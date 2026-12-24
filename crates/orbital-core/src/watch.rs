//! Server alerts: a small watcher that runs on the server itself and sends
//! Telegram messages without Orbital (or this computer) being on.
//!
//! The watcher is `watch/orbital_watch.py`: one file, Python's standard
//! library only, started once a minute by a systemd timer (or cron where
//! there's no systemd). It checks disks (and their SMART health), memory,
//! load, failed services, services Orbital knows that are enabled but not
//! running, the firewall, containers (crashed ones too), restarts,
//! certificates, Orbital's scheduled backups and nginx/Apache/HAProxy
//! config tests, reports each problem once (and
//! when it's fixed), and stops sending by itself when Telegram says the bot
//! was blocked, removed or revoked. Files: `/opt/orbital-watch/watch.py`,
//! `/etc/orbital-watch/config.json` (root only, holds the bot token),
//! `/var/lib/orbital-watch/` (state), `/var/log/orbital-watch.log`.
//!
//! The bot token and chat come from a Telegram channel in Settings →
//! Notifications; they reach the server only on stdin. Everything Orbital
//! runs there is fixed text.

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};

pub const WATCH_PY: &str = include_str!("watch/orbital_watch.py");
/// Kept equal to `VERSION` in the script.
pub const VERSION: &str = "1.6.0";
/// Minutes between checks that can be chosen.
pub const INTERVALS: [u32; 5] = [1, 2, 5, 10, 15];

fn default_interval() -> u32 {
    5
}
pub const DEFAULT_API: &str = "https://api.telegram.org";

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchChecks {
    pub disk: bool,
    pub memory: bool,
    pub load: bool,
    pub services: bool,
    pub containers: bool,
    pub restart: bool,
    pub certificates: bool,
    /// Orbital's scheduled backups that failed (watchers from before 1.4.0 lack it: on).
    #[serde(default = "on")]
    pub backups: bool,
    /// nginx, Apache and HAProxy configs that would no longer load.
    #[serde(default = "on")]
    pub configs: bool,
    /// A sign-in from an address never seen before (watchers before 1.5.0 lack it: on).
    #[serde(default = "on")]
    pub logins: bool,
    /// A web server answering many requests with server errors.
    #[serde(default = "on")]
    pub weberrors: bool,
    /// Cron jobs that failed (watchers before 1.6.0 lack it: on).
    #[serde(default = "on")]
    pub cron: bool,
}

fn on() -> bool {
    true
}

impl Default for WatchChecks {
    fn default() -> Self {
        WatchChecks {
            disk: true,
            memory: true,
            load: true,
            services: true,
            containers: true,
            restart: true,
            certificates: true,
            backups: true,
            configs: true,
            logins: true,
            weberrors: true,
            cron: true,
        }
    }
}

/// The same limits as the app's health dot (Settings → Monitoring).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchThresholds {
    pub disk_warn: f64,
    pub disk_bad: f64,
    pub mem_warn: f64,
    pub mem_bad: f64,
    pub load_warn: f64,
    pub load_bad: f64,
}

impl Default for WatchThresholds {
    fn default() -> Self {
        WatchThresholds {
            disk_warn: 85.0,
            disk_bad: 95.0,
            mem_warn: 90.0,
            mem_bad: 95.0,
            load_warn: 1.2,
            load_bad: 2.0,
        }
    }
}

/// What the Server alerts tab sends to install or change the watcher.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchSetup {
    /// A Telegram channel from Settings → Notifications.
    pub channel_id: String,
    #[serde(default)]
    pub checks: WatchChecks,
    #[serde(default)]
    pub thresholds: WatchThresholds,
    /// Minutes between checks: longer means less work for the server.
    #[serde(default = "default_interval")]
    pub interval: u32,
}

pub fn validate(s: &WatchSetup) -> Result<()> {
    if !INTERVALS.contains(&s.interval) {
        return Err(Error::InvalidInput("check every 1, 2, 5, 10 or 15 minutes".into()));
    }
    validate_thresholds(&s.thresholds)?;
    let c = &s.checks;
    if ![
        c.disk,
        c.memory,
        c.load,
        c.services,
        c.containers,
        c.restart,
        c.certificates,
        c.backups,
        c.configs,
        c.logins,
        c.weberrors,
        c.cron,
    ]
    .iter()
    .any(|x| *x)
    {
        return Err(Error::InvalidInput("turn on at least one check".into()));
    }
    Ok(())
}

pub fn validate_thresholds(t: &WatchThresholds) -> Result<()> {
    let pct = |v: f64| (50.0..=100.0).contains(&v);
    if !pct(t.disk_warn) || !pct(t.disk_bad) || t.disk_warn > t.disk_bad {
        return Err(Error::InvalidInput(
            "disk limits are percentages from 50 to 100, the first no higher than the second".into(),
        ));
    }
    if !pct(t.mem_warn) || !pct(t.mem_bad) || t.mem_warn > t.mem_bad {
        return Err(Error::InvalidInput(
            "memory limits are percentages from 50 to 100, the first no higher than the second".into(),
        ));
    }
    if !(0.5..=50.0).contains(&t.load_warn) || !(0.5..=50.0).contains(&t.load_bad) || t.load_warn > t.load_bad {
        return Err(Error::InvalidInput(
            "load limits are per core, from 0.5 to 50, the first no higher than the second".into(),
        ));
    }
    Ok(())
}

/// New limits for an installed watcher: a small change to its settings, with
/// no reinstall and without the bot token.
pub fn limits_command(t: &WatchThresholds) -> Result<String> {
    validate_thresholds(t)?;
    Ok(format!(
        "python3 /opt/orbital-watch/watch.py set limits {} {} {} {} {} {}",
        t.disk_warn, t.disk_bad, t.mem_warn, t.mem_bad, t.load_warn, t.load_bad
    ))
}

/// A name for messages: the profile's, without anything that could break a line.
pub fn server_name(name: &str) -> String {
    let n: String = name
        .chars()
        .filter(|c| !c.is_control())
        .take(60)
        .collect::<String>()
        .trim()
        .to_string();
    if n.is_empty() {
        "your server".into()
    } else {
        n
    }
}

/// The config file: root-only on the server, sent on stdin.
pub fn config_json(
    setup: &WatchSetup,
    token: &str,
    chat_id: &str,
    channel_name: &str,
    server: &str,
    api_base: &str,
    keep: &Kept,
) -> Result<String> {
    validate(setup)?;
    crate::notify::check_bot_token(token)?;
    let t = &setup.thresholds;
    Ok(serde_json::json!({
        "token": token.trim(),
        "chat_id": chat_id.trim(),
        "channel": channel_name,
        "channel_id": setup.channel_id,
        "server": server_name(server),
        "api_base": api_base.trim_end_matches('/'),
        "checks": setup.checks,
        "interval": setup.interval,
        "ignore": keep.ignore,
        "daily": keep.daily,
        "thresholds": {
            "diskWarn": t.disk_warn, "diskBad": t.disk_bad,
            "memWarn": t.mem_warn, "memBad": t.mem_bad,
            "loadWarn": t.load_warn, "loadBad": t.load_bad,
        },
    })
    .to_string())
}

/// Settings changed on the server itself (ignored problems, the daily
/// summary's time), carried over when the settings are saved again.
#[derive(Debug, Clone, Default)]
pub struct Kept {
    pub ignore: Vec<String>,
    pub daily: Option<String>,
}

/// A problem's key, as the watcher names them (`disk:/var`, `service:nginx.service`, `memory`).
pub fn check_key(key: &str) -> Result<&str> {
    let k = key.trim();
    let (kind, rest) = k.split_once(':').unwrap_or((k, ""));
    let kinds = [
        "disk",
        "inode",
        "memory",
        "load",
        "service",
        "stopped",
        "firewall",
        "container",
        "cert",
        "backup",
        "config",
        "smart",
        "weberrors",
        "cron",
    ];
    let ok =
        kinds.contains(&kind) && rest.chars().count() <= 200 && !rest.chars().any(char::is_control) && (k.contains(':') != rest.is_empty());
    if ok {
        Ok(k)
    } else {
        Err(Error::InvalidInput(format!("{k:?} isn't a problem the watcher reports")))
    }
}

/// Ignore a problem (no more messages about it) or watch it again.
pub fn ignore_command(key: &str, ignore: bool) -> Result<String> {
    Ok(format!(
        "python3 /opt/orbital-watch/watch.py ignore {} {}",
        if ignore { "add" } else { "remove" },
        crate::shell::quote(check_key(key)?)
    ))
}

/// A daily summary at `time` ("HH:MM", server time), or none.
pub fn daily_command(time: Option<&str>) -> Result<String> {
    let value = match time.map(str::trim).filter(|t| !t.is_empty()) {
        None => "off".to_string(),
        Some(t) => {
            let ok = t.len() == 5
                && t.as_bytes()[2] == b':'
                && t[..2].parse::<u8>().is_ok_and(|h| h < 24)
                && t[3..].parse::<u8>().is_ok_and(|m| m < 60);
            if !ok {
                return Err(Error::InvalidInput("give the time as HH:MM, like 09:00".into()));
            }
            t.to_string()
        }
    };
    Ok(format!("python3 /opt/orbital-watch/watch.py set daily {value}"))
}

/// Python 3.6+ (installed when missing) and the folders. Exit 3: no way to
/// install Python; 4: too old; 5: nothing can start it every minute.
pub const PREPARE_SCRIPT: &str = r#"set -e
# /etc/cron.d can exist without a cron daemon (e2fsprogs puts a file there).
if [ ! -d /run/systemd/system ] && { [ ! -d /etc/cron.d ] || ! { command -v cron || command -v crond; } >/dev/null 2>&1; }; then
  echo "This server has neither systemd nor cron, so nothing can run the checks every minute. Install cron (apt install cron) and try again."; exit 5
fi
if ! command -v python3 >/dev/null 2>&1; then
  if command -v apt-get >/dev/null 2>&1; then
    DEBIAN_FRONTEND=noninteractive apt-get update -qq
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq python3-minimal || DEBIAN_FRONTEND=noninteractive apt-get install -y -qq python3
  elif command -v dnf >/dev/null 2>&1; then dnf -y -q install python3
  elif command -v yum >/dev/null 2>&1; then yum -y -q install python3
  elif command -v apk >/dev/null 2>&1; then apk add -q python3
  else echo "This server has no python3 and no apt, dnf, yum or apk to install it."; exit 3; fi
fi
python3 -c 'import sys; sys.exit(0 if sys.version_info >= (3, 6) else 4)' || { echo "Python 3.6 or newer is needed."; exit 4; }
mkdir -p /opt/orbital-watch /etc/orbital-watch /var/lib/orbital-watch
chmod 755 /opt/orbital-watch
chmod 700 /etc/orbital-watch /var/lib/orbital-watch
"#;

/// Writes the watcher from stdin.
pub const WRITE_SCRIPT: &str = "cat > /opt/orbital-watch/watch.py.new && chmod 755 /opt/orbital-watch/watch.py.new && mv /opt/orbital-watch/watch.py.new /opt/orbital-watch/watch.py";

/// Writes the config (with the token) from stdin, readable by root only.
pub const WRITE_CONFIG: &str = "umask 077 && cat > /etc/orbital-watch/config.json.new && chmod 600 /etc/orbital-watch/config.json.new && mv /etc/orbital-watch/config.json.new /etc/orbital-watch/config.json";

/// Starts it every `mins` minutes: a systemd timer (small limits, low priority), or
/// a cron line where there's no systemd. Then one run now, to learn what's
/// normal (nothing is reported on a first run unless it's a failed service).
const SCHEDULE: &str = r#"set -e
rm -f /etc/orbital-watch/cron.off
if [ -d /run/systemd/system ]; then
  cat > /etc/systemd/system/orbital-watch.service <<'UNIT'
[Unit]
Description=Orbital server alerts (one check)
After=network-online.target
Wants=network-online.target

[Service]
Type=oneshot
ExecStart=/usr/bin/env python3 /opt/orbital-watch/watch.py run
User=root
Nice=10
IOSchedulingClass=idle
TimeoutStartSec=55
MemoryMax=128M
NoNewPrivileges=yes
PrivateTmp=yes
UNIT
  cat > /etc/systemd/system/orbital-watch.timer <<'UNIT'
[Unit]
Description=Orbital server alerts

[Timer]
OnBootSec=60
OnUnitActiveSec=@SECS@
AccuracySec=15

[Install]
WantedBy=timers.target
UNIT
  systemctl daemon-reload
  systemctl enable --now orbital-watch.timer >/dev/null 2>&1
  systemctl restart orbital-watch.timer
  rm -f /etc/cron.d/orbital-watch
else
  printf 'PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin\n@CRON@ * * * * root python3 /opt/orbital-watch/watch.py run >/dev/null 2>&1\n' > /etc/cron.d/orbital-watch
  chmod 644 /etc/cron.d/orbital-watch
fi
python3 /opt/orbital-watch/watch.py run || true
echo scheduled
"#;

/// The schedule script for a validated interval.
pub fn schedule_script(mins: u32) -> String {
    let mins = if INTERVALS.contains(&mins) { mins } else { default_interval() };
    let cron = if mins == 1 { "*".to_string() } else { format!("*/{mins}") };
    SCHEDULE.replace("@SECS@", &(mins * 60).to_string()).replace("@CRON@", &cron)
}

/// Sends a test message from the server; JSON `{"ok": true}` or `{"error", "kind"}`.
pub const TEST_COMMAND: &str = "python3 /opt/orbital-watch/watch.py test";

/// Pause: no checks, no messages (the config stays).
pub const PAUSE: &str = r#"if [ -d /run/systemd/system ] && [ -f /etc/systemd/system/orbital-watch.timer ]; then
  systemctl disable --now orbital-watch.timer >/dev/null 2>&1
elif [ -f /etc/cron.d/orbital-watch ]; then
  mv /etc/cron.d/orbital-watch /etc/orbital-watch/cron.off
fi
echo paused
"#;

pub const RESUME: &str = r#"if [ -d /run/systemd/system ] && [ -f /etc/systemd/system/orbital-watch.timer ]; then
  systemctl enable --now orbital-watch.timer >/dev/null 2>&1
elif [ -f /etc/orbital-watch/cron.off ]; then
  mv /etc/orbital-watch/cron.off /etc/cron.d/orbital-watch
fi
echo resumed
"#;

/// Removes everything, the token included.
pub const REMOVE: &str = r#"if [ -d /run/systemd/system ]; then
  systemctl disable --now orbital-watch.timer >/dev/null 2>&1 || true
  systemctl stop orbital-watch.service >/dev/null 2>&1 || true
  rm -f /etc/systemd/system/orbital-watch.timer /etc/systemd/system/orbital-watch.service
  systemctl daemon-reload || true
  systemctl reset-failed orbital-watch.service >/dev/null 2>&1 || true
fi
if grep -q '^# Orbital: also log the jobs that failed' /etc/default/cron 2>/dev/null; then
  sed -i '/^# Orbital: also log the jobs that failed/,+1d' /etc/default/cron
  systemctl restart cron.service || true
fi
rm -f /etc/cron.d/orbital-watch
rm -rf /opt/orbital-watch /etc/orbital-watch /var/lib/orbital-watch /run/orbital-watch /var/log/orbital-watch.log
echo removed
"#;

pub const STATUS_SCRIPT: &str = r#"if [ -f /opt/orbital-watch/watch.py ]; then
  echo "@@installed"
  if [ -f /etc/systemd/system/orbital-watch.timer ]; then
    echo "@@scheduler systemd"
    echo "@@active $(systemctl is-active orbital-watch.timer 2>/dev/null)"
    echo "@@result $(systemctl show -p Result --value orbital-watch.service 2>/dev/null)"
  elif [ -f /etc/cron.d/orbital-watch ]; then
    echo "@@scheduler cron"
    echo "@@active active"
  elif [ -f /etc/orbital-watch/cron.off ]; then
    echo "@@scheduler cron"
    echo "@@active inactive"
  else
    echo "@@scheduler none"
  fi
  python3 /opt/orbital-watch/watch.py status 2>&1 | head -c 200000 | sed 's/^/@@json /'
  tail -n 40 /var/log/orbital-watch.log 2>/dev/null | sed 's/^/@@log /'
fi
true
"#;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Delivery {
    /// "ok", "retrying" or "stopped".
    pub state: String,
    /// Why: blocked, deactivated, removed, not_started, forbidden, token, chat (stopped);
    /// rate, timeout, dns, tls, network, server (retrying).
    pub reason: Option<String>,
    /// In plain words.
    pub words: Option<String>,
    /// Unix seconds.
    pub since: Option<f64>,
    pub next_try: Option<f64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WatchProblem {
    pub key: String,
    pub level: String,
    pub text: String,
    /// Already sent to Telegram (else it hasn't lasted long enough yet).
    pub alerted: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchStatus {
    pub installed: bool,
    /// "systemd", "cron" or "none".
    pub scheduler: Option<String>,
    /// The timer or cron line is on (false = paused).
    pub active: bool,
    /// The last run of the service ended badly (systemd's Result).
    pub last_result: Option<String>,
    pub version: Option<String>,
    pub latest_version: String,
    pub update_available: bool,
    pub server: Option<String>,
    pub channel: Option<String>,
    /// The Telegram channel (Settings → Notifications) it was set up with.
    pub channel_id: Option<String>,
    /// The Telegram chat it messages (watchers before 1.5.1 don't say).
    pub chat_id: Option<String>,
    pub checks: Option<WatchChecks>,
    pub thresholds: Option<WatchThresholds>,
    /// Minutes between checks.
    pub interval: u32,
    /// Problems the owner chose to ignore.
    pub ignore: Vec<String>,
    /// Time of the daily summary ("HH:MM", server time).
    pub daily: Option<String>,
    pub config_error: Option<String>,
    /// Whether the server's cron records failed jobs: `on`, `off` (it can) or
    /// `none` (watchers before 1.6.0 don't say).
    pub cron_log: Option<String>,
    pub delivery: Delivery,
    /// Messages waiting to be sent.
    pub outbox: u32,
    pub held: u32,
    pub dropped: u32,
    /// Unix seconds, by the server's clock (`now` is the same clock).
    pub last_run: Option<f64>,
    pub last_sent: Option<f64>,
    pub now: Option<f64>,
    /// Checks that couldn't run, with why.
    pub check_errors: Vec<(String, String)>,
    pub problems: Vec<WatchProblem>,
    /// The last lines of its log (JSON, no token).
    pub recent: Vec<String>,
    /// The status call itself failed (e.g. no python3 any more).
    pub broken: Option<String>,
}

pub fn parse_status(out: &str) -> WatchStatus {
    let mut st = WatchStatus {
        latest_version: VERSION.into(),
        ..Default::default()
    };
    let mut raw_json = Vec::new();
    for line in out.lines() {
        if line == "@@installed" {
            st.installed = true;
        } else if let Some(v) = line.strip_prefix("@@scheduler ") {
            st.scheduler = Some(v.trim().to_string());
        } else if let Some(v) = line.strip_prefix("@@active ") {
            st.active = v.trim() == "active";
        } else if let Some(v) = line.strip_prefix("@@result ") {
            let v = v.trim();
            if !v.is_empty() && v != "success" {
                st.last_result = Some(v.to_string());
            }
        } else if let Some(j) = line.strip_prefix("@@json ") {
            raw_json.push(j);
        } else if let Some(l) = line.strip_prefix("@@log ") {
            st.recent.push(l.to_string());
        }
    }
    match raw_json.first().and_then(|j| serde_json::from_str::<serde_json::Value>(j).ok()) {
        Some(v) => {
            let s = |k: &str| v.get(k).and_then(|x| x.as_str()).map(String::from);
            let n = |k: &str| v.get(k).and_then(|x| x.as_f64());
            st.version = s("version");
            st.interval = n("interval").map_or(1, |x| x as u32);
            st.server = s("server");
            st.channel = s("channel");
            st.channel_id = s("channelId");
            st.chat_id = s("chatId").filter(|c| !c.is_empty());
            st.config_error = s("configError");
            st.daily = s("daily");
            st.cron_log = s("cronLog");
            st.ignore = v
                .get("ignore")
                .and_then(|x| x.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                .unwrap_or_default();
            st.checks = v.get("checks").and_then(|c| serde_json::from_value(c.clone()).ok());
            st.thresholds = v.get("thresholds").and_then(|c| serde_json::from_value(c.clone()).ok());
            st.delivery = v
                .get("delivery")
                .and_then(|d| {
                    Some(Delivery {
                        state: d.get("state")?.as_str()?.to_string(),
                        reason: d.get("reason").and_then(|x| x.as_str()).map(String::from),
                        words: d.get("words").and_then(|x| x.as_str()).map(String::from),
                        since: d.get("since").and_then(|x| x.as_f64()),
                        next_try: d.get("next_try").and_then(|x| x.as_f64()),
                    })
                })
                .unwrap_or_else(|| Delivery {
                    state: "ok".into(),
                    ..Default::default()
                });
            st.outbox = n("outbox").unwrap_or(0.0) as u32;
            st.held = n("held").unwrap_or(0.0) as u32;
            st.dropped = n("dropped").unwrap_or(0.0) as u32;
            st.last_run = n("lastRun");
            st.last_sent = n("lastSent");
            st.now = n("now");
            if let Some(m) = v.get("checkErrors").and_then(|x| x.as_object()) {
                st.check_errors = m
                    .iter()
                    .map(|(k, e)| (k.clone(), e.as_str().unwrap_or_default().to_string()))
                    .collect();
            }
            if let Some(a) = v.get("problems").and_then(|x| x.as_array()) {
                st.problems = a
                    .iter()
                    .filter_map(|p| {
                        Some(WatchProblem {
                            key: p.get("key")?.as_str()?.to_string(),
                            level: p.get("level").and_then(|x| x.as_str()).unwrap_or("bad").to_string(),
                            text: p.get("text").and_then(|x| x.as_str()).unwrap_or_default().to_string(),
                            alerted: p.get("alerted").and_then(|x| x.as_bool()).unwrap_or(false),
                        })
                    })
                    .collect();
            }
        }
        None if st.installed => {
            let said = raw_json.join("\n");
            st.broken = Some(if said.contains("python3: not found") || said.contains("No such file") {
                "python3 is missing on the server, so the checks can't run: click Update to install it again".into()
            } else {
                format!(
                    "the watcher couldn't report its state: {}",
                    said.lines().last().unwrap_or("no answer").chars().take(300).collect::<String>()
                )
            });
        }
        None => {}
    }
    st.update_available = st.installed && version_older(st.version.as_deref(), VERSION);
    st
}

/// Whether a script a server runs is older than this Orbital's. A newer one
/// (installed by a newer Orbital on another computer) is never replaced; one
/// that doesn't say its version is older than any that does.
pub fn version_older(found: Option<&str>, ours: &str) -> bool {
    let parts = |v: &str| v.split('.').map(|p| p.parse::<u64>().ok()).collect::<Option<Vec<_>>>();
    match (found.and_then(parts), parts(ours)) {
        (Some(a), Some(b)) => a < b,
        _ => true,
    }
}

/// Changes what's watched and how, in the config already on the server: the
/// bot token and the chat stay where they are and never leave it. For saving
/// the settings from a computer that doesn't have this bot.
pub const MERGE_CONFIG: &str = r#"umask 077 && python3 -c '
import json, os, sys
p = "/etc/orbital-watch/config.json"
c = json.load(open(p))
c.update(json.load(sys.stdin))
with open(p + ".new", "w") as f:
    json.dump(c, f)
os.chmod(p + ".new", 0o600)
os.rename(p + ".new", p)
'"#;

/// What [`MERGE_CONFIG`] takes on stdin.
pub fn settings_patch(setup: &WatchSetup) -> Result<String> {
    validate(setup)?;
    let t = &setup.thresholds;
    Ok(serde_json::json!({
        "checks": setup.checks,
        "interval": setup.interval,
        "thresholds": {
            "diskWarn": t.disk_warn, "diskBad": t.disk_bad,
            "memWarn": t.mem_warn, "memBad": t.mem_bad,
            "loadWarn": t.load_warn, "loadBad": t.load_bad,
        },
    })
    .to_string())
}

/// The Activity log line for an update made because Orbital itself was updated.
/// `opened`: Orbital opened the connection for it (else the server was already
/// connected, and the line doesn't mention a connection). Pure; tested.
pub fn auto_update_note(opened: bool, from: Option<&str>, outcome: std::result::Result<(), &str>) -> String {
    let versions = format!("{} → {VERSION}", from.unwrap_or("an older version"));
    match (opened, outcome) {
        (true, Ok(())) => format!("Opened connection to update the alert script ({versions})"),
        (false, Ok(())) => format!("Updated the alert script ({versions})"),
        (true, Err(e)) => format!("Opened connection to update the alert script ({versions}), but the update failed: {e}"),
        (false, Err(e)) => format!("Couldn't update the alert script ({versions}): {e}"),
    }
}

/// The Activity log line when no connection could be opened for the update.
pub fn missed_note(reason: &str) -> String {
    let r: String = reason.chars().filter(|c| !c.is_control()).take(300).collect();
    format!("Couldn't open a connection to update the alert script ({VERSION}): {r}. It must be updated to apply the changes: connect, then open Server alerts and click Update")
}

/// What `Engine::watch_auto_update` did.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoUpdate {
    /// The watcher is on this server.
    pub installed: bool,
    /// It was outdated and is now this Orbital's version.
    pub updated: bool,
    pub from: Option<String>,
    pub to: String,
    /// The line written to the Activity log (None when nothing needed doing).
    pub note: Option<String>,
    /// Why the update failed (the watcher keeps running its old version).
    pub error: Option<String>,
}

/// The test message's answer from the server.
pub fn parse_test(stdout: &str, stderr: &str) -> Result<bool> {
    let line = stdout.lines().rev().find(|l| l.trim_start().starts_with('{')).unwrap_or("");
    let v: serde_json::Value = serde_json::from_str(line).map_err(|_| {
        Error::Other(format!(
            "the watcher didn't answer: {}",
            stderr.trim().lines().last().unwrap_or("no output")
        ))
    })?;
    if v.get("ok").and_then(|x| x.as_bool()) == Some(true) {
        return Ok(v.get("resumed").and_then(|x| x.as_bool()).unwrap_or(false));
    }
    let words = v.get("error").and_then(|x| x.as_str()).unwrap_or("Telegram refused the message");
    let kind = v.get("kind").and_then(|x| x.as_str()).unwrap_or("");
    let hint = match kind {
        "blocked" => ": unblock the bot in Telegram (open its chat, then Restart or Unblock), then send a test again",
        "not_started" => ": open the bot in Telegram and tap Start, then send a test again",
        "token" => ": paste a new token for the channel in Settings → Notifications, then click Save settings here",
        "chat" | "removed" | "deactivated" => {
            ": pick another chat for the channel in Settings → Notifications, then click Save settings here"
        }
        "dns" | "network" | "timeout" | "tls" => ": the server itself must reach api.telegram.org over HTTPS (port 443)",
        _ => "",
    };
    Err(Error::Other(format!("the server couldn't send it: {words}{hint}")))
}

impl crate::ssh::SshSession {
    pub async fn watch_status(&self) -> Result<WatchStatus> {
        let (o, _) = self.exec_inspect(STATUS_SCRIPT).await?;
        Ok(parse_status(&o.stdout))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "123456789:AAH0abcdefghijklmnopqrstuvwxyz012345";

    fn setup() -> WatchSetup {
        WatchSetup {
            channel_id: "c1".into(),
            checks: WatchChecks::default(),
            interval: 5,
            thresholds: WatchThresholds::default(),
        }
    }

    #[test]
    fn version_matches_the_script() {
        assert!(WATCH_PY.contains(&format!("VERSION = \"{VERSION}\"")));
        assert!(version_older(None, "1.5.1") && version_older(Some("unknown"), "1.5.1"));
        assert!(version_older(Some("1.5.0"), "1.5.1") && version_older(Some("1.9.0"), "1.10.0"));
        assert!(!version_older(Some("1.5.1"), "1.5.1") && !version_older(Some("1.6.0"), "1.5.1"));
    }

    /// Every long-running service in Orbital's "+" menu is watched when it should run but doesn't.
    #[test]
    fn the_watcher_knows_every_tool_service() {
        // Oneshot or timer-driven ones: "inactive" is their normal state.
        let not_daemons = [
            "ufw.service",
            "postgresql.service",
            "unattended-upgrades.service",
            "wg-quick@wg0.service",
        ];
        let py = WATCH_PY.replace("\r\n", "\n");
        let start = py.find("TOOL_UNITS = (").unwrap();
        let list = &py[start..start + py[start..].find("\n)\n").unwrap()];
        let patterns: Vec<&str> = list.split('"').skip(1).step_by(2).collect();
        // fnmatch with at most one '*', as the patterns are written.
        let matches = |p: &str, u: &str| match p.split_once('*') {
            Some((a, b)) => u.starts_with(a) && u.ends_with(b) && u.len() >= a.len() + b.len(),
            None => p == u,
        };
        for t in crate::tools::CATALOG {
            for u in t.units.iter().filter(|u| u.ends_with(".service") && !not_daemons.contains(u)) {
                assert!(patterns.iter().any(|p| matches(p, u)), "{u} ({}) is missing from TOOL_UNITS", t.id);
            }
        }
        assert!(WATCH_PY.contains(&format!("UNIT_MARK = \"{}\"", crate::units::MARK)));
        assert!(WATCH_PY.contains(&format!("\"{}\"", crate::backups::BACKUP_DIR)));
        assert!(WATCH_PY.contains(&format!("\"{}\"", crate::backups::SCRIPT_DIR)));
    }

    #[test]
    fn limits_and_checks_are_validated() {
        assert!(validate(&setup()).is_ok());
        let mut s = setup();
        s.thresholds.disk_warn = 99.0;
        s.thresholds.disk_bad = 90.0;
        assert!(validate(&s).is_err());
        let mut s = setup();
        s.thresholds.mem_bad = 120.0;
        assert!(validate(&s).is_err());
        let mut s = setup();
        s.thresholds.load_bad = 0.1;
        assert!(validate(&s).is_err());
        let mut s = setup();
        s.checks = WatchChecks {
            disk: false,
            memory: false,
            load: false,
            services: false,
            containers: false,
            restart: false,
            certificates: false,
            backups: false,
            configs: false,
            logins: false,
            weberrors: false,
            cron: false,
        };
        assert!(validate(&s).is_err());
    }

    #[test]
    fn the_token_is_only_in_the_config_sent_on_stdin() {
        let keep = Kept {
            ignore: vec!["cert:old.example.com".into()],
            daily: Some("08:00".into()),
        };
        let c = config_json(&setup(), TOKEN, "42", "My phone", "web-1\n", DEFAULT_API, &keep).unwrap();
        let v: serde_json::Value = serde_json::from_str(&c).unwrap();
        assert_eq!(v["token"], TOKEN);
        assert_eq!(v["server"], "web-1");
        assert_eq!(v["channel_id"], "c1");
        assert_eq!(v["ignore"][0], "cert:old.example.com");
        assert_eq!(v["daily"], "08:00");
        assert_eq!(v["thresholds"]["diskBad"], 95.0);
        assert_eq!(v["checks"]["containers"], true);
        assert!(config_json(&setup(), "nope", "42", "x", "y", DEFAULT_API, &Kept::default()).is_err());
        for script in [
            PREPARE_SCRIPT,
            WRITE_SCRIPT,
            WRITE_CONFIG,
            &schedule_script(5),
            TEST_COMMAND,
            PAUSE,
            RESUME,
            REMOVE,
            STATUS_SCRIPT,
        ] {
            assert!(!script.contains("123456789"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn scripts_are_valid_sh() {
        for script in [
            PREPARE_SCRIPT,
            WRITE_SCRIPT,
            WRITE_CONFIG,
            &schedule_script(5),
            PAUSE,
            RESUME,
            REMOVE,
            STATUS_SCRIPT,
        ] {
            let o = std::process::Command::new("sh").arg("-n").arg("-c").arg(script).output().unwrap();
            assert!(o.status.success(), "{script}: {}", String::from_utf8_lossy(&o.stderr));
        }
    }

    #[test]
    fn ignore_and_daily_commands_take_only_checked_values() {
        assert_eq!(
            ignore_command("disk:/var/lib/docker", true).unwrap(),
            "python3 /opt/orbital-watch/watch.py ignore add disk:/var/lib/docker"
        );
        assert!(ignore_command("memory", false).unwrap().ends_with("remove memory"));
        for bad in ["x; rm -rf /", "disk:/a\nb", "disk:", ""] {
            assert!(ignore_command(bad, true).is_err(), "{bad}");
        }
        assert!(ignore_command("cert:it's mine", true).unwrap().ends_with("'cert:it'\\''s mine'"));
        assert!(daily_command(Some("08:30")).unwrap().ends_with("set daily 08:30"));
        assert!(daily_command(None).unwrap().ends_with("set daily off"));
        assert!(daily_command(Some("8:30")).is_err() && daily_command(Some("24:00")).is_err());
    }

    #[test]
    fn server_names_stay_on_one_line() {
        assert_eq!(server_name("  db\r\n-1 "), "db-1");
        assert_eq!(server_name("\n"), "your server");
        assert_eq!(server_name(&"x".repeat(100)).len(), 60);
    }

    #[cfg(unix)]
    #[test]
    fn settings_from_another_computer_keep_the_bot() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(&path, r#"{"token": "keep-me", "chat_id": "42", "channel_id": "a", "interval": 1}"#).unwrap();
        let script = MERGE_CONFIG.replace("/etc/orbital-watch/config.json", path.to_str().unwrap());
        let mut child = std::process::Command::new("sh")
            .arg("-c")
            .arg(script)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let setup = WatchSetup {
            channel_id: "a".into(),
            checks: WatchChecks::default(),
            thresholds: WatchThresholds::default(),
            interval: 10,
        };
        let patch = settings_patch(&setup).unwrap();
        child.stdin.take().unwrap().write_all(patch.as_bytes()).unwrap();
        assert!(child.wait().unwrap().success());
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(v["token"], "keep-me");
        assert_eq!(v["chat_id"], "42");
        assert_eq!(v["interval"], 10);
        assert_eq!(v["checks"]["disk"], true);
    }

    #[test]
    fn parses_status() {
        let out = r#"@@installed
@@scheduler systemd
@@active active
@@result success
@@json {"version": "1.6.0", "chatId": "-100123", "interval": 5, "server": "web-1", "channel": "My phone", "channelId": "c1", "checks": {"disk": true, "memory": true, "load": false, "services": true, "containers": true, "restart": true, "certificates": true}, "thresholds": {"diskWarn": 85, "diskBad": 95, "memWarn": 90, "memBad": 95, "loadWarn": 1.2, "loadBad": 2.0}, "ignore": ["cert:old.example.com"], "daily": "09:00", "delivery": {"state": "stopped", "reason": "blocked", "words": "the bot was blocked in Telegram", "since": 1800000000.0}, "outbox": 0, "held": 0, "dropped": 2, "lastRun": 1800000100.0, "lastSent": null, "checkErrors": {"container": "docker: Cannot connect to the Docker daemon"}, "problems": [{"key": "disk:/", "level": "bad", "text": "Disk / is 97% full", "alerted": true}], "now": 1800000130.0}
@@log {"time": "2026-12-02T10:00:00", "event": "stopped", "reason": "blocked"}
"#;
        let st = parse_status(out);
        assert!(st.installed && st.active && !st.update_available && st.last_result.is_none());
        assert_eq!(st.scheduler.as_deref(), Some("systemd"));
        assert_eq!(st.delivery.state, "stopped");
        assert_eq!(st.delivery.reason.as_deref(), Some("blocked"));
        assert_eq!(st.dropped, 2);
        assert_eq!(st.interval, 5);
        assert!(schedule_script(10).contains("OnUnitActiveSec=600") && schedule_script(10).contains("*/10 * * * * root"));
        assert!(schedule_script(1).contains("\\n* * * * * root"), "{}", schedule_script(1));
        assert!(schedule_script(7).contains("OnUnitActiveSec=300"), "only the offered intervals");
        assert_eq!(st.channel_id.as_deref(), Some("c1"));
        assert_eq!(st.chat_id.as_deref(), Some("-100123"));
        assert!(!st.checks.unwrap().load);
        assert_eq!(st.thresholds.unwrap().disk_bad, 95.0);
        assert_eq!(st.problems[0].text, "Disk / is 97% full");
        assert_eq!(st.check_errors[0].0, "container");
        assert_eq!(st.recent.len(), 1);
        assert_eq!(st.ignore, vec!["cert:old.example.com".to_string()]);
        assert_eq!(st.daily.as_deref(), Some("09:00"));

        let old = parse_status("@@installed\n@@scheduler cron\n@@active inactive\n@@json {\"version\": \"0.9.0\"}\n");
        assert!(old.update_available && !old.active);
        let broken = parse_status("@@installed\n@@scheduler systemd\n@@active active\n@@json sh: 1: python3: not found\n");
        assert!(broken.broken.unwrap().contains("python3 is missing"));
        let none = parse_status("");
        assert!(!none.installed && none.broken.is_none());
        let failing = parse_status("@@installed\n@@result exit-code\n");
        assert_eq!(failing.last_result.as_deref(), Some("exit-code"));
    }

    #[test]
    fn auto_update_notes_mention_a_connection_only_when_one_was_opened() {
        assert_eq!(
            auto_update_note(true, Some("1.3.0"), Ok(())),
            format!("Opened connection to update the alert script (1.3.0 → {VERSION})")
        );
        let here = auto_update_note(false, Some("1.3.0"), Ok(()));
        assert!(
            here.starts_with("Updated the alert script") && !here.contains("connection"),
            "{here}"
        );
        assert!(auto_update_note(true, None, Err("no python3")).ends_with("but the update failed: no python3"));
        assert!(auto_update_note(false, Some("1.2.0"), Err("x")).starts_with("Couldn't update the alert script (1.2.0"));
        let missed = missed_note("needs a password\nnow");
        assert!(
            missed.contains("needs a passwordnow") && missed.contains("must be updated"),
            "{missed}"
        );
    }

    #[test]
    fn test_answers_say_what_to_do() {
        assert!(!parse_test("{\"ok\": true, \"resumed\": false}\n", "").unwrap());
        assert!(parse_test("{\"ok\": true, \"resumed\": true}\n", "").unwrap());
        let e = parse_test("{\"error\": \"the bot was blocked in Telegram\", \"kind\": \"blocked\"}", "")
            .unwrap_err()
            .to_string();
        assert!(e.contains("blocked") && e.contains("Unblock"), "{e}");
        let e = parse_test("", "Traceback …\nPermissionError").unwrap_err().to_string();
        assert!(e.contains("PermissionError"));
    }

    #[cfg(unix)]
    #[test]
    fn the_watcher_passes_its_selftest() {
        let dir = std::env::temp_dir().join(format!("orbital-watch-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("watch.py");
        std::fs::write(&file, WATCH_PY).unwrap();
        match std::process::Command::new("python3").arg(&file).arg("selftest").output() {
            Ok(o) => assert!(
                o.status.success(),
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            ),
            Err(_) => eprintln!("python3 isn't installed here; skipped"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
