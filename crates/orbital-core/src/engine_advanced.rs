//! Engine calls for kernel tuning, SSH hardening, the security audit, the
//! SQL console and terminal recordings. A child module of `engine`, so it
//! uses the same audit plumbing.

use super::*;
use crate::shell::quote;
use std::collections::BTreeMap;

const APPLY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

impl Engine {
    // ---------- blocking an address for good (Fail2ban tab) ----------

    /// Orbital's permanent blocks and whether the firewall (ufw or firewalld) can enforce them.
    pub async fn blocked_addresses(&self, sid: &str) -> Result<crate::firewall::BlockList> {
        let s = self.session(sid).await?;
        let ufw = match s.ufw_status().await {
            Ok(st) => Some(crate::firewall::block_list(true, Some(&st))),
            Err(Error::NotFound(_)) => None,
            Err(e) => return Err(e),
        };
        match ufw {
            Some(b) if b.active => Ok(b),
            other => match s.firewalld_status().await {
                Ok(st) => Ok(crate::firewall::BlockList {
                    installed: true,
                    active: st.active,
                    addresses: crate::firewalld::blocked(&st),
                }),
                Err(Error::NotFound(_)) => Ok(other.unwrap_or_else(|| crate::firewall::block_list(false, None))),
                Err(e) => Err(e),
            },
        }
    }

    /// Block `ip` in the firewall until unblocked: a fail2ban ban ends after
    /// the jail's ban time. The connection's own address is refused with no
    /// override, and a block is refused while no firewall is on (it would
    /// do nothing).
    pub async fn block_address(&self, sid: &str, ip: &str) -> Result<crate::firewall::BlockList> {
        let s = self.session(sid).await?;
        const ACTION: &str = "firewall.block";
        let target = ip.trim().to_string();
        let cmd = crate::firewall::block_command(ip).map_err(|e| self.refused(&s, ACTION, &target, e))?;
        if let (Some(client), Ok(asked)) = (s.ssh_connection().await.0, target.parse::<std::net::IpAddr>()) {
            if client == asked {
                let e = Error::PreflightFailed {
                    check: "SSH access".into(),
                    output: format!("{target} is the address this connection comes from; blocking it would lock you out."),
                };
                return Err(self.refused(&s, ACTION, &target, e));
            }
        }
        let cmd = match self.blocker(&s).await {
            Ok(engine_firewalld::Blocker::Ufw) => Ok(cmd),
            Ok(engine_firewalld::Blocker::Firewalld(_)) => crate::firewalld::block_command(ip, true),
            Ok(engine_firewalld::Blocker::None(why)) => Err(Error::InvalidInput(why.into())),
            Err(e) => Err(e),
        }
        .map_err(|e| self.refused(&s, ACTION, &target, e))?;
        self.security_exec(&s, ACTION, &target, &cmd).await?.check()?;
        self.blocked_addresses(sid).await
    }

    pub async fn unblock_address(&self, sid: &str, ip: &str) -> Result<crate::firewall::BlockList> {
        let s = self.session(sid).await?;
        const ACTION: &str = "firewall.unblock";
        let target = ip.trim().to_string();
        let cmd = crate::firewall::unblock_command(ip).map_err(|e| self.refused(&s, ACTION, &target, e))?;
        let cmd = match self.blocker(&s).await {
            Ok(engine_firewalld::Blocker::Firewalld(_)) => crate::firewalld::block_command(ip, false)?,
            _ => cmd,
        };
        self.security_exec(&s, ACTION, &target, &cmd).await?.check()?;
        self.blocked_addresses(sid).await
    }

    /// WireGuard peers, OpenVPN clients and tunnel interfaces (read-only).
    pub async fn tunnels(&self, sid: &str) -> Result<crate::vpn::Tunnels> {
        self.session(sid).await?.tunnels().await
    }

    pub async fn connections(&self, sid: &str) -> Result<crate::connections::Connections> {
        self.session(sid).await?.connections().await
    }

    /// Close a port to everyone in the firewall (or open it again). The port SSH uses
    /// is refused, with no override: it would lock everyone out.
    pub async fn block_port(&self, sid: &str, port: u16, protocol: &str, block: bool) -> Result<()> {
        let s = self.session(sid).await?;
        let action = if block { "firewall.block_port" } else { "firewall.unblock_port" };
        let target = format!("{port}/{protocol}");
        let cmd = crate::firewall::port_block_command(port, protocol, block).map_err(|e| self.refused(&s, action, &target, e))?;
        if block {
            let (_, server_port) = s.ssh_connection().await;
            if protocol == "tcp" && (port == s.profile.port || Some(port) == server_port || port == 22) {
                let e = Error::PreflightFailed {
                    check: "SSH access".into(),
                    output: format!("SSH uses port {port}; blocking it would lock you out."),
                };
                return Err(self.refused(&s, action, &target, e));
            }
        }
        let cmd = match self.blocker(&s).await {
            Ok(engine_firewalld::Blocker::Ufw) => Ok(cmd),
            Ok(engine_firewalld::Blocker::Firewalld(st)) => crate::firewalld::port_block_command(&st.outside_zone, port, protocol, block),
            Ok(engine_firewalld::Blocker::None(why)) if block => Err(Error::InvalidInput(why.into())),
            Ok(engine_firewalld::Blocker::None(_)) => Ok(cmd),
            Err(e) => Err(e),
        }
        .map_err(|e| self.refused(&s, action, &target, e))?;
        self.security_exec(&s, action, &target, &cmd).await?.check()?;
        Ok(())
    }

    // ---------- kernel tuning ----------

    pub async fn kernel_report(&self, sid: &str) -> Result<crate::kernel::KernelReport> {
        let s = self.session(sid).await?;
        let (o, _) = s.exec_inspect(&crate::kernel::read_script()).await?;
        Ok(crate::kernel::parse(&o.stdout))
    }

    /// Write Orbital's sysctl file with exactly `values` and load it. An empty
    /// map removes the file. A refused value puts the previous file back.
    pub async fn kernel_apply(&self, sid: &str, values: &BTreeMap<String, String>) -> Result<crate::kernel::KernelReport> {
        let s = self.session(sid).await?;
        let content = crate::kernel::render(values)?;
        let keys: Vec<&str> = values.keys().map(String::as_str).collect();
        let script = crate::kernel::apply_script(&keys)?;
        let target = if values.is_empty() {
            format!("{} (removed)", crate::kernel::FILE)
        } else {
            values.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(", ")
        };
        let o = self
            .system_exec_with(&s, "kernel.apply", &target, &script, Some(content.as_bytes()), APPLY_TIMEOUT)
            .await?;
        if !o.ok() {
            if let Some(k) = crate::kernel::unknown_key(&o.stdout) {
                return Err(Error::InvalidInput(format!("{k} doesn't exist on this server's kernel")));
            }
            return Err(Error::Remote {
                code: o.exit_code,
                stderr: format!(
                    "the kernel refused a value, so the previous settings were put back:\n{}",
                    o.combined().trim()
                ),
            });
        }
        self.kernel_report(sid).await
    }
}

impl Engine {
    // ---------- SSH hardening ----------

    pub async fn harden_state(&self, sid: &str) -> Result<crate::harden::HardenState> {
        let s = self.session(sid).await?;
        let (o, _) = s.exec_inspect(crate::harden::STATE_SCRIPT).await?;
        Ok(crate::harden::parse_state(&o.stdout))
    }

    /// Who this connection is, for the lock-out check.
    async fn ssh_access(&self, sid: &str) -> Result<crate::harden::Access> {
        let s = self.session(sid).await?;
        let keys = self.authorized_keys(sid).await.map(|k| k.keys).unwrap_or_default();
        Ok(crate::harden::Access {
            password_login: s.profile.auth_method == AuthMethod::Password,
            root: s.profile.username == "root",
            key_from_here: keys.iter().any(|k| k.on_this_computer),
        })
    }

    /// Write Orbital's sshd drop-in with exactly `choices` (empty removes it),
    /// test it with `sshd -t` and reload sshd. Refused with `PreflightFailed`
    /// when it would lock this connection out, unless `force`.
    pub async fn harden_ssh(&self, sid: &str, choices: &BTreeMap<String, String>, force: bool) -> Result<crate::harden::HardenResult> {
        let s = self.session(sid).await?;
        let state = self.harden_state(sid).await?;
        if !state.includes_dropins && !choices.is_empty() {
            return Err(Error::InvalidInput(
                "this server's sshd_config doesn't read /etc/ssh/sshd_config.d (no Include line, OpenSSH before 8.2). \
                 Change the settings in sshd_config in the editor instead."
                    .into(),
            ));
        }
        let content = crate::harden::render(choices)?;
        let target = if choices.is_empty() {
            format!("{} (removed)", crate::harden::DROPIN)
        } else {
            choices.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", ")
        };
        if !force {
            if let Some(why) = crate::harden::lockout(choices, self.ssh_access(sid).await?) {
                let e = Error::PreflightFailed {
                    check: "your access".into(),
                    output: why,
                };
                self.record_error(&s, Category::Security, "sshd.harden", &target, None, &e);
                return Err(e);
            }
        }
        let script = crate::harden::apply_script(choices.is_empty());
        let sent = s.privileged_command(&script);
        let o = match s.exec_privileged_with(&script, Some(content.as_bytes()), APPLY_TIMEOUT).await {
            Ok(o) => o,
            Err(e) => {
                self.record_error(&s, Category::Security, "sshd.harden", &target, Some(sent), &e);
                return Err(e);
            }
        };
        // The effective settings sshd prints are long and not part of what was done.
        let shown = ExecOutput {
            stdout: o.stdout.split("@@effective").next().unwrap_or_default().to_string(),
            ..o.clone()
        };
        self.record_exec(&s, Category::Security, "sshd.harden", &target, &sent, &shown);
        if !o.ok() {
            return Err(Error::Remote {
                code: o.exit_code,
                stderr: format!(
                    "sshd wouldn't start with these settings, so nothing changed:\n{}",
                    shown.stdout.trim()
                ),
            });
        }
        Ok(crate::harden::HardenResult {
            not_in_effect: crate::harden::not_in_effect(choices, &o.stdout),
            state: self.harden_state(sid).await?,
        })
    }
}

impl Engine {
    // ---------- security audit ----------

    /// The read-only security scan (as root when sudo works).
    pub async fn security_audit(&self, sid: &str) -> Result<crate::secaudit::AuditReport> {
        let s = self.session(sid).await?;
        progress::step("Scanning accounts, permissions and open ports …");
        let (o, root) = s.exec_inspect(crate::secaudit::SCRIPT).await?;
        Ok(crate::secaudit::parse(&o.stdout, root))
    }
}

impl Engine {
    // ---------- SQL console ----------

    /// Run `query` against `db` on the server or in `container`. The query
    /// travels on stdin; the activity log gets its kind, size and hash only.
    pub async fn sql_query(
        &self,
        sid: &str,
        kind: crate::databases::DbKind,
        container: Option<&str>,
        db: &str,
        query: &str,
        read_only: bool,
    ) -> Result<crate::sqlconsole::SqlResult> {
        use crate::sqlconsole as sq;
        let s = self.session(sid).await?;
        sq::validate_query(query)?;
        let script = sq::script(kind, db, read_only)?;
        let timeout = std::time::Duration::from_secs(300);
        let started = Instant::now();
        let r = match container {
            Some(c) => {
                crate::shell::validate_container(c)?;
                let cmd = format!(
                    "docker exec -i -- {} sh -c {}",
                    quote(c),
                    quote(&format!("{}{script}", crate::docker::CONTAINER_PRELUDE))
                );
                match s.exec_with_input(&cmd, Some(query.as_bytes()), timeout).await {
                    Ok(o) if crate::docker::is_socket_denied(&o) && s.elevation_needed() => {
                        s.exec_privileged_with(&cmd, Some(query.as_bytes()), timeout).await
                    }
                    other => other,
                }
            }
            None if s.elevation_needed() => s.exec_privileged_with(&script, Some(query.as_bytes()), timeout).await,
            None => s.exec_with_input(&script, Some(query.as_bytes()), timeout).await,
        };
        let ms = started.elapsed().as_millis() as i64;
        let parsed = r.and_then(|o| sq::parse(kind, &o.stdout, ms));
        let (outcome, error) = match &parsed {
            Ok(res) if res.error.is_none() => (Outcome::Success, None),
            Ok(res) => (Outcome::Failure, res.error.clone()),
            Err(e) => (Outcome::Failure, Some(e.to_string())),
        };
        self.record(
            Some(&s),
            NewEvent {
                category: Some(Category::Command),
                action: "sql.query".into(),
                target: Some(format!(
                    "{} {db}{}{}",
                    kind.label(),
                    container.map(|c| format!(" in {c}")).unwrap_or_default(),
                    if read_only { " (read-only)" } else { "" }
                )),
                outcome: Some(outcome),
                duration_ms: Some(ms),
                details: Some(serde_json::json!({
                    "statement": sq::statement(query),
                    "bytes": query.len(),
                    "sha256": sq::fingerprint(query),
                    "readOnly": read_only,
                    "error": error.map(|e| e.chars().take(300).collect::<String>()),
                })),
                ..Default::default()
            },
        );
        parsed
    }
}

impl Engine {
    // ---------- terminal recordings ----------

    /// Open a terminal like [`Engine::open_terminal`], recording its output to
    /// a `.cast` file in the data folder.
    #[allow(clippy::too_many_arguments)]
    pub async fn open_recorded_terminal<F>(
        &self,
        sid: &str,
        cols: u32,
        rows: u32,
        cwd: Option<String>,
        as_root: bool,
        launch: crate::terminal::Launch,
        sink: F,
    ) -> Result<String>
    where
        F: Fn(TermEvent) + Send + Sync + 'static,
    {
        let tid = self.open_terminal(sid, cols, rows, cwd, as_root, launch, sink).await?;
        if let Err(e) = self.set_recording(&tid, true).await {
            let _ = self.terminal_close(&tid).await;
            return Err(e);
        }
        Ok(tid)
    }

    /// Start or stop recording a terminal that is already open.
    pub async fn set_recording(&self, tid: &str, on: bool) -> Result<()> {
        let sid = self.terminal_session(tid).await?;
        let s = self.session(&sid).await?;
        let tap = crate::recording::tap(tid).ok_or_else(|| Error::NotFound(format!("terminal {tid}")))?;
        let (action, name) = if on {
            let (name, new) = tap.start(crate::recording::dir()?)?;
            if !new {
                return Ok(());
            }
            ("terminal.record", name)
        } else {
            let Some(name) = tap.stop() else { return Ok(()) };
            ("terminal.record_stop", name)
        };
        self.record(
            Some(&s),
            NewEvent {
                category: Some(Category::Terminal),
                action: action.into(),
                target: Some(name),
                outcome: Some(Outcome::Success),
                ..Default::default()
            },
        );
        Ok(())
    }

    pub fn recordings(&self) -> Result<Vec<crate::recording::RecordingInfo>> {
        Ok(crate::recording::list(crate::recording::dir()?))
    }

    /// The whole `.cast` file, to play back.
    pub fn read_recording(&self, name: &str) -> Result<String> {
        let path = crate::recording::dir()?.join(crate::recording::check_name(name)?);
        let meta = std::fs::metadata(&path)?;
        if meta.len() > 64 * 1024 * 1024 {
            return Err(Error::InvalidInput("this recording is too large to play here".into()));
        }
        Ok(std::fs::read_to_string(path)?)
    }

    pub fn delete_recording(&self, name: &str) -> Result<()> {
        let path = crate::recording::dir()?.join(crate::recording::check_name(name)?);
        std::fs::remove_file(path)?;
        self.record(
            None,
            NewEvent {
                category: Some(Category::Terminal),
                action: "terminal.recording_delete".into(),
                target: Some(name.into()),
                outcome: Some(Outcome::Success),
                ..Default::default()
            },
        );
        Ok(())
    }
}

impl Engine {
    // ---------- processes ----------

    pub async fn processes(&self, sid: &str) -> Result<Vec<crate::procs::Proc>> {
        let s = self.session(sid).await?;
        let (o, _) = s.exec_inspect(crate::procs::LIST_SCRIPT).await?;
        Ok(crate::procs::parse_list(&o.stdout))
    }

    pub async fn process_detail(&self, sid: &str, pid: u32) -> Result<crate::procs::ProcDetail> {
        let s = self.session(sid).await?;
        let (o, _) = s.exec_inspect(&crate::procs::detail_script(pid)).await?;
        crate::procs::parse_detail(pid, &o.stdout)
    }

    /// The process's name, or NotFound when it has ended.
    async fn process_name(&self, s: &SshSession, pid: u32) -> Result<String> {
        let (o, _) = s.exec_inspect(&format!("ps -o comm= -p {pid}")).await?;
        let name = o.stdout.trim().to_string();
        if name.is_empty() {
            return Err(Error::NotFound(format!("no process {pid} (it may have ended)")));
        }
        Ok(name)
    }

    /// Send a signal (as root when the profile allows). PID 1 and sshd are protected.
    pub async fn signal_process(&self, sid: &str, pid: u32, signal: crate::procs::Signal) -> Result<()> {
        let s = self.session(sid).await?;
        let name = self.process_name(&s, pid).await?;
        let target = format!("{name} (PID {pid}) {}", signal.name());
        crate::procs::check_target(pid, &name, Some(signal))
            .map_err(|e| self.refused_as(&s, Category::Command, "process.signal", &target, e))?;
        self.user_then_root(&s, "process.signal", &target, &crate::procs::signal_command(pid, signal))
            .await?
            .check()?;
        Ok(())
    }

    /// Run as the login user first (their own processes need no sudo, so no
    /// sudo password is asked for); only when that's refused and the profile
    /// allows elevation, again with sudo. Recorded either way.
    async fn user_then_root(&self, s: &SshSession, action: &str, target: &str, cmd: &str) -> Result<ExecOutput> {
        let o = s.exec_with_input(cmd, None, APPLY_TIMEOUT).await?;
        if o.ok() || !s.elevation_needed() {
            self.record_exec(s, Category::Command, action, target, cmd, &o);
            return Ok(o);
        }
        self.system_exec(s, action, target, cmd, APPLY_TIMEOUT).await
    }

    /// Change a process's priority (nice -20 … 19).
    pub async fn renice_process(&self, sid: &str, pid: u32, nice: i32) -> Result<()> {
        let s = self.session(sid).await?;
        let name = self.process_name(&s, pid).await?;
        let target = format!("{name} (PID {pid}) nice {nice}");
        crate::procs::check_target(pid, &name, None).map_err(|e| self.refused_as(&s, Category::Command, "process.renice", &target, e))?;
        let cmd = crate::procs::renice_command(pid, nice)?;
        self.user_then_root(&s, "process.renice", &target, &cmd).await?.check()?;
        Ok(())
    }

    // ---------- disks ----------

    pub async fn disk_report(&self, sid: &str) -> Result<crate::disks::DiskReport> {
        let s = self.session(sid).await?;
        let (o, _) = s.exec_inspect(crate::disks::SCRIPT).await?;
        Ok(crate::disks::parse(&o.stdout))
    }

    // ---------- compare folders ----------

    /// How two folders differ, on one server or two (read-only; sizes decide).
    pub async fn compare_folders(&self, a_sid: &str, a_dir: &str, b_sid: &str, b_dir: &str) -> Result<crate::foldercompare::FolderDiff> {
        use crate::foldercompare as fc;
        let (ca, cb) = (fc::command(a_dir)?, fc::command(b_dir)?);
        let (a, b) = (self.session(a_sid).await?, self.session(b_sid).await?);
        let ((oa, _), (ob, _)) = tokio::try_join!(a.exec_inspect(&ca), b.exec_inspect(&cb))?;
        Ok(fc::diff(&fc::parse(&oa.stdout), &fc::parse(&ob.stdout)))
    }

    // ---------- config history ----------

    /// Every file safe save has kept earlier versions of on the server (read-only).
    pub async fn config_history(&self, sid: &str) -> Result<crate::confighistory::ConfigHistory> {
        let s = self.session(sid).await?;
        let (o, _) = s.exec_inspect(crate::confighistory::SCRIPT).await?;
        Ok(crate::confighistory::parse(&o.stdout))
    }

    /// What differs between two connected servers. Reads only.
    pub async fn compare_servers(&self, left: &str, right: &str) -> Result<Vec<crate::compare::Section>> {
        let (a, b) = (self.session(left).await?, self.session(right).await?);
        if a.profile.id == b.profile.id {
            return Err(Error::InvalidInput("choose two different servers".into()));
        }
        let (a, b) = tokio::try_join!(a.exec_inspect(crate::compare::SCRIPT), b.exec_inspect(crate::compare::SCRIPT))?;
        Ok(crate::compare::diff(
            &crate::compare::parse(&a.0.stdout),
            &crate::compare::parse(&b.0.stdout),
        ))
    }

    /// Works out why a website on a connected server isn't answering. Reads only: the
    /// server is asked with one script, and the site itself from this computer.
    pub async fn diagnose_site(&self, sid: &str, address: &str) -> Result<crate::diagnose::Diagnosis> {
        let trimmed = address.trim();
        let trimmed = trimmed
            .strip_prefix("https://")
            .or_else(|| trimmed.strip_prefix("http://"))
            .unwrap_or(trimmed);
        let host = trimmed.split('/').next().unwrap_or_default().to_ascii_lowercase();
        let host = crate::netcheck::validate_host(&host)?.to_string();
        if host.contains(':') || !host.contains('.') {
            return Err(Error::InvalidInput("enter a domain name, like example.com".into()));
        }
        let s = self.session(sid).await?;
        let script = crate::diagnose::script(&host);
        let lookup = |name: String| async move {
            let found = tokio::time::timeout(std::time::Duration::from_secs(8), tokio::net::lookup_host((name, 443u16))).await;
            let mut out: Vec<String> = match found {
                Ok(Ok(addrs)) => addrs.map(|a| a.ip().to_string()).collect(),
                _ => Vec::new(),
            };
            out.sort();
            out.dedup();
            out
        };
        let answer = async {
            let client = reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(12))
                .danger_accept_invalid_certs(true)
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|e| e.to_string())?;
            match client.get(format!("https://{host}/")).send().await {
                Ok(r) => Ok(r.status().as_u16()),
                Err(first) => match client.get(format!("http://{host}/")).send().await {
                    Ok(r) => Ok(r.status().as_u16()),
                    Err(_) if first.is_timeout() => Err("timed out".to_string()),
                    Err(_) => Err("the connection failed".to_string()),
                },
            }
        };
        let (facts, addresses, server_addresses, answer, tls) = tokio::join!(
            s.exec_inspect(&script),
            lookup(host.clone()),
            lookup(s.profile.host.clone()),
            answer,
            crate::tlsinspect::inspect(&host, 443)
        );
        let outside = crate::diagnose::Outside {
            addresses,
            server_addresses,
            answer: Some(answer),
            certificate: tls.ok().map(|t| {
                if t.trusted {
                    None
                } else {
                    Some(t.problem.unwrap_or_else(|| "it isn't trusted".into()))
                }
            }),
        };
        Ok(crate::diagnose::judge(&host, &outside, &crate::diagnose::parse(&facts?.0.stdout)))
    }

    // ---------- does the backup restore? ----------

    /// The last restore test of each backup job on the server.
    pub async fn backup_checks(&self, sid: &str) -> Result<Vec<crate::backupcheck::BackupCheck>> {
        let s = self.session(sid).await?;
        let (o, _) = s.exec_inspect(crate::backupcheck::LIST_SCRIPT).await?;
        Ok(crate::backupcheck::parse_list(&o.stdout))
    }

    async fn install_backup_check(&self, s: &crate::ssh::SshSession, job: &crate::backups::BackupJob) -> Result<String> {
        let (path, _) = crate::backupcheck::paths(&job.id)?;
        let script = crate::backupcheck::script_in(job, crate::backups::BACKUP_DIR)?;
        let cmd = crate::backups::write_command(&path, "700");
        s.exec_privileged_with(&cmd, Some(script.as_bytes()), std::time::Duration::from_secs(30))
            .await?
            .check()?;
        Ok(path)
    }

    async fn backup_job(&self, sid: &str, id: &str) -> Result<crate::backups::BackupJob> {
        self.backup_jobs(sid)
            .await?
            .into_iter()
            .find(|x| x.job.id == id)
            .map(|x| x.job)
            .ok_or_else(|| Error::NotFound(format!("no backup job {id} on this server")))
    }

    /// Restores a job's newest backup into a throwaway place on the server and says whether
    /// that worked. Returns what was found, e.g. `restores, 42 tables`.
    pub async fn test_backup_restore(&self, sid: &str, id: &str) -> Result<String> {
        let job = self.backup_job(sid, id).await?;
        let s = self.session(sid).await?;
        let path = self.install_backup_check(&s, &job).await?;
        crate::progress::step("Restoring the newest backup into a throwaway place …");
        let o = self
            .system_exec(
                &s,
                "backup.verify",
                id,
                &crate::shell::quote(&path),
                std::time::Duration::from_secs(3 * 3600),
            )
            .await?
            .check()?;
        for line in o.stdout.lines() {
            if let Some(ok) = line.strip_prefix("@@ok ") {
                return Ok(ok.to_string());
            }
            if let Some(bad) = line.strip_prefix("@@fail ") {
                return Err(Error::Other(bad.to_string()));
            }
        }
        Err(Error::Other("the test ended without an answer".into()))
    }

    /// Turns the weekly restore test of a job on or off.
    pub async fn set_backup_check_weekly(&self, sid: &str, id: &str, weekly: bool) -> Result<()> {
        let job = self.backup_job(sid, id).await?;
        let s = self.session(sid).await?;
        let (_, cron) = crate::backupcheck::paths(id)?;
        let cmd = if weekly {
            self.install_backup_check(&s, &job).await?;
            let text = crate::backupcheck::cron_file(id)?;
            format!(
                "printf '%s' {} | {{ {}; }}",
                crate::shell::quote(&text),
                crate::backups::write_command(&cron, "644")
            )
        } else {
            format!("rm -f -- {}", crate::shell::quote(&cron))
        };
        self.system_exec(
            &s,
            if weekly { "backup.verify.on" } else { "backup.verify.off" },
            id,
            &cmd,
            std::time::Duration::from_secs(30),
        )
        .await?
        .check()?;
        Ok(())
    }

    // ---------- status page ----------

    pub async fn status_page(&self, sid: &str) -> Result<crate::statuspage::StatusPage> {
        let s = self.session(sid).await?;
        let o = s.exec(crate::statuspage::READ).await?;
        Ok(crate::statuspage::parse(&o.stdout))
    }

    /// Sets the server's status page up, or changes what it shows.
    pub async fn status_page_save(&self, sid: &str, spec: crate::statuspage::StatusSpec) -> Result<crate::statuspage::StatusPage> {
        use crate::statuspage as sp;
        let spec = sp::validate(&spec)?;
        let s = self.session(sid).await?;
        let check = s.exec(sp::PREFLIGHT).await?;
        if check.exit_code != 0 {
            return Err(Error::InvalidInput(check.stderr.trim().to_string()));
        }
        let limit = std::time::Duration::from_secs(180);
        s.exec_privileged_with(sp::WRITE_SCRIPT, Some(sp::SCRIPT.as_bytes()), limit)
            .await?
            .check()?;
        let json = serde_json::to_vec(&spec).map_err(|e| Error::Other(e.to_string()))?;
        let r = s.exec_privileged_with(sp::START, Some(&json), limit).await;
        match r {
            Ok(o) => {
                self.record_exec(&s, Category::Command, "statuspage.save", &spec.title, sp::START, &o);
                o.check()?;
            }
            Err(e) => {
                self.record_error(&s, Category::Command, "statuspage.save", &spec.title, None, &e);
                return Err(e);
            }
        }
        self.status_page(sid).await
    }

    /// Takes the status page off the server, with its history.
    pub async fn status_page_remove(&self, sid: &str) -> Result<()> {
        let s = self.session(sid).await?;
        self.system_exec(
            &s,
            "statuspage.remove",
            crate::statuspage::SITE_DIR,
            crate::statuspage::REMOVE,
            std::time::Duration::from_secs(60),
        )
        .await?
        .check()?;
        Ok(())
    }

    // ---------- deploy on push ----------

    pub async fn auto_deploy(&self, sid: &str, app_id: &str) -> Result<crate::autodeploy::AutoDeploy> {
        let s = self.session(sid).await?;
        let o = s.exec(&crate::autodeploy::status_command(app_id)?).await?;
        Ok(crate::autodeploy::parse_status(&o.stdout))
    }

    /// Makes the server deploy this app by itself whenever its branch gets a new commit.
    pub async fn auto_deploy_on(
        &self,
        sid: &str,
        app_id: &str,
        input: crate::autodeploy::AutoDeployInput,
    ) -> Result<crate::autodeploy::AutoDeploy> {
        let s = self.session(sid).await?;
        let app = crate::deploy::get_app(&self.db, app_id)?;
        if app.profile_id != s.profile.id {
            return Err(Error::InvalidInput("that app belongs to another server".into()));
        }
        let channel = match input.channel_id.as_deref().filter(|c| !c.is_empty()) {
            Some(id) => {
                let (chat, _, token) = self.watch_channel(id)?;
                Some((token, chat))
            }
            None => None,
        };
        let script = crate::autodeploy::install_script(
            &app,
            &s.profile.username,
            input.health_url.as_deref(),
            channel.as_ref().map(|(t, c)| (t.as_str(), c.as_str())),
        )?;
        // The script goes over stdin: it can hold the bot token, so only the command is audited.
        self.system_exec_with(
            &s,
            "deploy.auto.on",
            &app.name,
            "sh -s",
            Some(script.as_bytes()),
            std::time::Duration::from_secs(120),
        )
        .await?
        .check()?;
        self.auto_deploy(sid, app_id).await
    }

    pub async fn auto_deploy_off(&self, sid: &str, app_id: &str) -> Result<()> {
        let s = self.session(sid).await?;
        self.system_exec(
            &s,
            "deploy.auto.off",
            app_id,
            &crate::autodeploy::remove_command(app_id)?,
            std::time::Duration::from_secs(60),
        )
        .await?
        .check()?;
        Ok(())
    }

    // ---------- packages ----------

    pub async fn installed_packages(&self, sid: &str) -> Result<Vec<crate::packages::Package>> {
        let s = self.session(sid).await?;
        let pm = s.package_manager().await?;
        let o = s.exec(crate::packages::list_command(pm)).await?;
        Ok(crate::packages::parse_list(pm, &o.stdout))
    }

    pub async fn search_packages(&self, sid: &str, term: &str) -> Result<Vec<crate::packages::Found>> {
        let s = self.session(sid).await?;
        let pm = s.package_manager().await?;
        let cmd = crate::packages::search_command(pm, term)?;
        let o = s.exec(&cmd).await?;
        let installed = crate::packages::parse_list(pm, &s.exec(crate::packages::list_command(pm)).await?.stdout);
        Ok(crate::packages::parse_search(pm, &o.stdout, &installed))
    }

    /// A dry run of installing or removing one package.
    pub async fn package_plan(&self, sid: &str, name: &str, action: crate::packages::PkgAction) -> Result<crate::packages::PkgPlan> {
        let s = self.session(sid).await?;
        let pm = s.package_manager().await?;
        let (o, _) = s.exec_inspect(&crate::packages::plan_command(pm, name, action)?).await?;
        Ok(crate::packages::parse_plan(pm, &o.stdout))
    }

    /// Install or remove one package. A removal that takes along something
    /// the server needs to stay reachable is refused unless `force`.
    pub async fn package_change(&self, sid: &str, name: &str, action: crate::packages::PkgAction, force: bool) -> Result<ExecOutput> {
        use crate::packages::PkgAction;
        let s = self.session(sid).await?;
        let pm = s.package_manager().await?;
        let verb = if action == PkgAction::Install {
            "package.install"
        } else {
            "package.remove"
        };
        if action == PkgAction::Remove && !force {
            progress::step("Checking what removing it would take along …");
            let plan = self.package_plan(sid, name, action).await?;
            if !plan.essential.is_empty() {
                let e = Error::PreflightFailed {
                    check: "your access".into(),
                    output: format!(
                        "Removing {name} would also remove {}, which the server needs to boot or to let you in over SSH.",
                        plan.essential.join(", ")
                    ),
                };
                self.record_error(&s, Category::Command, verb, name, None, &e);
                return Err(e);
            }
        }
        progress::step(if action == PkgAction::Install {
            format!("Installing {name} …")
        } else {
            format!("Removing {name} …")
        });
        let cmd = crate::packages::run_command(pm, name, action)?;
        let o = self.system_exec(&s, verb, name, &cmd, std::time::Duration::from_secs(900)).await?;
        o.check()
    }

    // ---------- TLS inspector ----------

    /// Look at a TLS server's certificate from this computer (nothing on a server changes).
    pub async fn tls_inspect(&self, host: &str, port: u16) -> Result<crate::tlsinspect::TlsReport> {
        crate::tlsinspect::inspect(host.trim(), port).await
    }

    // ---------- timers ----------

    /// What systemd makes of a schedule, and when it would run next.
    pub async fn check_schedule(&self, sid: &str, schedule: &str) -> Result<crate::timers::ScheduleCheck> {
        let s = self.session(sid).await?;
        let o = s.exec(&crate::timers::calendar_command(schedule)?).await?;
        crate::timers::parse_calendar(&o.stdout, o.exit_code)
    }

    /// Create (or replace an Orbital-made) systemd timer and start it.
    pub async fn create_timer(&self, sid: &str, spec: &crate::timers::TimerSpec) -> Result<String> {
        use crate::timers as t;
        let s = self.session(sid).await?;
        let spec = t::validate(spec).map_err(|e| self.refused_as(&s, Category::Service, "timer.create", &spec.name, e))?;
        progress::step("Checking the schedule …");
        self.check_schedule(sid, &spec.schedule)
            .await
            .map_err(|e| self.refused_as(&s, Category::Service, "timer.create", &spec.name, e))?;
        let (o, _) = s.exec_inspect(&t::existing_check(&spec.name)).await?;
        if let Some(path) = o.stdout.lines().find_map(|l| l.strip_prefix("@@theirs ")) {
            let e = Error::InvalidInput(format!("{path} already exists and wasn't created by Orbital; choose another name"));
            return Err(self.refused_as(&s, Category::Service, "timer.create", &spec.name, e));
        }
        let verify = |path: String| crate::config_edit::Validator {
            name: "systemd-analyze".into(),
            command: format!("systemd-analyze verify {}", quote(&path)),
            stage: crate::config_edit::ValidateStage::PostInstall,
        };
        progress::step(format!("Writing {}.service and {}.timer …", spec.name, spec.name));
        self.audited(&s, Category::Service, "timer.create", Some(&spec.name), None, async {
            s.safe_write(&t::service_path(&spec.name), &t::render_service(&spec), None, true, None)
                .await?;
            s.safe_write(
                &t::timer_path(&spec.name),
                &t::render_timer(&spec),
                Some(verify(t::timer_path(&spec.name))),
                true,
                None,
            )
            .await
        })
        .await?;
        progress::step("Starting the timer …");
        let o = self
            .system_exec(&s, "timer.enable", &spec.name, &t::enable_command(&spec.name), APPLY_TIMEOUT)
            .await?
            .check()?;
        Ok(o.stdout.lines().last().unwrap_or("").trim().to_string())
    }

    pub async fn remove_timer(&self, sid: &str, name: &str) -> Result<()> {
        let s = self.session(sid).await?;
        let probe = crate::timers::TimerSpec {
            name: name.into(),
            description: String::new(),
            command: "true".into(),
            user: None,
            schedule: "daily".into(),
            persistent: false,
        };
        let name = crate::timers::validate(&probe)?.name;
        self.system_exec(&s, "timer.remove", &name, &crate::timers::remove_command(&name), APPLY_TIMEOUT)
            .await?
            .check()?;
        Ok(())
    }

    // ---------- SFTP-only accounts (Users tab) ----------

    pub async fn sftp_state(&self, sid: &str) -> Result<crate::sftpuser::SftpState> {
        let s = self.session(sid).await?;
        let (o, _) = s.exec_inspect(&crate::sftpuser::state_script()).await?;
        Ok(crate::sftpuser::parse_state(&o.stdout))
    }

    /// Makes an account that can use SFTP in its own folder and nothing else. A password
    /// goes to chpasswd over stdin; sshd's config is checked, and the account taken back
    /// out again when sshd refuses it or doesn't apply the rule to it.
    pub async fn create_sftp_user(
        &self,
        sid: &str,
        name: &str,
        password: Option<String>,
        key: Option<String>,
    ) -> Result<crate::sftpuser::SftpState> {
        const ACTION: &str = "sftpuser.create";
        let s = self.session(sid).await?;
        let password = password.filter(|p| !p.is_empty()).map(zeroize::Zeroizing::new);
        let key = key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
        let prepared = crate::sftpuser::create_script(name, key.as_deref(), password.is_some()).and_then(|script| {
            let stdin = match &password {
                Some(p) => Some(zeroize::Zeroizing::new(crate::users::password_input(name, p)?)),
                None => None,
            };
            Ok((script, stdin))
        });
        let (script, stdin) = prepared.map_err(|e| self.refused(&s, ACTION, name, e))?;
        let sent = s.privileged_command(&script);
        let o = match s
            .exec_privileged_with(&script, stdin.as_ref().map(|v| v.as_slice()), APPLY_TIMEOUT)
            .await
        {
            Ok(o) => o,
            Err(e) => {
                self.record_error(&s, Category::Security, ACTION, name, Some(sent), &e);
                return Err(e);
            }
        };
        self.record_exec(&s, Category::Security, ACTION, name, &sent, &o);
        if !o.ok() {
            return Err(match crate::sftpuser::explain(&o.stdout, o.exit_code) {
                Some(why) => Error::InvalidInput(why),
                None => Error::Remote {
                    code: o.exit_code,
                    stderr: format!("{}{}", o.stdout.trim(), o.stderr.trim()),
                },
            });
        }
        self.sftp_state(sid).await
    }

    /// Removes one of Orbital's SFTP-only accounts; its files stay unless `delete_files`.
    pub async fn remove_sftp_user(&self, sid: &str, name: &str, delete_files: bool) -> Result<crate::sftpuser::SftpState> {
        const ACTION: &str = "sftpuser.remove";
        let s = self.session(sid).await?;
        let script = crate::sftpuser::remove_script(name, delete_files).map_err(|e| self.refused(&s, ACTION, name, e))?;
        let sent = s.privileged_command(&script);
        let o = match s.exec_privileged_with(&script, None, APPLY_TIMEOUT).await {
            Ok(o) => o,
            Err(e) => {
                self.record_error(&s, Category::Security, ACTION, name, Some(sent), &e);
                return Err(e);
            }
        };
        self.record_exec(&s, Category::Security, ACTION, name, &sent, &o);
        if !o.ok() {
            return Err(match crate::sftpuser::explain(&o.stdout, o.exit_code) {
                Some(why) => Error::InvalidInput(why),
                None => Error::Remote {
                    code: o.exit_code,
                    stderr: format!("{}{}", o.stdout.trim(), o.stderr.trim()),
                },
            });
        }
        self.sftp_state(sid).await
    }
}
