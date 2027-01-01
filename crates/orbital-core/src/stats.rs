//! Anonymous usage statistics: on by default, off for anyone who turned them
//! off in Settings → Privacy (that choice is kept through updates).
//!
//! What is sent is fixed here, not chosen by the UI. Everything is a number, a
//! yes or no, or one word from a fixed list in this file:
//! - the event ("opened", or "active" every few hours while Orbital is open),
//!   minutes open since the last report, how long the run before took (a band)
//! - the app version (and the one before, right after an update), the OS with
//!   its major version, the processor type, the interface's language and
//!   theme, and which of a few settings are on
//! - how many servers are connected and saved, and saved connections per type
//! - how often each page was opened (`VIEWS`) and each feature used
//!   (`FEATURES`), how often a part of the window crashed (`PARTS`), and how
//!   often kinds of error happened, as "command:kind" counts
//!
//! A random install id (made on this computer, tied to nothing) lets the
//! counts say "how many people". Never host names, addresses, user names,
//! paths, files, commands typed, AI questions, error messages or anything else
//! typed — except a name or contact, and only when the user turned on "Share
//! details" and wrote one.
//!
//! It goes to the project's own statistics server (`stats-server/` in this
//! repository: Python and SQLite, no outside service), whose address is the
//! `ORBITAL_STATS_URL` build variable. Builds without it (development, forks)
//! send nothing. The server has the same lists; a test keeps them equal.

use crate::db::Database;
use crate::error::{Error, Result};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// The statistics server, set at build time by the release workflow (an
/// unset GitHub variable arrives as an empty string, which means none). Only
/// https:// addresses count.
pub fn url() -> Option<&'static str> {
    option_env!("ORBITAL_STATS_URL")
        .map(|u| u.trim().trim_end_matches('/'))
        .filter(|u| u.starts_with("https://") && u.len() > "https://".len())
}
const SETTING: &str = "stats.enabled";
const ID: &str = "stats.install_id";
/// The version that reported last, to notice an update.
const LAST_VERSION: &str = "stats.version";
const DETAILS: &str = "stats.details";
const NAME: &str = "stats.name";
pub const MAX_NAME: usize = 80;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum StatsEvent {
    /// Orbital started.
    Opened,
    /// Still open, sent every few hours.
    Active,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsState {
    /// This build can send statistics (it has a server address).
    pub available: bool,
    /// On unless the user turned them off.
    pub enabled: bool,
    /// "Share details" is on: the name below goes with the statistics.
    pub details: bool,
    pub name: String,
}

/// The only numbers sent besides version and OS.
#[derive(Debug, Clone, Copy, Default)]
pub struct Counts {
    pub servers_connected: usize,
    pub servers_saved: usize,
}

pub fn state(db: &Database) -> Result<StatsState> {
    Ok(StatsState {
        available: url().is_some(),
        enabled: db.get_setting(SETTING)?.as_deref() != Some("0"),
        details: db.get_setting(DETAILS)?.as_deref() == Some("1"),
        name: db.get_setting(NAME)?.unwrap_or_default(),
    })
}

pub fn set_enabled(db: &Database, on: bool) -> Result<()> {
    db.set_setting(SETTING, if on { "1" } else { "0" })
}

/// "Share details", off unless the user turns it on, and the name they typed.
pub fn set_details(db: &Database, on: bool, name: &str) -> Result<()> {
    let name = typed(name).replace(['\n', '\t'], " ");
    if name.chars().count() > MAX_NAME {
        return Err(Error::InvalidInput(format!("the name is too long (at most {MAX_NAME} characters)")));
    }
    db.set_setting(DETAILS, if on { "1" } else { "0" })?;
    db.set_setting(NAME, &name)
}

/// What the app reports beside the counts of servers. Everything is checked
/// here, so nothing but these shapes can leave.
#[derive(Debug, Clone, Default)]
pub struct Report {
    /// Minutes open since the last report.
    pub minutes: u32,
    /// "command:kind" → how often.
    pub errors: BTreeMap<String, u32>,
    /// Connection type → how many saved.
    pub types: BTreeMap<String, u32>,
    pub usage: Usage,
    /// The version before the update, in the first report after one.
    pub updated_from: Option<String>,
    pub name: Option<String>,
}

/// What the UI counted. It can only name things in the lists below: `payload`
/// drops everything else.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Usage {
    /// Page → how often it was opened.
    pub views: BTreeMap<String, u32>,
    /// Feature → how often it was used and worked.
    pub features: BTreeMap<String, u32>,
    /// Part of the window → how often it crashed.
    pub crashes: BTreeMap<String, u32>,
    /// How long the run before this one was open (`SESSION_BANDS`).
    pub last_session: Option<String>,
    pub language: Option<String>,
    pub theme: Option<String>,
    /// The settings in `SETTINGS` that are on.
    pub settings: Vec<String>,
}

/// Orbital's own pages. Software found on a server adds its catalogue id (`tools::CATALOG`).
#[rustfmt::skip]
pub const VIEWS: &[&str] = &[
    // A server's tabs.
    "files", "monitor", "terminal", "services", "activity",
    // Pages for the whole app.
    "home", "workspace", "activity_log", "security", "settings", "domains", "uptime", "snippets", "changes", "help",
    "handbook", "feedback", "recordings", "tls",
    // Tools every server has.
    "checkup", "setup", "timeline", "alerts", "logs", "logins", "processes", "disks", "network", "requests", "stacks",
    "deploy", "tunnels", "ports", "backups", "caches", "secaudit", "sshkeys", "users", "sudo", "whydown", "statuspage", "aisessions",
    "compare", "confighistory", "system", "updates", "packages", "kernel", "cleanup", "notes", "agent",
];

#[rustfmt::skip]
pub const FEATURES: &[&str] = &[
    "connect", "terminal", "safe_save", "save_file", "upload", "download", "copy_between_servers", "find_files",
    "search_text", "archives", "new_website", "website_test", "diagnose_site", "certificate", "container_action",
    "compose_action", "image_action", "move_container", "service_action", "new_service", "install_software",
    "install_updates", "package_change", "deploy", "stack_action", "backup", "backup_schedule", "restore",
    "cron_change", "firewall_rule", "ban_address", "harden_ssh", "security_audit", "snippet", "tunnel",
    "ai_explain", "ai_agent", "server_alerts", "uptime_check", "status_page", "sql_query", "cleanup",
    "compare_servers", "ssh_key", "user_change", "recording", "add_server", "import_servers", "export_data",
    "import_data", "add_domain", "reboot", "feedback", "app_update", "ai_program", "ai_copy", "safe_update",
];

/// Parts of the window outside the pages, for crash counts.
#[rustfmt::skip]
pub const PARTS: &[&str] = &[
    "sidebar", "server_header", "editor", "folder_panel", "new_website", "server_settings", "search", "messages", "dialog",
    "background",
];

#[rustfmt::skip]
pub const SETTINGS: &[&str] = &[
    "auto_updates", "restore_session", "terminal_tmux", "record_terminals", "health_alerts", "keep_running", "auto_lock",
    "compact",
];
pub const SESSION_BANDS: &[&str] = &["under5m", "5to30m", "30mto2h", "2to8h", "over8h"];
pub const LANGUAGES: &[&str] = &["en", "ru", "uz"];
pub const THEMES: &[&str] = &["system", "light", "dark"];
/// Linux distributions by their os-release id; any other is "other".
#[rustfmt::skip]
pub const DISTROS: &[&str] = &[
    "ubuntu", "debian", "fedora", "arch", "manjaro", "linuxmint", "pop", "opensuse", "rhel", "centos", "rocky",
    "almalinux", "kali", "nixos", "elementary", "zorin", "endeavouros", "gentoo", "other",
];
/// Every kind an `Error` has, plus the updater's "Failed".
#[rustfmt::skip]
pub const ERROR_KINDS: &[&str] = &[
    "Ssh", "Sftp", "ConnectFailed", "AuthFailed", "UnknownHostKey", "HostKeyMismatch", "CodeRequired",
    "CredentialsRequired", "PresenceRequired", "Secret", "Db", "InvalidInput", "NotFound", "Remote", "PermissionDenied",
    "Conflict", "ValidationFailed", "PreflightFailed", "NotConnected", "Io", "Cancelled", "Other", "Failed",
];

fn is_view(id: &str) -> bool {
    VIEWS.contains(&id) || crate::tools::CATALOG.iter().any(|t| t.id == id)
}

/// The counts whose name is allowed; the rest never leaves.
fn listed(map: &BTreeMap<String, u32>, allowed: impl Fn(&str) -> bool) -> BTreeMap<String, u32> {
    map.iter()
        .filter(|(k, n)| allowed(k) && **n > 0)
        .map(|(k, n)| (k.clone(), (*n).min(100_000)))
        .collect()
}

fn one_of(v: &Option<String>, allowed: &[&'static str]) -> Option<&'static str> {
    allowed.iter().find(|a| Some(**a) == v.as_deref()).copied()
}

static ERROR_KEY: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-z0-9_]{1,48}:[A-Za-z]{1,32}$").unwrap());
static TYPE_KEY: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-z0-9]{1,16}$").unwrap());

static VERSION: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[0-9A-Za-z.+-]{1,32}$").unwrap());

/// The major version of this computer's system ("15", "11", "24.04") and, on
/// Linux, the distribution. Never the build, the kernel or the host name.
pub fn system() -> (Option<String>, Option<&'static str>) {
    static S: OnceLock<(Option<String>, Option<&'static str>)> = OnceLock::new();
    S.get_or_init(|| match std::env::consts::OS {
        "macos" => {
            let plist = std::fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist").unwrap_or_default();
            (macos_version(&plist), None)
        }
        "windows" => (windows_version(&windows_ver()), None),
        "linux" => {
            let (version, distro) = os_release(&std::fs::read_to_string("/etc/os-release").unwrap_or_default());
            (version, Some(distro))
        }
        _ => (None, None),
    })
    .clone()
}

#[cfg(windows)]
fn windows_ver() -> String {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("cmd")
        .args(["/C", "ver"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}
#[cfg(not(windows))]
fn windows_ver() -> String {
    String::new()
}

fn macos_version(plist: &str) -> Option<String> {
    static V: Lazy<Regex> = Lazy::new(|| Regex::new(r"<key>ProductVersion</key>\s*<string>([0-9]{1,3})[.<]").unwrap());
    V.captures(plist).map(|c| c[1].to_string())
}

/// Windows 11 still calls itself 10.0; its builds start at 22000.
fn windows_version(ver: &str) -> Option<String> {
    static V: Lazy<Regex> = Lazy::new(|| Regex::new(r"([0-9]{1,2})\.[0-9]+\.([0-9]{1,6})").unwrap());
    let c = V.captures(ver)?;
    let build: u32 = c[2].parse().ok()?;
    Some(if &c[1] == "10" && build >= 22_000 {
        "11".into()
    } else {
        c[1].to_string()
    })
}

fn os_release(text: &str) -> (Option<String>, &'static str) {
    static V: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[0-9]{1,3}(\.[0-9]{1,3})?").unwrap());
    let value = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
            .map(|v| v.trim().trim_matches('"').to_ascii_lowercase())
            .unwrap_or_default()
    };
    let id = value("ID");
    // openSUSE names its editions ("opensuse-leap", "opensuse-tumbleweed").
    let id = id.split('-').next().unwrap_or_default();
    let distro = DISTROS.iter().find(|d| **d == id).copied().unwrap_or("other");
    // Rolling releases put a date or nothing there.
    let version = V.find(&value("VERSION_ID")).map(|m| m.as_str().to_string());
    (version.filter(|v| v.len() < 7), distro)
}

fn checked_errors(map: &BTreeMap<String, u32>) -> BTreeMap<String, u32> {
    listed(map, |k| {
        ERROR_KEY.is_match(k) && k.split_once(':').is_some_and(|(_, kind)| ERROR_KINDS.contains(&kind))
    })
    .into_iter()
    .take(50)
    .collect()
}

fn checked(map: &BTreeMap<String, u32>, key: &Regex) -> BTreeMap<String, u32> {
    map.iter()
        .filter(|(k, n)| key.is_match(k) && **n > 0)
        .take(50)
        .map(|(k, n)| (k.clone(), (*n).min(100_000)))
        .collect()
}

fn install_id(db: &Database) -> Result<String> {
    if let Some(id) = db.get_setting(ID)? {
        return Ok(id);
    }
    let id = uuid::Uuid::new_v4().to_string();
    db.set_setting(ID, &id)?;
    Ok(id)
}

/// One id per run of the app, so a sitting can be told apart.
fn session_id() -> &'static str {
    static S: OnceLock<String> = OnceLock::new();
    S.get_or_init(|| uuid::Uuid::new_v4().to_string())
}

/// The request body. Everything that leaves the computer is in this function.
pub fn payload(install_id: &str, session: &str, event: StatsEvent, c: Counts, r: &Report) -> serde_json::Value {
    let mut body = serde_json::json!({
        "install": install_id,
        "session": session,
        "event": match event {
            StatsEvent::Opened => "opened",
            StatsEvent::Active => "active",
        },
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "connected": c.servers_connected,
        "saved": c.servers_saved,
        "minutes": r.minutes.min(10_080),
        "types": checked(&r.types, &TYPE_KEY),
        "errors": checked_errors(&r.errors),
        "views": listed(&r.usage.views, is_view),
        "features": listed(&r.usage.features, |k| FEATURES.contains(&k)),
        "crashes": listed(&r.usage.crashes, |k| PARTS.contains(&k) || is_view(k)),
        "settings": SETTINGS.iter().filter(|s| r.usage.settings.iter().any(|x| x == *s)).collect::<Vec<_>>(),
    });
    let (os_version, distro) = system();
    for (key, value) in [
        ("osVersion", os_version.as_deref()),
        ("distro", distro),
        ("language", one_of(&r.usage.language, LANGUAGES)),
        ("theme", one_of(&r.usage.theme, THEMES)),
        ("lastSession", one_of(&r.usage.last_session, SESSION_BANDS)),
        ("updatedFrom", r.updated_from.as_deref().filter(|v| VERSION.is_match(v))),
    ] {
        if let Some(v) = value {
            body[key] = v.into();
        }
    }
    if let Some(name) = r.name.as_deref().filter(|n| !n.trim().is_empty()) {
        body["name"] = typed(name).chars().take(MAX_NAME).collect::<String>().into();
    }
    body
}

/// Send one event if this build has a server and statistics are on. Never fails
/// the caller: no network, an outage or a refusal are all ignored. False when
/// it didn't arrive, so its counts can go with the next report.
pub async fn send(db: &Database, event: StatsEvent, c: Counts, mut r: Report) -> bool {
    let Some(base) = url() else { return true };
    let Ok(now) = state(db) else { return true };
    if !now.enabled {
        return true;
    }
    r.name = now.details.then_some(now.name);
    let version = env!("CARGO_PKG_VERSION");
    r.updated_from = db.get_setting(LAST_VERSION).ok().flatten().filter(|v| v != version);
    let Ok(id) = install_id(db) else { return true };
    let arrived = post_event(base, &payload(&id, session_id(), event, c, &r)).await;
    if arrived {
        let _ = db.set_setting(LAST_VERSION, version);
    }
    arrived
}

/// Whether the server took it, or refused it for good (sending it again wouldn't help).
async fn post_event(base: &str, body: &serde_json::Value) -> bool {
    let Ok(client) = reqwest::Client::builder().timeout(std::time::Duration::from_secs(10)).build() else {
        return false;
    };
    let sent = client
        .post(format!("{base}/v1/events"))
        .header("Content-Type", "application/json")
        .body(body.to_string())
        .send()
        .await;
    matches!(sent, Ok(r) if r.status().is_success() || matches!(r.status().as_u16(), 400 | 413))
}

/// What someone writes on the Feedback page. Sent only when they click Send,
/// whatever they answered about statistics, to the same server.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Feedback {
    /// "problem", "idea", "praise" or "other".
    pub kind: String,
    /// The part of Orbital it's about ("Docker", "1.4.0: Test a website"), or empty.
    #[serde(default)]
    pub about: String,
    pub message: String,
    /// How to answer (email, Telegram), only if they want an answer.
    #[serde(default)]
    pub contact: String,
}

pub const FEEDBACK_KINDS: [&str; 4] = ["problem", "idea", "praise", "other"];
pub const MAX_MESSAGE: usize = 4000;
pub const MAX_ABOUT: usize = 80;
pub const MAX_CONTACT: usize = 200;

/// Whether this build has somewhere to send feedback.
pub fn feedback_available() -> bool {
    url().is_some()
}

fn typed(v: &str) -> String {
    v.chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect::<String>()
        .trim()
        .to_string()
}

/// The request body for feedback: what they typed (checked, trimmed) plus the
/// app version and OS. Nothing about their servers, no install id.
pub fn feedback_payload(f: &Feedback) -> Result<serde_json::Value> {
    let kind = f.kind.trim();
    if !FEEDBACK_KINDS.contains(&kind) {
        return Err(Error::InvalidInput(format!("unknown feedback kind {kind:?}")));
    }
    let (about, message, contact) = (typed(&f.about), typed(&f.message), typed(&f.contact));
    if message.is_empty() {
        return Err(Error::InvalidInput("write a message first".into()));
    }
    for (name, v, max) in [
        ("message", &message, MAX_MESSAGE),
        ("topic", &about, MAX_ABOUT),
        ("contact", &contact, MAX_CONTACT),
    ] {
        if v.chars().count() > max {
            return Err(Error::InvalidInput(format!("the {name} is too long (at most {max} characters)")));
        }
    }
    Ok(serde_json::json!({
        "kind": kind,
        "about": about,
        "message": message,
        "contact": contact,
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
    }))
}

/// Sends feedback and says plainly when it didn't arrive.
pub async fn send_feedback(f: &Feedback) -> Result<()> {
    let body = feedback_payload(f)?;
    let Some(base) = url() else {
        return Err(Error::Other(
            "this copy of Orbital has no feedback address (a development build); open an issue on GitHub instead".into(),
        ));
    };
    post_feedback(base, &body).await
}

async fn post_feedback(base: &str, body: &serde_json::Value) -> Result<()> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| Error::Other(e.to_string()))?;
    let res = client
        .post(format!("{base}/v1/feedback"))
        .header("Content-Type", "application/json")
        .body(body.to_string())
        .send()
        .await
        .map_err(|e| {
            Error::Other(format!(
                "couldn't reach the feedback server ({}); check the internet connection and try again",
                e.without_url()
            ))
        })?;
    match res.status().as_u16() {
        200..=299 => Ok(()),
        429 => Err(Error::Other(
            "a lot of feedback arrived in the last hour; please try again later".into(),
        )),
        400 | 413 => Err(Error::InvalidInput("the feedback server refused this message".into())),
        code => Err(Error::Other(format!("the feedback server answered {code}; please try again later"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sends_only_the_fixed_fields() {
        let p = payload(
            "11111111-1111-4111-8111-111111111111",
            "s",
            StatsEvent::Active,
            Counts {
                servers_connected: 2,
                servers_saved: 7,
            },
            &Report::default(),
        );
        // The system's version depends on where the test runs; the rest is always this.
        let mut keys: Vec<&str> = p.as_object().unwrap().keys().map(String::as_str).collect();
        keys.retain(|k| !["osVersion", "distro"].contains(k));
        keys.sort();
        assert_eq!(
            keys.join(" "),
            "arch connected crashes errors event features install minutes os saved session settings types version views"
        );
        assert_eq!(
            (p["event"].as_str(), p["connected"].as_u64(), p["saved"].as_u64()),
            (Some("active"), Some(2), Some(7))
        );
        assert_eq!(
            payload("i", "s", StatsEvent::Opened, Counts::default(), &Report::default())["event"],
            "opened"
        );
        // Anything that isn't one of the fixed shapes is dropped: no messages, hosts or paths.
        let r = Report {
            minutes: 90,
            errors: [
                ("connect:AuthFailed".to_string(), 2),
                ("could not reach db.internal".to_string(), 1),
                ("connect:SecretHostname".to_string(), 1),
            ]
            .into(),
            types: [("sftp".to_string(), 3), ("deploy@203.0.113.5".to_string(), 1)].into(),
            name: Some("Alex\u{7}".into()),
            ..Report::default()
        };
        let p = payload("i", "s", StatsEvent::Active, Counts::default(), &r);
        assert_eq!(p["errors"], serde_json::json!({ "connect:AuthFailed": 2 }));
        assert_eq!(p["types"], serde_json::json!({ "sftp": 3 }));
        assert_eq!((p["name"].as_str(), p["minutes"].as_u64()), (Some("Alex"), Some(90)));
    }

    /// The server in stats-server/ accepts exactly what `payload` sends (its own selftest, then this payload).
    #[cfg(unix)]
    #[test]
    fn the_stats_server_accepts_the_payload() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../stats-server/orbital_stats.py");
        let out = match std::process::Command::new("python3").arg("-I").arg(file).arg("selftest").output() {
            Ok(o) => o,
            Err(_) => return, // no python3 here
        };
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let body = payload(
            "11111111-1111-4111-8111-111111111111",
            "22222222-2222-4222-8222-222222222222",
            StatsEvent::Active,
            Counts {
                servers_connected: 1,
                servers_saved: 4,
            },
            &Report {
                minutes: 180,
                errors: [("connect:AuthFailed".to_string(), 1)].into(),
                types: [("s3".to_string(), 2)].into(),
                name: Some("Alex".into()),
                ..Report::default()
            },
        )
        .to_string();
        let check = format!(
            "import sys; sys.path.insert(0, {dir:?}); import orbital_stats as s; e = s.clean({body:?}.encode()); assert e and e['saved'] == 4 and e['minutes'] == 180 and e['name'] == 'Alex' and e['types'] == {{'s3': 2}} and e['errors'] == {{'connect:AuthFailed': 1}}, e",
            dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../stats-server"),
        );
        let out = std::process::Command::new("python3").arg("-c").arg(check).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }

    fn counts(list: &[(&str, u32)]) -> BTreeMap<String, u32> {
        list.iter().map(|(k, n)| (k.to_string(), *n)).collect()
    }

    /// Whatever the UI passes, only words from the fixed lists leave this computer.
    #[test]
    fn nothing_outside_the_lists_is_sent() {
        let secrets = [
            "db.internal",
            "203.0.113.5",
            "deploy@example.com",
            "/etc/shadow",
            "rm -rf /",
            "hunter2",
            "my_server",
            "Docker",
            "docker ",
            "",
        ];
        let mut junk = counts(&secrets.map(|s| (s, 3)));
        junk.insert("docker".into(), 2);
        junk.insert("safe_save".into(), 4);
        junk.insert("sidebar".into(), 1);
        let r = Report {
            errors: junk.keys().map(|k| (format!("connect:{k}"), 1)).chain(junk.clone()).collect(),
            types: BTreeMap::new(),
            usage: Usage {
                views: junk.clone(),
                features: junk.clone(),
                crashes: junk.clone(),
                last_session: Some("since 10:42 on db.internal".into()),
                language: Some("hunter2".into()),
                theme: Some("/etc/shadow".into()),
                settings: secrets.iter().map(|s| s.to_string()).chain(["auto_lock".to_string()]).collect(),
            },
            updated_from: Some("3.1 on db.internal".into()),
            ..Report::default()
        };
        let p = payload("i", "s", StatsEvent::Active, Counts::default(), &r);
        assert_eq!(p["views"], serde_json::json!({ "docker": 2 }));
        assert_eq!(p["features"], serde_json::json!({ "safe_save": 4 }));
        assert_eq!(p["crashes"], serde_json::json!({ "docker": 2, "sidebar": 1 }));
        assert_eq!(p["settings"], serde_json::json!(["auto_lock"]));
        assert_eq!(p["errors"], serde_json::json!({}));
        for key in ["lastSession", "language", "theme", "updatedFrom"] {
            assert!(p.get(key).is_none(), "{key}");
        }
        let text = p.to_string();
        for s in secrets.iter().filter(|s| s.len() > 7) {
            assert!(!text.contains(s), "{s} in {text}");
        }
    }

    #[test]
    fn system_versions_are_only_major_numbers() {
        let plist = "<key>ProductVersion</key>\n\t<string>15.7.2</string>\n<key>ProductBuildVersion</key><string>24G1</string>";
        assert_eq!(macos_version(plist).as_deref(), Some("15"));
        assert_eq!(macos_version("<string>x</string>"), None);
        assert_eq!(
            windows_version("Microsoft Windows [Version 10.0.22631.4460]").as_deref(),
            Some("11")
        );
        assert_eq!(windows_version("Microsoft Windows [Version 10.0.19045.1]").as_deref(), Some("10"));
        assert_eq!(windows_version(""), None);
        assert_eq!(
            os_release("NAME=\"Ubuntu\"\nID=ubuntu\nVERSION_ID=\"24.04\"\n"),
            (Some("24.04".into()), "ubuntu")
        );
        assert_eq!(
            os_release("ID=\"opensuse-leap\"\nVERSION_ID=\"15.6\""),
            (Some("15.6".into()), "opensuse")
        );
        assert_eq!(os_release("ID=arch\nHOSTNAME=db.internal"), (None, "arch"));
        assert_eq!(os_release("ID=acme-internal-linux\nVERSION_ID=7"), (Some("7".into()), "other"));
        assert_eq!(os_release(""), (None, "other"));
    }

    /// Each kind of error the engine has can be counted.
    #[test]
    fn error_kinds_are_complete() {
        let source = include_str!("error.rs");
        let from = source.find("pub fn kind(&self)").unwrap();
        let body = &source[from..from + source[from..].find("fn data(&self)").unwrap()];
        let kinds: Vec<&str> = body.split("=> \"").skip(1).map(|s| s.split('"').next().unwrap()).collect();
        assert!(kinds.len() > 15);
        for k in kinds {
            assert!(ERROR_KINDS.contains(&k), "{k} is missing from ERROR_KINDS");
        }
    }

    /// The server accepts the same words: anything it doesn't know is shown as "other".
    #[cfg(unix)]
    #[test]
    fn the_stats_server_has_the_same_lists() {
        let mut views: Vec<&str> = VIEWS.iter().copied().chain(crate::tools::CATALOG.iter().map(|t| t.id)).collect();
        views.sort();
        views.dedup();
        let ours = serde_json::json!({
            "VIEWS": views, "FEATURES": FEATURES, "PARTS": PARTS, "SETTINGS": SETTINGS, "SESSION_BANDS": SESSION_BANDS,
            "LANGUAGES": LANGUAGES, "THEMES": THEMES, "DISTROS": DISTROS, "ERROR_KINDS": ERROR_KINDS,
        })
        .to_string();
        let check = format!(
            "import sys, json; sys.path.insert(0, {dir:?}); import orbital_stats as s; bad = {{k: sorted(set(v) ^ set(getattr(s, k))) for k, v in json.loads({ours:?}).items()}}; bad = {{k: v for k, v in bad.items() if v}}; assert not bad, bad",
            dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../stats-server"),
        );
        let Ok(out) = std::process::Command::new("python3").arg("-c").arg(check).output() else {
            return;
        };
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }

    #[test]
    fn answer_and_id_are_stored_and_nothing_is_sent_without_a_key() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        assert!(state(&db).unwrap().enabled, "on by default");
        set_enabled(&db, true).unwrap();
        assert!(state(&db).unwrap().enabled);
        set_enabled(&db, false).unwrap();
        assert!(!state(&db).unwrap().enabled, "someone who said no stays off");
        assert!(!state(&db).unwrap().details, "details are off unless turned on");
        set_details(&db, true, "  Alex\n").unwrap();
        assert_eq!(state(&db).unwrap().name, "Alex");
        assert!(set_details(&db, true, &"x".repeat(MAX_NAME + 1)).is_err());
        let a = install_id(&db).unwrap();
        assert_eq!(a, install_id(&db).unwrap());
        assert_eq!(a.len(), 36);
        // Test builds have no server address: `send` returns at once without touching the network.
        assert!(url().is_none());
        set_enabled(&db, true).unwrap();
        let _ = tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(send(&db, StatsEvent::Opened, Counts::default(), Report::default()));
    }

    fn fb(kind: &str, message: &str) -> Feedback {
        Feedback {
            kind: kind.into(),
            about: " Docker ".into(),
            message: message.into(),
            contact: String::new(),
        }
    }

    #[test]
    fn feedback_sends_what_was_typed_and_the_version_only() {
        let p = feedback_payload(&fb("idea", "  compose logs\u{7}\nplease ")).unwrap();
        let mut keys: Vec<&str> = p.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort();
        assert_eq!(keys, ["about", "arch", "contact", "kind", "message", "os", "version"]);
        assert_eq!(p["message"], "compose logs\nplease");
        assert_eq!(p["about"], "Docker");
        assert!(feedback_payload(&fb("spam", "x")).is_err());
        assert!(feedback_payload(&fb("idea", "  ")).is_err());
        assert!(feedback_payload(&fb("idea", &"é".repeat(MAX_MESSAGE))).is_ok());
        assert!(feedback_payload(&fb("idea", &"x".repeat(MAX_MESSAGE + 1))).is_err());
        let mut long = fb("problem", "x");
        long.contact = "c".repeat(MAX_CONTACT + 1);
        assert!(feedback_payload(&long).is_err());
        // Test builds have no server: a clear error, no network.
        let err = tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(send_feedback(&fb("idea", "hi")))
            .unwrap_err();
        assert!(err.to_string().contains("GitHub"), "{err}");
    }

    /// The stats server stores exactly what `feedback_payload` sends.
    #[cfg(unix)]
    #[test]
    fn the_stats_server_accepts_feedback() {
        let body = feedback_payload(&fb("problem", "Files: \"permission denied\" <here>\nsecond line"))
            .unwrap()
            .to_string();
        let check = format!(
            "import sys; sys.path.insert(0, {dir:?}); import orbital_stats as s; f = s.clean_feedback({body:?}.encode()); assert f and f['kind'] == 'problem' and '\\n' in f['message'], f",
            dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../stats-server"),
        );
        let out = match std::process::Command::new("python3").arg("-c").arg(check).output() {
            Ok(o) => o,
            Err(_) => return,
        };
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }

    /// End to end: the real stats server on a local port takes feedback from
    /// `post_feedback`, keeps it as typed (the dashboard only ever shows it as text), and refuses junk.
    #[cfg(unix)]
    #[test]
    fn feedback_reaches_the_stats_server_over_http() {
        use std::io::{BufRead, BufReader};
        let dir = tempfile::tempdir().unwrap();
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../stats-server/orbital_stats.py");
        let token = "t0ken-for-the-test-only";
        let Ok(mut child) = std::process::Command::new("python3")
            .arg("-I")
            .arg(file)
            .env("ORBITAL_STATS_TOKEN", token)
            .env("ORBITAL_STATS_DB", dir.path().join("s.db"))
            .env("ORBITAL_STATS_PORT", port.to_string())
            .stdout(std::process::Stdio::piped())
            .spawn()
        else {
            return; // no python3 here
        };
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
        assert!(line.contains("listening"), "{line}");
        let base = format!("http://127.0.0.1:{port}");
        let rt = tokio::runtime::Runtime::new().unwrap();
        let result = rt.block_on(async {
            // An event with the newer fields shows in the summary.
            let r = Report {
                minutes: 60,
                usage: Usage {
                    views: counts(&[("docker", 5)]),
                    features: counts(&[("safe_save", 2)]),
                    language: Some("uz".into()),
                    ..Usage::default()
                },
                updated_from: Some("3.14.0".into()),
                ..Report::default()
            };
            let id = "11111111-1111-4111-8111-111111111111";
            assert!(post_event(&base, &payload(id, id, StatsEvent::Opened, Counts::default(), &r)).await);
            assert!(post_event(&base, &serde_json::json!({})).await, "refused for good: not sent again");
            assert!(
                !post_event("http://127.0.0.1:9", &serde_json::json!({})).await,
                "offline: kept for later"
            );
            let summary: serde_json::Value = serde_json::from_str(
                &reqwest::Client::new()
                    .get(format!("{base}/v1/summary"))
                    .basic_auth("orbital", Some(token))
                    .send()
                    .await
                    .unwrap()
                    .text()
                    .await
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(summary["views"][0], serde_json::json!({ "id": "docker", "count": 5, "people": 1 }));
            assert_eq!(summary["updates"][0]["from"], "3.14.0");
            let body = feedback_payload(&fb("problem", "<script>alert(1)</script> breaks")).unwrap();
            post_feedback(&base, &body).await?;
            let refused = post_feedback(&base, &serde_json::json!({"kind": "spam", "message": "x"})).await;
            assert!(matches!(refused, Err(Error::InvalidInput(_))), "{refused:?}");
            let list: serde_json::Value = serde_json::from_str(
                &reqwest::Client::new()
                    .get(format!("{base}/v1/feedback"))
                    .basic_auth("orbital", Some(token))
                    .send()
                    .await
                    .unwrap()
                    .text()
                    .await
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(list[0]["kind"], "problem");
            assert_eq!(list[0]["about"], "Docker");
            assert_eq!(list[0]["message"], "<script>alert(1)</script> breaks");
            let anonymous = reqwest::get(format!("{base}/v1/feedback")).await.unwrap().status();
            assert_eq!(anonymous.as_u16(), 401);
            Ok::<_, Error>(())
        });
        let _ = child.kill();
        result.unwrap();
    }
}
