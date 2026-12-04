//! Automatic updates settings (Updates tab). On apt: Orbital's own file
//! `/etc/apt/apt.conf.d/99orbital-auto-upgrades` (the stock ones are left
//! alone). On dnf: the dnf-automatic install timer is switched on or off.
//! The software itself comes from the "+" menu (Automatic security updates).

use crate::error::{Error, Result};
use crate::ssh::SshSession;
use serde::{Deserialize, Serialize};

pub const APT_FILE: &str = "/etc/apt/apt.conf.d/99orbital-auto-upgrades";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoUpdates {
    /// "apt", "dnf" or "" (neither).
    pub manager: String,
    /// unattended-upgrades or dnf-automatic is installed.
    pub installed: bool,
    pub enabled: bool,
    /// apt only: restart by itself when an update needs it.
    pub reboot: bool,
    /// "HH:MM" server time.
    pub reboot_time: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoSettings {
    pub enabled: bool,
    #[serde(default)]
    pub reboot: bool,
    #[serde(default)]
    pub reboot_time: String,
}

pub const SCRIPT: &str = r#"export LC_ALL=C
if command -v apt-config >/dev/null 2>&1; then
  echo "@@manager apt"
  command -v unattended-upgrade >/dev/null 2>&1 && echo "@@installed"
  apt-config dump 2>/dev/null | grep -E '^(APT::Periodic::Unattended-Upgrade|Unattended-Upgrade::Automatic-Reboot) |^Unattended-Upgrade::Automatic-Reboot-Time '
elif command -v dnf >/dev/null 2>&1; then
  echo "@@manager dnf"
  command -v dnf-automatic >/dev/null 2>&1 && echo "@@installed"
  systemctl is-enabled dnf-automatic-install.timer >/dev/null 2>&1 && echo "@@enabled"
fi
true"#;

pub fn parse(out: &str) -> AutoUpdates {
    let mut a = AutoUpdates {
        reboot_time: "02:00".into(),
        ..Default::default()
    };
    for line in out.lines() {
        if let Some(m) = line.strip_prefix("@@manager ") {
            a.manager = m.trim().to_string();
        } else if line == "@@installed" {
            a.installed = true;
        } else if line == "@@enabled" {
            a.enabled = true;
        } else if let Some((key, value)) = line.split_once(' ') {
            let value = value.trim().trim_end_matches(';').trim_matches('"');
            match key {
                "APT::Periodic::Unattended-Upgrade" => a.enabled = value != "0" && !value.is_empty(),
                "Unattended-Upgrade::Automatic-Reboot" => a.reboot = value == "true",
                "Unattended-Upgrade::Automatic-Reboot-Time" => a.reboot_time = value.to_string(),
                _ => {}
            }
        }
    }
    a
}

fn check_time(t: &str) -> Result<&str> {
    let ok =
        t.len() == 5 && t.as_bytes()[2] == b':' && t[..2].parse::<u8>().is_ok_and(|h| h < 24) && t[3..].parse::<u8>().is_ok_and(|m| m < 60);
    if ok {
        Ok(t)
    } else {
        Err(Error::InvalidInput("give the restart time as HH:MM, like 04:00".into()))
    }
}

/// Orbital's apt file, written from stdin.
pub fn apt_file(s: &AutoSettings) -> Result<String> {
    let time = check_time(if s.reboot_time.is_empty() { "02:00" } else { &s.reboot_time })?;
    let on = u8::from(s.enabled);
    Ok(format!(
        "// Written by Orbital (Updates tab). Delete this file to go back to the system's settings.\nAPT::Periodic::Update-Package-Lists \"{on}\";\nAPT::Periodic::Unattended-Upgrade \"{on}\";\nUnattended-Upgrade::Automatic-Reboot \"{}\";\nUnattended-Upgrade::Automatic-Reboot-Time \"{time}\";\n",
        s.enabled && s.reboot
    ))
}

pub fn apt_write_command() -> String {
    format!("cat > {APT_FILE}.tmp && chmod 644 {APT_FILE}.tmp && mv -f {APT_FILE}.tmp {APT_FILE} && apt-config dump >/dev/null")
}

pub fn dnf_command(on: bool) -> &'static str {
    if on {
        "systemctl enable --now dnf-automatic-install.timer"
    } else {
        "systemctl disable --now dnf-automatic-install.timer"
    }
}

impl SshSession {
    pub async fn auto_updates(&self) -> Result<AutoUpdates> {
        let (o, _) = self.exec_inspect(SCRIPT).await?;
        Ok(parse(&o.stdout))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_the_settings() {
        let a = parse("@@manager apt\n@@installed\nAPT::Periodic::Unattended-Upgrade \"1\";\nUnattended-Upgrade::Automatic-Reboot \"true\";\nUnattended-Upgrade::Automatic-Reboot-Time \"04:30\";\n");
        assert!(a.installed && a.enabled && a.reboot);
        assert_eq!(a.reboot_time, "04:30");
        assert!(!parse("@@manager dnf\n").installed);
        let s = |enabled, reboot, t: &str| AutoSettings {
            enabled,
            reboot,
            reboot_time: t.into(),
        };
        let f = apt_file(&s(true, true, "03:00")).unwrap();
        assert!(f.contains("Unattended-Upgrade \"1\";") && f.contains("Reboot \"true\";") && f.contains("\"03:00\""));
        assert!(apt_file(&s(false, true, "")).unwrap().contains("Reboot \"false\";"));
        for bad in ["25:00", "3:00", "03:00\";"] {
            assert!(apt_file(&s(true, true, bad)).is_err(), "{bad}");
        }
    }
}
