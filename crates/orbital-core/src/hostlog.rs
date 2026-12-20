//! What happened on a server whether or not Orbital did it (Activity → This
//! server): sign-ins and failed attempts, sudo and su, account changes, edits
//! to crontabs and to authorized_keys files. Read from the server's own
//! records (the journal, or auth.log / secure) by one fixed read-only script
//! whose only value is the hour count. Services starting and stopping are in
//! the Timeline tool, so they aren't repeated here.
//!
//! sudo commands can carry secrets (`mysql -pSECRET`), so `hide_secrets` runs
//! over every command before it leaves this module.

use crate::timeline::{journal_line, local_time, zone};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_HOURS: u32 = 24 * 14;
const MAX_EVENTS: usize = 800;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostEvent {
    /// Unix seconds.
    pub t: i64,
    /// signin, failed, sudo, su, account, cron or keys.
    pub kind: &'static str,
    /// Looks like trouble (not just a change).
    pub bad: bool,
    /// Who did it, or whom it is about.
    pub user: String,
    pub address: String,
    pub title: String,
    pub detail: String,
    /// `SHA256:…` of the key a sign-in used.
    pub key: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostLog {
    /// Newest first.
    pub events: Vec<HostEvent>,
    /// "journal", "auth.log" or "" when nothing could be read.
    pub source: String,
    /// The records couldn't be read (needs administrator rights), so much is missing.
    pub partial: bool,
}

const PATTERN: &str = "Accepted |Failed |Invalid user|COMMAND=|incorrect password|NOT in sudoers|authentication failure|new user|delete user|password changed|to group|from group|FAILED SU|\\(to [^)]*\\) |\\) REPLACE \\(|\\) DELETE \\(";

pub fn script(hours: u32) -> String {
    let h = hours.clamp(1, MAX_HOURS);
    format!(
        r#"export LC_ALL=C
since=$(( $(date +%s) - {h} * 3600 ))
echo "@@now $(date +%s) $(date +%z)"
pat='{PATTERN}'
if command -v journalctl >/dev/null 2>&1 && journalctl -n 1 _PID=1 -q >/dev/null 2>&1; then
  echo "@@journal"
  journalctl --since "@$since" -o short-unix --no-pager -q _COMM=sshd _COMM=sshd-session _COMM=sudo _COMM=su _COMM=useradd _COMM=userdel _COMM=usermod _COMM=gpasswd _COMM=passwd _COMM=chpasswd _COMM=crontab 2>/dev/null | grep -E "$pat" | tail -n 30000
else
  found=
  for f in /var/log/auth.log /var/log/secure; do
    if [ -r "$f" ]; then echo "@@authlog"; grep -E "$pat" "$f" | tail -n 30000; found=1; break; fi
  done
  [ -z "$found" ] && echo "@@partial"
fi
echo "@@keys"
find /root /home -maxdepth 4 \( -name authorized_keys -o -name authorized_keys2 \) -newermt "@$since" -printf '%T@ %p\n' 2>/dev/null | head -n 50
true"#
    )
}

static SECRETS: Lazy<Vec<(Regex, &'static str)>> = Lazy::new(|| {
    let r = |p: &str, to: &'static str| (Regex::new(p).unwrap(), to);
    vec![
        r(
            r"(?i)(--?[\w-]*(?:password|passwd|token|secret|api-?key)[\w-]*)(=|\s+)\S+",
            "$1$2***",
        ),
        r(r"(?i)(\b[\w-]*(?:password|passwd|token|secret|api_?key)[\w-]*)=\S+", "$1=***"),
        r"(://[^/\s:@]+:)[^@\s]+@".parse::<Regex>().map(|x| (x, "${1}***@")).unwrap(),
        r(r"(?i)\b(Bearer|Basic)\s+\S+", "$1 ***"),
        r(r"(\s-p)\S+", "$1***"),
    ]
});

/// A command with what looks like a password, token or key hidden. Pure; tested.
pub fn hide_secrets(cmd: &str) -> String {
    let mut s = cmd.to_string();
    for (re, to) in SECRETS.iter() {
        s = re.replace_all(&s, *to).into_owned();
    }
    s.chars().filter(|c| !c.is_control()).take(240).collect()
}

fn word_after<'a>(line: &'a str, marker: &str) -> Option<&'a str> {
    let i = line.find(marker)? + marker.len();
    line[i..].split_whitespace().next()
}

fn looks_like_address(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_hexdigit() || c == '.' || c == ':') && (s.contains('.') || s.contains(':'))
}

fn month(m: &str) -> Option<i64> {
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
        .iter()
        .position(|x| *x == m)
        .map(|i| i as i64 + 1)
}

fn year_of(t: i64) -> i64 {
    // Inverse of `days`: the civil year of a day count (Hinnant's method).
    let z = t.div_euclid(86400) + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    yoe + era * 400 + if m <= 2 { 1 } else { 0 }
}

/// One auth.log line → (time, message). Classic syslog (`Dec 19 20:55:01 host sshd[1]: …`) or ISO.
fn authlog_line(line: &str, now: i64, offset: i64) -> Option<(i64, &str)> {
    let msg = line.split_once(": ")?.1;
    let f: Vec<&str> = line.split_whitespace().collect();
    let t = if f.first()?.starts_with(|c: char| c.is_ascii_digit()) {
        let tok = f[0];
        let (date, time) = (tok.get(..10)?, tok.get(11..19)?);
        let tz = tok
            .len()
            .checked_sub(6)
            .and_then(|i| tok.get(i..))
            .filter(|z| z.len() == 6 && (z.starts_with('+') || z.starts_with('-')) && z.as_bytes()[3] == b':');
        let off = tz.map(|z| zone(&z.replace(':', ""))).unwrap_or(offset);
        local_time(date, time, off)?
    } else {
        let (m, d, time) = (month(f.first()?)?, f.get(1)?.parse::<i64>().ok()?, f.get(2)?);
        let mut y = year_of(now + offset);
        let mut t = local_time(&format!("{y}-{m}-{d}"), time, offset)?;
        if t > now + 86400 {
            y -= 1;
            t = local_time(&format!("{y}-{m}-{d}"), time, offset)?;
        }
        t
    };
    Some((t, msg))
}

fn ev(t: i64, kind: &'static str, bad: bool, user: &str, address: &str, title: String, detail: String) -> HostEvent {
    HostEvent {
        t,
        kind,
        bad,
        user: user.chars().take(64).collect(),
        address: address.chars().take(64).collect(),
        title: title.chars().take(200).collect(),
        detail: detail.chars().take(300).collect(),
        key: None,
    }
}

const PRIVILEGED_GROUPS: [&str; 5] = ["sudo", "wheel", "admin", "root", "docker"];

fn quoted(msg: &str, after: &str) -> Option<String> {
    let i = msg.find(after)? + after.len();
    let rest = &msg[i..];
    let rest = rest.strip_prefix('\'')?;
    Some(rest.split('\'').next()?.to_string())
}

#[derive(Default)]
struct Failures {
    failed: u32,
    invalid: u32,
    last: i64,
    users: BTreeSet<String>,
}

/// One message from an account or privilege tool, when it tells of something that matters.
fn classify(t: i64, msg: &str, out: &mut Vec<HostEvent>, fails: &mut BTreeMap<String, Failures>) {
    // ---- sshd ----
    if let Some(rest) = msg.strip_prefix("Accepted ") {
        let method = rest.split_whitespace().next().unwrap_or("").to_string();
        let user = word_after(rest, " for ").unwrap_or("").to_string();
        let addr = word_after(rest, " from ")
            .filter(|a| looks_like_address(a))
            .unwrap_or("")
            .to_string();
        let key = rest
            .split_whitespace()
            .find(|w| w.starts_with("SHA256:") || w.starts_with("MD5:"))
            .map(String::from);
        let how = match method.as_str() {
            "publickey" => "a key".to_string(),
            "password" => "a password".to_string(),
            m => m.to_string(),
        };
        let mut e = ev(
            t,
            "signin",
            user == "root" && method == "password",
            &user,
            &addr,
            format!("{user} signed in with {how}"),
            format!("from {addr}"),
        );
        e.key = key;
        out.push(e);
        return;
    }
    if msg.starts_with("Failed ") || msg.starts_with("Invalid user ") {
        let addr = word_after(msg, " from ").filter(|a| looks_like_address(a));
        let Some(addr) = addr else { return };
        let user = word_after(msg, "invalid user ")
            .or_else(|| word_after(msg, "Invalid user "))
            .or_else(|| word_after(msg, " for "))
            .unwrap_or("?");
        let f = fails.entry(addr.to_string()).or_default();
        if msg.starts_with("Failed ") {
            f.failed += 1;
        } else {
            f.invalid += 1;
        }
        f.last = f.last.max(t);
        f.users.insert(user.chars().take(32).collect());
        return;
    }
    // ---- sudo ----
    if let Some((who, rest)) = msg.split_once(" : ") {
        let who = who.trim();
        if rest.contains("COMMAND=") && !who.contains(' ') {
            let command = hide_secrets(rest.split("COMMAND=").nth(1).unwrap_or("").trim());
            let target = rest
                .split("USER=")
                .nth(1)
                .and_then(|s| s.split_whitespace().next())
                .map(|s| s.trim_end_matches(';'))
                .unwrap_or("root");
            let tty = rest
                .split("TTY=")
                .nth(1)
                .and_then(|s| s.split_whitespace().next())
                .unwrap_or("")
                .trim_end_matches(';');
            let pwd = rest.split("PWD=").nth(1).and_then(|s| s.split(" ; ").next()).unwrap_or("").trim();
            // `sudo -n true`: Orbital's own check whether sudo works; when it needs a
            // password it is a failed probe, not something anybody ran.
            if rest.contains("a password is required") && command.ends_with("/true") {
                return;
            }
            let bad = rest.contains("incorrect password") || rest.contains("NOT in sudoers");
            let title = if rest.contains("a password is required") {
                format!("{who} tried sudo (it needed a password): {command}")
            } else if rest.contains("NOT in sudoers") {
                format!("{who} tried sudo: {command}")
            } else if rest.contains("incorrect password") {
                format!("{who}: wrong sudo password: {command}")
            } else {
                format!("{who} ran as {target}: {command}")
            };
            out.push(ev(t, "sudo", bad, who, "", title, format!("{tty} in {pwd}").trim().to_string()));
            return;
        }
    }
    if msg.contains("pam_unix(sudo:auth): authentication failure") {
        let user = word_after(msg, "user=").unwrap_or("?");
        out.push(ev(t, "sudo", true, user, "", format!("{user}: sudo sign-in failed"), String::new()));
        return;
    }
    // ---- su ----
    if let Some(i) = msg.find("(to ") {
        if msg.starts_with("(to ") || msg.starts_with("FAILED SU") {
            let target = msg[i + 4..].split(')').next().unwrap_or("");
            let who = msg.split(") ").nth(1).and_then(|s| s.split_whitespace().next()).unwrap_or("?");
            let failed = msg.starts_with("FAILED SU");
            out.push(ev(
                t,
                "su",
                failed,
                who,
                "",
                if failed {
                    format!("{who}: su to {target} failed")
                } else {
                    format!("{who} switched to {target} with su")
                },
                String::new(),
            ));
            return;
        }
    }
    // ---- accounts ----
    if let Some(rest) = msg.strip_prefix("new user: name=") {
        let name = rest.split(',').next().unwrap_or("");
        out.push(ev(t, "account", false, name, "", format!("User {name} added"), rest.to_string()));
    } else if let Some(name) = quoted(msg, "delete user ") {
        out.push(ev(t, "account", false, &name, "", format!("User {name} deleted"), String::new()));
    } else if let Some(i) = msg.find("password changed for ") {
        let name = msg[i + 21..].split_whitespace().next().unwrap_or("");
        out.push(ev(
            t,
            "account",
            false,
            name,
            "",
            format!("Password changed for {name}"),
            String::new(),
        ));
    } else if msg.contains(" to group ") || msg.contains(" to shadow group ") {
        let name = quoted(msg, "add ").unwrap_or_default();
        let group = msg.rsplit("group ").next().unwrap_or("").trim().trim_matches('\'').to_string();
        if !name.is_empty() && PRIVILEGED_GROUPS.contains(&group.as_str()) {
            out.push(ev(
                t,
                "account",
                true,
                &name,
                "",
                format!("{name} added to the {group} group"),
                "gives administrator rights".into(),
            ));
        }
    } else if msg.contains(" from group ") || msg.contains(" from shadow group ") {
        let name = quoted(msg, "removed ").or_else(|| quoted(msg, "delete ")).unwrap_or_default();
        let group = msg.rsplit("group ").next().unwrap_or("").trim().trim_matches('\'').to_string();
        if !name.is_empty() {
            out.push(ev(
                t,
                "account",
                false,
                &name,
                "",
                format!("{name} removed from the {group} group"),
                String::new(),
            ));
        }
    } else if msg.contains(") REPLACE (") || msg.contains(") DELETE (") {
        let user = msg.strip_prefix('(').and_then(|s| s.split(')').next()).unwrap_or("?");
        let what = if msg.contains(") DELETE (") { "deleted" } else { "changed" };
        out.push(ev(t, "cron", false, user, "", format!("Crontab of {user} {what}"), String::new()));
    }
}

/// `1765700000.5 /home/alice/.ssh/authorized_keys` → the user and the file.
fn key_file(line: &str) -> Option<(i64, String, String)> {
    let (t, path) = line.split_once(' ')?;
    let t: i64 = t.split('.').next()?.parse().ok()?;
    if !path.starts_with('/') || path.chars().any(|c| c.is_control()) {
        return None;
    }
    let user = if path.starts_with("/root/") {
        "root".to_string()
    } else {
        path.strip_prefix("/home/")?.split('/').next()?.to_string()
    };
    Some((t, user, path.to_string()))
}

pub fn parse(out: &str) -> HostLog {
    let (mut now, mut offset) = (0i64, 0i64);
    let mut section = "";
    let mut log = HostLog::default();
    let mut events = Vec::new();
    let mut fails: BTreeMap<String, Failures> = BTreeMap::new();
    for line in out.lines() {
        if let Some(s) = line.strip_prefix("@@") {
            let mut w = s.split_whitespace();
            match w.next() {
                Some("now") => {
                    now = w.next().and_then(|x| x.parse().ok()).unwrap_or(0);
                    offset = zone(w.next().unwrap_or("+0000"));
                }
                Some("journal") => {
                    section = "journal";
                    log.source = "journal".into();
                }
                Some("authlog") => {
                    section = "authlog";
                    log.source = "auth.log".into();
                }
                Some("keys") => section = "keys",
                Some("partial") => log.partial = true,
                _ => {}
            }
            continue;
        }
        match section {
            "journal" => {
                if let Some((t, msg)) = journal_line(line) {
                    classify(t, msg, &mut events, &mut fails);
                }
            }
            "authlog" => {
                if let Some((t, msg)) = authlog_line(line, now, offset) {
                    classify(t, msg, &mut events, &mut fails);
                }
            }
            "keys" => {
                if let Some((t, user, path)) = key_file(line) {
                    events.push(ev(
                        t,
                        "keys",
                        false,
                        &user,
                        "",
                        format!("Keys of {user} changed"),
                        format!("{path} was written"),
                    ));
                }
            }
            _ => {}
        }
    }
    // Failed attempts are many and alike: one row per address.
    for (addr, f) in &fails {
        let n = if f.failed > 0 { f.failed } else { f.invalid };
        let mut users: Vec<&String> = f.users.iter().collect();
        let more = users.len().saturating_sub(5);
        users.truncate(5);
        let tried = users.iter().map(|u| u.as_str()).collect::<Vec<_>>().join(", ");
        events.push(ev(
            f.last,
            "failed",
            false,
            "",
            addr,
            format!("{n} failed sign-in{} from {addr}", if n == 1 { "" } else { "s" }),
            format!(
                "tried: {tried}{}",
                if more > 0 { format!(" and {more} more") } else { String::new() }
            ),
        ));
    }
    // A sign-in from an address that was guessing passwords is worth a look.
    for e in events.iter_mut().filter(|e| e.kind == "signin") {
        if let Some(f) = fails.get(&e.address) {
            e.bad = true;
            e.detail = format!(
                "{}; the same address failed {} time{} before or after",
                e.detail,
                f.failed.max(f.invalid),
                if f.failed.max(f.invalid) == 1 { "" } else { "s" }
            );
        }
    }
    events.sort_by_key(|e| std::cmp::Reverse(e.t));
    events.truncate(MAX_EVENTS);
    log.events = events;
    log
}

#[cfg(test)]
mod tests {
    use super::*;

    const JOURNAL: &str = "@@now 1766180000 +0000\n@@journal\n\
1766170000.1 h sshd[10]: Accepted publickey for alice from 203.0.113.5 port 50000 ssh2: ED25519 SHA256:abcDEF123\n\
1766170100.1 h sshd[11]: Accepted password for root from 198.51.100.9 port 50001 ssh2\n\
1766170200.1 h sshd[12]: Failed password for root from 198.51.100.9 port 40000 ssh2\n\
1766170210.1 h sshd[12]: Failed password for invalid user admin from 198.51.100.9 port 40001 ssh2\n\
1766170220.1 h sshd[12]: Invalid user admin from 198.51.100.9 port 40001\n\
1766170300.1 h sudo[20]:    alice : TTY=pts/0 ; PWD=/home/alice ; USER=root ; COMMAND=/usr/bin/mysql -pHUNTER2 -e 'show databases'\n\
1766170400.1 h sudo[21]:      bob : user NOT in sudoers ; TTY=pts/1 ; PWD=/home/bob ; USER=root ; COMMAND=/bin/cat /etc/shadow\n\
1766170500.1 h useradd[30]: new user: name=mallory, UID=1002, GID=1002, home=/home/mallory, shell=/bin/bash\n\
1766170510.1 h usermod[31]: add 'mallory' to group 'sudo'\n\
1766170520.1 h useradd[30]: add 'mallory' to group 'mallory'\n\
1766170600.1 h passwd[40]: pam_unix(passwd:chauthtok): password changed for mallory\n\
1766170700.1 h su[50]: (to root) alice on pts/0\n\
1766170800.1 h crontab[60]: (alice) REPLACE (alice)\n\
@@keys\n1766170900.5 /home/alice/.ssh/authorized_keys\n1766170950.5 /root/.ssh/authorized_keys\n";

    #[test]
    fn reads_signins_sudo_accounts_cron_and_keys() {
        let log = parse(JOURNAL);
        assert_eq!(log.source, "journal");
        assert!(!log.partial);
        let by = |k: &str| log.events.iter().filter(|e| e.kind == k).collect::<Vec<_>>();
        let ins = by("signin");
        assert_eq!(ins.len(), 2);
        let alice = ins.iter().find(|e| e.user == "alice").unwrap();
        assert_eq!(alice.address, "203.0.113.5");
        assert_eq!(alice.key.as_deref(), Some("SHA256:abcDEF123"));
        assert!(!alice.bad);
        // root by password, from an address that guessed passwords: both reasons to look.
        let root = ins.iter().find(|e| e.user == "root").unwrap();
        assert!(root.bad && root.detail.contains("failed 2 times"));
        // The two failure lines and the invalid-user probe are one row.
        let failed = by("failed");
        assert_eq!(failed.len(), 1);
        assert!(
            failed[0].title.starts_with("2 failed sign-ins from 198.51.100.9")
                && failed[0].detail.contains("admin")
                && failed[0].detail.contains("root")
        );
        let sudo = by("sudo");
        assert_eq!(sudo.len(), 2);
        let run = sudo.iter().find(|e| e.user == "alice").unwrap();
        assert!(run.title.contains("-p***") && !run.title.contains("HUNTER2") && !run.bad);
        assert!(sudo.iter().find(|e| e.user == "bob").unwrap().bad);
        // Only the administrator group is news; the user's own group isn't.
        let acc = by("account");
        assert!(acc.iter().any(|e| e.title == "User mallory added"));
        assert!(acc.iter().any(|e| e.bad && e.title.contains("mallory added to the sudo group")));
        assert!(acc.iter().any(|e| e.title == "Password changed for mallory"));
        assert!(!acc.iter().any(|e| e.title.contains("group mallory")));
        assert_eq!(by("su").len(), 1);
        assert_eq!(by("cron")[0].title, "Crontab of alice changed");
        assert_eq!(by("keys").iter().map(|e| e.user.as_str()).collect::<Vec<_>>().len(), 2);
        // Newest first.
        assert!(log.events.windows(2).all(|w| w[0].t >= w[1].t));
    }

    #[test]
    fn reads_auth_log_in_both_time_formats() {
        // 2025-12-19 20:55:01 UTC = 1766177701
        let out = "@@now 1766180000 +0000\n@@authlog\n\
Dec 19 20:55:01 h sshd[1]: Accepted publickey for ci from 203.0.113.77 port 1 ssh2: RSA SHA256:zzz\n\
2025-12-19T20:56:02.123456+00:00 h sudo:       ci : TTY=unknown ; PWD=/srv ; USER=root ; COMMAND=/bin/systemctl restart app\n\
Dec 31 23:59:59 h sshd[2]: Accepted password for old from 203.0.113.78 port 1 ssh2\n";
        let log = parse(out);
        assert_eq!(log.source, "auth.log");
        let ci = log.events.iter().find(|e| e.user == "ci" && e.kind == "signin").unwrap();
        assert_eq!(ci.t, 1766177701);
        let sudo = log.events.iter().find(|e| e.kind == "sudo").unwrap();
        assert_eq!(sudo.t, 1766177762);
        assert!(sudo.title.ends_with("/bin/systemctl restart app"));
        // A date still ahead of the server's clock is last year's.
        let old = log.events.iter().find(|e| e.user == "old").unwrap();
        assert_eq!(old.t, 1735689599); // 2024-12-31 23:59:59 UTC
    }

    /// Taken from Ubuntu 24.04 in the live-test container (addresses and the host name replaced).
    #[test]
    fn reads_what_a_real_ubuntu_journal_prints() {
        let out = "@@now 1797699541 +0000\n@@journal\n\
1797699505.354056 host useradd[341]: new user: name=orbital, UID=1001, GID=1001, home=/home/orbital, shell=/bin/bash, from=none\n\
1797699505.377516 host chpasswd[350]: pam_unix(chpasswd:chauthtok): password changed for orbital\n\
1797699505.616125 host usermod[452]: add 'orbital' to group 'docker'\n\
1797699514.957598 host sshd[632]: Accepted publickey for orbital from 203.0.113.1 port 57066 ssh2: ED25519 SHA256:e45WfprYlMFPYGONCBiuLtGK2sfE68NCXwMfH6bol5o\n\
1797699541.762207 host su[732]: (to orbital) root on none\n\
1797699541.771721 host sudo[734]:  orbital : a password is required ; PWD=/ ; USER=root ; COMMAND=/usr/bin/true\n\
1797699541.771999 host sudo[735]:  orbital : a password is required ; PWD=/ ; USER=root ; COMMAND=/usr/bin/apt update\n\
@@keys\n1797699505.3790180020 /home/orbital/.ssh/authorized_keys\n";
        let log = parse(out);
        let kinds: Vec<&str> = log.events.iter().map(|e| e.kind).collect();
        assert_eq!(kinds.iter().filter(|k| **k == "signin").count(), 1);
        assert_eq!(kinds.iter().filter(|k| **k == "account").count(), 3);
        assert_eq!(kinds.iter().filter(|k| **k == "keys").count(), 1);
        assert_eq!(kinds.iter().filter(|k| **k == "su").count(), 1);
        // The probe is dropped; a real command that needed a password stays, and says so.
        let sudo: Vec<_> = log.events.iter().filter(|e| e.kind == "sudo").collect();
        assert_eq!(sudo.len(), 1);
        assert!(sudo[0].title.contains("needed a password") && sudo[0].title.ends_with("/usr/bin/apt update"));
    }

    #[test]
    fn secrets_in_commands_are_hidden() {
        for (cmd, gone) in [
            ("mysql -pHUNTER2 -e x", "HUNTER2"),
            ("curl -H 'Authorization: Bearer abc123tok' https://x", "abc123tok"),
            ("curl https://bob:s3cret@example.com/x", "s3cret"),
            ("tool --password hunter2 run", "hunter2"),
            ("env DB_PASSWORD=hunter2 ./run", "hunter2"),
            ("deploy --api-key=AKIA123 now", "AKIA123"),
        ] {
            let h = hide_secrets(cmd);
            assert!(!h.contains(gone), "{cmd} -> {h}");
        }
        assert_eq!(hide_secrets("mkdir -p /srv/app"), "mkdir -p /srv/app");
        assert_eq!(hide_secrets("systemctl restart nginx"), "systemctl restart nginx");
        assert_eq!(hide_secrets(&"x".repeat(1000)).len(), 240);
    }

    #[test]
    fn nothing_readable_is_partial_and_the_script_is_valid_sh() {
        let log = parse("@@now 1 +0000\n@@partial\n@@keys\n");
        assert!(log.partial && log.events.is_empty() && log.source.is_empty());
        assert_eq!(parse(""), HostLog::default());
        for h in [1, 24, 100000] {
            let o = std::process::Command::new("sh")
                .arg("-n")
                .arg("-c")
                .arg(script(h))
                .output()
                .unwrap();
            assert!(o.status.success());
        }
        assert!(script(100000).contains(&format!("{} * 3600", MAX_HOURS)));
    }
}
