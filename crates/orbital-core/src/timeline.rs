//! Incident timeline: what happened on a server in the last hours, from the
//! server's own records (journal, package logs, /etc). One read-only script;
//! the hour count is the only value put into it. Orbital's own changes and the
//! metrics come from the local database and are merged in the UI.

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerEvent {
    /// Unix seconds.
    pub t: i64,
    /// boot, failed, service, oom, package, signin or file.
    pub kind: &'static str,
    /// Looks like trouble (not just a change).
    pub bad: bool,
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerEvents {
    /// Newest first.
    pub events: Vec<ServerEvent>,
    /// The journal couldn't be read (needs administrator rights), so much is missing.
    pub partial: bool,
}

pub const MAX_HOURS: u32 = 24 * 7;
const MAX_EVENTS: usize = 600;

pub fn script(hours: u32) -> String {
    let h = hours.clamp(1, MAX_HOURS);
    format!(
        r#"export LC_ALL=C
since=$(( $(date +%s) - {h} * 3600 ))
echo "@@now $(date +%s) $(date +%z)"
echo "@@boot $(( $(date +%s) - $(cut -d. -f1 /proc/uptime) ))"
echo "@@journal"
if command -v journalctl >/dev/null 2>&1 && journalctl -n 1 _PID=1 -q >/dev/null 2>&1; then
  journalctl --since "@$since" -o short-unix --no-pager -q _PID=1 2>/dev/null | grep -E ': (Started|Stopped|Failed to start|Reloaded) |Failed with result|entered failed state' | tail -n 400
  echo "@@kernel"
  journalctl --since "@$since" -o short-unix --no-pager -q -k 2>/dev/null | grep -E 'Out of memory: Killed|I/O error|EXT4-fs error|segfault at' | tail -n 60
  echo "@@signins"
  journalctl --since "@$since" -o short-unix --no-pager -q -t sshd -t sshd-session 2>/dev/null | grep -E ': Accepted ' | tail -n 60
else
  echo "@@partial"
fi
echo "@@dpkg"
[ -r /var/log/dpkg.log ] && grep -E ' (install|upgrade|remove|purge) ' /var/log/dpkg.log | tail -n 200
echo "@@dnf"
[ -r /var/log/dnf.rpm.log ] && grep -E ' SUBDEBUG (Installed|Upgrade|Upgraded|Erase|Removed): | SUBDEBUG (Installed|Upgrade): ' /var/log/dnf.rpm.log | tail -n 200
echo "@@files"
find /etc -xdev -type f -newermt "@$since" -printf '%T@ %p\n' 2>/dev/null | grep -vE '/etc/(mtab|ld\.so\.cache|adjtime|\.pwd\.lock|resolv\.conf)$|\.orbital-' | head -n 150
true"#
    )
}

/// Units that start and stop all the time and would bury the rest.
fn routine(unit: &str) -> bool {
    const NOISE: [&str; 12] = [
        "systemd-",
        "user@",
        "user-runtime-dir@",
        "session-",
        "apt-daily",
        "man-db",
        "logrotate",
        "fstrim",
        "dpkg-db-backup",
        "e2scrub",
        "motd-news",
        "sysstat",
    ];
    NOISE.iter().any(|n| unit.starts_with(n))
}

/// Days since 1970-01-01 of a civil date (Howard Hinnant's method).
pub(crate) fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// `2026-12-14 10:00:01` (also with `T`) in the server's zone, `offset` seconds east of UTC.
pub(crate) fn local_time(date: &str, time: &str, offset: i64) -> Option<i64> {
    let mut d = date.splitn(3, '-').map(|x| x.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let mut c = time.get(..8)?.splitn(3, ':').map(|x| x.parse::<i64>().ok());
    let (h, min, s) = (c.next()??, c.next()??, c.next()??);
    if !(1970..=9999).contains(&y)
        || !(1..=12).contains(&m)
        || !(1..=31).contains(&day)
        || !(0..48).contains(&h)
        || !(0..60).contains(&min)
        || !(0..61).contains(&s)
    {
        return None;
    }
    Some(days(y, m, day) * 86400 + h * 3600 + min * 60 + s - offset)
}

/// `+0530` → seconds east of UTC.
pub(crate) fn zone(z: &str) -> i64 {
    let sign = if z.starts_with('-') { -1 } else { 1 };
    let n: i64 = z.trim_start_matches(['+', '-']).parse().unwrap_or(0);
    let n = n.clamp(0, 2400);
    sign * ((n / 100) * 3600 + (n % 100) * 60)
}

/// `1765700000.123 host unit[1]: message` → (time, message).
pub(crate) fn journal_line(line: &str) -> Option<(i64, &str)> {
    let (t, rest) = line.split_once(' ')?;
    let t = t.split('.').next()?.parse().ok()?;
    let msg = rest.split_once(": ")?.1;
    Some((t, msg))
}

fn event(t: i64, kind: &'static str, bad: bool, title: impl Into<String>, detail: impl Into<String>) -> ServerEvent {
    ServerEvent {
        t,
        kind,
        bad,
        title: title.into().chars().take(160).collect(),
        detail: detail.into().chars().take(300).collect(),
    }
}

fn unit_event(t: i64, msg: &str) -> Option<ServerEvent> {
    // "nginx.service: Failed with result 'exit-code'."
    if let Some((unit, why)) = msg.split_once(": Failed with result ") {
        return Some(event(
            t,
            "failed",
            true,
            format!("{unit} failed"),
            why.trim_end_matches('.').trim_matches('\''),
        ));
    }
    for (start, verb, bad) in [
        ("Failed to start ", "failed to start", true),
        ("Started ", "started", false),
        ("Stopped ", "stopped", false),
        ("Reloaded ", "reloaded", false),
    ] {
        let Some(rest) = msg.strip_prefix(start) else { continue };
        // "nginx.service - A high performance web server." (systemd 246+) or just the description.
        let rest = rest.trim_end_matches('.').trim_end_matches("...");
        let (unit, about) = rest.split_once(" - ").unwrap_or((rest, ""));
        let not_a_service = [".scope", ".slice", ".mount", ".socket", ".target", ".timer"]
            .iter()
            .any(|x| unit.ends_with(x));
        if !bad && (routine(unit) || not_a_service || unit.starts_with("Session ")) {
            return None;
        }
        return Some(event(
            t,
            if bad { "failed" } else { "service" },
            bad,
            format!("{unit} {verb}"),
            about,
        ));
    }
    None
}

pub fn parse(out: &str, hours: u32) -> ServerEvents {
    let (mut now, mut offset, mut boot, mut partial) = (0i64, 0i64, 0i64, false);
    let mut section = "";
    let mut events = Vec::new();
    for line in out.lines() {
        if let Some(rest) = line.strip_prefix("@@now ") {
            let mut p = rest.split(' ');
            now = p.next().and_then(|x| x.parse().ok()).unwrap_or(0);
            offset = zone(p.next().unwrap_or(""));
            continue;
        }
        if let Some(rest) = line.strip_prefix("@@boot ") {
            boot = rest.trim().parse().unwrap_or(0);
            continue;
        }
        if line == "@@partial" {
            partial = true;
            continue;
        }
        if let Some(s) = line.strip_prefix("@@") {
            section = s;
            continue;
        }
        match section {
            "journal" => events.extend(journal_line(line).and_then(|(t, m)| unit_event(t, m))),
            "kernel" => {
                if let Some((t, m)) = journal_line(line) {
                    if m.contains("Out of memory: Killed") {
                        let who = m
                            .split_once('(')
                            .and_then(|(_, r)| r.split_once(')'))
                            .map_or("a program", |(n, _)| n);
                        events.push(event(t, "oom", true, format!("Out of memory: {who} was killed"), m));
                    } else {
                        events.push(event(t, "failed", true, "The kernel reported an error", m));
                    }
                }
            }
            "signins" => {
                if let Some((t, m)) = journal_line(line) {
                    // "Accepted publickey for deploy from 203.0.113.9 port 50022 ssh2: …"
                    let w: Vec<&str> = m.split_whitespace().collect();
                    if let (Some(how), Some(who), Some(from)) = (w.get(1), w.get(3), w.get(5)) {
                        events.push(event(
                            t,
                            "signin",
                            false,
                            format!("{who} signed in from {from}"),
                            format!("with {how}"),
                        ));
                    }
                }
            }
            "dpkg" => {
                // "2026-12-14 10:00:01 upgrade nginx:amd64 1.24-1 1.24-2"
                let w: Vec<&str> = line.split_whitespace().collect();
                if w.len() >= 6 {
                    if let Some(t) = local_time(w[0], w[1], offset) {
                        let name = w[3].split(':').next().unwrap_or(w[3]);
                        let detail = match w[2] {
                            "upgrade" => format!("{} → {}", w[4], w[5]),
                            "install" => w[5].to_string(),
                            _ => w[4].to_string(),
                        };
                        let did = match w[2] {
                            "upgrade" => "updated",
                            "install" => "installed",
                            _ => "removed",
                        };
                        events.push(event(t, "package", false, format!("{name} {did}"), detail));
                    }
                }
            }
            "dnf" => {
                // "2026-12-14T10:00:01+0000 SUBDEBUG Upgrade: nginx-1.24.x86_64"
                let w: Vec<&str> = line.split_whitespace().collect();
                if w.len() >= 4 && w[0].len() >= 19 {
                    let own = zone(w[0].get(19..).unwrap_or(""));
                    if let Some(t) = w[0]
                        .get(..10)
                        .zip(w[0].get(11..))
                        .and_then(|(date, time)| local_time(date, time, own))
                    {
                        let did = match w[2].trim_end_matches(':') {
                            "Upgrade" => "updated",
                            "Installed" => "installed",
                            "Upgraded" => continue, // the old version of an update
                            _ => "removed",
                        };
                        events.push(event(t, "package", false, format!("{} {did}", w[3]), ""));
                    }
                }
            }
            "files" => {
                if let Some((t, path)) = line.split_once(' ') {
                    if let Some(t) = t.split('.').next().and_then(|x| x.parse().ok()) {
                        events.push(event(t, "file", false, format!("{path} changed"), path));
                    }
                }
            }
            _ => {}
        }
    }
    let since = now.saturating_sub(i64::from(hours.clamp(1, MAX_HOURS)) * 3600);
    if boot > since && boot > 0 {
        events.push(event(boot, "boot", true, "The server started (it was restarted)", ""));
    }
    events.retain(|e| e.t >= since);
    events.sort_by(|a, b| b.t.cmp(&a.t).then(a.title.cmp(&b.title)));
    events.truncate(MAX_EVENTS);
    ServerEvents { events, partial }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_source_into_one_list() {
        // 2026-12-14 12:00:00 UTC, on a server two hours ahead.
        let now = days(2026, 12, 14) * 86400 + 12 * 3600;
        let t = now - 600;
        let out = format!(
            "@@now {now} +0200\n@@boot {}\n@@journal\n{t}.1 web systemd[1]: nginx.service: Failed with result 'exit-code'.\n{t}.2 web systemd[1]: Started cron.service - Regular background program processing daemon.\n{t}.3 web systemd[1]: Started session-4.scope - Session 4 of User x.\n{t}.4 web systemd[1]: Started logrotate.service - Rotate log files.\n@@kernel\n{t}.5 web kernel: Out of memory: Killed process 912 (mysqld) total-vm:1kB\n@@signins\n{t}.6 web sshd[9]: Accepted publickey for deploy from 203.0.113.9 port 50022 ssh2: ED25519\n@@dpkg\n2026-12-14 13:00:00 upgrade nginx:amd64 1.24-1 1.24-2\n2026-12-10 13:00:00 upgrade old:amd64 1 2\n@@dnf\n2026-12-14T11:00:00+0000 SUBDEBUG Installed: htop-3.x86_64\n@@files\n{t}.0 /etc/nginx/nginx.conf\n",
            now - 30 * 86400
        );
        let r = parse(&out, 24);
        let titles: Vec<&str> = r.events.iter().map(|e| e.title.as_str()).collect();
        assert!(!r.partial);
        for want in [
            "nginx.service failed",
            "cron.service started",
            "Out of memory: mysqld was killed",
            "deploy signed in from 203.0.113.9",
            "nginx updated",
            "htop-3.x86_64 installed",
            "/etc/nginx/nginx.conf changed",
        ] {
            assert!(titles.contains(&want), "{want}: {titles:?}");
        }
        assert_eq!(r.events.len(), 7, "{titles:?}");
        // 13:00 two hours ahead is 11:00 UTC.
        assert_eq!(r.events.iter().find(|e| e.title == "nginx updated").unwrap().t, now - 3600);
    }

    #[test]
    fn says_when_the_journal_is_closed_and_limits_hours() {
        let r = parse("@@now 1000000 +0000\n@@boot 999000\n@@journal\n@@partial\n", 1);
        assert!(r.partial);
        assert_eq!(r.events[0].kind, "boot");
        assert!(script(9999).contains("168 * 3600"));
        assert!(script(0).contains("1 * 3600"));
    }
}
