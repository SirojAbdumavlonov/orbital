//! The team server's database and the rules it enforces. The server never sees a key or a
//! readable record: it checks who may do what, keeps revisions in order and hands blobs back.
//!
//! Every method takes the time as a parameter so tests can move the clock.

use crate::crypto::{random_bytes, PublicKeys};
use crate::proto::*;
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

pub const MAX_BLOB: usize = 256 * 1024;
pub const MAX_RECORDS: i64 = 5000;
pub const MAX_MEMBERS: i64 = 200;
pub const MAX_AUDIT_BATCH: usize = 200;
pub const MAX_AUDIT_BLOB: usize = 64 * 1024;
pub const CHANGES_PAGE: i64 = 500;
pub const INVITE_MAX_SECS: i64 = 30 * 24 * 3600;
const MAX_WRAPPED: usize = 48 * 1024;

/// Why a call was refused. The server turns each into an HTTP status.
#[derive(Debug)]
pub enum Fail {
    Unauthorized(String),
    Forbidden(String),
    NotFound(String),
    Invalid(String),
    Conflict {
        code: &'static str,
        message: String,
        current: Option<Box<Record>>,
    },
    Internal(String),
}

impl From<rusqlite::Error> for Fail {
    fn from(e: rusqlite::Error) -> Fail {
        Fail::Internal(format!("database: {e}"))
    }
}

type R<T> = std::result::Result<T, Fail>;

/// A caller who proved who they are (signature checked by the server layer).
#[derive(Debug, Clone)]
pub struct Me {
    pub id: String,
    pub team: String,
    pub role: Role,
    pub state: MemberState,
    pub sign_pub: [u8; 32],
}

/// How much one server, and one team on it, may hold.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub teams: i64,
    pub members: i64,
    /// Record ids a team may ever use, deleted ones included.
    pub record_rows: i64,
    /// Invites a team may have at once.
    pub invites: i64,
    /// Stored record and audit blobs of one team, in bytes.
    pub team_bytes: i64,
}

impl Default for Limits {
    /// A server only its owner can create teams on.
    fn default() -> Limits {
        Limits {
            teams: i64::MAX,
            members: MAX_MEMBERS,
            record_rows: i64::MAX,
            invites: i64::MAX,
            team_bytes: i64::MAX,
        }
    }
}

impl Limits {
    /// A server where anyone can create a team.
    pub fn open() -> Limits {
        Limits {
            teams: 5000,
            members: 50,
            record_rows: 5000,
            invites: 200,
            team_bytes: 5 * 1024 * 1024,
        }
    }
}

fn check_team_bytes(tx: &Transaction, team: &str, limit: i64) -> R<()> {
    if limit == i64::MAX {
        return Ok(());
    }
    let used: i64 = tx.query_row(
        "SELECT (SELECT COALESCE(SUM(LENGTH(blob)), 0) FROM records WHERE team_id = ?1) + (SELECT COALESCE(SUM(LENGTH(blob)), 0) FROM audit WHERE team_id = ?1)",
        [team],
        |r| r.get(0),
    )?;
    if used > limit {
        return Err(Fail::Conflict {
            code: "team_full",
            message: "this team has used all the space this server gives a team".into(),
            current: None,
        });
    }
    Ok(())
}

pub struct Store {
    conn: Mutex<Connection>,
    limits: Limits,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS teams (id TEXT PRIMARY KEY, name TEXT NOT NULL, epoch INTEGER NOT NULL, seq INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS members (team_id TEXT NOT NULL, id TEXT NOT NULL, name TEXT NOT NULL, role TEXT NOT NULL, state TEXT NOT NULL,
  sign_pub TEXT NOT NULL, box_pub TEXT NOT NULL, joined_at INTEGER NOT NULL, PRIMARY KEY (team_id, id));
CREATE TABLE IF NOT EXISTS member_keys (team_id TEXT NOT NULL, member_id TEXT NOT NULL, epoch INTEGER NOT NULL, wrapped TEXT NOT NULL,
  PRIMARY KEY (team_id, member_id, epoch));
CREATE TABLE IF NOT EXISTS invites (id TEXT PRIMARY KEY, team_id TEXT NOT NULL, secret_hash TEXT NOT NULL UNIQUE, role TEXT NOT NULL,
  label TEXT NOT NULL, expires_at INTEGER NOT NULL, created_by TEXT NOT NULL, used_by TEXT);
CREATE TABLE IF NOT EXISTS records (team_id TEXT NOT NULL, id TEXT NOT NULL, kind TEXT NOT NULL, rev INTEGER NOT NULL, epoch INTEGER NOT NULL,
  blob TEXT NOT NULL, deleted INTEGER NOT NULL, updated_by TEXT NOT NULL, updated_at INTEGER NOT NULL, seq INTEGER NOT NULL, PRIMARY KEY (team_id, id));
CREATE INDEX IF NOT EXISTS records_seq ON records (team_id, seq);
CREATE TABLE IF NOT EXISTS audit (id INTEGER PRIMARY KEY AUTOINCREMENT, team_id TEXT NOT NULL, member_id TEXT NOT NULL, seq INTEGER NOT NULL,
  epoch INTEGER NOT NULL, blob TEXT NOT NULL, received_at INTEGER NOT NULL, UNIQUE (team_id, member_id, seq));
CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
";

fn clean_name(s: &str, what: &str) -> R<String> {
    let t = s.trim();
    if t.is_empty() || t.chars().count() > 80 || t.chars().any(|c| c.is_control()) {
        return Err(Fail::Invalid(format!(
            "{what} must be 1 to 80 characters without control characters"
        )));
    }
    Ok(t.to_string())
}

fn clean_label(s: &str) -> R<String> {
    let t = s.trim();
    if t.chars().count() > 80 || t.chars().any(|c| c.is_control()) {
        return Err(Fail::Invalid(
            "a label must be at most 80 characters without control characters".into(),
        ));
    }
    Ok(t.to_string())
}

fn check_wrapped(w: &str) -> R<()> {
    if w.is_empty() || w.len() > MAX_WRAPPED || B64.decode(w).is_err() {
        return Err(Fail::Invalid("a wrapped key must be base64 text of a sensible size".into()));
    }
    Ok(())
}

fn check_blob(b: &str, max: usize) -> R<()> {
    if b.is_empty() || b.len() > max * 4 / 3 + 8 || B64.decode(b).is_err() {
        return Err(Fail::Invalid(format!("a blob must be base64 text of at most {} KiB", max / 1024)));
    }
    Ok(())
}

fn hex_id(n: usize) -> String {
    match n {
        8 => hex::encode(random_bytes::<8>()),
        _ => hex::encode(random_bytes::<16>()),
    }
}

fn role_of(s: &str) -> Role {
    Role::parse(s).unwrap_or(Role::Viewer)
}

fn state_of(s: &str) -> MemberState {
    match s {
        "active" => MemberState::Active,
        "pending" => MemberState::Pending,
        _ => MemberState::Removed,
    }
}

fn keys_from(sign: &str, boxk: &str) -> R<PublicKeys> {
    let dec = |s: &str| -> R<[u8; 32]> {
        B64.decode(s)
            .ok()
            .and_then(|v| v.try_into().ok())
            .ok_or_else(|| Fail::Internal("a stored key is damaged".into()))
    };
    Ok(PublicKeys {
        sign: dec(sign)?,
        boxk: dec(boxk)?,
    })
}

fn team_row(tx: &Transaction, team: &str) -> R<(String, i64)> {
    tx.query_row("SELECT name, epoch FROM teams WHERE id = ?1", [team], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })
    .optional()?
    .ok_or_else(|| Fail::NotFound("there is no such team".into()))
}

fn next_seq(tx: &Transaction, team: &str) -> R<i64> {
    tx.execute("UPDATE teams SET seq = seq + 1 WHERE id = ?1", [team])?;
    Ok(tx.query_row("SELECT seq FROM teams WHERE id = ?1", [team], |r| r.get(0))?)
}

struct Row {
    role: Role,
    state: MemberState,
}

fn member_row(tx: &Transaction, team: &str, id: &str) -> R<Option<Row>> {
    Ok(tx
        .query_row("SELECT role, state FROM members WHERE team_id = ?1 AND id = ?2", [team, id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .optional()?
        .map(|(r, s)| Row {
            role: role_of(&r),
            state: state_of(&s),
        })
        .filter(|m| m.state != MemberState::Removed))
}

fn active_owners_except(tx: &Transaction, team: &str, id: &str) -> R<i64> {
    Ok(tx.query_row(
        "SELECT COUNT(*) FROM members WHERE team_id = ?1 AND role = 'owner' AND state = 'active' AND id != ?2",
        [team, id],
        |r| r.get(0),
    )?)
}

fn record_from(r: &rusqlite::Row) -> rusqlite::Result<Record> {
    Ok(Record {
        id: r.get(0)?,
        kind: r.get(1)?,
        rev: r.get(2)?,
        epoch: r.get(3)?,
        blob: r.get(4)?,
        deleted: r.get::<_, i64>(5)? != 0,
        updated_by: r.get(6)?,
        updated_at: r.get(7)?,
        seq: r.get(8)?,
    })
}

const RECORD_COLUMNS: &str = "id, kind, rev, epoch, blob, deleted, updated_by, updated_at, seq";

fn need_active(me: &Me) -> R<()> {
    if me.state != MemberState::Active {
        return Err(Fail::Forbidden(
            "you have not been approved yet: an admin must confirm your fingerprint first".into(),
        ));
    }
    Ok(())
}

fn need_role(me: &Me, min: Role, what: &str) -> R<()> {
    need_active(me)?;
    if me.role < min {
        return Err(Fail::Forbidden(format!("only {what} can do this")));
    }
    Ok(())
}

impl Store {
    pub fn open(path: &Path) -> R<Store> {
        // The file holds invite and setup-token hashes: make it private before SQLite does.
        #[cfg(unix)]
        if !path.exists() {
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(path)
                .map_err(|e| Fail::Internal(format!("cannot create {}: {e}", path.display())))?;
        }
        let conn = Connection::open(path)?;
        let _ = conn.pragma_update(None, "journal_mode", "WAL");
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Store {
            conn: Mutex::new(conn),
            limits: Limits::default(),
        })
    }

    pub fn with_limits(mut self, limits: Limits) -> Store {
        self.limits = limits;
        self
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    // ----- who may create teams -----

    /// Remembers (the hash of) the token that allows creating a team on this server.
    pub fn set_bootstrap(&self, token: &str) -> R<()> {
        let h = hex::encode(Sha256::digest(token.as_bytes()));
        self.lock().execute(
            "INSERT INTO settings (key, value) VALUES ('bootstrap_hash', ?1) ON CONFLICT(key) DO UPDATE SET value = ?1",
            [h],
        )?;
        Ok(())
    }

    pub fn has_bootstrap(&self) -> R<bool> {
        Ok(self
            .lock()
            .query_row("SELECT COUNT(*) FROM settings WHERE key = 'bootstrap_hash'", [], |r| {
                r.get::<_, i64>(0)
            })?
            > 0)
    }

    pub fn check_bootstrap(&self, token: &str) -> R<bool> {
        let h = hex::encode(Sha256::digest(token.as_bytes()));
        let stored: Option<String> = self
            .lock()
            .query_row("SELECT value FROM settings WHERE key = 'bootstrap_hash'", [], |r| r.get(0))
            .optional()?;
        Ok(stored.is_some_and(|s| s == h))
    }

    // ----- teams and members -----

    pub fn create_team(&self, c: &CreateTeam, now: i64) -> R<CreatedTeam> {
        let name = clean_name(&c.name, "the team name")?;
        let member_name = clean_name(&c.member_name, "your name")?;
        check_wrapped(&c.wrapped_key)?;
        if c.id.len() != 32 || !c.id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(Fail::Invalid("a team id is 32 lowercase hex characters".into()));
        }
        let team = c.id.clone();
        let member = c.keys.member_id();
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        if team_row(&tx, &team).is_ok() {
            return Err(Fail::Conflict {
                code: "exists",
                message: "a team with this id already exists".into(),
                current: None,
            });
        }
        let teams: i64 = tx.query_row("SELECT COUNT(*) FROM teams", [], |r| r.get(0))?;
        if teams >= self.limits.teams {
            return Err(Fail::Conflict {
                code: "server_full",
                message: "this team server isn't taking new teams right now".into(),
                current: None,
            });
        }
        tx.execute(
            "INSERT INTO teams (id, name, epoch, seq, created_at) VALUES (?1, ?2, 1, 0, ?3)",
            params![team, name, now],
        )?;
        tx.execute(
            "INSERT INTO members (team_id, id, name, role, state, sign_pub, box_pub, joined_at) VALUES (?1, ?2, ?3, 'owner', 'active', ?4, ?5, ?6)",
            params![team, member, member_name, B64.encode(c.keys.sign), B64.encode(c.keys.boxk), now],
        )?;
        tx.execute(
            "INSERT INTO member_keys (team_id, member_id, epoch, wrapped) VALUES (?1, ?2, 1, ?3)",
            params![team, member, c.wrapped_key],
        )?;
        tx.commit()?;
        Ok(CreatedTeam {
            team_id: team,
            member_id: member,
        })
    }

    /// Finds the caller. Unknown, or removed: the same answer.
    pub fn member(&self, team: &str, id: &str) -> R<Me> {
        let conn = self.lock();
        let row: Option<(String, String, String, String)> = conn
            .query_row(
                "SELECT role, state, sign_pub, box_pub FROM members WHERE team_id = ?1 AND id = ?2",
                [team, id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let (role, state, sign, boxk) = row.ok_or_else(|| Fail::Unauthorized("you are not a member of this team".into()))?;
        let state = state_of(&state);
        if state == MemberState::Removed {
            return Err(Fail::Unauthorized("you are not a member of this team".into()));
        }
        Ok(Me {
            id: id.to_string(),
            team: team.to_string(),
            role: role_of(&role),
            state,
            sign_pub: keys_from(&sign, &boxk)?.sign,
        })
    }

    pub fn info(&self, me: &Me) -> R<TeamInfo> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let (name, epoch) = team_row(&tx, &me.team)?;
        let created_at: i64 = tx.query_row("SELECT created_at FROM teams WHERE id = ?1", [&me.team], |r| r.get(0))?;
        let (mut members, mut wrapped_key) = (Vec::new(), None);
        if me.state == MemberState::Active {
            let mut q = tx.prepare("SELECT id, name, role, state, sign_pub, box_pub, joined_at FROM members WHERE team_id = ?1 AND state != 'removed' ORDER BY joined_at, id")?;
            let rows = q.query_map([&me.team], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, i64>(6)?,
                ))
            })?;
            for row in rows {
                let (id, name, role, state, sign, boxk, joined_at) = row?;
                members.push(MemberInfo {
                    id,
                    name,
                    role: role_of(&role),
                    state: state_of(&state),
                    keys: keys_from(&sign, &boxk)?,
                    joined_at,
                });
            }
            drop(q);
            wrapped_key = tx
                .query_row(
                    "SELECT wrapped FROM member_keys WHERE team_id = ?1 AND member_id = ?2 AND epoch = ?3",
                    params![me.team, me.id, epoch],
                    |r| r.get::<_, String>(0),
                )
                .optional()?
                .map(|key| WrappedKey { epoch, key });
        }
        Ok(TeamInfo {
            id: me.team.clone(),
            name,
            epoch,
            created_at,
            me: me.id.clone(),
            my_role: me.role,
            my_state: me.state,
            members,
            wrapped_key,
        })
    }

    // ----- invites and joining -----

    pub fn create_invite(&self, me: &Me, n: &NewInvite, now: i64) -> R<InviteInfo> {
        need_role(me, Role::Admin, "admins")?;
        if !may_manage(me.role, None, Some(n.role)) {
            return Err(Fail::Forbidden("you can only invite roles below your own".into()));
        }
        let label = clean_label(&n.label)?;
        if n.secret_hash.len() != 64 || !n.secret_hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Fail::Invalid("the invite secret hash must be 64 hex characters".into()));
        }
        if n.expires_at <= now || n.expires_at > now + INVITE_MAX_SECS {
            return Err(Fail::Invalid("an invite must expire within the next 30 days".into()));
        }
        let id = hex_id(8);
        {
            let conn = self.lock();
            // Used and expired ones make room by themselves.
            conn.execute(
                "DELETE FROM invites WHERE team_id = ?1 AND (used_by IS NOT NULL OR expires_at <= ?2)",
                params![me.team, now],
            )?;
            let count: i64 = conn.query_row("SELECT COUNT(*) FROM invites WHERE team_id = ?1", [&me.team], |r| r.get(0))?;
            if count >= self.limits.invites {
                return Err(Fail::Conflict {
                    code: "team_full",
                    message: "this team has too many open invites; withdraw some first".into(),
                    current: None,
                });
            }
        }
        let r = self.lock().execute(
            "INSERT INTO invites (id, team_id, secret_hash, role, label, expires_at, created_by) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id,
                me.team,
                n.secret_hash.to_ascii_lowercase(),
                n.role.as_str(),
                label,
                n.expires_at,
                me.id
            ],
        );
        match r {
            Ok(_) => Ok(InviteInfo {
                id,
                role: n.role,
                label,
                expires_at: n.expires_at,
                used: false,
            }),
            Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::ConstraintViolation => {
                Err(Fail::Invalid("make a new secret for every invite".into()))
            }
            Err(e) => Err(e.into()),
        }
    }

    pub fn list_invites(&self, me: &Me) -> R<Vec<InviteInfo>> {
        need_role(me, Role::Admin, "admins")?;
        let conn = self.lock();
        let mut q = conn.prepare(
            "SELECT id, role, label, expires_at, used_by IS NOT NULL FROM invites WHERE team_id = ?1 ORDER BY expires_at DESC LIMIT 100",
        )?;
        let rows = q.query_map([&me.team], |r| {
            Ok(InviteInfo {
                id: r.get(0)?,
                role: role_of(&r.get::<_, String>(1)?),
                label: r.get(2)?,
                expires_at: r.get(3)?,
                used: r.get::<_, i64>(4)? != 0,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn delete_invite(&self, me: &Me, id: &str) -> R<()> {
        need_role(me, Role::Admin, "admins")?;
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let role: Option<String> = tx
            .query_row("SELECT role FROM invites WHERE id = ?1 AND team_id = ?2", [id, &me.team], |r| {
                r.get(0)
            })
            .optional()?;
        let role = role_of(&role.ok_or_else(|| Fail::NotFound("there is no such invite".into()))?);
        if !may_manage(me.role, None, Some(role)) {
            return Err(Fail::Forbidden("you can only withdraw invites for roles below your own".into()));
        }
        tx.execute("DELETE FROM invites WHERE id = ?1", [id])?;
        tx.commit()?;
        Ok(())
    }

    /// Someone opened an invite link. They become **pending**: no key yet.
    pub fn join(&self, team: &str, j: &Join, now: i64) -> R<Joined> {
        let name = clean_name(&j.member_name, "your name")?;
        if j.secret.is_empty() || j.secret.len() > 200 {
            return Err(Fail::Forbidden("this invite is not valid".into()));
        }
        let hash = crate::crypto::invite_hash(&j.secret);
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        team_row(&tx, team)?;
        let invite: Option<(String, String, i64, Option<String>)> = tx
            .query_row(
                "SELECT id, role, expires_at, used_by FROM invites WHERE team_id = ?1 AND secret_hash = ?2",
                [team, &hash],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        // Unknown, used and expired look the same, so a guesser learns nothing.
        let (invite_id, role, _) = match invite {
            Some((id, role, exp, None)) if exp > now => (id, role_of(&role), exp),
            _ => return Err(Fail::Forbidden("this invite is not valid".into())),
        };
        let member = j.keys.member_id();
        if member_row(&tx, team, &member)?.is_some() {
            return Err(Fail::Conflict {
                code: "already_member",
                message: "these keys already belong to a member".into(),
                current: None,
            });
        }
        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM members WHERE team_id = ?1 AND state != 'removed'",
            [team],
            |r| r.get(0),
        )?;
        if count >= self.limits.members {
            return Err(Fail::Conflict {
                code: "team_full",
                message: format!("a team can have at most {} members", self.limits.members),
                current: None,
            });
        }
        // A removed member who is invited again gets a fresh row.
        tx.execute(
            "DELETE FROM members WHERE team_id = ?1 AND id = ?2 AND state = 'removed'",
            [team, &member],
        )?;
        tx.execute(
            "INSERT INTO members (team_id, id, name, role, state, sign_pub, box_pub, joined_at) VALUES (?1, ?2, ?3, ?4, 'pending', ?5, ?6, ?7)",
            params![team, member, name, role.as_str(), B64.encode(j.keys.sign), B64.encode(j.keys.boxk), now],
        )?;
        tx.execute("UPDATE invites SET used_by = ?1 WHERE id = ?2", [&member, &invite_id])?;
        tx.commit()?;
        Ok(Joined { member_id: member, role })
    }

    /// An admin confirmed the fingerprint and wrapped the team key for a pending member.
    pub fn approve(&self, me: &Me, target: &str, a: &Approve) -> R<()> {
        need_role(me, Role::Admin, "admins")?;
        check_wrapped(&a.wrapped_key)?;
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let (_, epoch) = team_row(&tx, &me.team)?;
        let row = member_row(&tx, &me.team, target)?.ok_or_else(|| Fail::NotFound("there is no such member".into()))?;
        if row.state != MemberState::Pending {
            return Err(Fail::Invalid("this member is already approved".into()));
        }
        if !may_manage(me.role, None, Some(row.role)) {
            return Err(Fail::Forbidden("you can only approve roles below your own".into()));
        }
        if a.epoch != epoch {
            return Err(Fail::Conflict {
                code: "stale_epoch",
                message: format!("the team key is now at epoch {epoch}; wrap that one"),
                current: None,
            });
        }
        tx.execute(
            "INSERT INTO member_keys (team_id, member_id, epoch, wrapped) VALUES (?1, ?2, ?3, ?4)",
            params![me.team, target, epoch, a.wrapped_key],
        )?;
        tx.execute(
            "UPDATE members SET state = 'active' WHERE team_id = ?1 AND id = ?2",
            [&me.team, target],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn set_role(&self, me: &Me, target: &str, role: Role) -> R<()> {
        need_role(me, Role::Admin, "admins")?;
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let row = member_row(&tx, &me.team, target)?.ok_or_else(|| Fail::NotFound("there is no such member".into()))?;
        if !may_manage(me.role, Some(row.role), Some(role)) {
            return Err(Fail::Forbidden("you cannot change this member to that role".into()));
        }
        if row.role == Role::Owner
            && role != Role::Owner
            && row.state == MemberState::Active
            && active_owners_except(&tx, &me.team, target)? == 0
        {
            return Err(Fail::Conflict {
                code: "last_owner",
                message: "a team needs at least one owner".into(),
                current: None,
            });
        }
        tx.execute(
            "UPDATE members SET role = ?1 WHERE team_id = ?2 AND id = ?3",
            params![role.as_str(), me.team, target],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Removes a member (or lets someone leave: `target == me.id`).
    pub fn remove(&self, me: &Me, target: &str) -> R<Removed> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let row = member_row(&tx, &me.team, target)?.ok_or_else(|| Fail::NotFound("there is no such member".into()))?;
        if me.id != target {
            need_role(me, Role::Admin, "admins")?;
            if !may_manage(me.role, Some(row.role), None) {
                return Err(Fail::Forbidden("you cannot remove this member".into()));
            }
        }
        if row.role == Role::Owner && row.state == MemberState::Active && active_owners_except(&tx, &me.team, target)? == 0 {
            return Err(Fail::Conflict {
                code: "last_owner",
                message: "a team needs at least one owner".into(),
                current: None,
            });
        }
        tx.execute(
            "UPDATE members SET state = 'removed' WHERE team_id = ?1 AND id = ?2",
            [&me.team, target],
        )?;
        tx.execute("DELETE FROM member_keys WHERE team_id = ?1 AND member_id = ?2", [&me.team, target])?;
        tx.commit()?;
        Ok(Removed {
            rotate_needed: row.state == MemberState::Active,
        })
    }

    /// New epoch: a new key for everyone who remains and every live record sealed again.
    pub fn rotate(&self, me: &Me, r: &Rotate, now: i64) -> R<()> {
        need_role(me, Role::Admin, "admins")?;
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let (_, epoch) = team_row(&tx, &me.team)?;
        if r.epoch != epoch + 1 {
            return Err(Fail::Conflict {
                code: "stale_epoch",
                message: format!("the next epoch is {}", epoch + 1),
                current: None,
            });
        }
        let active: BTreeSet<String> = {
            let mut q = tx.prepare("SELECT id FROM members WHERE team_id = ?1 AND state = 'active'")?;
            let rows = q.query_map([&me.team], |r| r.get::<_, String>(0))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        let given: BTreeSet<String> = r.wrapped_keys.keys().cloned().collect();
        if active != given {
            return Err(Fail::Invalid(
                "wrapped_keys must hold a key for every active member and nobody else".into(),
            ));
        }
        for w in r.wrapped_keys.values() {
            check_wrapped(w)?;
        }
        let live: BTreeMap<String, i64> = {
            let mut q = tx.prepare("SELECT id, rev FROM records WHERE team_id = ?1 AND deleted = 0")?;
            let rows = q.query_map([&me.team], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        let sent: BTreeSet<&str> = r.records.iter().map(|x| x.id.as_str()).collect();
        if sent.len() != r.records.len() || sent != live.keys().map(|s| s.as_str()).collect() {
            return Err(Fail::Conflict {
                code: "conflict",
                message: "the records changed while the key was being rotated; try again".into(),
                current: None,
            });
        }
        for rec in &r.records {
            if live[&rec.id] != rec.base_rev {
                return Err(Fail::Conflict {
                    code: "conflict",
                    message: "a record changed while the key was being rotated; try again".into(),
                    current: None,
                });
            }
            check_blob(&rec.blob, MAX_BLOB)?;
        }
        for rec in &r.records {
            let seq = next_seq(&tx, &me.team)?;
            tx.execute(
                "UPDATE records SET rev = rev + 1, epoch = ?1, blob = ?2, updated_by = ?3, updated_at = ?4, seq = ?5 WHERE team_id = ?6 AND id = ?7",
                params![r.epoch, rec.blob, me.id, now, seq, me.team, rec.id],
            )?;
        }
        tx.execute("DELETE FROM member_keys WHERE team_id = ?1", [&me.team])?;
        for (member, wrapped) in &r.wrapped_keys {
            tx.execute(
                "INSERT INTO member_keys (team_id, member_id, epoch, wrapped) VALUES (?1, ?2, ?3, ?4)",
                params![me.team, member, r.epoch, wrapped],
            )?;
        }
        tx.execute("UPDATE teams SET epoch = ?1 WHERE id = ?2", params![r.epoch, me.team])?;
        tx.commit()?;
        Ok(())
    }

    // ----- records -----

    pub fn put_record(&self, me: &Me, id: &str, p: &RecordPut, now: i64) -> R<Record> {
        need_role(me, Role::Member, "members and above")?;
        if !valid_id(id) || !valid_kind(&p.kind) {
            return Err(Fail::Invalid("a record needs a plain id and a kind such as \"server\"".into()));
        }
        let blob = if p.deleted {
            String::new()
        } else {
            check_blob(&p.blob, MAX_BLOB)?;
            p.blob.clone()
        };
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let (_, epoch) = team_row(&tx, &me.team)?;
        if p.epoch != epoch {
            return Err(Fail::Conflict {
                code: "stale_epoch",
                message: format!("the team key is now at epoch {epoch}; fetch it and seal again"),
                current: None,
            });
        }
        let current: Option<Record> = tx
            .query_row(
                &format!("SELECT {RECORD_COLUMNS} FROM records WHERE team_id = ?1 AND id = ?2"),
                [&me.team, id],
                record_from,
            )
            .optional()?;
        match &current {
            None if p.base_rev != 0 => {
                return Err(Fail::Conflict {
                    code: "conflict",
                    message: "this record does not exist yet; start from revision 0".into(),
                    current: None,
                })
            }
            Some(cur) if cur.rev != p.base_rev => {
                return Err(Fail::Conflict {
                    code: "conflict",
                    message: "someone changed this record first".into(),
                    current: Some(Box::new(cur.clone())),
                })
            }
            Some(cur) if cur.kind != p.kind => return Err(Fail::Invalid("a record's kind cannot change".into())),
            _ => {}
        }
        if current.is_none() {
            let rows: i64 = tx.query_row("SELECT COUNT(*) FROM records WHERE team_id = ?1", [&me.team], |r| r.get(0))?;
            if rows >= self.limits.record_rows {
                return Err(Fail::Conflict {
                    code: "team_full",
                    message: format!("a team can keep at most {} records", self.limits.record_rows),
                    current: None,
                });
            }
        }
        if current.as_ref().is_none_or(|c| c.deleted) && !p.deleted {
            let live: i64 = tx.query_row("SELECT COUNT(*) FROM records WHERE team_id = ?1 AND deleted = 0", [&me.team], |r| {
                r.get(0)
            })?;
            if live >= MAX_RECORDS {
                return Err(Fail::Conflict {
                    code: "team_full",
                    message: format!("a team can keep at most {MAX_RECORDS} records"),
                    current: None,
                });
            }
        }
        let seq = next_seq(&tx, &me.team)?;
        let rec = Record {
            id: id.to_string(),
            kind: p.kind.clone(),
            rev: p.base_rev + 1,
            epoch,
            blob,
            deleted: p.deleted,
            updated_by: me.id.clone(),
            updated_at: now,
            seq,
        };
        tx.execute(
            "INSERT INTO records (team_id, id, kind, rev, epoch, blob, deleted, updated_by, updated_at, seq) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(team_id, id) DO UPDATE SET rev = ?4, epoch = ?5, blob = ?6, deleted = ?7, updated_by = ?8, updated_at = ?9, seq = ?10",
            params![me.team, rec.id, rec.kind, rec.rev, rec.epoch, rec.blob, rec.deleted as i64, rec.updated_by, rec.updated_at, rec.seq],
        )?;
        // A full team can still delete things.
        if !rec.deleted {
            check_team_bytes(&tx, &me.team, self.limits.team_bytes)?;
        }
        tx.commit()?;
        Ok(rec)
    }

    /// Records changed after `since` (oldest first, one page). Ask again from `cursor`
    /// until `records` is empty.
    pub fn changes(&self, me: &Me, since: i64) -> R<Changes> {
        need_active(me)?;
        let conn = self.lock();
        let mut q = conn.prepare(&format!(
            "SELECT {RECORD_COLUMNS} FROM records WHERE team_id = ?1 AND seq > ?2 ORDER BY seq LIMIT ?3"
        ))?;
        let records: Vec<Record> = q
            .query_map(params![me.team, since, CHANGES_PAGE], record_from)?
            .collect::<std::result::Result<_, _>>()?;
        let cursor = records.last().map_or(since, |r| r.seq);
        Ok(Changes { records, cursor })
    }

    // ----- audit -----

    pub fn push_audit(&self, me: &Me, b: &AuditBatch, now: i64) -> R<AuditAccepted> {
        need_active(me)?;
        if b.events.is_empty() || b.events.len() > MAX_AUDIT_BATCH {
            return Err(Fail::Invalid(format!("send 1 to {MAX_AUDIT_BATCH} audit events at a time")));
        }
        for e in &b.events {
            if e.seq < 1 {
                return Err(Fail::Invalid("audit sequence numbers start at 1".into()));
            }
            check_blob(&e.blob, MAX_AUDIT_BLOB)?;
        }
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let (_, epoch) = team_row(&tx, &me.team)?;
        if b.epoch != epoch {
            return Err(Fail::Conflict {
                code: "stale_epoch",
                message: format!("the team key is now at epoch {epoch}; seal with it"),
                current: None,
            });
        }
        let mut accepted = 0;
        for e in &b.events {
            accepted += tx.execute(
                "INSERT OR IGNORE INTO audit (team_id, member_id, seq, epoch, blob, received_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![me.team, me.id, e.seq, epoch, e.blob, now],
            )?;
        }
        check_team_bytes(&tx, &me.team, self.limits.team_bytes)?;
        tx.commit()?;
        Ok(AuditAccepted { accepted })
    }

    pub fn audit(&self, me: &Me, after: i64, limit: i64) -> R<AuditPage> {
        need_role(me, Role::Admin, "admins")?;
        let conn = self.lock();
        let mut q = conn.prepare(
            "SELECT id, member_id, seq, epoch, blob, received_at FROM audit WHERE team_id = ?1 AND id > ?2 ORDER BY id LIMIT ?3",
        )?;
        let rows = q.query_map(params![me.team, after, limit.clamp(1, 500)], |r| {
            Ok(AuditRow {
                id: r.get(0)?,
                member_id: r.get(1)?,
                seq: r.get(2)?,
                epoch: r.get(3)?,
                blob: r.get(4)?,
                received_at: r.get(5)?,
            })
        })?;
        Ok(AuditPage {
            rows: rows.collect::<std::result::Result<_, _>>()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn the_database_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("team.db");
        let store = Store::open(&path).unwrap();
        store.set_bootstrap("some-long-setup-token").unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        // Opening it again keeps working and keeps the mode.
        drop(store);
        Store::open(&path).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn the_setup_token_is_kept_only_as_a_hash() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("team.db")).unwrap();
        assert!(!store.has_bootstrap().unwrap());
        assert!(!store.check_bootstrap("anything").unwrap());
        store.set_bootstrap("some-long-setup-token").unwrap();
        assert!(store.has_bootstrap().unwrap());
        assert!(store.check_bootstrap("some-long-setup-token").unwrap());
        assert!(!store.check_bootstrap("some-long-setup-tokeN").unwrap());
        assert!(!store.check_bootstrap("").unwrap());
        let raw = std::fs::read(dir.path().join("team.db")).unwrap();
        let wal = std::fs::read(dir.path().join("team.db-wal")).unwrap_or_default();
        let hay = [raw, wal].concat();
        assert!(
            !hay.windows(21).any(|w| w == b"some-long-setup-token"),
            "the token itself is never written"
        );
    }
}
