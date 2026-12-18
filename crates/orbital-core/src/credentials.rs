//! Shared credentials: one named sign-in (user name, password or key) that several servers use,
//! so a changed password is changed once. The secret lives in the vault under
//! `credential:<id>:secret`; each linked server gets the same value under its own key, so the
//! sign-in code reads exactly what it always did. A server edited to another account leaves it.

use crate::db::Database;
use crate::error::{Error, Result};
use crate::profiles::{enum_str, AuthMethod};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_NAME: usize = 64;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Credential {
    pub id: String,
    pub name: String,
    pub username: String,
    pub auth_method: AuthMethod,
    pub key_path: Option<String>,
    /// The servers that use it.
    pub servers: Vec<String>,
    pub has_secret: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialInput {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    pub username: String,
    pub auth_method: AuthMethod,
    #[serde(default)]
    pub key_path: Option<String>,
    /// The password, or the key's passphrase. Empty or missing keeps the saved one.
    #[serde(default)]
    pub secret: Option<String>,
}

pub fn secret_name(id: &str) -> String {
    format!("credential:{id}:secret")
}

/// The input as it is stored, or why it can't be.
pub fn clean(i: &CredentialInput) -> Result<CredentialInput> {
    let name = i.name.trim().to_string();
    if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(|c| c.is_control()) {
        return Err(Error::InvalidInput(format!("a credential's name is 1 to {MAX_NAME} characters")));
    }
    let username = i.username.trim().to_string();
    if username.is_empty() || username.chars().any(|c| c.is_control()) {
        return Err(Error::InvalidInput("a credential needs a user name".into()));
    }
    let key_path = i.key_path.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    match i.auth_method {
        AuthMethod::Agent => return Err(Error::InvalidInput("a shared credential is a password or a key file".into())),
        AuthMethod::Key if key_path.is_none() => return Err(Error::InvalidInput("choose the key file".into())),
        _ => {}
    }
    Ok(CredentialInput {
        id: i.id.clone(),
        name,
        username,
        auth_method: i.auth_method,
        key_path: if i.auth_method == AuthMethod::Key { key_path } else { None },
        secret: i.secret.clone().filter(|s| !s.is_empty()),
    })
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<(String, String, String, String, Option<String>)> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
}

fn build(db: &Database, t: (String, String, String, String, Option<String>)) -> Result<Credential> {
    let auth_method = serde_json::from_value(serde_json::Value::String(t.3.clone()))
        .map_err(|_| Error::Other(format!("a saved credential has an unknown kind: {}", t.3)))?;
    let servers = {
        let conn = db.conn();
        let mut st = conn.prepare("SELECT profile_id FROM profile_credential WHERE credential_id = ?1 ORDER BY profile_id")?;
        let v = st
            .query_map(params![t.0], |r| r.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        v
    };
    Ok(Credential {
        id: t.0,
        name: t.1,
        username: t.2,
        auth_method,
        key_path: t.4,
        servers,
        has_secret: false,
    })
}

pub fn list(db: &Database) -> Result<Vec<Credential>> {
    let rows = {
        let conn = db.conn();
        let mut st = conn.prepare("SELECT id, name, username, auth_method, key_path FROM credentials ORDER BY name COLLATE NOCASE")?;
        let v = st.query_map([], row)?.collect::<std::result::Result<Vec<_>, _>>()?;
        v
    };
    rows.into_iter().map(|t| build(db, t)).collect()
}

pub fn get(db: &Database, id: &str) -> Result<Credential> {
    let t = {
        let conn = db.conn();
        conn.query_row(
            "SELECT id, name, username, auth_method, key_path FROM credentials WHERE id = ?1",
            params![id],
            row,
        )
        .optional()?
    };
    build(db, t.ok_or_else(|| Error::NotFound("that credential".into()))?)
}

/// Each linked server's credential id.
pub fn links(db: &Database) -> Result<BTreeMap<String, String>> {
    let conn = db.conn();
    let mut st = conn.prepare("SELECT profile_id, credential_id FROM profile_credential")?;
    let v = st
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<std::result::Result<BTreeMap<_, _>, _>>()?;
    Ok(v)
}

/// Creates or updates (by `id`) and returns the stored credential. Names are unique, ignoring case.
pub fn upsert(db: &Database, i: &CredentialInput) -> Result<Credential> {
    let i = clean(i)?;
    let id = {
        let conn = db.conn();
        let clash: Option<String> = conn
            .query_row("SELECT id FROM credentials WHERE name = ?1 COLLATE NOCASE", params![i.name], |r| {
                r.get(0)
            })
            .optional()?;
        if clash.as_ref().is_some_and(|c| Some(c) != i.id.as_ref()) {
            return Err(Error::InvalidInput(format!("there is already a credential named {}", i.name)));
        }
        match &i.id {
            Some(id) => {
                let n = conn.execute(
                    "UPDATE credentials SET name=?2, username=?3, auth_method=?4, key_path=?5 WHERE id=?1",
                    params![id, i.name, i.username, enum_str(&i.auth_method), i.key_path],
                )?;
                if n == 0 {
                    return Err(Error::NotFound("that credential".into()));
                }
                id.clone()
            }
            None => {
                let id = uuid::Uuid::new_v4().to_string();
                conn.execute(
                    "INSERT INTO credentials (id, name, username, auth_method, key_path) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![id, i.name, i.username, enum_str(&i.auth_method), i.key_path],
                )?;
                id
            }
        }
    };
    get(db, &id)
}

pub fn delete(db: &Database, id: &str) -> Result<()> {
    let conn = db.conn();
    conn.execute("DELETE FROM credentials WHERE id = ?1", params![id])?;
    Ok(())
}

/// Links a server to a credential, or frees it with `None`. Doesn't touch the server's fields.
pub fn link(db: &Database, profile_id: &str, credential_id: Option<&str>) -> Result<()> {
    crate::profiles::get(db, profile_id)?;
    let conn = db.conn();
    match credential_id {
        Some(c) => {
            conn.execute(
                "INSERT INTO profile_credential (profile_id, credential_id) VALUES (?1, ?2)
                 ON CONFLICT(profile_id) DO UPDATE SET credential_id = ?2",
                params![profile_id, c],
            )?;
        }
        None => {
            conn.execute("DELETE FROM profile_credential WHERE profile_id = ?1", params![profile_id])?;
        }
    }
    Ok(())
}

/// Gives a server the credential's user name and sign-in kind. Only SSH servers take part.
pub fn apply_fields(db: &Database, profile_id: &str, c: &Credential) -> Result<()> {
    let conn = db.conn();
    conn.execute(
        "UPDATE profiles SET username = ?2, auth_method = ?3, key_path = ?4 WHERE id = ?1",
        params![profile_id, c.username, enum_str(&c.auth_method), c.key_path],
    )?;
    Ok(())
}

/// A server edited to a user name or sign-in other than its credential's has left it.
/// Returns whether it was unlinked.
pub fn unlink_if_changed(db: &Database, p: &crate::profiles::Profile) -> Result<bool> {
    let Some(cid) = links(db)?.remove(&p.id) else {
        return Ok(false);
    };
    let Ok(c) = get(db, &cid) else {
        return Ok(false);
    };
    let same = p.username == c.username && p.auth_method == c.auth_method && (c.auth_method != AuthMethod::Key || p.key_path == c.key_path);
    if same {
        return Ok(false);
    }
    link(db, &p.id, None)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::{self, ProfileInput};

    fn input(name: &str) -> CredentialInput {
        CredentialInput {
            id: None,
            name: name.into(),
            username: "deploy".into(),
            auth_method: AuthMethod::Password,
            key_path: None,
            secret: Some("s3cret".into()),
        }
    }

    fn server(db: &Database, name: &str) -> profiles::Profile {
        profiles::create(
            db,
            ProfileInput {
                name: name.into(),
                host: "203.0.113.7".into(),
                port: None,
                username: "root".into(),
                auth_method: AuthMethod::Agent,
                key_path: None,
                sudo_mode: None,
                group_name: None,
                color: None,
                initial_path: None,
                jump_profile_id: None,
                protocol: Default::default(),
                region: None,
                path_style: false,
            },
        )
        .unwrap()
    }

    #[test]
    fn input_is_checked() {
        assert!(clean(&input("Staging")).is_ok());
        assert!(clean(&input("  ")).is_err());
        assert!(clean(&input(&"x".repeat(65))).is_err());
        let mut i = input("a");
        i.username = " ".into();
        assert!(clean(&i).is_err());
        let mut i = input("a");
        i.auth_method = AuthMethod::Key;
        assert!(clean(&i).is_err(), "a key credential needs a file");
        i.key_path = Some("/home/me/.ssh/id_ed25519".into());
        assert!(clean(&i).is_ok());
        i.auth_method = AuthMethod::Agent;
        assert!(clean(&i).is_err());
        let mut i = input("a");
        i.key_path = Some("/x".into());
        assert_eq!(clean(&i).unwrap().key_path, None, "a password credential keeps no key path");
        assert_eq!(secret_name("abc"), "credential:abc:secret");
    }

    #[test]
    fn stored_linked_and_left() {
        let db = Database::in_memory().unwrap();
        let a = server(&db, "a");
        let b = server(&db, "b");
        let c = upsert(&db, &input("Staging")).unwrap();
        assert!(upsert(&db, &input("staging")).is_err(), "names are unique ignoring case");
        link(&db, &a.id, Some(&c.id)).unwrap();
        link(&db, &b.id, Some(&c.id)).unwrap();
        assert_eq!(get(&db, &c.id).unwrap().servers.len(), 2);
        apply_fields(&db, &a.id, &c).unwrap();
        let a2 = profiles::get(&db, &a.id).unwrap();
        assert_eq!((a2.username.as_str(), a2.auth_method), ("deploy", AuthMethod::Password));
        assert!(!unlink_if_changed(&db, &a2).unwrap(), "same sign-in stays linked");
        // b still has its own user name: editing it elsewhere leaves the credential.
        let b2 = profiles::get(&db, &b.id).unwrap();
        assert!(unlink_if_changed(&db, &b2).unwrap());
        assert_eq!(links(&db).unwrap().len(), 1);
        // A rename keeps the id and the links.
        let mut again = input("Staging 2");
        again.id = Some(c.id.clone());
        assert_eq!(upsert(&db, &again).unwrap().servers, vec![a.id.clone()]);
        // Deleting the credential frees its servers.
        delete(&db, &c.id).unwrap();
        assert!(links(&db).unwrap().is_empty());
        assert!(list(&db).unwrap().is_empty());
        assert!(get(&db, &c.id).is_err());
    }
}
