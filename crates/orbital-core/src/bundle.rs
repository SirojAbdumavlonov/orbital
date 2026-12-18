//! Export and import (Settings → Export and import): one file with the saved
//! servers, snippets, uptime checks and what the app keeps in the window
//! (preferences, notes, bookmarks). Passwords, keys, passphrases and tokens
//! are never in it. With a password the whole file is encrypted
//! (ChaCha20-Poly1305, key from the password with Argon2).

use crate::error::{Error, Result};
use crate::profiles::Profile;
use crate::snippets::SnippetInput;
use crate::uptime::CheckInput;
use argon2::Argon2;
use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const KIND: &str = "orbital-backup";
pub const MIN_PASSWORD: usize = 8;
const MAX_FILE: usize = 8 * 1024 * 1024;

/// What to put in the file. A part left out is simply absent.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Choice {
    pub servers: bool,
    pub snippets: bool,
    pub uptime: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Bundle {
    pub kind: String,
    pub app_version: String,
    pub servers: Vec<Profile>,
    pub snippets: Vec<SnippetInput>,
    pub uptime: Vec<CheckInput>,
    /// Notes per server id.
    pub notes: BTreeMap<String, String>,
    /// Tags per server id.
    pub tags: BTreeMap<String, Vec<String>>,
    /// The proxy each server is reached through, by server id (no secrets in it).
    pub proxies: BTreeMap<String, crate::proxy::Proxy>,
    /// The window's own data (localStorage keys and values), written by the app.
    pub local: BTreeMap<String, String>,
}

/// What an import did.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Imported {
    pub servers: u32,
    pub snippets: u32,
    pub uptime: u32,
    /// Already there, so left alone.
    pub skipped: u32,
    /// Server ids in the file → ids on this computer, to move per-server data.
    pub ids: BTreeMap<String, String>,
    pub local: BTreeMap<String, String>,
    /// What couldn't be imported, in words.
    pub problems: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct Sealed {
    kind: String,
    salt: String,
    nonce: String,
    data: String,
}

fn key(password: &str, salt: &[u8]) -> Result<ChaCha20Poly1305> {
    let mut out = zeroize::Zeroizing::new([0u8; 32]);
    Argon2::default()
        .hash_password_into(password.as_bytes(), salt, out.as_mut())
        .map_err(|e| Error::Other(format!("couldn't make the file's key: {e}")))?;
    Ok(ChaCha20Poly1305::new_from_slice(out.as_ref()).expect("32 bytes"))
}

/// The file's text: encrypted when a password is given.
pub fn write(b: &Bundle, password: Option<&str>) -> Result<String> {
    let plain = serde_json::to_string_pretty(b).map_err(|e| Error::Other(e.to_string()))?;
    let Some(password) = password.filter(|p| !p.is_empty()) else {
        return Ok(plain + "\n");
    };
    if password.chars().count() < MIN_PASSWORD {
        return Err(Error::InvalidInput(format!(
            "use at least {MIN_PASSWORD} characters for the file's password"
        )));
    }
    let salt = *uuid::Uuid::new_v4().as_bytes();
    let nonce = ChaCha20Poly1305::generate_nonce(&mut OsRng);
    let data = key(password, &salt)?
        .encrypt(&nonce, plain.as_bytes())
        .map_err(|_| Error::Other("couldn't encrypt the file".into()))?;
    let sealed = Sealed {
        kind: format!("{KIND}-encrypted"),
        salt: hex::encode(salt),
        nonce: hex::encode(nonce),
        data: hex::encode(data),
    };
    serde_json::to_string(&sealed).map_err(|e| Error::Other(e.to_string()))
}

/// Read a file, asking for its password when it has one.
pub fn read(text: &str, password: Option<&str>) -> Result<Bundle> {
    let not_ours = || Error::InvalidInput("this isn't an Orbital export file".into());
    if text.len() > MAX_FILE {
        return Err(Error::InvalidInput("the file is too large to be an Orbital export".into()));
    }
    let value: serde_json::Value = serde_json::from_str(text).map_err(|_| not_ours())?;
    let kind = value["kind"].as_str().unwrap_or_default();
    let value = if kind == format!("{KIND}-encrypted") {
        let s: Sealed = serde_json::from_value(value).map_err(|_| not_ours())?;
        let Some(password) = password.filter(|p| !p.is_empty()) else {
            return Err(Error::InvalidInput("this file is protected: type its password".into()));
        };
        let (salt, nonce, data) = (
            hex::decode(s.salt).map_err(|_| not_ours())?,
            hex::decode(s.nonce).map_err(|_| not_ours())?,
            hex::decode(s.data).map_err(|_| not_ours())?,
        );
        if nonce.len() != 12 {
            return Err(not_ours());
        }
        let plain = key(password, &salt)?
            .decrypt(Nonce::from_slice(&nonce), data.as_slice())
            .map_err(|_| Error::InvalidInput("that password doesn't open the file".into()))?;
        serde_json::from_slice(&plain).map_err(|_| not_ours())?
    } else if kind == KIND {
        value
    } else {
        return Err(not_ours());
    };
    serde_json::from_value(value).map_err(|_| not_ours())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Bundle {
        Bundle {
            kind: KIND.into(),
            notes: [("p1".to_string(), "restart with make".to_string())].into(),
            ..Default::default()
        }
    }

    #[test]
    fn plain_and_protected_files_read_back() {
        let plain = write(&sample(), None).unwrap();
        assert_eq!(read(&plain, None).unwrap().notes["p1"], "restart with make");
        let sealed = write(&sample(), Some("correct horse")).unwrap();
        assert!(!sealed.contains("restart with make"));
        assert_eq!(read(&sealed, Some("correct horse")).unwrap().notes.len(), 1);
        assert!(read(&sealed, None).is_err());
        assert!(read(&sealed, Some("wrong horse!")).is_err());
        assert!(write(&sample(), Some("short")).is_err());
        assert!(read("{}", None).is_err());
        assert!(read("not json", None).is_err());
    }
}
