//! What the app uses to talk to a team server. Every call is signed with the member's
//! identity; records and audit events are sealed with the team key before they leave.

use crate::crypto::*;
use crate::proto::*;
use crate::{Error, Result};
use reqwest::Method;
use serde::{de::DeserializeOwned, Serialize};
use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// A server address is `https://host[:port]`. Plain `http://` is only for this computer.
pub fn check_server_url(server: &str) -> Result<String> {
    let u = url::Url::parse(server.trim()).map_err(|_| Error::Invalid("that is not a web address".into()))?;
    let host = u.host_str().ok_or_else(|| Error::Invalid("the address has no host".into()))?;
    let local = matches!(host, "localhost" | "127.0.0.1" | "[::1]" | "::1");
    match u.scheme() {
        "https" => {}
        "http" if local => {}
        "http" => {
            return Err(Error::Invalid(
                "a team server must use https:// (http:// is only allowed for localhost)".into(),
            ))
        }
        _ => return Err(Error::Invalid("a team server address starts with https://".into())),
    }
    if (!u.path().is_empty() && u.path() != "/") || u.query().is_some() || u.fragment().is_some() || !u.username().is_empty() {
        return Err(Error::Invalid(
            "give just the server's address, like https://team.example.com".into(),
        ));
    }
    Ok(u.as_str().trim_end_matches('/').to_string())
}

fn http() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| Error::Network(e.to_string()))
}

async fn finish<R: DeserializeOwned>(resp: reqwest::Response) -> Result<R> {
    let status = resp.status();
    let bytes = resp.bytes().await.map_err(|e| Error::Network(e.to_string()))?;
    if status.is_success() {
        return serde_json::from_slice(&bytes).map_err(|e| Error::Network(format!("the team server's answer was not understood: {e}")));
    }
    Err(match serde_json::from_slice::<ErrorBody>(&bytes) {
        Ok(b) => Error::Server {
            status: status.as_u16(),
            code: b.code,
            message: b.message,
            current: b.current.map(Box::new),
        },
        Err(_) => Error::Server {
            status: status.as_u16(),
            code: "unknown".into(),
            message: format!("the team server answered {status}"),
            current: None,
        },
    })
}

fn net(e: reqwest::Error) -> Error {
    Error::Network(if e.is_connect() {
        "could not reach the team server".to_string()
    } else {
        e.to_string()
    })
}

/// Asks a server whether it is a team server and which version.
pub async fn health(server: &str) -> Result<serde_json::Value> {
    let base = check_server_url(server)?;
    finish(http()?.get(format!("{base}/v1/health")).send().await.map_err(net)?).await
}

/// Creates a team. The setup token is the one the server printed when it first started.
pub async fn create_team(
    server: &str,
    setup_token: &str,
    name: &str,
    member_name: &str,
    identity: Identity,
) -> Result<(TeamClient, TeamKey, CreatedTeam)> {
    let base = check_server_url(server)?;
    let key = TeamKey::generate();
    let keys = identity.public();
    let id = new_team_id();
    let wrapped_key = wrap_key(&key, &keys.boxk, &wrap_context(&id, 1, &keys.member_id()))?;
    let body = CreateTeam {
        id,
        name: name.into(),
        member_name: member_name.into(),
        keys,
        wrapped_key,
    };
    let resp = http()?
        .post(format!("{base}/v1/teams"))
        .bearer_auth(setup_token)
        .body(serde_json::to_vec(&body).expect("serialises"))
        .header("content-type", "application/json")
        .send()
        .await
        .map_err(net)?;
    let created: CreatedTeam = finish(resp).await?;
    let client = TeamClient {
        http: http()?,
        base,
        team: created.team_id.clone(),
        member: created.member_id.clone(),
        me: identity,
    };
    Ok((client, key, created))
}

/// Joins with an invite secret. The member is **pending** until an admin approves.
pub async fn join_team(server: &str, team: &str, secret: &str, member_name: &str, identity: Identity) -> Result<(TeamClient, Joined)> {
    let base = check_server_url(server)?;
    let body = Join {
        secret: secret.into(),
        member_name: member_name.into(),
        keys: identity.public(),
    };
    let resp = http()?
        .post(format!("{base}/v1/teams/{team}/join"))
        .body(serde_json::to_vec(&body).expect("serialises"))
        .header("content-type", "application/json")
        .send()
        .await
        .map_err(net)?;
    let joined: Joined = finish(resp).await?;
    Ok((
        TeamClient {
            http: http()?,
            base,
            team: team.into(),
            member: joined.member_id.clone(),
            me: identity,
        },
        joined,
    ))
}

/// One record as the app sees it after opening it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub kind: String,
    pub rev: i64,
    pub deleted: bool,
    pub updated_by: String,
    pub updated_at: i64,
    /// The decrypted bytes (JSON, by convention); `None` for a deletion.
    pub value: Option<Vec<u8>>,
}

#[derive(Debug, Default)]
pub struct Pulled {
    pub items: Vec<Item>,
    /// Records that could not be opened with the key given (a damaged blob, or sealed for
    /// another epoch). The app must not drop its copy because of these.
    pub undecryptable: Vec<String>,
    pub cursor: i64,
}

pub struct TeamClient {
    http: reqwest::Client,
    base: String,
    pub team: String,
    pub member: String,
    me: Identity,
}

impl TeamClient {
    pub fn new(server: &str, team: &str, identity: Identity) -> Result<TeamClient> {
        Ok(TeamClient {
            http: http()?,
            base: check_server_url(server)?,
            team: team.into(),
            member: identity.public().member_id(),
            me: identity,
        })
    }

    pub fn server(&self) -> &str {
        &self.base
    }

    pub fn keys(&self) -> PublicKeys {
        self.me.public()
    }

    async fn call<R: DeserializeOwned>(&self, method: Method, path: &str, body: Option<Vec<u8>>) -> Result<R> {
        let body = body.unwrap_or_default();
        let time = unix_now();
        let nonce = new_nonce();
        let sig = sign_request(&self.me, method.as_str(), path, time, &nonce, &body);
        let mut req = self
            .http
            .request(method, format!("{}{path}", self.base))
            .header("x-orbital-member", &self.member)
            .header("x-orbital-time", time.to_string())
            .header("x-orbital-nonce", nonce)
            .header("x-orbital-signature", sig);
        if !body.is_empty() {
            req = req.header("content-type", "application/json").body(body);
        }
        finish(req.send().await.map_err(net)?).await
    }

    fn t(&self, rest: &str) -> String {
        format!("/v1/teams/{}{rest}", self.team)
    }

    fn json<T: Serialize>(v: &T) -> Option<Vec<u8>> {
        Some(serde_json::to_vec(v).expect("serialises"))
    }

    pub async fn info(&self) -> Result<TeamInfo> {
        self.call(Method::GET, &self.t(""), None).await
    }

    /// The team key for the current epoch, once approved.
    pub fn open_key(&self, info: &TeamInfo) -> Result<TeamKey> {
        let w = info
            .wrapped_key
            .as_ref()
            .ok_or_else(|| Error::Invalid("you have not been approved yet".into()))?;
        unwrap_key(&self.me, &w.key, &wrap_context(&self.team, w.epoch, &self.member))
    }

    /// Makes an invite and returns the link to send to the person (the secret is only in
    /// the link; the server keeps its hash).
    pub async fn create_invite(&self, role: Role, label: &str, valid_for_secs: i64) -> Result<(InviteInfo, String)> {
        let secret = new_invite_secret();
        let n = NewInvite {
            secret_hash: invite_hash(&secret),
            role,
            label: label.into(),
            expires_at: unix_now() + valid_for_secs,
        };
        let info: InviteInfo = self.call(Method::POST, &self.t("/invites"), Self::json(&n)).await?;
        Ok((info, invite_link(&self.base, &self.team, &secret)))
    }

    pub async fn invites(&self) -> Result<Vec<InviteInfo>> {
        self.call(Method::GET, &self.t("/invites"), None).await
    }

    pub async fn revoke_invite(&self, id: &str) -> Result<()> {
        self.call::<serde_json::Value>(Method::DELETE, &self.t(&format!("/invites/{id}")), None)
            .await
            .map(|_| ())
    }

    /// Hands the team key to a pending member. The caller has checked their fingerprint.
    pub async fn approve(&self, key: &TeamKey, epoch: i64, member: &MemberInfo) -> Result<()> {
        let wrapped = wrap_key(key, &member.keys.boxk, &wrap_context(&self.team, epoch, &member.id))?;
        self.call::<serde_json::Value>(
            Method::PUT,
            &self.t(&format!("/members/{}/key", member.id)),
            Self::json(&Approve {
                epoch,
                wrapped_key: wrapped,
            }),
        )
        .await
        .map(|_| ())
    }

    pub async fn set_role(&self, member: &str, role: Role) -> Result<()> {
        self.call::<serde_json::Value>(
            Method::PUT,
            &self.t(&format!("/members/{member}/role")),
            Self::json(&SetRole { role }),
        )
        .await
        .map(|_| ())
    }

    /// Removes a member (or leaves, with your own id). If the answer says `rotate_needed`,
    /// call `rotate` next.
    pub async fn remove(&self, member: &str) -> Result<Removed> {
        self.call(Method::DELETE, &self.t(&format!("/members/{member}")), None).await
    }

    /// Seals and sends one record. `base_rev` is the revision the edit started from (0 for new).
    pub async fn put(&self, key: &TeamKey, epoch: i64, id: &str, kind: &str, base_rev: i64, plain: &[u8]) -> Result<Record> {
        let blob = seal(key, &record_aad(&self.team, id, kind, base_rev + 1, epoch), plain);
        let body = RecordPut {
            kind: kind.into(),
            base_rev,
            epoch,
            blob,
            deleted: false,
        };
        self.call(Method::PUT, &self.t(&format!("/records/{id}")), Self::json(&body)).await
    }

    pub async fn delete(&self, epoch: i64, id: &str, kind: &str, base_rev: i64) -> Result<Record> {
        let body = RecordPut {
            kind: kind.into(),
            base_rev,
            epoch,
            blob: String::new(),
            deleted: true,
        };
        self.call(Method::PUT, &self.t(&format!("/records/{id}")), Self::json(&body)).await
    }

    /// Everything that changed after `since` (use 0 the first time, then the returned cursor).
    pub async fn pull(&self, key: &TeamKey, since: i64) -> Result<Pulled> {
        let mut out = Pulled {
            cursor: since,
            ..Default::default()
        };
        loop {
            let page: Changes = self
                .call(Method::GET, &self.t(&format!("/records?since={}", out.cursor)), None)
                .await?;
            if page.records.is_empty() {
                return Ok(out);
            }
            out.cursor = page.cursor;
            for r in page.records {
                let value = if r.deleted {
                    None
                } else {
                    match open(key, &record_aad(&self.team, &r.id, &r.kind, r.rev, r.epoch), &r.blob) {
                        Ok(v) => Some(v),
                        Err(_) => {
                            out.undecryptable.push(r.id.clone());
                            continue;
                        }
                    }
                };
                out.items.push(Item {
                    id: r.id,
                    kind: r.kind,
                    rev: r.rev,
                    deleted: r.deleted,
                    updated_by: r.updated_by,
                    updated_at: r.updated_at,
                    value,
                });
            }
        }
    }

    /// Moves the team to a new key, for after someone who held the old one was removed.
    /// Every live record is opened with `old` and sealed again. Returns the new key and epoch;
    /// the caller must save them. Fails with `conflict` if a record changed meanwhile: retry.
    pub async fn rotate(&self, old: &TeamKey) -> Result<(TeamKey, i64)> {
        let info = self.info().await?;
        let epoch = info.epoch + 1;
        let new = TeamKey::generate();
        let mut wrapped_keys = BTreeMap::new();
        for m in info.members.iter().filter(|m| m.state == MemberState::Active) {
            wrapped_keys.insert(m.id.clone(), wrap_key(&new, &m.keys.boxk, &wrap_context(&self.team, epoch, &m.id))?);
        }
        let pulled = self.pull(old, 0).await?;
        if !pulled.undecryptable.is_empty() {
            return Err(Error::Crypto(format!(
                "{} records could not be opened with the current key, so the key was not rotated",
                pulled.undecryptable.len()
            )));
        }
        let mut records = Vec::new();
        for it in pulled.items.into_iter().filter(|i| !i.deleted) {
            let plain = it.value.expect("live records have a value");
            records.push(RotatedRecord {
                blob: seal(&new, &record_aad(&self.team, &it.id, &it.kind, it.rev + 1, epoch), &plain),
                id: it.id,
                base_rev: it.rev,
            });
        }
        self.call::<serde_json::Value>(
            Method::POST,
            &self.t("/rotate"),
            Self::json(&Rotate {
                epoch,
                wrapped_keys,
                records,
            }),
        )
        .await?;
        Ok((new, epoch))
    }

    /// Sends audit events (already turned into bytes by the app); each one gets `seq`.
    pub async fn push_audit(&self, key: &TeamKey, epoch: i64, events: &[(i64, Vec<u8>)]) -> Result<usize> {
        let events = events
            .iter()
            .map(|(seq, plain)| AuditEventIn {
                seq: *seq,
                blob: seal(key, &audit_aad(&self.team, &self.member, *seq, epoch), plain),
            })
            .collect();
        let r: AuditAccepted = self
            .call(Method::POST, &self.t("/audit"), Self::json(&AuditBatch { epoch, events }))
            .await?;
        Ok(r.accepted)
    }

    pub async fn audit(&self, after: i64, limit: i64) -> Result<Vec<AuditRow>> {
        let p: AuditPage = self
            .call(Method::GET, &self.t(&format!("/audit?after={after}&limit={limit}")), None)
            .await?;
        Ok(p.rows)
    }

    /// Opens one audit row with the key of its epoch.
    pub fn open_audit(&self, key: &TeamKey, row: &AuditRow) -> Result<Vec<u8>> {
        open(key, &audit_aad(&self.team, &row.member_id, row.seq, row.epoch), &row.blob)
    }
}
