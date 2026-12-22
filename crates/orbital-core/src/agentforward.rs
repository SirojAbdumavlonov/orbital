//! SSH agent forwarding, chosen per server and off unless chosen. While a terminal is open on such
//! a server, programs there (git, ssh) can ask this computer's agent to sign with its keys; the keys
//! themselves never leave. Anyone with root on that server can ask too, which is why the server must
//! be picked and a request from any other server is refused.

use crate::db::Database;
use crate::error::Result;
use rusqlite::{params, OptionalExtension};
use russh::client::Msg;
use russh::Channel;

pub fn all(db: &Database) -> Result<Vec<String>> {
    let conn = db.conn();
    let mut st = conn.prepare("SELECT profile_id FROM profile_agent_forward ORDER BY profile_id")?;
    let rows = st.query_map([], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

pub fn get(db: &Database, profile_id: &str) -> Result<bool> {
    let conn = db.conn();
    Ok(conn
        .query_row(
            "SELECT 1 FROM profile_agent_forward WHERE profile_id = ?1",
            params![profile_id],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

pub fn set(db: &Database, profile_id: &str, on: bool) -> Result<()> {
    crate::profiles::get(db, profile_id)?;
    let conn = db.conn();
    if on {
        conn.execute(
            "INSERT OR IGNORE INTO profile_agent_forward (profile_id) VALUES (?1)",
            params![profile_id],
        )?;
    } else {
        conn.execute("DELETE FROM profile_agent_forward WHERE profile_id = ?1", params![profile_id])?;
    }
    Ok(())
}

/// Joins a channel the server opened to the local agent until either side closes it.
/// Without a local agent the channel just closes, and the server's program reports that.
#[cfg(not(windows))]
pub(crate) async fn serve(channel: Channel<Msg>) {
    let Some(path) = std::env::var_os("SSH_AUTH_SOCK").filter(|p| !p.is_empty()) else {
        return;
    };
    if let Ok(mut agent) = tokio::net::UnixStream::connect(path).await {
        let _ = tokio::io::copy_bidirectional(&mut channel.into_stream(), &mut agent).await;
    }
}

/// Windows: the OpenSSH agent's pipe, or the one `SSH_AUTH_SOCK` names (1Password). Pageant isn't forwarded.
#[cfg(windows)]
pub(crate) async fn serve(channel: Channel<Msg>) {
    let pipe = std::env::var("SSH_AUTH_SOCK")
        .ok()
        .filter(|p| p.starts_with(r"\\.\pipe\"))
        .unwrap_or_else(|| r"\\.\pipe\openssh-ssh-agent".into());
    if let Ok(mut agent) = tokio::net::windows::named_pipe::ClientOptions::new().open(pipe) {
        let _ = tokio::io::copy_bidirectional(&mut channel.into_stream(), &mut agent).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::{self, AuthMethod, ProfileInput, Protocol};

    #[test]
    fn off_by_default_kept_and_removed_with_the_server() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        let p = profiles::create(
            &db,
            ProfileInput {
                name: "web".into(),
                host: "example.com".into(),
                port: None,
                username: "deploy".into(),
                auth_method: AuthMethod::Agent,
                key_path: None,
                sudo_mode: None,
                group_name: None,
                color: None,
                initial_path: None,
                jump_profile_id: None,
                protocol: Protocol::default(),
                region: None,
                path_style: false,
            },
        )
        .unwrap();
        assert!(!get(&db, &p.id).unwrap());
        set(&db, &p.id, true).unwrap();
        set(&db, &p.id, true).unwrap();
        assert!(get(&db, &p.id).unwrap());
        assert_eq!(all(&db).unwrap(), vec![p.id.clone()]);
        assert!(set(&db, "nobody", true).is_err());
        profiles::delete(&db, &p.id).unwrap();
        assert!(all(&db).unwrap().is_empty());
    }
}
