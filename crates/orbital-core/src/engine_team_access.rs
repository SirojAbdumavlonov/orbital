//! Giving teammates SSH access, and taking it away. A child module of engine_team.rs.
//!
//! A member publishes the public half of one of their SSH keys as a team record signed
//! with their team identity, so neither the team server nor another member can put a
//! different key under their name. Giving access adds that key to the connected account's
//! authorized_keys; taking it away removes every key that was ever theirs. Who has access
//! is always read from the server itself.

use super::{deceptive, TeamView};
use crate::audit::Category;
use crate::engine::Engine;
use crate::error::{Error, Result};
use crate::profiles::{self, AuthMethod, ProfileInput};
use crate::sshkeys;
use orbital_team::client::Item;
use orbital_team::crypto::{verify_statement, PublicKeys};
use orbital_team::proto::{MemberState, TeamInfo};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub(super) const KIND: &str = "ssh_key";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamSshKey {
    /// `SHA256:…`
    pub fingerprint: String,
    pub algorithm: String,
    /// The same key is in this computer's ~/.ssh.
    pub on_this_computer: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormerMember {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AccessState {
    /// None of their keys can sign in to this account.
    None,
    /// The key they use now can.
    Current,
    /// Only a key they have since replaced can.
    Old,
    /// Their key is still listed, but the time it was given for is over.
    Expired,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamAccess {
    pub state: AccessState,
    /// The account that was looked at: the one this connection signs in as.
    pub user: String,
    /// When access that was given for a while ends or ended (`2026-03-04 15:30`, the server's clock).
    pub until: Option<String>,
}

/// What a `ssh_key` record holds.
#[derive(Serialize, Deserialize)]
struct Published {
    keys: PublicKeys,
    /// `type base64`, without options or comment.
    line: String,
    issued: i64,
    sig: String,
}

fn record_id(member: &str) -> String {
    format!("key-{member}")
}

fn statement(team: &str, member: &str, line: &str, issued: i64) -> String {
    format!("ssh-key\n{team}\n{member}\n{issued}\n{line}")
}

/// The key alone: whatever options or comment came with it are dropped.
fn bare_line(line: &str) -> Result<(String, String)> {
    let line = sshkeys::validate_public_line(line)?;
    let (_, algorithm, b64, _) = sshkeys::split_line(&line).expect("validated");
    let fingerprint = sshkeys::fingerprint(&algorithm, &b64).expect("validated");
    if algorithm == "ssh-dss" {
        return Err(Error::InvalidInput(
            "DSA keys are no longer safe: choose or make an ed25519 key".into(),
        ));
    }
    Ok((format!("{algorithm} {b64}"), fingerprint))
}

/// The record's key, if it really is that member's own statement for this team.
fn verified(team: &str, record: &str, plain: &[u8]) -> Option<(String, String, String, i64)> {
    let p: Published = serde_json::from_slice(plain).ok()?;
    let member = p.keys.member_id();
    if record != record_id(&member) || !verify_statement(&p.keys, &statement(team, &member, &p.line, p.issued), &p.sig) {
        return None;
    }
    let (line, fingerprint) = bare_line(&p.line).ok()?;
    (line == p.line).then_some((member, line, fingerprint, p.issued))
}

/// The `expiry-time` on an authorized_keys line, as `YYYYMMDDHHMM`.
fn expiry_of(options: Option<&str>) -> Option<String> {
    let rest = options?.split_once("expiry-time=\"")?.1;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    match digits.len() {
        8 => Some(format!("{digits}0000")),
        12 | 14 => Some(digits[..12].to_string()),
        _ => None,
    }
}

fn readable(stamp: &str) -> String {
    format!(
        "{}-{}-{} {}:{}",
        &stamp[..4],
        &stamp[4..6],
        &stamp[6..8],
        &stamp[8..10],
        &stamp[10..12]
    )
}

/// Prints the server's clock `hours` from now, as sshd reads `expiry-time` (GNU date, then BSD).
fn clock_command(hours: u32) -> String {
    format!("date -d '+{hours} hours' +%Y%m%d%H%M 2>/dev/null || date -v+{hours}H +%Y%m%d%H%M")
}

/// The comment on the line we add, so whoever reads authorized_keys later knows whose it is.
fn comment_for(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || "._-".contains(c) { c } else { '-' })
        .take(64)
        .collect();
    format!("orbital-team:{name}")
}

struct Known {
    fingerprint: String,
    name: String,
    line: String,
}

impl Engine {
    /// Every key known to have been this member's, the one they use now first.
    fn team_keys_of(&self, team: &str, member: &str) -> Result<Vec<Known>> {
        let conn = self.db.conn();
        let mut q = conn.prepare(
            "SELECT fingerprint, name, line FROM team_keys WHERE team_id = ?1 AND member_id = ?2 ORDER BY issued DESC, rowid DESC",
        )?;
        let rows = q.query_map([team, member], |r| {
            Ok(Known {
                fingerprint: r.get(0)?,
                name: r.get(1)?,
                line: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    fn team_key_keep(&self, team: &str, member: &str, name: &str, line: &str, fingerprint: &str, issued: i64) -> Result<()> {
        self.db.conn().execute(
            "INSERT INTO team_keys (team_id, member_id, fingerprint, name, line, issued) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(team_id, member_id, fingerprint) DO UPDATE SET name = ?4, issued = MAX(issued, ?6)",
            params![team, member, fingerprint, name, line, issued],
        )?;
        Ok(())
    }

    /// Takes in one `ssh_key` record during a sync. Returns a warning when it doesn't check out.
    pub(super) fn team_key_seen(&self, team: &str, info: &TeamInfo, item: &Item) -> Result<Option<String>> {
        let Some(plain) = item.value.as_deref() else {
            return Ok(None);
        };
        let Some((member, line, fingerprint, issued)) = verified(team, &item.id, plain) else {
            return Ok(Some(
                "an SSH key shared in this team is not signed by the person it claims to belong to, so it was ignored".into(),
            ));
        };
        let listed = info.members.iter().find(|m| m.id == member);
        let name = match listed {
            Some(m) => m.name.clone(),
            // Someone who has left: only followed while this computer still lists them, so
            // "Stop listing" stays done.
            None => match self.team_keys_of(team, &member)?.into_iter().next() {
                Some(k) => k.name,
                None => return Ok(None),
            },
        };
        let name: String = name.chars().filter(|c| !c.is_control() && !deceptive(*c)).collect();
        self.team_key_keep(team, &member, &name, &line, &fingerprint, issued)?;
        Ok(None)
    }

    /// Adds each member's current key, and the people who left, to a team's view.
    pub(super) fn team_keys_into(&self, team: &str, info: &TeamInfo, view: &mut TeamView) -> Result<()> {
        let local: Vec<String> = self.local_ssh_keys().into_iter().map(|k| k.fingerprint).collect();
        for m in &mut view.members {
            if let Some(k) = self.team_keys_of(team, &m.id)?.into_iter().next() {
                m.ssh_key = Some(TeamSshKey {
                    on_this_computer: local.contains(&k.fingerprint),
                    algorithm: k.line.split(' ').next().unwrap_or_default().to_string(),
                    fingerprint: k.fingerprint,
                });
            }
        }
        let mut former = BTreeMap::new();
        {
            let conn = self.db.conn();
            let mut q = conn.prepare("SELECT member_id, name FROM team_keys WHERE team_id = ?1 ORDER BY issued")?;
            for row in q.query_map([team], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
                let (id, name) = row?;
                if !info.members.iter().any(|m| m.id == id) {
                    former.insert(id, name);
                }
            }
        }
        view.former = former.into_iter().map(|(id, name)| FormerMember { id, name }).collect();
        Ok(())
    }

    /// The key file on this computer for the key I published to this team, if there is one.
    pub(super) fn team_my_key_path(&self, team: &str) -> Option<String> {
        let mine = self.team_my_member_id(team)?;
        let current = self.team_keys_of(team, &mine).ok()?.into_iter().next()?.fingerprint;
        self.local_ssh_keys().into_iter().find(|k| k.fingerprint == current).map(|k| k.path)
    }

    /// My member id in a team, remembered when I publish a key (reading it from the vault
    /// could ask for Touch ID).
    fn team_my_member_id(&self, team: &str) -> Option<String> {
        self.db.get_setting(&format!("team_me:{team}")).ok().flatten()
    }

    /// Publishes the public key teammates should give access to. Servers already added from
    /// this team that have no way to sign in yet start using it.
    pub async fn team_publish_key(&self, id: &str, public_line: &str) -> Result<()> {
        let _lock = self.team_lock.lock().await;
        let (team, client, saved) = self.team_open(id).await?;
        let r = async {
            let (line, fingerprint) = bare_line(public_line)?;
            let key = saved
                .key
                .as_deref()
                .and_then(super::decode_key)
                .ok_or_else(|| Error::InvalidInput("you have not received the team key yet".into()))?;
            let record = record_id(&client.member);
            let pulled = client.pull(&key, 0).await.map_err(super::team_err)?;
            let existing = pulled.items.iter().filter(|i| i.id == record).max_by_key(|i| i.rev);
            // Later than the key it replaces, even if this computer's clock went back.
            let before = existing.and_then(|i| verified(id, &i.id, i.value.as_deref()?)).map_or(0, |v| v.3);
            let issued = chrono::Utc::now().timestamp_millis().max(before + 1);
            let published = Published {
                keys: client.keys(),
                sig: client.sign_statement(&statement(id, &client.member, &line, issued)),
                line: line.clone(),
                issued,
            };
            let plain = serde_json::to_vec(&published).expect("serialises");
            client
                .put(&key, saved.trust.epoch, &record, KIND, existing.map_or(0, |i| i.rev), &plain)
                .await
                .map_err(|e| match e {
                    orbital_team::Error::Server { ref code, .. } if code == "forbidden" => {
                        Error::InvalidInput("viewers can't publish a key: ask an admin to make you a member".into())
                    }
                    e => super::team_err(e),
                })?;
            self.team_key_keep(id, &client.member, "", &line, &fingerprint, issued)?;
            self.db.set_setting(&format!("team_me:{id}"), &client.member)?;
            if let Some(path) = self.team_my_key_path(id) {
                for row in self.team_rows(id)? {
                    let Some(p) = row
                        .local_id
                        .filter(|_| row.kind == "server")
                        .and_then(|l| profiles::get(&self.db, &l).ok())
                    else {
                        continue;
                    };
                    if p.auth_method != AuthMethod::Agent || p.key_path.is_some() {
                        continue;
                    }
                    self.update_profile(
                        &p.id,
                        ProfileInput {
                            name: p.name,
                            host: p.host,
                            port: Some(p.port),
                            username: p.username,
                            auth_method: AuthMethod::Key,
                            key_path: Some(path.clone()),
                            sudo_mode: Some(p.sudo_mode),
                            group_name: p.group_name,
                            color: p.color,
                            initial_path: p.initial_path,
                            jump_profile_id: p.jump_profile_id,
                            protocol: p.protocol,
                            region: p.region,
                            path_style: p.path_style,
                        },
                    )?;
                }
            }
            Ok(())
        }
        .await;
        self.team_audit("team.ssh_key", &team.name, &r);
        r
    }

    /// Whether this member can sign in to the account of a connected session.
    pub async fn team_access_check(&self, id: &str, member: &str, sid: &str) -> Result<TeamAccess> {
        let keys = self.team_keys_of(id, member)?;
        let s = self.session(sid).await?;
        let (text, _) = self.read_authorized(&s).await?;
        let there = sshkeys::parse_authorized(&text, &[]);
        let mut until = None;
        let found = keys
            .iter()
            .position(|k| there.iter().any(|l| l.fingerprint.as_deref() == Some(k.fingerprint.as_str())));
        let mut state = match found {
            None => AccessState::None,
            Some(0) => AccessState::Current,
            Some(_) => AccessState::Old,
        };
        if let Some(i) = found {
            let ends: Vec<Option<String>> = there
                .iter()
                .filter(|l| l.fingerprint.as_deref() == Some(keys[i].fingerprint.as_str()))
                .map(|l| expiry_of(l.options.as_deref()))
                .collect();
            // One line without an end is access without an end.
            if let Some(last) = ends.iter().all(Option::is_some).then(|| ends.into_iter().flatten().max()).flatten() {
                let now = s.exec(&clock_command(0)).await?.stdout.trim().to_string();
                if now.len() == 12 && now >= last {
                    state = AccessState::Expired;
                }
                until = Some(readable(&last));
            }
        }
        Ok(TeamAccess {
            state,
            user: s.profile.username.clone(),
            until,
        })
    }

    /// Lets a member sign in as the connected user. `fingerprint` is the key the user was
    /// shown; nothing happens if it isn't the member's current one. Their older keys are
    /// taken out in the same write. With `hours`, sshd itself stops accepting the key once
    /// they have passed (`expiry-time`), whether or not Orbital is running.
    pub async fn team_access_give(&self, id: &str, member: &str, fingerprint: &str, hours: Option<u32>, sid: &str) -> Result<()> {
        if hours.is_some_and(|h| !(1..=8760).contains(&h)) {
            return Err(Error::InvalidInput("temporary access lasts between an hour and a year".into()));
        }
        let _lock = self.team_lock.lock().await;
        let (_, client, saved) = self.team_open(id).await?;
        let info = client.info().await.map_err(super::team_err)?;
        let m = info
            .members
            .iter()
            .find(|m| m.id == member && m.state == MemberState::Active)
            .ok_or_else(|| Error::InvalidInput("this person is not in the team".into()))?;
        if m.keys.member_id() != m.id || !saved.trust.roster.members.contains(&m.id) {
            return Err(Error::InvalidInput(format!(
                "verify {} first: this computer has not checked that they are who the team server says",
                m.name
            )));
        }
        let pulled = match saved.key.as_deref().and_then(super::decode_key) {
            Some(key) => client.pull(&key, 0).await.map_err(super::team_err)?.items,
            None => Vec::new(),
        };
        for item in pulled.iter().filter(|i| i.kind == KIND) {
            self.team_key_seen(id, &info, item)?;
        }
        let keys = self.team_keys_of(id, member)?;
        let Some(current) = keys.first() else {
            return Err(Error::InvalidInput(format!("{} hasn't chosen an SSH key yet", m.name)));
        };
        if current.fingerprint != fingerprint {
            return Err(Error::InvalidInput(format!(
                "{} changed their SSH key since you looked: check again",
                m.name
            )));
        }
        let s = self.session(sid).await?;
        let (text, _) = self.read_authorized(&s).await?;
        let mine = self.my_key_fingerprints(&s).await;
        let old: Vec<String> = keys[1..]
            .iter()
            .map(|k| k.fingerprint.clone())
            .filter(|f| !mine.contains(f))
            .collect();
        let (kept, removed) = sshkeys::without_fingerprints(&text, &old);
        let comment = comment_for(&m.name);
        let lines: Vec<_> = sshkeys::parse_authorized(&kept, &[])
            .into_iter()
            .filter(|k| k.fingerprint.as_deref() == Some(fingerprint))
            .collect();
        let mut target = format!("{fingerprint} {}", m.name);
        let new = if let Some(h) = hours {
            if mine.iter().any(|f| f == fingerprint) {
                return Err(Error::InvalidInput(
                    "this key is also on this computer, so it can't be given an end date: that could lock you out".into(),
                ));
            }
            if lines.iter().any(|l| l.comment != comment) {
                return Err(Error::InvalidInput(format!(
                    "{}'s key is already on this server on a line Orbital didn't add. Remove that line in the SSH keys tab first.",
                    m.name
                )));
            }
            let stamp = s.exec(&clock_command(h)).await?.stdout.trim().to_string();
            if stamp.len() != 12 || !stamp.bytes().all(|b| b.is_ascii_digit()) {
                return Err(Error::InvalidInput(
                    "couldn't read this server's clock, so nothing was changed".into(),
                ));
            }
            target = format!("{target} until {}", readable(&stamp));
            let (rest, _) = sshkeys::without_fingerprints(&kept, &[fingerprint.to_string()]);
            sshkeys::with_key(&rest, &format!("expiry-time=\"{stamp}\" {} {comment}", current.line))?
        } else if lines.iter().any(|l| l.options.is_none()) {
            if removed == 0 {
                return Ok(());
            }
            kept
        } else {
            // Access that had an end date becomes access without one.
            let base = if !lines.is_empty()
                && lines
                    .iter()
                    .all(|l| l.comment == comment && expiry_of(l.options.as_deref()).is_some())
            {
                sshkeys::without_fingerprints(&kept, &[fingerprint.to_string()]).0
            } else {
                kept
            };
            sshkeys::with_key(&base, &format!("{} {comment}", current.line))?
        };
        self.write_authorized(&s, "team.access.give", &target, &new).await
    }

    /// Removes every key that was ever this member's from the connected user's
    /// authorized_keys. Works for people who have already left, and without the team server.
    /// Returns how many lines were removed.
    pub async fn team_access_take(&self, id: &str, member: &str, sid: &str) -> Result<usize> {
        let keys = self.team_keys_of(id, member)?;
        let Some(first) = keys.first() else {
            return Ok(0);
        };
        let name = if first.name.is_empty() { member } else { first.name.as_str() };
        let fingerprints: Vec<String> = keys.iter().map(|k| k.fingerprint.clone()).collect();
        let s = self.session(sid).await?;
        let (text, _) = self.read_authorized(&s).await?;
        let (new, removed) = sshkeys::without_fingerprints(&text, &fingerprints);
        if removed == 0 {
            return Ok(0);
        }
        let mine = self.my_key_fingerprints(&s).await;
        if fingerprints.iter().any(|f| mine.contains(f)) {
            let e = Error::PreflightFailed {
                check: "your access".into(),
                output: format!(
                    "The key listed as {name}'s is also a key on this computer. Removing it could lock you out, so nothing was changed. Look at this server's SSH keys tab and remove the right line yourself."
                ),
            };
            self.record_error(&s, Category::Security, "team.access.take", name, None, &e);
            return Err(e);
        }
        self.write_authorized(&s, "team.access.take", name, &new).await?;
        Ok(removed)
    }

    /// Stops listing someone who left, once their access has been dealt with.
    pub async fn team_forget_member(&self, id: &str, member: &str) -> Result<()> {
        let team = self.team_row(id)?;
        let r = self
            .db
            .conn()
            .execute("DELETE FROM team_keys WHERE team_id = ?1 AND member_id = ?2", [id, member])
            .map(|_| ())
            .map_err(Error::from);
        self.team_audit("team.forget_member", &team.name, &r);
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orbital_team::crypto::{sign_statement, Identity};

    const KEY: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl";

    fn record(by: &Identity, team: &str, line: &str, issued: i64) -> (String, Vec<u8>) {
        let keys = by.public();
        let member = keys.member_id();
        let p = Published {
            keys,
            line: line.into(),
            issued,
            sig: sign_statement(by, &statement(team, &member, line, issued)),
        };
        (record_id(&member), serde_json::to_vec(&p).unwrap())
    }

    #[test]
    fn a_published_key_counts_only_as_its_owners_statement_for_this_team() {
        let dana = Identity::generate();
        let (id, plain) = record(&dana, "t1", KEY, 5);
        let got = verified("t1", &id, &plain).unwrap();
        assert_eq!(
            (got.0.as_str(), got.1.as_str(), got.3),
            (dana.public().member_id().as_str(), KEY, 5)
        );
        assert!(verified("t2", &id, &plain).is_none(), "signed for another team");

        // Put under someone else's name.
        let other = Identity::generate();
        assert!(verified("t1", &record_id(&other.public().member_id()), &plain).is_none());

        // The key swapped after signing.
        let mut v: serde_json::Value = serde_json::from_slice(&plain).unwrap();
        v["line"] = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJ1234567890abcdefghijklmnopqrstuvwxyzABCD".into();
        assert!(verified("t1", &id, &serde_json::to_vec(&v).unwrap()).is_none());

        // Somebody else's signature on Dana's claim.
        let mut v: serde_json::Value = serde_json::from_slice(&plain).unwrap();
        v["sig"] = sign_statement(&other, &statement("t1", &dana.public().member_id(), KEY, 5)).into();
        assert!(verified("t1", &id, &serde_json::to_vec(&v).unwrap()).is_none());
    }

    #[test]
    fn options_and_extra_lines_never_reach_authorized_keys() {
        let dana = Identity::generate();
        for line in [
            format!("command=\"/bin/evil\" {KEY}"),
            format!("{KEY} a comment"),
            format!("{KEY}\n{KEY}"),
        ] {
            let (id, plain) = record(&dana, "t1", &line, 1);
            assert!(verified("t1", &id, &plain).is_none(), "{line}");
        }
        assert_eq!(bare_line(&format!("  {KEY} dana@laptop  ")).unwrap().0, KEY);
        assert!(bare_line("not a key").is_err());
    }

    #[test]
    fn reads_when_access_ends() {
        assert_eq!(expiry_of(Some("expiry-time=\"202612181430\"")).unwrap(), "202612181430");
        assert_eq!(expiry_of(Some("no-pty,expiry-time=\"20261218\"")).unwrap(), "202612180000");
        assert_eq!(expiry_of(Some("expiry-time=\"20261218143059\"")).unwrap(), "202612181430");
        assert_eq!(expiry_of(Some("no-pty")), None);
        assert_eq!(expiry_of(None), None);
        assert_eq!(readable("202612181430"), "2026-12-18 14:30");
        for h in [0, 24] {
            let out = std::process::Command::new("sh").arg("-c").arg(clock_command(h)).output().unwrap();
            assert_eq!(String::from_utf8_lossy(&out.stdout).trim().len(), 12);
        }
    }

    #[test]
    fn the_comment_names_the_person_and_nothing_else() {
        assert_eq!(comment_for("Dana"), "orbital-team:Dana");
        assert_eq!(comment_for("Dana O'Neil\nssh-rsa AAA"), "orbital-team:Dana-O-Neil-ssh-rsa-AAA");
    }

    #[test]
    fn taking_access_away_removes_their_keys_however_the_line_looks() {
        let fp = bare_line(KEY).unwrap().1;
        let other = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIPXXXX unreadable";
        let text = format!("# team\n{KEY} orbital-team:Dana\nno-pty {KEY} renamed by hand\n{other}\n");
        let (left, n) = sshkeys::without_fingerprints(&text, &[fp]);
        assert_eq!(n, 2);
        assert_eq!(left, format!("# team\n{other}\n"));
    }
}
