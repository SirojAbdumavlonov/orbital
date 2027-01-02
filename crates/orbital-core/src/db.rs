//! Local SQLite store: connection profiles (no secrets), pinned host keys,
//! the audit log and app settings. Secrets live in the OS keychain only.

use crate::error::Result;
use rusqlite::Connection;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

pub struct Database {
    conn: Mutex<Connection>,
}

const MIGRATIONS: &[&str] = &[
    // v1
    r#"
    CREATE TABLE profiles (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        host TEXT NOT NULL,
        port INTEGER NOT NULL DEFAULT 22,
        username TEXT NOT NULL,
        auth_method TEXT NOT NULL,
        key_path TEXT,
        sudo_mode TEXT NOT NULL DEFAULT 'auto',
        group_name TEXT,
        color TEXT,
        initial_path TEXT,
        created_at TEXT NOT NULL,
        last_connected_at TEXT
    );
    CREATE TABLE known_hosts (
        host TEXT NOT NULL,
        port INTEGER NOT NULL,
        algorithm TEXT NOT NULL,
        fingerprint TEXT NOT NULL,
        public_key TEXT NOT NULL,
        added_at TEXT NOT NULL,
        PRIMARY KEY (host, port, algorithm)
    );
    CREATE TABLE audit_log (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        id TEXT NOT NULL UNIQUE,
        ts TEXT NOT NULL,
        profile_id TEXT,
        server TEXT,
        actor TEXT NOT NULL,
        category TEXT NOT NULL,
        action TEXT NOT NULL,
        target TEXT,
        command TEXT,
        outcome TEXT NOT NULL,
        exit_code INTEGER,
        duration_ms INTEGER,
        details TEXT,
        prev_hash TEXT NOT NULL,
        hash TEXT NOT NULL
    );
    CREATE INDEX audit_profile_idx ON audit_log(profile_id, seq);
    CREATE INDEX audit_category_idx ON audit_log(category, seq);
    -- The audit log is append-only: updates and deletes are rejected at the DB level.
    CREATE TRIGGER audit_no_update BEFORE UPDATE ON audit_log
        BEGIN SELECT RAISE(ABORT, 'audit log is append-only'); END;
    CREATE TRIGGER audit_no_delete BEFORE DELETE ON audit_log
        BEGIN SELECT RAISE(ABORT, 'audit log is append-only'); END;
    CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
    "#,
    // v2: jump hosts (ProxyJump). A profile may be reached through another profile.
    r#"
    ALTER TABLE profiles ADD COLUMN jump_profile_id TEXT;
    "#,
    // v3: apps deployed with the Deploy tab, and every deploy and rollback of them.
    r#"
    CREATE TABLE apps (
        id TEXT PRIMARY KEY,
        profile_id TEXT NOT NULL,
        name TEXT NOT NULL,
        path TEXT NOT NULL,
        branch TEXT NOT NULL,
        build TEXT NOT NULL DEFAULT '',
        restart_kind TEXT NOT NULL DEFAULT 'none',
        restart_target TEXT,
        created_at TEXT NOT NULL
    );
    CREATE TABLE deploys (
        id TEXT PRIMARY KEY,
        app_id TEXT NOT NULL,
        kind TEXT NOT NULL,
        started_at TEXT NOT NULL,
        finished_at TEXT,
        from_commit TEXT,
        to_commit TEXT,
        outcome TEXT NOT NULL,
        summary TEXT,
        log TEXT
    );
    CREATE INDEX deploys_app_idx ON deploys(app_id, started_at);
    "#,
    // v4: other kinds of file connections (FTP, WebDAV, S3, …) besides SSH/SFTP.
    r#"
    ALTER TABLE profiles ADD COLUMN protocol TEXT NOT NULL DEFAULT 'sftp';
    ALTER TABLE profiles ADD COLUMN region TEXT;
    ALTER TABLE profiles ADD COLUMN path_style INTEGER NOT NULL DEFAULT 0;
    "#,
    // v5: DNS provider accounts (their API tokens are in the vault, not here).
    r#"
    CREATE TABLE dns_accounts (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        kind TEXT NOT NULL,
        created_at TEXT NOT NULL
    );
    "#,
    // v6: uptime checks run from this Mac, their recent results and up/down changes.
    r#"
    CREATE TABLE uptime_checks (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        kind TEXT NOT NULL,
        target TEXT NOT NULL,
        expected_status INTEGER NOT NULL DEFAULT 200,
        contains TEXT,
        interval_minutes INTEGER NOT NULL DEFAULT 5,
        paused INTEGER NOT NULL DEFAULT 0,
        created_at TEXT NOT NULL
    );
    CREATE TABLE uptime_results (
        check_id TEXT NOT NULL,
        at TEXT NOT NULL,
        up INTEGER NOT NULL,
        latency_ms INTEGER,
        status_code INTEGER,
        error TEXT,
        cert_expires TEXT,
        warning TEXT
    );
    CREATE INDEX uptime_results_idx ON uptime_results(check_id, at);
    CREATE TABLE uptime_changes (
        check_id TEXT NOT NULL,
        at TEXT NOT NULL,
        up INTEGER NOT NULL,
        error TEXT
    );
    CREATE INDEX uptime_changes_idx ON uptime_changes(check_id, at);
    "#,
    // v7: snippets, saved commands to run on one or many servers.
    r#"
    CREATE TABLE snippets (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        command TEXT NOT NULL,
        description TEXT,
        sudo INTEGER NOT NULL DEFAULT 0,
        created_at TEXT NOT NULL,
        updated_at TEXT NOT NULL
    );
    "#,
    // v8: where alerts go besides Orbital's window (Telegram, email, the AI agent).
    // Bot tokens and SMTP passwords are in the vault, never here.
    r#"
    CREATE TABLE notify_channels (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        kind TEXT NOT NULL,
        config TEXT NOT NULL,
        events TEXT NOT NULL,
        enabled INTEGER NOT NULL DEFAULT 1,
        created_at TEXT NOT NULL
    );
    "#,
    // v9: monitoring history, one point a minute per server, kept 30 days.
    r#"
    CREATE TABLE metric_history (
        profile_id TEXT NOT NULL,
        t INTEGER NOT NULL,
        cpu REAL,
        mem REAL NOT NULL,
        disk REAL,
        load REAL NOT NULL,
        rx REAL,
        tx REAL,
        uptime INTEGER,
        PRIMARY KEY (profile_id, t)
    ) WITHOUT ROWID;
    CREATE INDEX metric_history_t ON metric_history(t);
    -- What ran and how full each disk was, a minute at a time (program names only, never arguments).
    CREATE TABLE metric_detail (
        profile_id TEXT NOT NULL,
        t INTEGER NOT NULL,
        procs TEXT NOT NULL,
        disks TEXT NOT NULL,
        PRIMARY KEY (profile_id, t)
    ) WITHOUT ROWID;
    CREATE INDEX metric_detail_t ON metric_detail(t);
    -- Quiet hours per alert channel (JSON {"from":"22:00","to":"07:00"} or NULL).
    ALTER TABLE notify_channels ADD COLUMN quiet TEXT;
    "#,
    // v10: the activity log by date (Activity's range filter) and a server's changes in a
    // chart's range, without reading the whole log.
    r#"
    CREATE INDEX IF NOT EXISTS audit_ts_idx ON audit_log(ts);
    CREATE INDEX IF NOT EXISTS audit_profile_ts_idx ON audit_log(profile_id, ts);
    "#,
    // v11: per uptime check, whether it alerts and whether it reminds after an hour down.
    r#"
    ALTER TABLE uptime_checks ADD COLUMN alerts INTEGER NOT NULL DEFAULT 1;
    ALTER TABLE uptime_checks ADD COLUMN remind_hour INTEGER NOT NULL DEFAULT 0;
    "#,
    // v12: the person's domains (looked-up facts as JSON), and the user name some
    // DNS providers need beside the key.
    r#"
    CREATE TABLE domains (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL UNIQUE,
        registrar TEXT,
        login_url TEXT,
        expires TEXT,
        notes TEXT,
        found TEXT,
        created_at TEXT NOT NULL
    );
    ALTER TABLE dns_accounts ADD COLUMN username TEXT;
    "#,
    // v13: teams this computer is in, and what each shares. Keys are in the vault.
    r#"
    CREATE TABLE teams (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        server TEXT NOT NULL,
        created_at TEXT NOT NULL
    );
    CREATE TABLE team_items (
        team_id TEXT NOT NULL,
        id TEXT NOT NULL,
        kind TEXT NOT NULL,
        rev INTEGER NOT NULL,
        accepted_rev INTEGER NOT NULL DEFAULT 0,
        deleted INTEGER NOT NULL DEFAULT 0,
        local_id TEXT,
        remote TEXT NOT NULL,
        updated_by TEXT NOT NULL,
        PRIMARY KEY (team_id, id)
    );
    "#,
    // v14: SSH public keys teammates have published for themselves. Old ones are kept:
    // taking someone's access away has to find every key that was ever theirs.
    r#"
    CREATE TABLE team_keys (
        team_id TEXT NOT NULL,
        member_id TEXT NOT NULL,
        fingerprint TEXT NOT NULL,
        name TEXT NOT NULL,
        line TEXT NOT NULL,
        issued INTEGER NOT NULL,
        PRIMARY KEY (team_id, member_id, fingerprint)
    );
    "#,
    // v15: tags on servers, several per server, next to the group.
    r#"
    CREATE TABLE IF NOT EXISTS profile_tags (
        profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
        tag TEXT NOT NULL,
        PRIMARY KEY (profile_id, tag)
    );
    "#,
    // v16: a proxy per server, and credentials shared by several servers (the secret is in the vault).
    r#"
    CREATE TABLE IF NOT EXISTS profile_proxy (
        profile_id TEXT PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE,
        kind TEXT NOT NULL,
        host TEXT NOT NULL,
        port INTEGER NOT NULL
    );
    CREATE TABLE IF NOT EXISTS credentials (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL UNIQUE,
        username TEXT NOT NULL,
        auth_method TEXT NOT NULL,
        key_path TEXT
    );
    CREATE TABLE IF NOT EXISTS profile_credential (
        profile_id TEXT PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE,
        credential_id TEXT NOT NULL REFERENCES credentials(id) ON DELETE CASCADE
    );
    "#,
    // v17: the servers this computer's SSH agent is forwarded to (opted in one by one).
    r#"
    CREATE TABLE IF NOT EXISTS profile_agent_forward (
        profile_id TEXT PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE
    );
    "#,
    // v18: connected Cloudflare accounts (their API tokens are in the vault, not here).
    r#"
    CREATE TABLE IF NOT EXISTS cloudflare_accounts (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        created_at TEXT NOT NULL
    );
    "#,
    // v19: an app copied from a folder on this computer, not from a repository.
    "ALTER TABLE apps ADD COLUMN local_folder TEXT;",
];

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
        Self::init(conn)
    }

    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        // With WAL this can't corrupt the file; at worst the very last write before a power
        // cut is lost. It saves a disk flush on every write (a metrics point a minute per server).
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        // Another Orbital (a second window's process, a backup tool) may hold the file for a moment.
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(version as usize) {
            // The version is written in the same transaction: a crash in between
            // must not run a migration twice ("table already exists" on every launch).
            let batch = format!("BEGIN; {sql}\n; PRAGMA user_version = {}; COMMIT;", i + 1);
            if let Err(e) = conn.execute_batch(&batch) {
                let _ = conn.execute_batch("ROLLBACK;");
                return Err(e.into());
            }
        }
        Ok(Self { conn: Mutex::new(conn) })
    }

    pub fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        use rusqlite::OptionalExtension;
        Ok(self
            .conn()
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn().execute(
            "INSERT INTO settings(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_record_their_version_with_them_and_reopen_cleanly() {
        let dir = std::env::temp_dir().join(format!("orbital-db-test-{}", std::process::id()));
        let path = dir.join("orbital.db");
        let _ = std::fs::remove_dir_all(&dir);
        for _ in 0..2 {
            let db = Database::open(&path).unwrap();
            let v: i64 = db.conn().pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
            assert_eq!(v as usize, MIGRATIONS.len());
        }
        // One migration behind: it runs again; if it fails (its table is
        // there), the version doesn't move and nothing is left half-done.
        Database::open(&path)
            .unwrap()
            .conn()
            .pragma_update(None, "user_version", MIGRATIONS.len() as i64 - 1)
            .unwrap();
        let reopened = Database::open(&path);
        let conn = Connection::open(&path).unwrap();
        let v: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        match reopened {
            Ok(_) => assert_eq!(v as usize, MIGRATIONS.len()),
            Err(_) => assert_eq!(v as usize, MIGRATIONS.len() - 1),
        }
        assert!(conn.is_autocommit(), "no transaction left open");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
