//! Everyone's keys (SSH keys tab): every account's `~/.ssh/authorized_keys`,
//! with weak and shared keys marked. A key is removed with the account's own
//! rights, so a link planted in its home can't reach other files.

use crate::error::{Error, Result};
use crate::shell::quote;
use crate::sshkeys;
use base64::Engine as _;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserKey {
    pub user: String,
    /// The line exactly as it is in the file (used to remove it).
    pub line: String,
    pub algorithm: String,
    pub comment: String,
    pub fingerprint: Option<String>,
    /// `command="…"`, `from="…"`, … before the key.
    pub options: Option<String>,
    /// Why the key is weak, if it is.
    pub weak: Option<String>,
    /// The other accounts the same key can sign in to.
    pub also: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyAudit {
    pub keys: Vec<UserKey>,
    /// Every account's file could be read (needs root).
    pub complete: bool,
}

/// Each account's authorized_keys (links skipped).
pub const SCRIPT: &str = r#"export LC_ALL=C
(getent passwd 2>/dev/null || cat /etc/passwd) | while IFS=: read -r n _ _ _ _ home _; do
  f="$home/.ssh/authorized_keys"
  if [ -f "$f" ] && [ ! -L "$f" ] && [ -r "$f" ]; then
    echo "@@user $n"
    head -c 40000 "$f"
    echo
  fi
done
true"#;

/// Length of an RSA key's modulus, from its base64 blob.
fn rsa_bits(b64: &str) -> Option<usize> {
    let blob = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    let mut rest = blob.as_slice();
    let mut field = || {
        let len = u32::from_be_bytes(rest.get(..4)?.try_into().ok()?) as usize;
        let value = rest.get(4..4 + len)?;
        rest = &rest[4 + len..];
        Some(value)
    };
    let (_type, _e, n) = (field()?, field()?, field()?);
    let n = &n[n.iter().take_while(|b| **b == 0).count()..];
    Some(n.len() * 8 - n.first().map_or(0, |b| b.leading_zeros() as usize))
}

fn weakness(algorithm: &str, b64: &str) -> Option<String> {
    match algorithm {
        "ssh-dss" => Some("DSA keys are no longer considered safe".into()),
        "ssh-rsa" => rsa_bits(b64).filter(|bits| *bits < 2048).map(|bits| format!("only {bits} bits")),
        _ => None,
    }
}

pub fn parse(out: &str) -> Vec<UserKey> {
    let mut keys = Vec::new();
    let mut user = String::new();
    for line in out.lines() {
        if let Some(u) = line.strip_prefix("@@user ") {
            user = u.trim().to_string();
            continue;
        }
        let Some((options, algorithm, b64, comment)) = sshkeys::split_line(line) else {
            continue;
        };
        keys.push(UserKey {
            user: user.clone(),
            line: line.to_string(),
            fingerprint: sshkeys::fingerprint(&algorithm, &b64),
            weak: weakness(&algorithm, &b64),
            algorithm,
            comment,
            options,
            also: Vec::new(),
        });
    }
    let owners: Vec<(Option<String>, String)> = keys.iter().map(|k| (k.fingerprint.clone(), k.user.clone())).collect();
    for k in &mut keys {
        if k.fingerprint.is_some() {
            k.also = owners
                .iter()
                .filter(|(f, u)| *f == k.fingerprint && *u != k.user)
                .map(|(_, u)| u.clone())
                .collect();
            k.also.sort();
            k.also.dedup();
        }
    }
    keys
}

/// Removes the line read from stdin from `user`'s authorized_keys, running as
/// that user. Exit 4 when the line isn't there any more.
pub fn remove_script(user: &str) -> Result<String> {
    let user = crate::users::validate_user(user)?;
    let inner = r#"set -e
f="$HOME/.ssh/authorized_keys"
[ -f "$f" ] && [ ! -L "$f" ] || { echo "no authorized_keys file" >&2; exit 4; }
IFS= read -r line
grep -qxF -- "$line" "$f" || { echo "that key is no longer in the file: reload" >&2; exit 4; }
kept=$(grep -vxF -- "$line" "$f" || true)
if [ -n "$kept" ]; then printf '%s\n' "$kept" > "$f"; else : > "$f"; fi"#;
    let u = quote(user);
    Ok(format!(
        "h=$(getent passwd {u} | cut -d: -f6); [ -n \"$h\" ] || {{ echo 'no such user' >&2; exit 4; }}\nif [ \"$(id -un)\" = {u} ]; then HOME=\"$h\" sh -c {inner}; else runuser -u {u} -- env HOME=\"$h\" sh -c {inner}; fi",
        inner = quote(inner)
    ))
}

/// The line to send on stdin: exactly one line.
pub fn line_input(line: &str) -> Result<Vec<u8>> {
    if line.is_empty() || line.contains(['\n', '\r', '\0']) {
        return Err(Error::InvalidInput("that isn't one line of authorized_keys".into()));
    }
    Ok(format!("{line}\n").into_bytes())
}

impl crate::ssh::SshSession {
    pub async fn key_audit(&self) -> Result<KeyAudit> {
        let (o, root) = self.exec_inspect(SCRIPT).await?;
        Ok(KeyAudit {
            keys: parse(&o.stdout),
            complete: root,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rsa(bits: usize) -> String {
        let field = |v: &[u8]| [&(v.len() as u32).to_be_bytes()[..], v].concat();
        let mut n = vec![0u8, 0x80];
        n.resize(bits / 8 + 1, 7);
        let blob = [field(b"ssh-rsa"), field(&[1, 0, 1]), field(&n)].concat();
        base64::engine::general_purpose::STANDARD.encode(blob)
    }

    #[test]
    fn marks_weak_and_shared_keys() {
        let ed = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ";
        let out = format!(
            "@@user root\n{ed} alex\n# note\nssh-rsa {} old\n@@user deploy\nno-pty {ed} alex\nssh-rsa {} fine\n",
            rsa(1024),
            rsa(3072)
        );
        let keys = parse(&out);
        assert_eq!(keys.len(), 4);
        assert_eq!(keys[0].also, ["deploy"]);
        assert_eq!(keys[2].also, ["root"]);
        assert_eq!(keys[2].options.as_deref(), Some("no-pty"));
        assert_eq!(keys[1].weak.as_deref(), Some("only 1024 bits"));
        assert!(keys[3].weak.is_none() && keys[0].weak.is_none());
    }

    #[test]
    fn removes_exactly_one_checked_line() {
        assert!(remove_script("a b").is_err());
        assert!(line_input("a\nb").is_err() && line_input("").is_err());
        // The script itself, under sh with a stand-in for the account's home.
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".ssh")).unwrap();
        let file = dir.path().join(".ssh/authorized_keys");
        std::fs::write(&file, "keep one\n-ssh gone *\nkeep two\n").unwrap();
        let script = remove_script("anna").unwrap();
        let start = script.find("sh -c ").unwrap() + 6;
        let inner = &script[start..script[start..].find("; else runuser").unwrap() + start];
        let run = |line: &str| {
            use std::io::Write;
            let mut c = std::process::Command::new("sh")
                .args(["-c", &format!("sh -c {inner}")])
                .env("HOME", dir.path())
                .stdin(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap();
            c.stdin.take().unwrap().write_all(&line_input(line).unwrap()).unwrap();
            c.wait().unwrap().success()
        };
        assert!(run("-ssh gone *"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "keep one\nkeep two\n");
        assert!(!run("-ssh gone *"), "already gone");
    }
}
