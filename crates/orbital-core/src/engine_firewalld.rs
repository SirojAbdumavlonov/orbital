//! Engine calls for firewalld (firewalld.rs). A child module of `engine`, so
//! it uses the same audit plumbing.

use super::*;
use crate::firewalld::{self as fwd, FirewalldRule, FirewalldStatus, Item};

/// Which firewall can enforce a block, or why none can.
pub(super) enum Blocker {
    Ufw,
    Firewalld(FirewalldStatus),
    None(&'static str),
}

impl Engine {
    pub async fn firewalld_status(&self, sid: &str) -> Result<FirewalldStatus> {
        self.session(sid).await?.firewalld_status().await
    }

    async fn firewalld_lockout_check(&self, s: &SshSession, after: &FirewalldStatus) -> Result<()> {
        let (client, server_port) = s.ssh_connection().await;
        let port = server_port.unwrap_or(s.profile.port);
        if after.ssh_reachable(port, client) {
            return Ok(());
        }
        let from = client.map(|c| format!(" from {c}")).unwrap_or_default();
        Err(Error::PreflightFailed {
            check: "SSH access".into(),
            output: format!(
                "After this change the firewall would block SSH on port {port}{from} (zone {}), which would cut off this connection and lock you out. Allow port {port} first.",
                after.zone
            ),
        })
    }

    pub async fn firewalld_add(&self, sid: &str, rule: FirewalldRule, force: bool) -> Result<FirewalldStatus> {
        let s = self.session(sid).await?;
        const ACTION: &str = "firewall.rule_add";
        let items = fwd::items(&rule).map_err(|e| self.refused(&s, ACTION, "firewalld", e))?;
        self.firewalld_change(&s, ACTION, &rule.zone, &items, true, force).await
    }

    /// Remove one entry, as it is listed now.
    pub async fn firewalld_remove(&self, sid: &str, zone: &str, item: Item, force: bool) -> Result<FirewalldStatus> {
        let s = self.session(sid).await?;
        self.firewalld_change(&s, "firewall.rule_delete", zone, &[item], false, force).await
    }

    async fn firewalld_change(
        &self,
        s: &SshSession,
        action: &str,
        zone: &str,
        items: &[Item],
        add: bool,
        force: bool,
    ) -> Result<FirewalldStatus> {
        let target = format!("{zone}: {}", items.iter().map(Item::text).collect::<Vec<_>>().join(", "));
        let st = s.firewalld_status().await?;
        let check = async {
            if st.zone_named(zone).is_none() {
                return Err(Error::InvalidInput(format!("there is no zone {zone:?}")));
            }
            if !add && !items.iter().all(|i| st.has(zone, i)) {
                return Err(Error::InvalidInput(
                    "the firewall rules changed since they were loaded; refresh and try again".into(),
                ));
            }
            if st.active && !force {
                self.firewalld_lockout_check(s, &st.after(zone, items, add)).await?;
            }
            fwd::change_command(st.active, zone, items, add)
        };
        let cmd = check.await.map_err(|e| self.refused(s, action, &target, e))?;
        self.security_exec(s, action, &target, &cmd).await?.check()?;
        s.firewalld_status().await
    }

    /// Turn firewalld on or off, now and at boot. Turning it on is refused if its saved rules
    /// would shut this connection out.
    pub async fn firewalld_set_enabled(&self, sid: &str, enabled: bool, force: bool) -> Result<FirewalldStatus> {
        let s = self.session(sid).await?;
        let action = if enabled { "firewall.enable" } else { "firewall.disable" };
        if enabled && !force {
            let st = s.firewalld_status().await?;
            self.firewalld_lockout_check(&s, &st)
                .await
                .map_err(|e| self.refused(&s, action, "firewalld", e))?;
        }
        let cmd = format!("systemctl {} --now firewalld", if enabled { "enable" } else { "disable" });
        self.security_exec(&s, action, "firewalld", &cmd).await?.check()?;
        s.firewalld_status().await
    }

    /// The firewall that is on, for permanent blocks.
    pub(super) async fn blocker(&self, s: &SshSession) -> Result<Blocker> {
        let ufw = match s.ufw_status().await {
            Ok(st) if st.active => return Ok(Blocker::Ufw),
            Ok(_) => true,
            Err(Error::NotFound(_)) => false,
            Err(e) => return Err(e),
        };
        Ok(match s.firewalld_status().await {
            Ok(st) if st.active => Blocker::Firewalld(st),
            Ok(_) => Blocker::None("the firewall is off, so a block wouldn't stop anything: turn it on in the Firewall tab first"),
            Err(Error::NotFound(_)) if ufw => {
                Blocker::None("the firewall (ufw) is off, so a block wouldn't stop anything: turn it on in the Firewall tab first")
            }
            Err(Error::NotFound(_)) => Blocker::None(
                "blocking for good uses a firewall (ufw or firewalld), and none is installed on this server: install one from the \"+\" menu and turn it on first",
            ),
            Err(e) => return Err(e),
        })
    }
}
