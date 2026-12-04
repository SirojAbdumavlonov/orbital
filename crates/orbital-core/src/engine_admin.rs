//! Engine calls for sudo rules, ending SSH sessions, the Docker security
//! check, automatic updates and the network view. A child module of `engine`,
//! so it uses the same audit plumbing.

use super::*;
use crate::autoupdate::{self as au, AutoSettings, AutoUpdates};
use crate::keyaudit::{self, KeyAudit};
use crate::packages::{self, Holds};
use crate::sudoers::{self, SudoReport, SudoRule};
use crate::system::{self, BootTime, HostEntry};

const SHORT: std::time::Duration = std::time::Duration::from_secs(60);

fn your_access(output: String) -> Error {
    Error::PreflightFailed {
        check: "your access".into(),
        output,
    }
}

impl Engine {
    pub async fn sudo_rules(&self, sid: &str) -> Result<SudoReport> {
        self.session(sid).await?.sudo_rules().await
    }

    /// Whether changing the rules about `who` could take away our own sudo.
    async fn own_sudo_at_risk(&self, s: &SshSession, who: &str) -> Result<bool> {
        if s.profile.username == "root" || !s.elevation_needed() {
            return Ok(false);
        }
        let r = s.sudo_rules().await?;
        Ok(sudoers::touches_login(who, &r.login, &r.login_groups))
    }

    /// Write Orbital's rule for a user or group, checked by `visudo`. A rule
    /// that would make our own sudo ask for a password (or change it) needs
    /// `force`.
    pub async fn set_sudo_rule(&self, sid: &str, rule: &SudoRule, force: bool) -> Result<SudoReport> {
        let s = self.session(sid).await?;
        const ACTION: &str = "sudo.rule";
        let who = rule.who.trim().to_string();
        let refuse = |e: Error| self.refused(&s, ACTION, &who, e);
        let rule = sudoers::validate(rule).map_err(refuse)?;
        let content = sudoers::render(&rule).map_err(refuse)?;
        let cmd = sudoers::install_command(&rule.who).map_err(refuse)?;
        if !force && !rule.no_password && self.own_sudo_at_risk(&s, &rule.who).await.map_err(refuse)? {
            return Err(refuse(your_access(format!(
                "{} includes the user Orbital signs in as. A later rule that asks for a password wins, so Orbital's sudo could stop working.",
                rule.who
            ))));
        }
        self.system_exec_with(&s, ACTION, &rule.who, &cmd, Some(content.as_bytes()), SHORT)
            .await?
            .check()?;
        s.sudo_rules().await
    }

    /// Remove one of Orbital's rules. One that applies to us needs `force`.
    pub async fn remove_sudo_rule(&self, sid: &str, file: &str, force: bool) -> Result<SudoReport> {
        let s = self.session(sid).await?;
        const ACTION: &str = "sudo.remove";
        let refuse = |e: Error| self.refused(&s, ACTION, file, e);
        let cmd = sudoers::remove_command(file).map_err(refuse)?;
        let rules = s.sudo_rules().await.map_err(refuse)?;
        let mine = rules
            .rules
            .iter()
            .any(|r| r.file == file && sudoers::touches_login(&r.who, &rules.login, &rules.login_groups));
        if !force && mine && s.profile.username != "root" && s.elevation_needed() {
            return Err(refuse(your_access(
                "This rule applies to the user Orbital signs in as. Without it, sudo may stop working for you.".into(),
            )));
        }
        self.security_exec(&s, ACTION, file, &cmd).await?.check()?;
        s.sudo_rules().await
    }

    /// End someone's SSH session. The one Orbital itself is using is refused,
    /// with no override.
    pub async fn end_session(&self, sid: &str, pid: u32) -> Result<()> {
        let s = self.session(sid).await?;
        const ACTION: &str = "session.end";
        let target = format!("PID {pid}");
        let refuse = |e: Error| self.refused(&s, ACTION, &target, e);
        let now = s.connections().await.map_err(refuse)?;
        let Some(who) = now.ssh.iter().find(|x| x.pid == pid && pid > 1) else {
            return Err(refuse(Error::InvalidInput(
                "that isn't an SSH session any more: read the list again".into(),
            )));
        };
        // Our own command's ancestors include the sshd process carrying this connection.
        let chain = s.exec(crate::connections::OWN_CHAIN).await.map_err(refuse)?;
        let ours: Vec<u32> = chain.stdout.split_whitespace().filter_map(|p| p.parse().ok()).collect();
        if ours.len() < 2 {
            return Err(refuse(Error::InvalidInput(
                "couldn't tell which session is Orbital's own, so nothing was ended".into(),
            )));
        }
        if ours.contains(&pid) {
            return Err(refuse(your_access("That is the connection Orbital is using.".into())));
        }
        let target = format!("{} ({}, PID {pid})", who.user, who.tty);
        self.security_exec(&s, ACTION, &target, &format!("kill -- {pid}")).await?.check()?;
        Ok(())
    }

    pub async fn docker_audit(&self, sid: &str) -> Result<crate::dockercheck::DockerAudit> {
        self.session(sid).await?.docker_audit().await
    }

    pub async fn auto_updates(&self, sid: &str) -> Result<AutoUpdates> {
        self.session(sid).await?.auto_updates().await
    }

    pub async fn set_auto_updates(&self, sid: &str, settings: &AutoSettings) -> Result<AutoUpdates> {
        let s = self.session(sid).await?;
        const ACTION: &str = "updates.automatic";
        let target = if settings.enabled { "on" } else { "off" };
        let refuse = |e: Error| self.refused_as(&s, Category::Command, ACTION, target, e);
        let now = s.auto_updates().await.map_err(refuse)?;
        if !now.installed {
            return Err(refuse(Error::InvalidInput(
                "install Automatic security updates first (the \"+\" menu)".into(),
            )));
        }
        match now.manager.as_str() {
            "apt" => {
                let content = au::apt_file(settings).map_err(refuse)?;
                self.system_exec_with(&s, ACTION, target, &au::apt_write_command(), Some(content.as_bytes()), SHORT)
                    .await?
                    .check()?;
            }
            "dnf" => {
                self.security_exec(&s, ACTION, target, au::dnf_command(settings.enabled))
                    .await?
                    .check()?;
            }
            _ => return Err(refuse(Error::InvalidInput("this needs apt or dnf".into()))),
        }
        s.auto_updates().await
    }

    pub async fn net_info(&self, sid: &str) -> Result<crate::netinfo::NetInfo> {
        self.session(sid).await?.net_info().await
    }

    // ---------- everyone's SSH keys ----------

    pub async fn key_audit(&self, sid: &str) -> Result<KeyAudit> {
        self.session(sid).await?.key_audit().await
    }

    /// Take one key out of an account's authorized_keys. For the account
    /// Orbital signs in as, the same lock-out check as removing your own key.
    pub async fn remove_user_key(&self, sid: &str, user: &str, line: &str, force: bool) -> Result<KeyAudit> {
        let s = self.session(sid).await?;
        if user == s.profile.username {
            self.remove_authorized_key(sid, line, force).await?;
            return s.key_audit().await;
        }
        const ACTION: &str = "sshkey.revoke";
        let refuse = |e: Error| self.refused(&s, ACTION, user, e);
        let cmd = keyaudit::remove_script(user).map_err(refuse)?;
        let input = keyaudit::line_input(line).map_err(refuse)?;
        let found = s.key_audit().await.map_err(refuse)?;
        let Some(key) = found.keys.iter().find(|k| k.user == user && k.line == line) else {
            return Err(refuse(Error::NotFound("that key isn't there any more: read the list again".into())));
        };
        let target = format!("{user}: {} {}", key.fingerprint.as_deref().unwrap_or("?"), key.comment);
        let sent = s.privileged_command(&cmd);
        match s.exec_privileged_with(&cmd, Some(&input), SHORT).await {
            Ok(o) => {
                self.record_exec(&s, Category::Security, ACTION, target.trim(), &sent, &o);
                o.check()?;
            }
            Err(e) => {
                self.record_error(&s, Category::Security, ACTION, target.trim(), Some(sent), &e);
                return Err(e);
            }
        }
        s.key_audit().await
    }

    // ---------- held packages ----------

    pub async fn package_holds(&self, sid: &str) -> Result<Holds> {
        let s = self.session(sid).await?;
        if s.package_manager().await? != crate::updates::PackageManager::Apt {
            return Ok(Holds::default());
        }
        let o = s.exec(packages::HOLDS_COMMAND).await?;
        Ok(Holds {
            supported: o.ok(),
            names: packages::parse_holds(&o.stdout),
        })
    }

    /// Keep a package at its version (or let it be upgraded again).
    pub async fn hold_package(&self, sid: &str, name: &str, hold: bool) -> Result<Holds> {
        let s = self.session(sid).await?;
        let action = if hold { "package.hold" } else { "package.unhold" };
        let cmd = packages::hold_command(name, hold).map_err(|e| self.refused_as(&s, Category::Command, action, name, e))?;
        self.system_exec(&s, action, name, &cmd, SHORT).await?.check()?;
        self.package_holds(sid).await
    }

    // ---------- /etc/hosts and boot time ----------

    pub async fn host_entries(&self, sid: &str) -> Result<Vec<HostEntry>> {
        let o = self.session(sid).await?.exec(system::HOSTS_READ).await?.check()?;
        Ok(system::parse_hosts(&o.stdout))
    }

    pub async fn add_host_entry(&self, sid: &str, address: &str, names: &str) -> Result<Vec<HostEntry>> {
        let s = self.session(sid).await?;
        const ACTION: &str = "system.hosts.add";
        let line = system::hosts_line(address, names).map_err(|e| self.refused_as(&s, Category::Config, ACTION, address, e))?;
        let input = format!("{line}\n");
        self.system_exec_with(&s, ACTION, &line, system::HOSTS_ADD, Some(input.as_bytes()), SHORT)
            .await?
            .check()?;
        self.host_entries(sid).await
    }

    /// Remove one line. The server's own names and localhost stay.
    pub async fn remove_host_entry(&self, sid: &str, line: &str) -> Result<Vec<HostEntry>> {
        let s = self.session(sid).await?;
        const ACTION: &str = "system.hosts.remove";
        let entries = self.host_entries(sid).await?;
        let Some(entry) = entries.iter().find(|e| e.line == line && !e.fixed) else {
            let e = Error::InvalidInput("that line can't be removed here: the server needs it, or the file changed".into());
            return Err(self.refused_as(&s, Category::Config, ACTION, line, e));
        };
        let input = format!("{}\n", entry.line);
        self.system_exec_with(&s, ACTION, &entry.line, system::HOSTS_REMOVE, Some(input.as_bytes()), SHORT)
            .await?
            .check()?;
        self.host_entries(sid).await
    }

    pub async fn boot_time(&self, sid: &str) -> Result<BootTime> {
        let o = self.session(sid).await?.exec(system::BOOT_SCRIPT).await?;
        Ok(system::parse_boot(&o.stdout))
    }
}
