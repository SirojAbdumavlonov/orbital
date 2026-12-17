//! A public status page for a server's sites: a small script on the server asks each
//! address every minute and writes a static page nginx can serve. It runs as `nobody`
//! from a systemd timer, so it keeps going with Orbital closed.

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};

pub const SCRIPT: &str = include_str!("statuspage/orbital_status.py");
pub const DIR: &str = "/opt/orbital-status";
pub const SITE_DIR: &str = "/var/www/orbital-status";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusCheck {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusSpec {
    pub title: String,
    pub checks: Vec<StatusCheck>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusPage {
    /// `None`: not set up on this server.
    pub spec: Option<StatusSpec>,
    pub folder: String,
}

pub fn validate(spec: &StatusSpec) -> Result<StatusSpec> {
    let bad = |m: String| Err(Error::InvalidInput(m));
    let text = |s: &str| {
        let s = s.trim();
        (!s.is_empty() && s.chars().count() <= 80 && !s.chars().any(char::is_control)).then(|| s.to_string())
    };
    let Some(title) = text(&spec.title) else {
        return bad("give the page a short title".into());
    };
    if spec.checks.is_empty() || spec.checks.len() > 30 {
        return bad("add between 1 and 30 addresses to check".into());
    }
    let mut checks: Vec<StatusCheck> = Vec::new();
    for c in &spec.checks {
        let Some(name) = text(&c.name) else {
            return bad("give every row a short name: it is what visitors see".into());
        };
        let url = c.url.trim().to_string();
        let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
        let host = rest.and_then(|r| r.split(['/', '?', '#']).next()).unwrap_or("");
        if host.is_empty() || url.len() > 500 || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return bad(format!("{url:?} isn't an address starting with https://"));
        }
        if host.contains('@') {
            return bad("an address on a public page's list can't have a user name or password in it".into());
        }
        if checks.iter().any(|x| x.url == url) {
            return bad(format!("{url} is in the list twice"));
        }
        checks.push(StatusCheck { name, url });
    }
    Ok(StatusSpec { title, checks })
}

/// Checked before anything is written. Prints nothing when the server can do it.
pub const PREFLIGHT: &str = r#"command -v python3 >/dev/null 2>&1 || { echo "python3 isn't installed on this server" >&2; exit 3; }
[ -d /run/systemd/system ] || { echo "the status page needs systemd, which this server doesn't run" >&2; exit 3; }"#;

/// Reads the script from stdin and puts it in place with the folders it writes to.
pub const WRITE_SCRIPT: &str = "set -e; mkdir -p /opt/orbital-status /var/lib/orbital-status /var/www/orbital-status; \
cat > /opt/orbital-status/status.py.tmp; chmod 644 /opt/orbital-status/status.py.tmp; mv -f /opt/orbital-status/status.py.tmp /opt/orbital-status/status.py; \
chown nobody /var/lib/orbital-status /var/www/orbital-status; chmod 755 /var/www/orbital-status";

/// Reads the settings from stdin, installs the unit and timer, and writes the page once.
pub const START: &str = r#"set -e
cat > /opt/orbital-status/config.json.tmp
chmod 644 /opt/orbital-status/config.json.tmp
mv -f /opt/orbital-status/config.json.tmp /opt/orbital-status/config.json
cat > /etc/systemd/system/orbital-status.service <<'UNIT'
[Unit]
Description=Orbital status page
After=network-online.target

[Service]
Type=oneshot
User=nobody
ExecStart=/usr/bin/env python3 /opt/orbital-status/status.py
NoNewPrivileges=yes
ProtectSystem=full
ProtectHome=yes
UNIT
cat > /etc/systemd/system/orbital-status.timer <<'UNIT'
[Unit]
Description=Orbital status page, every minute

[Timer]
OnBootSec=30
OnUnitActiveSec=60
AccuracySec=5

[Install]
WantedBy=timers.target
UNIT
systemctl daemon-reload
systemctl enable --now orbital-status.timer
systemctl start orbital-status.service"#;

pub const REMOVE: &str = "systemctl disable --now orbital-status.timer 2>/dev/null || true; \
rm -f /etc/systemd/system/orbital-status.timer /etc/systemd/system/orbital-status.service; systemctl daemon-reload; \
rm -rf /opt/orbital-status /var/lib/orbital-status /var/www/orbital-status";

pub const READ: &str = "cat /opt/orbital-status/config.json 2>/dev/null || true";

pub fn parse(out: &str) -> StatusPage {
    StatusPage {
        spec: serde_json::from_str::<StatusSpec>(out.trim()).ok().and_then(|s| validate(&s).ok()),
        folder: SITE_DIR.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(url: &str) -> StatusSpec {
        StatusSpec {
            title: "Status".into(),
            checks: vec![StatusCheck {
                name: "Site".into(),
                url: url.into(),
            }],
        }
    }

    #[test]
    fn only_web_addresses_without_credentials_are_listed() {
        assert!(validate(&spec("https://example.com/health")).is_ok());
        for bad in [
            "ftp://example.com",
            "example.com",
            "file:///etc/passwd",
            "https://u:p@example.com",
            "https://exa mple.com",
            "https://",
        ] {
            assert!(validate(&spec(bad)).is_err(), "{bad}");
        }
        let mut twice = spec("https://example.com");
        twice.checks.push(twice.checks[0].clone());
        assert!(validate(&twice).is_err());
    }

    #[test]
    fn saved_settings_read_back() {
        let s = spec("https://example.com");
        assert_eq!(parse(&serde_json::to_string(&s).unwrap()).spec, Some(s));
        assert_eq!(parse("").spec, None);
    }

    #[test]
    fn scripts_are_valid_sh() {
        for s in [PREFLIGHT, WRITE_SCRIPT, START, REMOVE, READ] {
            assert!(
                std::process::Command::new("sh")
                    .arg("-n")
                    .arg("-c")
                    .arg(s)
                    .status()
                    .unwrap()
                    .success(),
                "{s}"
            );
        }
    }

    #[test]
    fn the_python_selftest_passes() {
        let p = concat!(env!("CARGO_MANIFEST_DIR"), "/src/statuspage/orbital_status.py");
        match std::process::Command::new("python3").arg("-I").arg(p).arg("selftest").output() {
            Ok(o) => assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr)),
            Err(_) => eprintln!("python3 not found, skipped"),
        }
    }
}
