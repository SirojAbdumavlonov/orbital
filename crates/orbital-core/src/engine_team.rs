//! Teams: servers and snippets shared through a self-hosted team server (docs/TEAMS.md).
//! A child module of engine.rs, so it uses the private audit plumbing.
//!
//! Nothing a teammate shares changes this computer by itself: a new or edited server or
//! snippet waits until the user accepts that exact revision (`team_accept`). Passwords,
//! key paths and sign-in settings are never part of what is shared.

use super::Engine;
use crate::audit::{Category, NewEvent, Outcome};
use crate::error::{Error, Result};
use crate::profiles::{self, AuthMethod, ProfileInput};
use crate::secrets::SecretStore;
use crate::snippets::{self, SnippetInput};
use orbital_team::client::{self, TeamClient, Trust};
use orbital_team::crypto::{parse_invite_link, Identity, TeamKey};
use orbital_team::proto::{MemberInfo, MemberState, Role, TeamInfo};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use zeroize::Zeroizing;

#[path = "engine_team_access.rs"]
mod access;
pub use access::{AccessState, FormerMember, TeamAccess, TeamSshKey};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamSummary {
    pub id: String,
    pub name: String,
    pub server: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamMember {
    pub id: String,
    pub name: String,
    pub role: Role,
    pub pending: bool,
    pub me: bool,
    pub fingerprint: String,
    /// This computer has checked this person's keys, or an admin it trusts has.
    pub verified: bool,
    /// The SSH key they asked teammates to give access to, if they published one.
    pub ssh_key: Option<TeamSshKey>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ItemStatus {
    /// Shared by the team, not on this computer.
    New,
    /// The team's version is newer than the one accepted here.
    Changed,
    /// Edited on this computer since it was last shared or accepted.
    Edited,
    Same,
    /// The team stopped sharing it; the copy here is untouched.
    Removed,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamItem {
    pub id: String,
    pub kind: String,
    pub rev: i64,
    pub status: ItemStatus,
    pub local_id: Option<String>,
    pub name: String,
    /// `user@host:port` for a server, the full command for a snippet.
    pub detail: String,
    pub sudo: bool,
    /// What is on this computer now, when it differs.
    pub local_detail: Option<String>,
    pub by: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamView {
    pub id: String,
    pub name: String,
    pub server: String,
    pub my_role: Role,
    pub pending: bool,
    pub my_fingerprint: String,
    pub members: Vec<TeamMember>,
    pub items: Vec<TeamItem>,
    /// People who are no longer in the team but whose SSH keys this computer knows.
    pub former: Vec<FormerMember>,
    /// Things that did not check out. Shown to the user as they are.
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamInviteRow {
    pub id: String,
    pub role: Role,
    pub label: String,
    pub expires_at: i64,
    pub used: bool,
}

/// What is shared for a server: where it is and as whom. Nothing about how to sign in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SharedServer {
    name: String,
    host: String,
    port: u16,
    username: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
enum Shared {
    Server(SharedServer),
    Snippet(SnippetInput),
}

/// Kept in the vault under `team:<id>`, behind the Touch ID gate.
#[derive(Serialize, Deserialize)]
struct Saved {
    identity: String,
    key: Option<String>,
    trust: Trust,
}

fn vault_key(team: &str) -> String {
    format!("team:{team}")
}

fn team_err(e: orbital_team::Error) -> Error {
    Error::Other(e.to_string())
}

/// Characters that make text look different from what it is (bidirectional overrides,
/// zero-width characters). A command containing them can't be reviewed by reading it.
fn deceptive(c: char) -> bool {
    matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

fn parse_shared(kind: &str, plain: &[u8]) -> Result<Shared> {
    let bad = |m: &str| Error::InvalidInput(m.to_string());
    match kind {
        "server" => {
            let s: SharedServer = serde_json::from_slice(plain).map_err(|_| bad("a shared server could not be read"))?;
            let host_ok = !s.host.is_empty()
                && s.host.len() <= 253
                && !s.host.starts_with('-')
                && s.host.chars().all(|c| c.is_alphanumeric() || ".-_:[]%".contains(c));
            let user_ok = !s.username.is_empty()
                && s.username.len() <= 128
                && !s.username.starts_with('-')
                && s.username.chars().all(|c| c.is_alphanumeric() || "._-@$\\".contains(c));
            let name_ok = !s.name.trim().is_empty() && s.name.len() <= 200 && !s.name.chars().any(|c| c.is_control() || deceptive(c));
            if !host_ok || !user_ok || !name_ok || s.port == 0 {
                return Err(bad("a shared server has a name, address or user that isn't allowed"));
            }
            Ok(Shared::Server(s))
        }
        "snippet" => {
            let s: SnippetInput = serde_json::from_slice(plain).map_err(|_| bad("a shared snippet could not be read"))?;
            let text = format!("{}{}{}", s.name, s.command, s.description.as_deref().unwrap_or(""));
            if text.chars().any(|c| deceptive(c) || (c.is_control() && c != '\n' && c != '\t')) {
                return Err(bad("a shared snippet contains hidden characters, so it can't be reviewed safely"));
            }
            Ok(Shared::Snippet(snippets::validate(&s)?))
        }
        _ => Err(bad("this kind of shared item needs a newer Orbital")),
    }
}

impl Shared {
    fn name(&self) -> &str {
        match self {
            Shared::Server(s) => &s.name,
            Shared::Snippet(s) => &s.name,
        }
    }
    fn detail(&self) -> String {
        match self {
            Shared::Server(s) => format!("{}@{}:{}", s.username, s.host, s.port),
            Shared::Snippet(s) => s.command.clone(),
        }
    }
    fn sudo(&self) -> bool {
        matches!(self, Shared::Snippet(s) if s.sudo)
    }
}

struct Row {
    id: String,
    kind: String,
    rev: i64,
    accepted_rev: i64,
    deleted: bool,
    local_id: Option<String>,
    remote: String,
    by: String,
}

impl Engine {
    pub fn team_list(&self) -> Result<Vec<TeamSummary>> {
        let conn = self.db.conn();
        let mut q = conn.prepare("SELECT id, name, server FROM teams ORDER BY created_at, id")?;
        let rows = q.query_map([], |r| {
            Ok(TeamSummary {
                id: r.get(0)?,
                name: r.get(1)?,
                server: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    fn team_row(&self, id: &str) -> Result<TeamSummary> {
        self.team_list()?
            .into_iter()
            .find(|t| t.id == id)
            .ok_or_else(|| Error::InvalidInput("this team is no longer on this computer".into()))
    }

    fn team_audit<T>(&self, action: &str, target: &str, r: &Result<T>) {
        self.record(
            None,
            NewEvent {
                category: Some(Category::Team),
                action: action.into(),
                target: Some(target.into()),
                outcome: Some(if r.is_ok() { Outcome::Success } else { Outcome::Failure }),
                details: r.as_ref().err().map(|e| serde_json::json!({ "error": e.to_string() })),
                ..Default::default()
            },
        );
    }

    async fn team_open(&self, id: &str) -> Result<(TeamSummary, TeamClient, Saved)> {
        let team = self.team_row(id)?;
        let key = vault_key(id);
        let unlock = if self.secrets.gate_enabled() && self.secrets.exists(&key)? {
            if !self.launch_verified.load(std::sync::atomic::Ordering::SeqCst) {
                self.verify_presence(format!("use your keys for the team \"{}\"", team.name))
                    .await?;
                self.launch_verified.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            Some(self.secrets.unlock())
        } else {
            None
        };
        let raw = self.secrets.get(&key)?;
        drop(unlock);
        let raw = raw.ok_or_else(|| Error::InvalidInput("your keys for this team are missing on this computer".into()))?;
        let saved: Saved = serde_json::from_str(&raw).map_err(|_| Error::Other("your saved keys for this team are damaged".into()))?;
        let bytes =
            Zeroizing::new(hex::decode(&saved.identity).map_err(|_| Error::Other("your saved keys for this team are damaged".into()))?);
        let client = TeamClient::new(&team.server, id, Identity::from_bytes(&bytes).map_err(team_err)?).map_err(team_err)?;
        Ok((team, client, saved))
    }

    fn team_save(&self, id: &str, saved: &Saved) -> Result<()> {
        let text = Zeroizing::new(serde_json::to_string(saved).expect("serialises"));
        self.secrets.set(&vault_key(id), &text)
    }

    fn team_insert(&self, id: &str, name: &str, server: &str) -> Result<()> {
        self.db.conn().execute(
            "INSERT INTO teams (id, name, server, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![id, name, server, chrono::Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub async fn team_create(&self, server: &str, setup_token: &str, name: &str, my_name: &str) -> Result<TeamSummary> {
        let _lock = self.team_lock.lock().await;
        let r = async {
            let identity = Identity::generate();
            let bytes = Zeroizing::new(identity.to_bytes());
            let (client, key, created) = client::create_team(server, setup_token.trim(), name, my_name, identity)
                .await
                .map_err(team_err)?;
            let mut trust = Trust::invited_by(&created.member_id);
            trust.epoch = 1;
            self.team_save(
                &created.team_id,
                &Saved {
                    identity: hex::encode(&*bytes),
                    key: Some(hex::encode(key.as_bytes())),
                    trust,
                },
            )?;
            self.team_insert(&created.team_id, name.trim(), client.server())?;
            self.team_row(&created.team_id)
        }
        .await;
        self.team_audit("team.create", name.trim(), &r);
        r
    }

    pub async fn team_join(&self, link: &str, my_name: &str) -> Result<TeamSummary> {
        let _lock = self.team_lock.lock().await;
        let r = async {
            let l = parse_invite_link(link).map_err(team_err)?;
            if self.team_row(&l.team).is_ok() {
                return Err(Error::InvalidInput("this computer is already in that team".into()));
            }
            let identity = Identity::generate();
            let bytes = Zeroizing::new(identity.to_bytes());
            let (client, _) = client::join_team(&l.server, &l.team, &l.secret, my_name, identity)
                .await
                .map_err(team_err)?;
            self.team_save(
                &l.team,
                &Saved {
                    identity: hex::encode(&*bytes),
                    key: None,
                    trust: Trust::invited_by(&l.by),
                },
            )?;
            // The team's name is known once an admin has approved; until then, its address.
            self.team_insert(&l.team, client.server().trim_start_matches("https://"), client.server())?;
            self.team_row(&l.team)
        }
        .await;
        let target = r.as_ref().map(|t| t.server.clone()).unwrap_or_default();
        self.team_audit("team.join", &target, &r);
        r
    }

    /// Fetches the team as it is now. Changes nothing locally except what is known about
    /// the team itself (its key once approved, and the list of shared items).
    pub async fn team_sync(&self, id: &str) -> Result<TeamView> {
        let _lock = self.team_lock.lock().await;
        let (team, client, mut saved) = self.team_open(id).await?;
        let info = client.info().await.map_err(team_err)?;
        let mut view = TeamView {
            id: team.id.clone(),
            name: team.name.clone(),
            server: team.server.clone(),
            my_role: info.my_role,
            pending: info.my_state == MemberState::Pending,
            my_fingerprint: client.keys().fingerprint(),
            members: Vec::new(),
            items: Vec::new(),
            former: Vec::new(),
            warnings: Vec::new(),
        };
        if view.pending {
            return Ok(view);
        }
        if info.name != team.name && !info.name.chars().any(|c| c.is_control() || deceptive(c)) {
            self.db
                .conn()
                .execute("UPDATE teams SET name = ?1 WHERE id = ?2", params![info.name, id])?;
            view.name = info.name.clone();
        }
        if saved.key.is_none() || info.epoch != saved.trust.epoch {
            match client.open_key(&info, &saved.trust) {
                Ok((key, trust)) => {
                    saved.key = Some(hex::encode(key.as_bytes()));
                    saved.trust = trust;
                    self.team_save(id, &saved)?;
                }
                Err(e) => view.warnings.push(e.to_string()),
            }
        }
        view.members = members(&info, &client, &saved.trust);
        if let Some(key) = saved.key.as_deref().and_then(decode_key) {
            let pulled = client.pull(&key, 0).await.map_err(team_err)?;
            if !pulled.undecryptable.is_empty() {
                view.warnings.push(format!(
                    "{} shared item(s) could not be opened with your team key and are not shown",
                    pulled.undecryptable.len()
                ));
            }
            for item in pulled.items.iter().filter(|i| i.kind == access::KIND) {
                if let Some(problem) = self.team_key_seen(id, &info, item)? {
                    view.warnings.push(problem);
                }
            }
            let conn = self.db.conn();
            for item in pulled.items.into_iter().filter(|i| i.kind != access::KIND) {
                let known: Option<i64> = conn
                    .query_row("SELECT rev FROM team_items WHERE team_id = ?1 AND id = ?2", [id, &item.id], |r| {
                        r.get(0)
                    })
                    .optional()?;
                if known.is_some_and(|k| item.rev < k) {
                    view.warnings
                        .push("the team server sent an older version of a shared item than before; it was ignored".into());
                    continue;
                }
                let remote = match &item.value {
                    None => String::new(),
                    Some(v) => match parse_shared(&item.kind, v) {
                        Ok(_) => String::from_utf8_lossy(v).into_owned(),
                        Err(e) => {
                            view.warnings.push(e.to_string());
                            continue;
                        }
                    },
                };
                conn.execute(
                    "INSERT INTO team_items (team_id, id, kind, rev, deleted, remote, updated_by) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT(team_id, id) DO UPDATE SET rev = ?4, deleted = ?5, updated_by = ?7,
                       remote = CASE WHEN ?5 THEN remote ELSE ?6 END",
                    params![id, item.id, item.kind, item.rev, item.deleted, remote, item.updated_by],
                )?;
            }
        }
        self.team_keys_into(id, &info, &mut view)?;
        let names: BTreeMap<&str, &str> = info.members.iter().map(|m| (m.id.as_str(), m.name.as_str())).collect();
        for row in self.team_rows(id)? {
            if let Some(item) = self.team_item(id, row, &names)? {
                view.items.push(item);
            }
        }
        view.items
            .sort_by(|a, b| (&a.kind, a.name.to_lowercase()).cmp(&(&b.kind, b.name.to_lowercase())));
        Ok(view)
    }

    fn team_rows(&self, team: &str) -> Result<Vec<Row>> {
        let conn = self.db.conn();
        let mut q =
            conn.prepare("SELECT id, kind, rev, accepted_rev, deleted, local_id, remote, updated_by FROM team_items WHERE team_id = ?1")?;
        let rows = q.query_map([team], |r| {
            Ok(Row {
                id: r.get(0)?,
                kind: r.get(1)?,
                rev: r.get(2)?,
                accepted_rev: r.get(3)?,
                deleted: r.get(4)?,
                local_id: r.get(5)?,
                remote: r.get(6)?,
                by: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// The local server or snippet in the form it is shared in, if it still exists.
    fn team_local(&self, kind: &str, local_id: &str) -> Option<Shared> {
        match kind {
            "server" => profiles::get(&self.db, local_id).ok().map(|p| {
                Shared::Server(SharedServer {
                    name: p.name,
                    host: p.host,
                    port: p.port,
                    username: p.username,
                })
            }),
            "snippet" => snippets::get(&self.db, local_id).ok().map(|s| {
                Shared::Snippet(SnippetInput {
                    name: s.name,
                    command: s.command,
                    description: s.description,
                    sudo: s.sudo,
                })
            }),
            _ => None,
        }
    }

    fn team_item(&self, team: &str, row: Row, names: &BTreeMap<&str, &str>) -> Result<Option<TeamItem>> {
        let Ok(remote) = parse_shared(&row.kind, row.remote.as_bytes()) else {
            return Ok(None);
        };
        let local = row.local_id.as_deref().and_then(|l| self.team_local(&row.kind, l));
        let status = match (&local, row.deleted) {
            (None, true) => return Ok(None),
            (Some(_), true) => ItemStatus::Removed,
            (None, false) => ItemStatus::New,
            (Some(l), false) if *l == remote => {
                if row.accepted_rev != row.rev {
                    // Same content under a new revision (a key rotation, say): nothing to review.
                    self.db.conn().execute(
                        "UPDATE team_items SET accepted_rev = rev WHERE team_id = ?1 AND id = ?2",
                        [team, &row.id],
                    )?;
                }
                ItemStatus::Same
            }
            (Some(_), false) if row.rev > row.accepted_rev => ItemStatus::Changed,
            (Some(_), false) => ItemStatus::Edited,
        };
        Ok(Some(TeamItem {
            id: row.id,
            kind: row.kind,
            rev: row.rev,
            status,
            name: remote.name().to_string(),
            detail: remote.detail(),
            sudo: remote.sudo(),
            local_detail: local.as_ref().filter(|l| **l != remote).map(|l| l.detail()),
            local_id: local.and(row.local_id),
            by: names.get(row.by.as_str()).map(|n| n.to_string()),
        }))
    }

    /// Shares a saved server or snippet with the team, or sends this computer's edits to
    /// one that is already shared.
    pub async fn team_share(&self, id: &str, kind: &str, local_id: &str) -> Result<()> {
        let _lock = self.team_lock.lock().await;
        let (team, client, saved) = self.team_open(id).await?;
        let r = async {
            let local = self
                .team_local(kind, local_id)
                .ok_or_else(|| Error::InvalidInput("that server or snippet no longer exists".into()))?;
            if kind == "server" && !profiles::get(&self.db, local_id)?.protocol.is_ssh() {
                return Err(Error::InvalidInput("only SSH servers can be shared with a team".into()));
            }
            let plain = serde_json::to_vec(&local).expect("serialises");
            parse_shared(kind, &plain)?;
            let key = saved
                .key
                .as_deref()
                .and_then(decode_key)
                .ok_or_else(|| Error::InvalidInput("you have not received the team key yet".into()))?;
            let linked = self
                .team_rows(id)?
                .into_iter()
                .find(|row| row.kind == kind && !row.deleted && row.local_id.as_deref() == Some(local_id));
            let (record, base) = match &linked {
                Some(row) if row.rev > row.accepted_rev => {
                    return Err(Error::InvalidInput("someone in the team changed this first: look at their version before sending yours".into()))
                }
                Some(row) => (row.id.clone(), row.rev),
                None => (uuid::Uuid::new_v4().to_string(), 0),
            };
            let rec = client.put(&key, saved.trust.epoch, &record, kind, base, &plain).await.map_err(|e| match e {
                orbital_team::Error::Server { ref code, .. } if code == "conflict" => {
                    Error::InvalidInput("someone in the team changed this first: refresh and look at their version".into())
                }
                e => team_err(e),
            })?;
            self.db.conn().execute(
                "INSERT INTO team_items (team_id, id, kind, rev, accepted_rev, deleted, local_id, remote, updated_by) VALUES (?1, ?2, ?3, ?4, ?4, 0, ?5, ?6, ?7)
                 ON CONFLICT(team_id, id) DO UPDATE SET rev = ?4, accepted_rev = ?4, deleted = 0, local_id = ?5, remote = ?6, updated_by = ?7",
                params![id, record, kind, rec.rev, local_id, String::from_utf8_lossy(&plain), client.member],
            )?;
            Ok(())
        }
        .await;
        self.team_audit("team.share", &format!("{} · {kind}", team.name), &r);
        r
    }

    /// Takes the team's version of one item onto this computer. `rev` is the revision the
    /// user was looking at: if the item changed since, nothing happens.
    pub fn team_accept(&self, id: &str, item: &str, rev: i64) -> Result<()> {
        let team = self.team_row(id)?;
        let row = self
            .team_rows(id)?
            .into_iter()
            .find(|r| r.id == item)
            .ok_or_else(|| Error::InvalidInput("that item is no longer shared".into()))?;
        let r = (|| {
            if row.rev != rev {
                return Err(Error::InvalidInput(
                    "this item changed again since you looked at it: check it once more".into(),
                ));
            }
            let local_id = if row.deleted {
                None // Keep the copy here; only stop linking it to the team.
            } else {
                let existing = row.local_id.clone().filter(|l| self.team_local(&row.kind, l).is_some());
                Some(match parse_shared(&row.kind, row.remote.as_bytes())? {
                    Shared::Snippet(s) => self.save_snippet(existing.as_deref(), &s)?.id,
                    Shared::Server(s) => match existing {
                        Some(l) => {
                            let p = profiles::get(&self.db, &l)?;
                            let input = ProfileInput {
                                name: s.name,
                                host: s.host,
                                port: Some(s.port),
                                username: s.username,
                                auth_method: p.auth_method,
                                key_path: p.key_path,
                                sudo_mode: Some(p.sudo_mode),
                                group_name: p.group_name,
                                color: p.color,
                                initial_path: p.initial_path,
                                jump_profile_id: p.jump_profile_id,
                                protocol: p.protocol,
                                region: p.region,
                                path_style: p.path_style,
                            };
                            // Through the engine: a new address or user drops the saved passwords.
                            self.update_profile(&l, input)?.id
                        }
                        None => {
                            let key_path = self.team_my_key_path(id);
                            self.create_profile(ProfileInput {
                                name: s.name,
                                host: s.host,
                                port: Some(s.port),
                                username: s.username,
                                auth_method: if key_path.is_some() { AuthMethod::Key } else { AuthMethod::Agent },
                                key_path,
                                sudo_mode: None,
                                group_name: Some(team.name.clone()),
                                color: None,
                                initial_path: None,
                                jump_profile_id: None,
                                protocol: Default::default(),
                                region: None,
                                path_style: false,
                            })?
                            .id
                        }
                    },
                })
            };
            self.db.conn().execute(
                "UPDATE team_items SET accepted_rev = rev, local_id = ?1 WHERE team_id = ?2 AND id = ?3",
                params![local_id, id, item],
            )?;
            Ok(())
        })();
        self.team_audit("team.accept", &format!("{} · {}", team.name, row.kind), &r);
        r
    }

    /// Stops sharing an item with the team. Everyone keeps the copies they already have.
    pub async fn team_unshare(&self, id: &str, item: &str) -> Result<()> {
        let _lock = self.team_lock.lock().await;
        let (team, client, saved) = self.team_open(id).await?;
        let row = self
            .team_rows(id)?
            .into_iter()
            .find(|r| r.id == item)
            .ok_or_else(|| Error::InvalidInput("that item is no longer shared".into()))?;
        let r = async {
            let rec = client.delete(saved.trust.epoch, item, &row.kind, row.rev).await.map_err(team_err)?;
            self.db.conn().execute(
                "UPDATE team_items SET rev = ?1, accepted_rev = ?1, deleted = 1, local_id = NULL WHERE team_id = ?2 AND id = ?3",
                params![rec.rev, id, item],
            )?;
            Ok(())
        }
        .await;
        self.team_audit("team.unshare", &format!("{} · {}", team.name, row.kind), &r);
        r
    }

    /// An invite link for one person. It contains the secret, so it is returned once and not stored.
    pub async fn team_invite(&self, id: &str, as_role: &str, label: &str) -> Result<String> {
        let role = role(as_role)?;
        let _lock = self.team_lock.lock().await;
        let (team, client, _) = self.team_open(id).await?;
        let r = client
            .create_invite(role, label, 7 * 24 * 3600)
            .await
            .map(|(_, link)| link)
            .map_err(team_err);
        self.team_audit("team.invite", &format!("{} · {}", team.name, role.as_str()), &r);
        r
    }

    pub async fn team_invites(&self, id: &str) -> Result<Vec<TeamInviteRow>> {
        let _lock = self.team_lock.lock().await;
        let (_, client, _) = self.team_open(id).await?;
        let rows = client.invites().await.map_err(team_err)?;
        Ok(rows
            .into_iter()
            .map(|i| TeamInviteRow {
                id: i.id,
                role: i.role,
                label: i.label,
                expires_at: i.expires_at,
                used: i.used,
            })
            .collect())
    }

    pub async fn team_revoke_invite(&self, id: &str, invite: &str) -> Result<()> {
        let _lock = self.team_lock.lock().await;
        let (team, client, _) = self.team_open(id).await?;
        let r = client.revoke_invite(invite).await.map_err(team_err);
        self.team_audit("team.invite_revoke", &team.name, &r);
        r
    }

    /// The member as the server lists them now, provided their fingerprint is still the one
    /// the user compared.
    async fn team_member_as_seen(client: &TeamClient, member: &str, fingerprint: &str) -> Result<MemberInfo> {
        let info = client.info().await.map_err(team_err)?;
        let m = info
            .members
            .into_iter()
            .find(|m| m.id == member)
            .ok_or_else(|| Error::InvalidInput("this person is no longer in the team".into()))?;
        if m.keys.fingerprint() != fingerprint || m.keys.member_id() != m.id {
            return Err(Error::InvalidInput(
                "this person's keys are not the ones you checked, so nothing was done".into(),
            ));
        }
        Ok(m)
    }

    /// Lets a waiting person in. `fingerprint` is the code the admin compared with them.
    pub async fn team_approve(&self, id: &str, member: &str, fingerprint: &str) -> Result<()> {
        let _lock = self.team_lock.lock().await;
        let (team, client, mut saved) = self.team_open(id).await?;
        let r = async {
            let m = Self::team_member_as_seen(&client, member, fingerprint).await?;
            let key = saved
                .key
                .as_deref()
                .and_then(decode_key)
                .ok_or_else(|| Error::InvalidInput("you have not received the team key yet".into()))?;
            saved.trust = client.approve(&key, &saved.trust, &m).await.map_err(team_err)?;
            self.team_save(id, &saved)
        }
        .await;
        self.team_audit("team.approve", &team.name, &r);
        r
    }

    /// Records that the user compared this member's fingerprint with them.
    pub async fn team_verify(&self, id: &str, member: &str, fingerprint: &str) -> Result<()> {
        let _lock = self.team_lock.lock().await;
        let (team, client, mut saved) = self.team_open(id).await?;
        let r = async {
            let m = Self::team_member_as_seen(&client, member, fingerprint).await?;
            saved.trust.roster.members.insert(m.id.clone());
            if m.role >= Role::Admin {
                saved.trust.roster.admins.insert(m.id);
            }
            self.team_save(id, &saved)
        }
        .await;
        self.team_audit("team.verify", &team.name, &r);
        r
    }

    pub async fn team_set_role(&self, id: &str, member: &str, as_role: &str) -> Result<()> {
        let role = role(as_role)?;
        let _lock = self.team_lock.lock().await;
        let (team, client, mut saved) = self.team_open(id).await?;
        let r = async {
            client.set_role(member, role).await.map_err(team_err)?;
            if role < Role::Admin && member != client.member {
                saved.trust.roster.admins.remove(member);
                self.team_save(id, &saved)?;
            }
            Ok(())
        }
        .await;
        self.team_audit("team.role", &format!("{} · {}", team.name, role.as_str()), &r);
        r
    }

    /// Removes someone and moves the team to a new key. The removal stands even if the key
    /// could not be changed; the returned text then says why.
    pub async fn team_remove_member(&self, id: &str, member: &str) -> Result<Option<String>> {
        let _lock = self.team_lock.lock().await;
        let (team, client, mut saved) = self.team_open(id).await?;
        let r = async {
            let removed = client.remove(member).await.map_err(team_err)?;
            saved.trust.roster.members.remove(member);
            saved.trust.roster.admins.remove(member);
            self.team_save(id, &saved)?;
            if !removed.rotate_needed {
                return Ok(None);
            }
            Ok(self.team_rotate_locked(id, &client, &mut saved).await.err().map(|e| e.to_string()))
        }
        .await;
        self.team_audit("team.remove_member", &team.name, &r);
        r
    }

    async fn team_rotate_locked(&self, id: &str, client: &TeamClient, saved: &mut Saved) -> Result<()> {
        let key = saved
            .key
            .as_deref()
            .and_then(decode_key)
            .ok_or_else(|| Error::InvalidInput("you have not received the team key yet".into()))?;
        let (new, trust) = client.rotate(&key, &saved.trust).await.map_err(team_err)?;
        saved.key = Some(hex::encode(new.as_bytes()));
        saved.trust = trust;
        self.team_save(id, saved)
    }

    pub async fn team_rotate(&self, id: &str) -> Result<()> {
        let _lock = self.team_lock.lock().await;
        let (team, client, mut saved) = self.team_open(id).await?;
        let r = self.team_rotate_locked(id, &client, &mut saved).await;
        self.team_audit("team.rotate", &team.name, &r);
        r
    }

    /// Leaves the team and forgets it here. With `local_only` the team server isn't asked,
    /// for a server that is gone. Servers and snippets already on this computer stay.
    pub async fn team_leave(&self, id: &str, local_only: bool) -> Result<()> {
        let _lock = self.team_lock.lock().await;
        let team = self.team_row(id)?;
        let r = async {
            if !local_only {
                let (_, client, _) = self.team_open(id).await?;
                match client.remove(&client.member).await {
                    Ok(_) => {}
                    // Already removed by someone else.
                    Err(orbital_team::Error::Server { status: 401, .. }) => {}
                    Err(e) => return Err(team_err(e)),
                }
            }
            self.secrets.delete(&vault_key(id))?;
            let conn = self.db.conn();
            conn.execute("DELETE FROM team_items WHERE team_id = ?1", [id])?;
            conn.execute("DELETE FROM team_keys WHERE team_id = ?1", [id])?;
            conn.execute("DELETE FROM teams WHERE id = ?1", [id])?;
            Ok(())
        }
        .await;
        self.team_audit("team.leave", &team.name, &r);
        r
    }
}

/// The team server this build creates teams on: the `ORBITAL_TEAM_URL` build variable.
/// Empty or unset means none, and the user types an address. Development builds also read
/// it from the environment they are started in.
pub fn default_server() -> Option<String> {
    let run = if cfg!(debug_assertions) {
        std::env::var("ORBITAL_TEAM_URL").ok()
    } else {
        None
    };
    pick_server(run.as_deref().or(option_env!("ORBITAL_TEAM_URL")))
}

fn pick_server(value: Option<&str>) -> Option<String> {
    let v = value?.trim().trim_end_matches('/');
    (!v.is_empty()).then(|| v.to_string())
}

fn role(text: &str) -> Result<Role> {
    Role::parse(text).ok_or_else(|| Error::InvalidInput("that is not a role".into()))
}

fn decode_key(hex_key: &str) -> Option<TeamKey> {
    TeamKey::from_bytes(&Zeroizing::new(hex::decode(hex_key).ok()?)).ok()
}

fn members(info: &TeamInfo, client: &TeamClient, trust: &Trust) -> Vec<TeamMember> {
    info.members
        .iter()
        .map(|m| TeamMember {
            id: m.id.clone(),
            name: m.name.clone(),
            role: m.role,
            pending: m.state == MemberState::Pending,
            me: m.id == client.member,
            fingerprint: m.keys.fingerprint(),
            verified: m.id == client.member || (m.keys.member_id() == m.id && trust.roster.members.contains(&m.id)),
            ssh_key: None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(host: &str, user: &str) -> Result<Shared> {
        parse_shared(
            "server",
            &serde_json::to_vec(&serde_json::json!({"name": "web", "host": host, "port": 22, "username": user})).unwrap(),
        )
    }

    #[test]
    fn an_empty_build_variable_means_no_built_in_server() {
        assert_eq!(super::pick_server(None), None);
        assert_eq!(super::pick_server(Some("  ")), None);
        assert_eq!(
            super::pick_server(Some("https://team.example.com/")).as_deref(),
            Some("https://team.example.com")
        );
    }

    #[test]
    fn shared_servers_are_checked_before_they_can_be_accepted() {
        assert!(server("203.0.113.10", "deploy").is_ok());
        assert!(server("[2001:db8::1]", "root").is_ok());
        for host in ["", "-oProxyCommand=x", "a b", "a;rm", "a\nb", "$(x)"] {
            assert!(server(host, "root").is_err(), "{host}");
        }
        for user in ["", "-l", "a b", "a;b", "a\nb"] {
            assert!(server("example.com", user).is_err(), "{user}");
        }
    }

    #[test]
    fn a_snippet_that_hides_what_it_runs_is_refused() {
        let snip = |c: &str| {
            parse_shared(
                "snippet",
                &serde_json::to_vec(&serde_json::json!({"name": "x", "command": c})).unwrap(),
            )
        };
        assert!(snip("df -h\nuptime").is_ok());
        assert!(snip("echo safe \u{202e} hs.live").is_err());
        assert!(snip("echo a\u{200b}b").is_err());
        assert!(snip("echo a\u{1b}[2Kb").is_err());
        assert!(snip("echo a\rrm -rf /").is_err());
    }

    #[test]
    fn what_is_shared_about_a_server_has_no_way_to_sign_in() {
        let json = serde_json::to_value(SharedServer {
            name: "web".into(),
            host: "example.com".into(),
            port: 22,
            username: "deploy".into(),
        })
        .unwrap();
        let mut keys: Vec<_> = json.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["host", "name", "port", "username"]);
    }
}
