//! System basics: the server's name, its time zone and whether its clock is
//! kept in sync (NTP). Reads come from one fixed script; each change is one
//! fixed command with the checked value quoted, using `hostnamectl` and
//! `timedatectl` where systemd has them and plain files where it doesn't.

use crate::error::{Error, Result};
use crate::shell::quote;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};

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
    /// A restart or shutdown already scheduled (`shutdown -r +N`).
    pub scheduled: Option<Scheduled>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Scheduled {
    /// Unix seconds.
    pub at: i64,
    /// `reboot`, `poweroff`, …
    pub mode: String,
}

/// When to restart: in so many minutes, or at a time of day (server time).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum RebootWhen {
    InMinutes { minutes: u32 },
    At { time: String },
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
echo @@sched
cat /run/systemd/shutdown/scheduled 2>/dev/null
echo @@zones
if command -v timedatectl >/dev/null 2>&1 && timedatectl list-timezones >/dev/null 2>&1; then timedatectl list-timezones
elif [ -d /usr/share/zoneinfo ]; then cd /usr/share/zoneinfo && find . -type f -name '[A-Z]*' | sed 's|^\./||' | grep -v '^posix/\|^right/' | sort; fi
"#;

pub fn parse(out: &str) -> SystemSettings {
    let mut s = SystemSettings::default();
    let mut zones = false;
    let mut sched = false;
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
        } else if l == "@@sched" {
            sched = true;
        } else if let (true, Some(v)) = (sched, l.strip_prefix("USEC=")) {
            let at = v.trim().parse::<i64>().unwrap_or(0) / 1_000_000;
            s.scheduled = Some(Scheduled {
                at,
                ..s.scheduled.take().unwrap_or_default()
            });
        } else if let (true, Some(v)) = (sched, l.strip_prefix("MODE=")) {
            s.scheduled = Some(Scheduled {
                mode: v.trim().to_string(),
                ..s.scheduled.take().unwrap_or_default()
            });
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

/// `shutdown -r` at the time asked, with an optional line for logged-in
/// users (checked: one short line, quoted).
pub fn reboot_command(when: &RebootWhen, message: &str) -> Result<String> {
    let at = match when {
        RebootWhen::InMinutes { minutes } if (1..=10_080).contains(minutes) => format!("+{minutes}"),
        RebootWhen::InMinutes { .. } => return Err(Error::InvalidInput("restart in 1 minute to 7 days (10080 minutes)".into())),
        RebootWhen::At { time } => {
            let ok = time.len() == 5
                && time.as_bytes()[2] == b':'
                && time[..2].parse::<u8>().is_ok_and(|h| h < 24)
                && time[3..].parse::<u8>().is_ok_and(|m| m < 60);
            if !ok {
                return Err(Error::InvalidInput("give the time as HH:MM, e.g. 03:30".into()));
            }
            time.clone()
        }
    };
    let msg = message.trim();
    if msg.chars().count() > 200 || msg.chars().any(|c| c.is_control()) {
        return Err(Error::InvalidInput("the message is one short line".into()));
    }
    let msg = if msg.is_empty() {
        String::new()
    } else {
        format!(" {}", quote(msg))
    };
    Ok(format!("shutdown -r {at}{msg} 2>&1"))
}

/// `shutdown` schedules through systemd-logind; without it (containers,
/// minimal images) it can't.
pub fn shutdown_hint(out: &str) -> Option<&'static str> {
    (out.contains("login1") || out.contains("logind"))
        .then_some("this server's login manager (systemd-logind) isn't running, so a restart can't be scheduled here (common in containers); restart it now from the Updates tab instead")
}

pub const CANCEL_REBOOT: &str = "shutdown -c 'The restart was cancelled.' 2>&1";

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

// ---------- /etc/hosts ----------

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostEntry {
    /// The line as it is in the file (used to remove it).
    pub line: String,
    pub address: String,
    pub names: Vec<String>,
    /// Needed by the server itself: localhost, IPv6 basics and its own name.
    pub fixed: bool,
}

/// The name on the first line, then the file.
pub const HOSTS_READ: &str = "hostname 2>/dev/null || cat /etc/hostname; cat /etc/hosts";

pub fn parse_hosts(out: &str) -> Vec<HostEntry> {
    let mut lines = out.lines();
    let own = lines.next().unwrap_or_default().trim().to_ascii_lowercase();
    let short = own.split('.').next().unwrap_or_default().to_string();
    lines
        .filter_map(|line| {
            let mut words = line.split('#').next()?.split_whitespace();
            let address = words.next()?.to_string();
            let names: Vec<String> = words.map(String::from).collect();
            if names.is_empty() {
                return None;
            }
            let fixed = names.iter().any(|n| {
                let n = n.to_ascii_lowercase();
                n == "localhost" || n.starts_with("ip6-") || n == own || n == short
            });
            Some(HostEntry {
                line: line.to_string(),
                address,
                names,
                fixed,
            })
        })
        .collect()
}

/// The new line for an address and its names, checked.
pub fn hosts_line(address: &str, names: &str) -> Result<String> {
    let address: std::net::IpAddr = address
        .trim()
        .parse()
        .map_err(|_| Error::InvalidInput(format!("{:?} isn't an IP address", address.trim())))?;
    let names: Vec<String> = names.split_whitespace().map(validate_hostname).collect::<Result<_>>()?;
    if names.is_empty() || names.len() > 10 {
        return Err(Error::InvalidInput("give one to ten names".into()));
    }
    Ok(format!("{address} {}", names.join(" ")))
}

/// Appends the line read from stdin. `cat >>` keeps a bind-mounted file working.
pub const HOSTS_ADD: &str = r#"set -e
IFS= read -r line
[ -z "$(tail -c 1 /etc/hosts)" ] || echo >> /etc/hosts
printf '%s\n' "$line" >> /etc/hosts"#;

/// Removes the line read from stdin; exit 4 when it isn't there any more.
pub const HOSTS_REMOVE: &str = r#"set -e
IFS= read -r line
grep -qxF -- "$line" /etc/hosts || { echo "that line is no longer in /etc/hosts: reload"; exit 4; }
t=$(mktemp)
grep -vxF -- "$line" /etc/hosts > "$t" || true
cat "$t" > /etc/hosts
rm -f "$t""#;

// ---------- boot time ----------

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootUnit {
    pub unit: String,
    /// As systemd writes it, e.g. `1min 2.5s`.
    pub time: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootTime {
    /// "Startup finished in …"; `None` without systemd.
    pub summary: Option<String>,
    pub slowest: Vec<BootUnit>,
}

pub const BOOT_SCRIPT: &str = "export LC_ALL=C; systemd-analyze time 2>/dev/null | head -1; echo @@blame; systemd-analyze blame --no-pager 2>/dev/null | head -n 10; true";

pub fn parse_boot(out: &str) -> BootTime {
    let (head, blame) = out.split_once("@@blame").unwrap_or((out, ""));
    BootTime {
        summary: head
            .lines()
            .find_map(|l| l.trim().strip_prefix("Startup finished in "))
            .map(|l| l.trim().to_string()),
        slowest: blame
            .lines()
            .filter_map(|l| {
                let (time, unit) = l.trim().rsplit_once(' ')?;
                Some(BootUnit {
                    unit: unit.to_string(),
                    time: time.trim().to_string(),
                })
            })
            .collect(),
    }
}

#[cfg(test)]
mod hosts_tests {
    use super::*;

    #[test]
    fn reads_hosts_and_checks_new_lines() {
        let h = parse_hosts("web-1.example.com\n127.0.0.1 localhost\n127.0.1.1 web-1.example.com web-1\n# 1.2.3.4 off\n203.0.113.7\tdb db.internal # primary\n::1 ip6-localhost ip6-loopback\n");
        assert_eq!(h.iter().map(|e| e.fixed).collect::<Vec<_>>(), [true, true, false, true]);
        assert_eq!(h[2].names, ["db", "db.internal"]);
        assert_eq!(hosts_line(" 203.0.113.7 ", "DB db.internal").unwrap(), "203.0.113.7 db db.internal");
        for (a, n) in [("db", "x"), ("203.0.113.7", ""), ("203.0.113.7", "a;b")] {
            assert!(hosts_line(a, n).is_err(), "{a} {n}");
        }
    }

    #[test]
    fn reads_boot_time() {
        let b = parse_boot(
            "Startup finished in 3.1s (kernel) + 40s (userspace) = 43s\n@@blame\n1min 2.5s cloud-init.service\n   812ms nginx.service\n",
        );
        assert!(b.summary.unwrap().starts_with("3.1s"));
        assert_eq!(b.slowest[0].time, "1min 2.5s");
        assert_eq!(b.slowest[1].unit, "nginx.service");
        assert_eq!(parse_boot("@@blame\n"), BootTime::default());
    }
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
    fn scheduled_restarts() {
        let s = parse("@@now 5\n@@hostname x\n@@sched\nUSEC=1795003600000000\nWARN_WALL=1\nMODE=reboot\n@@zones\nUTC\n");
        assert_eq!(
            s.scheduled,
            Some(Scheduled {
                at: 1795003600,
                mode: "reboot".into()
            })
        );
        assert_eq!(s.timezones, ["UTC"]);
        assert!(parse("@@now 5\n@@sched\n@@zones\n").scheduled.is_none());
        assert_eq!(
            reboot_command(&RebootWhen::InMinutes { minutes: 30 }, "Kernel update, back in 2 minutes").unwrap(),
            "shutdown -r +30 'Kernel update, back in 2 minutes' 2>&1"
        );
        assert_eq!(
            reboot_command(&RebootWhen::At { time: "03:30".into() }, "").unwrap(),
            "shutdown -r 03:30 2>&1"
        );
        for (w, m) in [
            (RebootWhen::InMinutes { minutes: 0 }, ""),
            (RebootWhen::InMinutes { minutes: 20_000 }, ""),
            (RebootWhen::At { time: "24:00".into() }, ""),
            (RebootWhen::At { time: "3:30".into() }, ""),
            (RebootWhen::At { time: "now; id".into() }, ""),
            (RebootWhen::InMinutes { minutes: 5 }, "a\nb"),
        ] {
            assert!(reboot_command(&w, m).is_err(), "{w:?} {m:?}");
        }
        assert!(reboot_command(&RebootWhen::InMinutes { minutes: 5 }, "it's; $(id)")
            .unwrap()
            .ends_with(r#"'it'\''s; $(id)' 2>&1"#));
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
