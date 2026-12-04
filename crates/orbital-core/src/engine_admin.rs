//! Engine calls for sudo rules, ending SSH sessions, the Docker security
//! check, automatic updates and the network view. A child module of `engine`,
//! so it uses the same audit plumbing.

use super::*;
use crate::autoupdate::{self as au, AutoSettings, AutoUpdates};
use crate::sudoers::{self, SudoReport, SudoRule};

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
}
