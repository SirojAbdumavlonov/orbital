//! Engine calls for Docker images and volumes, the System tab (name, time
//! zone, time sync), the SOCKS proxy and service limits. A child module of
//! `engine`, so it uses the same audit plumbing.

use super::*;
use crate::images::{self, ImageAction, Storage};
use crate::limits::{self, Limits, LimitsState};
use crate::system::{self, SystemSettings};

const SHORT: std::time::Duration = std::time::Duration::from_secs(60);
/// Pulls and prunes of large images.
const LONG: std::time::Duration = std::time::Duration::from_secs(30 * 60);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageResult {
    pub output: String,
    /// Bytes freed, for prunes.
    pub reclaimed: Option<u64>,
    pub storage: Storage,
}

/// What a prune did. One part failing doesn't undo or stop the others.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PruneResult {
    pub reclaimed: u64,
    /// "unused networks: …" for each part Docker refused.
    pub failed: Vec<String>,
    pub storage: Storage,
}

/// A connection test that signed in.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionTest {
    pub ms: i64,
    /// Jump hosts it went through, outermost first.
    pub via: Vec<String>,
}

impl Engine {
    /// Turns on nginx's extra access log with the site name (Requests tab). Only Orbital's own
    /// conf.d file is written; nginx -t checks it, and it is removed again if nginx refuses it.
    pub async fn enable_request_logging(&self, sid: &str) -> Result<()> {
        let s = self.session(sid).await?;
        let o = self
            .system_exec_quiet(&s, "nginx.sitelog", "on", &crate::traffic::enable_site_log_script(), SHORT)
            .await?;
        self.sitelog_result(o)
    }

    pub async fn disable_request_logging(&self, sid: &str) -> Result<()> {
        let s = self.session(sid).await?;
        let o = self
            .system_exec_quiet(&s, "nginx.sitelog", "off", crate::traffic::DISABLE_SITE_LOG_SCRIPT, SHORT)
            .await?;
        self.sitelog_result(o)
    }

    fn sitelog_result(&self, o: ExecOutput) -> Result<()> {
        if o.ok() {
            return Ok(());
        }
        let text = o.stderr.trim().to_string();
        match o.exit_code {
            3..=8 if !text.is_empty() => Err(Error::InvalidInput(text)),
            code => Err(Error::Remote {
                code,
                stderr: o.combined().trim().to_string(),
            }),
        }
    }

    /// Watches the names in HTTPS handshakes and HTTP requests on ports 443 and 80 for a while (tcpdump, root).
    /// Only the names, directions and addresses are kept: no payload beyond the Host header and request line.
    pub async fn capture_domains(&self, sid: &str, seconds: u32) -> Result<crate::traffic::CaptureReport> {
        let secs = seconds.clamp(crate::traffic::MIN_CAPTURE, crate::traffic::MAX_CAPTURE);
        let s = self.session(sid).await?;
        let script = crate::traffic::capture_script(secs);
        let timeout = std::time::Duration::from_secs(u64::from(secs) + 30);
        let o = self
            .system_exec_quiet(&s, "traffic.capture", &format!("{secs}s"), &script, timeout)
            .await?;
        if !o.ok() {
            let text = o.stderr.trim().to_string();
            return Err(match o.exit_code {
                3 if !text.is_empty() => Error::InvalidInput(text),
                code => Error::Remote {
                    code,
                    stderr: o.combined().trim().to_string(),
                },
            });
        }
        Ok(crate::traffic::parse_capture(&o.stdout, secs))
    }

    // ---------- Docker images and volumes ----------

    pub async fn docker_storage(&self, sid: &str) -> Result<Storage> {
        let s = self.session(sid).await?;
        let (o, _) = s.exec_inspect(images::SCRIPT).await?;
        Ok(images::parse(&o.stdout))
    }

    /// A docker command for the images/volumes calls, recorded like container actions.
    async fn docker_audited(&self, s: &SshSession, action: &str, target: &str, args: &str) -> Result<ExecOutput> {
        match progress::with_output(s.docker_for(args, LONG)).await {
            Ok((cmd, o)) => {
                self.record_exec(s, Category::Docker, action, target, &cmd, &o);
                Ok(o)
            }
            Err(e) => {
                self.record_error(s, Category::Docker, action, target, None, &e);
                Err(e)
            }
        }
    }

    pub async fn image_action(&self, sid: &str, a: &ImageAction) -> Result<ImageResult> {
        let s = self.session(sid).await?;
        let (action, target) = images::describe(a);
        let args = images::action_args(a).map_err(|e| self.refused_as(&s, Category::Docker, action, &target, e))?;
        progress::step(match a {
            ImageAction::Pull { reference } => format!("Pulling {reference} …"),
            ImageAction::Remove { .. } => "Removing the image …".into(),
            _ => "Cleaning up …".into(),
        });
        let o = self.docker_audited(&s, action, &target, &args).await?;
        if !o.ok() {
            let text = o.combined();
            let why = if text.contains("being used") || text.contains("conflict") {
                "a container uses this image; remove the container first (Docker tab)".to_string()
            } else if text.contains("pull access denied") || text.contains("not found") || text.contains("manifest unknown") {
                format!("the registry has no image called {target}, or it needs a login (docker login on the server)")
            } else {
                text.trim().to_string()
            };
            return Err(Error::Remote {
                code: o.exit_code,
                stderr: why,
            });
        }
        Ok(ImageResult {
            reclaimed: images::reclaimed(&o.stdout),
            output: o.stdout,
            storage: self.docker_storage(sid).await?,
        })
    }

    /// Remove stopped containers, images, networks and build cache, as chosen. Never volumes.
    /// Each command is audited on its own.
    pub async fn docker_prune(&self, sid: &str, choice: &images::PruneChoice) -> Result<PruneResult> {
        let s = self.session(sid).await?;
        let steps = images::prune_steps(choice).map_err(|e| self.refused_as(&s, Category::Docker, "docker.prune", "nothing", e))?;
        let (mut reclaimed, mut failed, count) = (0, Vec::new(), steps.len());
        for step in steps {
            progress::step(format!("Removing {} …", step.what));
            let target = match choice.older_hours {
                Some(h) => format!("{} older than {h} h", step.what),
                None => step.what.to_string(),
            };
            match self.docker_audited(&s, step.action, &target, &step.args).await {
                Ok(o) if o.ok() => reclaimed += images::reclaimed(&o.stdout).unwrap_or(0),
                Ok(o) => failed.push(format!("{}: {}", step.what, o.combined().trim())),
                Err(e @ (Error::Cancelled | Error::NotConnected(_))) => return Err(e),
                Err(e) => failed.push(format!("{}: {e}", step.what)),
            }
        }
        if failed.len() == count {
            return Err(Error::Remote {
                code: 1,
                stderr: failed.join("\n"),
            });
        }
        progress::step("Measuring again …");
        Ok(PruneResult {
            reclaimed,
            failed,
            storage: self.docker_storage(sid).await?,
        })
    }

    /// Remove one volume and the data in it. Refused while any container,
    /// running or stopped, uses it.
    pub async fn remove_volume(&self, sid: &str, name: &str) -> Result<Storage> {
        let s = self.session(sid).await?;
        const ACTION: &str = "docker.volume.rm";
        let args = images::volume_rm_args(name).map_err(|e| self.refused_as(&s, Category::Docker, ACTION, name, e))?;
        let st = self.docker_storage(sid).await?;
        match st.volumes.iter().find(|v| v.name == name) {
            None => {
                return Err(self.refused_as(
                    &s,
                    Category::Docker,
                    ACTION,
                    name,
                    Error::NotFound(format!("there is no volume called {name}")),
                ))
            }
            Some(v) if !v.used_by.is_empty() => {
                let e = Error::InvalidInput(format!(
                    "{} uses this volume; remove the container first, or its data would be gone while it still needs it",
                    v.used_by.join(", ")
                ));
                return Err(self.refused_as(&s, Category::Docker, ACTION, name, e));
            }
            Some(_) => {}
        }
        self.docker_audited(&s, ACTION, name, &args).await?.check()?;
        self.docker_storage(sid).await
    }

    // ---------- System: name, time zone, time sync ----------

    pub async fn system_settings(&self, sid: &str) -> Result<SystemSettings> {
        let s = self.session(sid).await?;
        let (o, _) = s.exec_inspect(system::SCRIPT).await?;
        let mut st = system::parse(&o.stdout);
        if st.now > 0 {
            st.skew_secs = Some(st.now - chrono::Utc::now().timestamp());
        }
        Ok(st)
    }

    pub async fn set_hostname(&self, sid: &str, name: &str) -> Result<SystemSettings> {
        let s = self.session(sid).await?;
        let cmd = system::hostname_command(name).map_err(|e| self.refused_as(&s, Category::Config, "system.hostname", name, e))?;
        self.system_exec(&s, "system.hostname", name.trim(), &cmd, SHORT).await?.check()?;
        self.system_settings(sid).await
    }

    pub async fn set_timezone(&self, sid: &str, tz: &str) -> Result<SystemSettings> {
        let s = self.session(sid).await?;
        let cmd = system::timezone_command(tz).map_err(|e| self.refused_as(&s, Category::Config, "system.timezone", tz, e))?;
        self.system_exec(&s, "system.timezone", tz.trim(), &cmd, SHORT).await?.check()?;
        self.system_settings(sid).await
    }

    pub async fn set_time_sync(&self, sid: &str, on: bool) -> Result<SystemSettings> {
        let s = self.session(sid).await?;
        let o = self
            .system_exec(&s, "system.ntp", if on { "on" } else { "off" }, system::ntp_command(on), SHORT)
            .await?;
        if !o.ok() {
            let text = o.combined();
            return Err(match system::ntp_hint(&text) {
                Some(h) => Error::InvalidInput(h.into()),
                None => Error::Remote {
                    code: o.exit_code,
                    stderr: text.trim().to_string(),
                },
            });
        }
        self.system_settings(sid).await
    }

    // ---------- SOCKS proxy ----------

    /// A SOCKS5 proxy on 127.0.0.1 through this server (port 1080 when free).
    pub async fn open_socks_proxy(&self, sid: &str, local_port: Option<u16>, label: Option<String>) -> Result<TunnelInfo> {
        let s = self.session(sid).await?;
        let r = async {
            let listener = match local_port {
                Some(_) => tunnels::bind_local(local_port, 0).await?,
                None => tunnels::bind_local(None, tunnels::SOCKS_PORT).await?,
            };
            let mut t = tunnels::start_socks(s.clone(), listener, label)?;
            t.info.session_id = sid.to_string();
            Ok::<_, Error>(t)
        }
        .await;
        let target = format!(
            "localhost:{} → SOCKS proxy",
            r.as_ref().map(|t| t.info.local_port).unwrap_or(local_port.unwrap_or(0))
        );
        match r {
            Ok(t) => {
                self.record(
                    Some(&s),
                    NewEvent {
                        category: Some(Category::Connection),
                        action: "tunnel.socks".into(),
                        target: Some(target),
                        ..Default::default()
                    },
                );
                let info = t.info();
                self.tunnels.lock().await.insert(info.id.clone(), t);
                Ok(info)
            }
            Err(e) => {
                self.record_error(&s, Category::Connection, "tunnel.socks", &target, None, &e);
                Err(e)
            }
        }
    }

    // ---------- service limits ----------

    pub async fn service_limits(&self, sid: &str, unit: &str) -> Result<LimitsState> {
        let s = self.session(sid).await?;
        let unit = limits::unit_name(unit)?;
        let (o, _) = s.exec_inspect(&limits::state_script(&unit)).await?;
        Ok(limits::parse_state(&unit, &o.stdout))
    }

    /// Write Orbital's limits drop-in for `unit` with exactly `wanted` (none
    /// removes it). sshd and the login services need `force`: a cap that
    /// kills them ends every SSH login.
    pub async fn set_service_limits(&self, sid: &str, unit: &str, wanted: &Limits, restart: bool, force: bool) -> Result<LimitsState> {
        let s = self.session(sid).await?;
        const ACTION: &str = "service.limits";
        let unit = limits::unit_name(unit).map_err(|e| self.refused_as(&s, Category::Service, ACTION, unit, e))?;
        let l = limits::validate(wanted).map_err(|e| self.refused_as(&s, Category::Service, ACTION, &unit, e))?;
        if limits::risky(&unit) && !l.is_empty() && !force {
            let e = Error::PreflightFailed {
                check: "your access".into(),
                output: format!(
                    "{unit} carries SSH logins (or the sessions behind them): if a limit stops or kills it, nobody can log in until the server is rebooted from your provider's console."
                ),
            };
            return Err(self.refused_as(&s, Category::Service, ACTION, &unit, e));
        }
        let content = limits::render(&l);
        let script = limits::apply_script(&unit, l.is_empty(), restart);
        let sent = s.privileged_command(&script);
        let input = (!l.is_empty()).then_some(content.as_bytes());
        progress::step(format!("Writing the limits for {unit} …"));
        let o = match progress::with_output(s.exec_privileged_with(&script, input, SHORT)).await {
            Ok(o) => {
                self.record_exec(&s, Category::Service, ACTION, &unit, &sent, &o);
                o
            }
            Err(e) => {
                self.record_error(&s, Category::Service, ACTION, &unit, Some(sent), &e);
                return Err(e);
            }
        };
        if !o.ok() {
            return Err(Error::Remote {
                code: o.exit_code,
                stderr: match o.exit_code {
                    3 => "a limits file Orbital didn't write is in the way; change it in the editor".into(),
                    4 => format!(
                        "systemd refused the limits, so the previous ones were put back:\n{}",
                        o.stderr.trim()
                    ),
                    _ => o.combined().trim().to_string(),
                },
            });
        }
        self.service_limits(sid, &unit).await
    }

    // ---------- container limits ----------

    pub async fn container_limits(&self, sid: &str, id: &str) -> Result<crate::containerlimits::ContainerLimitsState> {
        let v = self.session(sid).await?.inspect_container(id).await?;
        Ok(crate::containerlimits::read(&v))
    }

    /// Change a container's memory/CPU caps and restart policy live (`docker update`).
    pub async fn set_container_limits(
        &self,
        sid: &str,
        id: &str,
        limits: &crate::containerlimits::ContainerLimits,
    ) -> Result<crate::containerlimits::ContainerLimitsState> {
        let s = self.session(sid).await?;
        const ACTION: &str = "docker.update";
        let args = crate::containerlimits::update_args(id, limits).map_err(|e| self.refused_as(&s, Category::Docker, ACTION, id, e))?;
        let current = crate::containerlimits::read(&s.inspect_container(id).await?).limits;
        if let Some(why) = crate::containerlimits::removal_refused(&current, limits) {
            return Err(self.refused_as(&s, Category::Docker, ACTION, id, Error::InvalidInput(why)));
        }
        let o = self.docker_audited(&s, ACTION, id, &args).await?;
        if !o.ok() {
            let text = o.combined();
            let why = if text.contains("Minimum memory limit") {
                "Docker needs at least 6 MB".to_string()
            } else if text.contains("kernel does not support") || text.contains("swap limit capabilities") {
                format!("this server's kernel can't limit that (cgroup support missing): {}", text.trim())
            } else {
                text.trim().to_string()
            };
            return Err(Error::Remote {
                code: o.exit_code,
                stderr: why,
            });
        }
        self.container_limits(sid, id).await
    }

    // ---------- scheduled restart ----------

    /// Restart the server later (`shutdown -r`), telling logged-in users.
    pub async fn schedule_reboot(&self, sid: &str, when: &system::RebootWhen, message: &str) -> Result<SystemSettings> {
        let s = self.session(sid).await?;
        const ACTION: &str = "server.reboot.schedule";
        let target = match when {
            system::RebootWhen::InMinutes { minutes } => format!("in {minutes} min"),
            system::RebootWhen::At { time } => format!("at {time}"),
        };
        let cmd = system::reboot_command(when, message).map_err(|e| self.refused_as(&s, Category::Command, ACTION, &target, e))?;
        let o = self.system_exec(&s, ACTION, &target, &cmd, SHORT).await?;
        if !o.ok() {
            let text = o.combined();
            return Err(match system::shutdown_hint(&text) {
                Some(h) => Error::InvalidInput(h.into()),
                None => Error::Remote {
                    code: o.exit_code,
                    stderr: text.trim().to_string(),
                },
            });
        }
        self.system_settings(sid).await
    }

    pub async fn cancel_reboot(&self, sid: &str) -> Result<SystemSettings> {
        let s = self.session(sid).await?;
        self.system_exec(&s, "server.reboot.cancel", &s.profile.host, system::CANCEL_REBOOT, SHORT)
            .await?
            .check()?;
        self.system_settings(sid).await
    }

    // ---------- testing a connection ----------

    /// Try settings that aren't saved: reach the server, check its key and
    /// sign in, then disconnect. Saves nothing (a host key only when the user
    /// confirmed it in `opts`). A saved secret is used only if the settings
    /// sign in exactly as the saved profile does ([`profiles::draft_route`]).
    pub async fn test_connection(
        &self,
        saved: Option<&str>,
        input: profiles::ProfileInput,
        opts: ConnectOptions,
    ) -> Result<ConnectionTest> {
        // Whatever the caller asks, a test remembers nothing and has one typed secret: the target's.
        let opts = ConnectOptions {
            remember: false,
            hop_secrets: Default::default(),
            ..opts
        };
        let route = profiles::draft_route(&self.db, saved, input)?;
        let draft = route.last().cloned().ok_or_else(|| Error::InvalidInput("empty route".into()))?;
        let target = format!("{}@{}:{}", draft.username, draft.host, draft.port);
        let accepted = opts.accept_fingerprint.clone();
        let (pin_host, pin_port) = opts.accept_host.clone().unwrap_or((draft.host.clone(), draft.port));
        let t = Instant::now();
        let res = async {
            if !draft.protocol.is_ssh() {
                self.open_storage(&draft, &opts).await?;
                return Ok(vec![]);
            }
            let _unlock = self.unlock_for(&route, &opts).await?;
            let secrets: &dyn SecretStore = self.secrets.as_ref();
            let s = SshSession::connect_route(self.db.clone(), secrets, route, opts).await?;
            let via = s.via();
            s.close().await;
            Ok(via)
        }
        .await;
        self.record_trust(saved, &target, &pin_host, pin_port, accepted.as_deref())?;
        let ms = t.elapsed().as_millis() as i64;
        let (category, outcome) = res
            .as_ref()
            .map_or_else(connect_outcome, |_: &Vec<String>| (Category::Connection, Outcome::Success));
        self.record(
            None,
            NewEvent {
                category: Some(category),
                action: "session.test".into(),
                profile_id: saved.map(String::from),
                server: Some(target.clone()),
                target: Some(target),
                outcome: Some(outcome),
                duration_ms: Some(ms),
                details: res
                    .as_ref()
                    .err()
                    .map(|e| serde_json::json!({ "error": e.to_string(), "kind": e.kind() })),
                ..Default::default()
            },
        );
        res.map(|via| ConnectionTest { ms, via })
    }
}
