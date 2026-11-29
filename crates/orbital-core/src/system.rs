//! System basics: the server's name, its time zone and whether its clock is
//! kept in sync (NTP). Reads come from one fixed script; each change is one
//! fixed command with the checked value quoted, using `hostnamectl` and
//! `timedatectl` where systemd has them and plain files where it doesn't.

use crate::error::{Error, Result};
use crate::shell::quote;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SystemSettings {
    pub hostname: String,
    /// `/etc/hosts` has a line for the name (sudo warns "unable to resolve host" without one).
    pub hosts_has_name: bool,
    pub timezone: Option<String>,
    /// `timedatectl` is there (systemd); without it only the time zone file is changed.
    pub timedatectl: bool,
    /// Time sync is turned on.
    pub ntp: Option<bool>,
    /// The clock is synchronised right now.
    pub synchronized: Option<bool>,
    /// The program keeping time: chrony, systemd-timesyncd, ntpd, …
    pub sync_service: Option<String>,
    /// Server time, Unix seconds, when the script ran.
    pub now: i64,
    /// Server minus this computer, in seconds (filled in by the engine).
    pub skew_secs: Option<i64>,
    pub timezones: Vec<String>,
}

pub const SCRIPT: &str = r#"export LC_ALL=C
echo "@@now $(date +%s)"
echo "@@hostname $(hostname 2>/dev/null || cat /etc/hostname)"
n=$(hostname 2>/dev/null)
if [ -n "$n" ] && grep -Eq "[[:space:]]$n([[:space:]]|\$)" /etc/hosts 2>/dev/null; then echo @@hosts yes; fi
if command -v timedatectl >/dev/null 2>&1 && timedatectl show >/dev/null 2>&1; then
  echo @@timedatectl
  timedatectl show -p Timezone -p NTP -p NTPSynchronized 2>/dev/null
else
  tz=$(cat /etc/timezone 2>/dev/null || readlink /etc/localtime 2>/dev/null | sed 's|.*/zoneinfo/||')
  echo "Timezone=$tz"
fi
for s in chronyd chrony systemd-timesyncd ntpd ntp ntpsec openntpd; do
  if systemctl is-active --quiet "$s" 2>/dev/null; then echo "@@sync $s"; break; fi
done
echo @@zones
if command -v timedatectl >/dev/null 2>&1 && timedatectl list-timezones >/dev/null 2>&1; then timedatectl list-timezones
elif [ -d /usr/share/zoneinfo ]; then cd /usr/share/zoneinfo && find . -type f -name '[A-Z]*' | sed 's|^\./||' | grep -v '^posix/\|^right/' | sort; fi
"#;

pub fn parse(out: &str) -> SystemSettings {
    let mut s = SystemSettings::default();
    let mut zones = false;
    for l in out.lines() {
        let l = l.trim();
        if zones {
            if !l.is_empty() && TIMEZONE.is_match(l) {
                s.timezones.push(l.to_string());
            }
            continue;
        }
        if let Some(v) = l.strip_prefix("@@now ") {
            s.now = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = l.strip_prefix("@@hostname ") {
            s.hostname = v.trim().to_string();
        } else if l == "@@hosts yes" {
            s.hosts_has_name = true;
        } else if l == "@@timedatectl" {
            s.timedatectl = true;
        } else if let Some(v) = l.strip_prefix("Timezone=") {
            s.timezone = Some(v.trim().to_string()).filter(|v| !v.is_empty());
        } else if let Some(v) = l.strip_prefix("NTP=") {
            s.ntp = Some(v == "yes");
        } else if let Some(v) = l.strip_prefix("NTPSynchronized=") {
            s.synchronized = Some(v == "yes");
        } else if let Some(v) = l.strip_prefix("@@sync ") {
            s.sync_service = Some(v.trim().to_string());
        } else if l == "@@zones" {
            zones = true;
        }
    }
    if s.ntp.is_none() && s.sync_service.is_some() {
        s.ntp = Some(true);
    }
    s
}

static LABEL: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$").unwrap());
static TIMEZONE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z][A-Za-z0-9_+\-]{0,30}(/[A-Za-z0-9_+\-]{1,30}){0,2}$").unwrap());

/// A host name: letters, digits and hyphens, dot-separated, at most 253 characters.
pub fn validate_hostname(name: &str) -> Result<String> {
    let n = name.trim().trim_end_matches('.').to_ascii_lowercase();
    if n.is_empty() || n.len() > 253 || !n.split('.').all(|p| LABEL.is_match(p)) {
        return Err(Error::InvalidInput(
            "a server name has letters, digits and hyphens (e.g. web-1 or web-1.example.com), no spaces".into(),
        ));
    }
    Ok(n)
}

pub fn validate_timezone(tz: &str) -> Result<&str> {
    let tz = tz.trim();
    if TIMEZONE.is_match(tz) && !tz.contains("..") {
        Ok(tz)
    } else {
        Err(Error::InvalidInput(format!(
            "{tz:?} isn't a time zone name like Europe/Berlin or UTC"
        )))
    }
}

/// Set the name now and at boot, and keep `/etc/hosts` resolving it.
pub fn hostname_command(name: &str) -> Result<String> {
    let n = validate_hostname(name)?;
    let q = quote(&n);
    Ok(format!(
        "set -e; if command -v hostnamectl >/dev/null 2>&1 && hostnamectl set-hostname {q} 2>/dev/null; then :; \
         else printf '%s\\n' {q} > /etc/hostname; hostname {q}; fi; {}; hostname",
        hosts_command(&n, "/etc/hosts")
    ))
}

/// The `127.0.1.1` line of a hosts file (Debian's convention) names the
/// server: changed when there is one, added when there isn't. `name` is
/// already checked (letters, digits, dots and hyphens only).
fn hosts_command(name: &str, hosts: &str) -> String {
    let short = name.split('.').next().unwrap_or(name);
    let names = if short == name {
        name.to_string()
    } else {
        format!("{name} {short}")
    };
    let h = quote(hosts);
    format!(
        "t=$(mktemp); if grep -q '^127\\.0\\.1\\.1[[:space:]]' {h}; then \
           sed 's/^127\\.0\\.1\\.1[[:space:]].*/127.0.1.1 {names}/' {h} > \"$t\" && cat \"$t\" > {h}; \
         else printf '127.0.1.1 %s\\n' {n} >> {h}; fi; rm -f \"$t\"",
        n = quote(&names)
    )
}

pub fn timezone_command(tz: &str) -> Result<String> {
    let q = quote(validate_timezone(tz)?);
    Ok(format!(
        "[ -f /usr/share/zoneinfo/{q} ] || {{ echo 'this server has no time zone called '{q} >&2; exit 3; }}; \
         if command -v timedatectl >/dev/null 2>&1 && timedatectl set-timezone {q} 2>&1; then :; \
         else ln -sf /usr/share/zoneinfo/{q} /etc/localtime && {{ [ ! -e /etc/timezone ] || printf '%s\\n' {q} > /etc/timezone; }}; fi; date"
    ))
}

pub fn ntp_command(on: bool) -> &'static str {
    if on {
        "timedatectl set-ntp true 2>&1"
    } else {
        "timedatectl set-ntp false 2>&1"
    }
}

/// `timedatectl set-ntp true` fails when no time-sync program is installed.
pub fn ntp_hint(out: &str) -> Option<&'static str> {
    let o = out.to_lowercase();
    (o.contains("ntp not supported") || o.contains("not supported") || o.contains("no such file"))
        .then_some("no time-sync program is installed: add chrony from the \"+\" menu (You may try), then turn this on")
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUT: &str = "@@now 1795000000\n@@hostname web-1\n@@hosts yes\n@@timedatectl\nTimezone=Europe/Berlin\nNTP=yes\nNTPSynchronized=no\n@@sync chrony\n@@zones\nAfrica/Abidjan\nAmerica/Argentina/Buenos_Aires\nEurope/Berlin\nUTC\n";

    #[test]
    fn reads_the_settings() {
        let s = parse(OUT);
        assert_eq!(
            (s.hostname.as_str(), s.timezone.as_deref(), s.now),
            ("web-1", Some("Europe/Berlin"), 1795000000)
        );
        assert!(s.hosts_has_name && s.timedatectl);
        assert_eq!(
            (s.ntp, s.synchronized, s.sync_service.as_deref()),
            (Some(true), Some(false), Some("chrony"))
        );
        assert_eq!(s.timezones.len(), 4);
        let old = parse("@@now 5\n@@hostname box\nTimezone=Asia/Tashkent\n@@zones\n");
        assert_eq!((old.timedatectl, old.ntp, old.hosts_has_name), (false, None, false));
        assert_eq!(old.timezone.as_deref(), Some("Asia/Tashkent"));
    }

    #[test]
    fn names_and_zones_are_checked() {
        assert_eq!(validate_hostname(" Web-1.Example.com. ").unwrap(), "web-1.example.com");
        for bad in ["", "-web", "web_1", "a b", "web;id", "$(id)", &"a".repeat(64)] {
            assert!(validate_hostname(bad).is_err(), "{bad}");
        }
        assert!(validate_timezone("America/Argentina/Buenos_Aires").is_ok());
        assert!(validate_timezone("Etc/GMT+5").is_ok());
        for bad in ["", "../etc/passwd", "Europe/../x", "a b", "Europe/Berlin;id", "/UTC"] {
            assert!(validate_timezone(bad).is_err(), "{bad}");
        }
        assert!(hostname_command("web-2.example.com")
            .unwrap()
            .contains("set-hostname web-2.example.com"));
        assert!(timezone_command("Asia/Tashkent").unwrap().contains("set-timezone Asia/Tashkent"));
        assert!(ntp_hint("Failed to set ntp: NTP not supported").is_some());
        assert!(ntp_hint("").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn scripts_are_valid_sh() {
        for s in [
            SCRIPT.to_string(),
            hostname_command("web-2.example.com").unwrap(),
            timezone_command("UTC").unwrap(),
            ntp_command(true).to_string(),
        ] {
            let o = std::process::Command::new("sh").arg("-n").arg("-c").arg(&s).output().unwrap();
            assert!(o.status.success(), "{s}");
        }
    }

    /// The hosts-file edit, run for real on a copy.
    #[cfg(unix)]
    #[test]
    fn hosts_line_is_changed_or_added() {
        let dir = std::env::temp_dir().join(format!("orbital-hosts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let hosts = dir.join("hosts");
        // Rewritten in place (not replaced), so a bind-mounted /etc/hosts works too.
        let cmd = hosts_command("web-2.example.com", hosts.to_str().unwrap());
        for (before, want) in [
            ("127.0.0.1\tlocalhost\n127.0.1.1\told\n", "127.0.1.1 web-2.example.com web-2\n"),
            ("127.0.0.1\tlocalhost\n", "127.0.1.1 web-2.example.com web-2\n"),
        ] {
            std::fs::write(&hosts, before).unwrap();
            let o = std::process::Command::new("sh").arg("-c").arg(&cmd).output().unwrap();
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
            let after = std::fs::read_to_string(&hosts).unwrap();
            assert!(after.contains(want), "{after:?}");
            assert!(after.starts_with("127.0.0.1\tlocalhost\n") && !after.contains("old"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
