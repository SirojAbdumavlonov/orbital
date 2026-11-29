//! Service limits: restart on failure, memory and CPU caps, task and
//! open-file limits and priority for any systemd service, written as one
//! drop-in (`/etc/systemd/system/NAME.service.d/90-orbital-limits.conf`) so
//! the unit file itself, packaged or not, is never touched. Removing every
//! limit removes the file.
//!
//! Values are checked against strict patterns before anything is written; the
//! unit is then checked with `systemd-analyze verify` and the previous file is
//! put back if systemd refuses. Limits on sshd need a typed confirmation: a
//! memory cap that kills it ends every SSH login.

use crate::error::{Error, Result};
use crate::shell::{quote, validate_unit};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};

pub const FILE_NAME: &str = "90-orbital-limits.conf";
pub const MARK: &str = "# Limits set by Orbital";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    /// `no`, `on-failure`, `always`, `on-abnormal`.
    #[serde(default)]
    pub restart: Option<String>,
    /// Seconds between restarts.
    #[serde(default)]
    pub restart_sec: Option<u32>,
    /// `512M`, `2G`, `40%`.
    #[serde(default)]
    pub memory_max: Option<String>,
    /// Percent of one CPU: `50%`, `200%` (two CPUs).
    #[serde(default)]
    pub cpu_quota: Option<String>,
    #[serde(default)]
    pub tasks_max: Option<u32>,
    #[serde(default)]
    pub nofile: Option<u32>,
    /// -20 (first) to 19 (last).
    #[serde(default)]
    pub nice: Option<i32>,
}

impl Limits {
    pub fn is_empty(&self) -> bool {
        *self == Limits::default()
    }
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LimitsState {
    pub unit: String,
    /// What Orbital's drop-in sets now.
    pub ours: Limits,
    /// What is in effect (`systemctl show`), in systemd's words.
    pub effective: Vec<(String, String)>,
    /// Other drop-ins that may set the same things.
    pub other_dropins: Vec<String>,
    /// Running processes keep the old limits until the service restarts.
    pub active: bool,
}

static MEMORY: Lazy<Regex> = Lazy::new(|| Regex::new(r"^([1-9][0-9]{0,6}[KMGT]|[1-9][0-9]?%)$").unwrap());
static CPU: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[1-9][0-9]{0,4}%$").unwrap());

pub fn unit_name(unit: &str) -> Result<String> {
    let u = unit.trim();
    let u = if u.contains('.') { u.to_string() } else { format!("{u}.service") };
    if !u.ends_with(".service") {
        return Err(Error::InvalidInput("limits can be set on services (.service) only".into()));
    }
    validate_unit(&u)?;
    Ok(u)
}

pub fn validate(l: &Limits) -> Result<Limits> {
    let bad = |m: &str| Err(Error::InvalidInput(m.into()));
    let clean = |v: &Option<String>| v.as_deref().map(|s| s.trim().to_uppercase()).filter(|s| !s.is_empty());
    let restart = l.restart.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    if let Some(r) = &restart {
        if !["no", "on-failure", "always", "on-abnormal"].contains(&r.as_str()) {
            return bad("restart is no, on-failure, on-abnormal or always");
        }
    }
    if l.restart_sec.is_some_and(|s| s > 3600) {
        return bad("wait at most an hour (3600 seconds) between restarts");
    }
    let memory_max = clean(&l.memory_max);
    if let Some(m) = &memory_max {
        if !MEMORY.is_match(m) {
            return bad("memory is a size like 512M or 2G, or a share like 40%");
        }
        if m.ends_with('K') || (m.ends_with('M') && m.trim_end_matches('M').parse::<u32>().unwrap_or(0) < 16) {
            return bad("a memory cap under 16M would kill almost any program at start");
        }
    }
    let cpu_quota = clean(&l.cpu_quota);
    if let Some(c) = &cpu_quota {
        if !CPU.is_match(c) {
            return bad("CPU is a percentage of one core, like 50% (half a core) or 200% (two cores)");
        }
    }
    if l.tasks_max.is_some_and(|t| t < 8) {
        return bad("allow at least 8 tasks (processes and threads)");
    }
    if l.nofile.is_some_and(|n| !(64..=1_048_576).contains(&n)) {
        return bad("open files go from 64 to 1048576");
    }
    if l.nice.is_some_and(|n| !(-20..=19).contains(&n)) {
        return bad("priority (nice) goes from -20 (first) to 19 (last)");
    }
    Ok(Limits {
        restart,
        restart_sec: l.restart_sec,
        memory_max,
        cpu_quota,
        tasks_max: l.tasks_max,
        nofile: l.nofile,
        nice: l.nice,
    })
}

pub fn dropin_dir(unit: &str) -> String {
    format!("{}/{unit}.d", crate::units::UNIT_DIR)
}

pub fn dropin_path(unit: &str) -> String {
    format!("{}/{FILE_NAME}", dropin_dir(unit))
}

/// The drop-in for already validated limits. With restarts on, systemd's
/// start limit (5 tries in 10 s, then it gives up) is lifted so a service that
/// keeps failing keeps being retried, `RestartSec` apart.
pub fn render(l: &Limits) -> String {
    let mut s = format!("{MARK}; change them in Orbital (Services → Limits) or here.\n");
    if l.restart.as_deref().is_some_and(|r| r != "no") {
        s.push_str("[Unit]\nStartLimitIntervalSec=0\n\n");
    }
    s.push_str("[Service]\n");
    let mut put = |k: &str, v: Option<String>| {
        if let Some(v) = v {
            s.push_str(&format!("{k}={v}\n"));
        }
    };
    put("Restart", l.restart.clone());
    put("RestartSec", l.restart_sec.map(|v| v.to_string()));
    put("MemoryMax", l.memory_max.clone());
    put("CPUQuota", l.cpu_quota.clone());
    put("TasksMax", l.tasks_max.map(|v| v.to_string()));
    put("LimitNOFILE", l.nofile.map(|v| v.to_string()));
    put("Nice", l.nice.map(|v| v.to_string()));
    s
}

/// Orbital's drop-in read back.
pub fn parse_dropin(text: &str) -> Limits {
    let mut l = Limits::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim().to_string();
        match k.trim() {
            "Restart" => l.restart = Some(v),
            "RestartSec" => l.restart_sec = v.parse().ok(),
            "MemoryMax" => l.memory_max = Some(v),
            "CPUQuota" => l.cpu_quota = Some(v),
            "TasksMax" => l.tasks_max = v.parse().ok(),
            "LimitNOFILE" => l.nofile = v.parse().ok(),
            "Nice" => l.nice = v.parse().ok(),
            _ => {}
        }
    }
    l
}

pub const SHOWN: [&str; 8] = [
    "Restart",
    "RestartUSec",
    "MemoryMax",
    "CPUQuotaPerSecUSec",
    "TasksMax",
    "LimitNOFILE",
    "Nice",
    "ActiveState",
];

pub fn state_script(unit: &str) -> String {
    let u = quote(unit);
    let props = SHOWN.iter().map(|p| format!("-p {p}")).collect::<Vec<_>>().join(" ");
    format!(
        "systemctl show {props} -- {u} 2>/dev/null\n\
         echo @@ours\n\
         cat {f} 2>/dev/null\n\
         echo @@others\n\
         systemctl show -p DropInPaths --value -- {u} 2>/dev/null | tr ' ' '\\n' | grep -v {name}\n",
        f = quote(&dropin_path(unit)),
        name = quote(&format!("/{FILE_NAME}$"))
    )
}

pub fn parse_state(unit: &str, out: &str) -> LimitsState {
    let mut st = LimitsState {
        unit: unit.into(),
        ..Default::default()
    };
    let (show, rest) = out.split_once("@@ours").unwrap_or((out, ""));
    let (ours, others) = rest.split_once("@@others").unwrap_or((rest, ""));
    for l in show.lines() {
        if let Some((k, v)) = l.split_once('=') {
            if k == "ActiveState" {
                st.active = v == "active" || v == "reloading";
            } else {
                st.effective.push((k.to_string(), v.to_string()));
            }
        }
    }
    if ours.contains(MARK) {
        st.ours = parse_dropin(ours);
    }
    st.other_dropins = others.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
    st
}

/// Write the drop-in from stdin (or remove it when `remove`), reload systemd
/// and verify the unit; if systemd complains about the file, the previous one
/// is put back. With `restart`, a running service restarts so its processes
/// get the limits (they keep the old ones until then).
pub fn apply_script(unit: &str, remove: bool, restart: bool) -> String {
    let (d, f, u) = (quote(&dropin_dir(unit)), quote(&dropin_path(unit)), quote(unit));
    let write = if remove {
        format!("rm -f -- {f}; rmdir -- {d} 2>/dev/null || true")
    } else {
        format!("mkdir -p -- {d}; cat > {f}.new; chmod 0644 {f}.new; mv -f {f}.new {f}")
    };
    format!(
        "set -e; b=$(mktemp); had=0\n\
         if [ -f {f} ]; then head -1 {f} | grep -q {mark} || {{ echo 'this drop-in was not written by Orbital' >&2; rm -f \"$b\"; exit 3; }}; cp -p {f} \"$b\"; had=1; fi\n\
         {write}\n\
         systemctl daemon-reload\n\
         if command -v systemd-analyze >/dev/null 2>&1 && [ -f {f} ]; then\n\
           out=$(systemd-analyze verify {u} 2>&1 | grep -F -- {name} || true)\n\
           if [ -n \"$out\" ]; then echo \"$out\" >&2; if [ $had = 1 ]; then cp -p \"$b\" {f}; else rm -f {f}; fi; rm -f \"$b\"; systemctl daemon-reload; exit 4; fi\n\
         fi\n\
         rm -f \"$b\"\n\
         {restart}\n",
        mark = quote(&format!("^{MARK}")),
        name = quote(FILE_NAME),
        restart = if restart { format!("systemctl try-restart -- {u}") } else { String::new() }
    )
}

/// sshd carries this connection: a limit that kills it ends every login.
pub fn risky(unit: &str) -> bool {
    matches!(unit, "ssh.service" | "sshd.service" | "dbus.service" | "systemd-logind.service")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Limits {
        Limits {
            restart: Some("on-failure".into()),
            restart_sec: Some(5),
            memory_max: Some(" 512m ".into()),
            cpu_quota: Some("50%".into()),
            tasks_max: Some(256),
            nofile: Some(65536),
            nice: Some(5),
        }
    }

    #[test]
    fn validates_renders_and_reads_back() {
        let l = validate(&all()).unwrap();
        assert_eq!(l.memory_max.as_deref(), Some("512M"));
        let text = render(&l);
        assert!(text.starts_with(MARK));
        assert!(text.contains("[Unit]\nStartLimitIntervalSec=0\n"));
        assert!(text.contains(
            "[Service]\nRestart=on-failure\nRestartSec=5\nMemoryMax=512M\nCPUQuota=50%\nTasksMax=256\nLimitNOFILE=65536\nNice=5\n"
        ));
        assert_eq!(parse_dropin(&text), l);
        let only_mem = Limits {
            memory_max: Some("40%".into()),
            ..Default::default()
        };
        assert!(!render(&validate(&only_mem).unwrap()).contains("[Unit]"));
        for bad in [
            Limits {
                restart: Some("sometimes".into()),
                ..Default::default()
            },
            Limits {
                memory_max: Some("512MB; id".into()),
                ..Default::default()
            },
            Limits {
                memory_max: Some("8M".into()),
                ..Default::default()
            },
            Limits {
                memory_max: Some("100K".into()),
                ..Default::default()
            },
            Limits {
                cpu_quota: Some("0.5".into()),
                ..Default::default()
            },
            Limits {
                tasks_max: Some(2),
                ..Default::default()
            },
            Limits {
                nofile: Some(10),
                ..Default::default()
            },
            Limits {
                nice: Some(30),
                ..Default::default()
            },
            Limits {
                restart_sec: Some(99999),
                ..Default::default()
            },
        ] {
            assert!(validate(&bad).is_err(), "{bad:?}");
        }
        assert!(validate(&Limits::default()).unwrap().is_empty());
    }

    #[test]
    fn units_and_state() {
        assert_eq!(unit_name("shop").unwrap(), "shop.service");
        assert!(unit_name("backup.timer").is_err());
        assert!(unit_name("x;id").is_err());
        assert!(risky("ssh.service") && !risky("nginx.service"));
        let out = format!(
            "Restart=on-failure\nRestartUSec=5s\nMemoryMax=536870912\nCPUQuotaPerSecUSec=500ms\nTasksMax=256\nLimitNOFILE=65536\nNice=5\nActiveState=active\n@@ours\n{}\n@@others\n/usr/lib/systemd/system/shop.service.d/10-vendor.conf\n",
            render(&validate(&all()).unwrap())
        );
        let st = parse_state("shop.service", &out);
        assert!(st.active);
        assert_eq!(st.ours.cpu_quota.as_deref(), Some("50%"));
        assert_eq!(st.effective[0], ("Restart".to_string(), "on-failure".to_string()));
        assert_eq!(st.other_dropins.len(), 1);
        let foreign = parse_state("x.service", "ActiveState=inactive\n@@ours\n[Service]\nMemoryMax=1G\n@@others\n");
        assert!(foreign.ours.is_empty(), "a file without our mark isn't ours");
    }

    #[cfg(unix)]
    #[test]
    fn scripts_are_valid_sh() {
        for s in [
            state_script("shop.service"),
            apply_script("shop.service", false, true),
            apply_script("shop.service", true, false),
        ] {
            let o = std::process::Command::new("sh").arg("-n").arg("-c").arg(&s).output().unwrap();
            assert!(o.status.success(), "{s}");
        }
    }
}
