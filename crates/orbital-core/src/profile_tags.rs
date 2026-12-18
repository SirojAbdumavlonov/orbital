//! Tags on servers: a few short labels per server ("web", "eu", "client-a") to filter by,
//! next to the single group. They live in their own table, so a profile's fields don't change.

use crate::db::Database;
use crate::error::{Error, Result};
use rusqlite::params;
use std::collections::BTreeMap;

pub const MAX_TAGS: usize = 10;
pub const MAX_TAG_LEN: usize = 32;

/// The tags as they are stored: trimmed, no control characters, at most `MAX_TAG_LEN` characters,
/// no duplicates (ignoring case; the first spelling wins), in the order given. Too many or a bad one is refused.
pub fn clean(tags: &[String]) -> Result<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for t in tags {
        let t = t.trim();
        if t.is_empty() {
            continue;
        }
        if t.chars().count() > MAX_TAG_LEN || t.chars().any(|c| c.is_control() || c == ',') {
            return Err(Error::InvalidInput(format!(
                "a tag is at most {MAX_TAG_LEN} characters, with no commas or control characters"
            )));
        }
        if !out.iter().any(|x| x.to_lowercase() == t.to_lowercase()) {
            out.push(t.to_string());
        }
    }
    if out.len() > MAX_TAGS {
        return Err(Error::InvalidInput(format!("a server can have at most {MAX_TAGS} tags")));
    }
    Ok(out)
}

/// Every server's tags, by profile id.
pub fn all(db: &Database) -> Result<BTreeMap<String, Vec<String>>> {
    let conn = db.conn();
    let mut st = conn.prepare("SELECT profile_id, tag FROM profile_tags ORDER BY rowid")?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for r in rows {
        let (id, tag) = r?;
        map.entry(id).or_default().push(tag);
    }
    Ok(map)
}

/// Replaces one server's tags (already `clean`ed by the caller or here).
pub fn set(db: &Database, profile_id: &str, tags: &[String]) -> Result<Vec<String>> {
    let tags = clean(tags)?;
    crate::profiles::get(db, profile_id)?;
    let mut conn = db.conn();
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM profile_tags WHERE profile_id = ?1", params![profile_id])?;
    for t in &tags {
        tx.execute("INSERT INTO profile_tags (profile_id, tag) VALUES (?1, ?2)", params![profile_id, t])?;
    }
    tx.commit()?;
    Ok(tags)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::{create, delete, AuthMethod, ProfileInput};

    fn server(db: &Database, name: &str) -> String {
        create(
            db,
            ProfileInput {
                name: name.into(),
                host: "203.0.113.7".into(),
                port: None,
                username: "deploy".into(),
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
        .id
    }

    fn v(x: &[&str]) -> Vec<String> {
        x.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn tags_are_trimmed_deduplicated_and_limited() {
        assert_eq!(clean(&v([" web ", "Web", "", "eu"].as_slice())).unwrap(), v(&["web", "eu"]));
        assert!(clean(&v(&["a,b"])).is_err());
        assert!(clean(&v(&["tab\there"])).is_err());
        assert!(clean(&["x".repeat(MAX_TAG_LEN + 1)]).is_err());
        let many: Vec<String> = (0..=MAX_TAGS).map(|i| format!("t{i}")).collect();
        assert!(clean(&many).is_err());
    }

    #[test]
    fn tags_are_kept_per_server_replaced_and_dropped_with_the_server() {
        let db = Database::in_memory().unwrap();
        let a = server(&db, "a");
        let b = server(&db, "b");
        set(&db, &a, &v(&["web", "eu"])).unwrap();
        set(&db, &b, &v(&["db"])).unwrap();
        assert_eq!(all(&db).unwrap()[&a], v(&["web", "eu"]));
        set(&db, &a, &v(&["eu"])).unwrap();
        assert_eq!(all(&db).unwrap()[&a], v(&["eu"]));
        assert!(set(&db, "nobody", &v(&["x"])).is_err());
        delete(&db, &b).unwrap();
        assert!(!all(&db).unwrap().contains_key(&b));
    }
}
