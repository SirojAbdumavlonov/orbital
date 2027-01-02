//! "Put my project online" (a child of `engine`): fetch the code, read what it
//! is, then install, build, start and check it. See `project.rs`.

use super::*;
use crate::project::{self, DeployKey, Fetched, Install, Kind, ProjectRead, StartSpec, Started};
use std::path::PathBuf;
use std::time::Duration;

/// A large repository over a slow line.
const FETCH: Duration = Duration::from_secs(20 * 60);
const SHORT: Duration = Duration::from_secs(60);

/// A folder on this computer that may be copied to a server: never the home
/// folder or one around it, which hold keys and everything else.
fn local_source(folder: &str) -> Result<PathBuf> {
    let bad = |m: &str| Err(Error::InvalidInput(m.into()));
    let p = match std::fs::canonicalize(crate::ssh::expand_tilde(folder.trim())) {
        Ok(p) if p.is_dir() => p,
        _ => return bad("that folder isn't on this computer any more"),
    };
    let home = crate::ssh::home_dir().and_then(|h| std::fs::canonicalize(h).ok());
    if p.parent().is_none() || home.is_some_and(|h| h.starts_with(&p) || p == h.join(".ssh")) {
        return bad("choose the project's own folder, not your whole home folder");
    }
    Ok(p)
}

/// The values of a local project's own `.env` files; the later file wins.
fn local_env(folder: &Path) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for n in [".env", ".env.local", ".env.production"] {
        let small = std::fs::metadata(folder.join(n)).is_ok_and(|m| m.len() < 200_000);
        let Some(t) = small.then(|| std::fs::read_to_string(folder.join(n)).ok()).flatten() else {
            continue;
        };
        for (k, v) in project::parse_env(&t) {
            out.retain(|(x, _)| *x != k);
            out.push((k, v));
        }
    }
    out
}

fn tail(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.trim_end().lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

/// One project being started: where its steps are shown and kept.
struct Run<'a, F> {
    s: &'a Arc<SshSession>,
    name: &'a str,
    sink: Arc<F>,
    log: Arc<std::sync::Mutex<String>>,
}

impl<F: Fn(DeployEvent) + Send + Sync + 'static> Run<'_, F> {
    fn step(&self, name: &str) {
        self.log
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push_str(&format!("\n$ {name}\n"));
        (self.sink)(DeployEvent::Step { name: name.into() });
    }

    fn say(&self, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        let text = format!("{}\n", text.trim_end());
        self.log.lock().unwrap_or_else(|p| p.into_inner()).push_str(&text);
        (self.sink)(DeployEvent::Output { text });
    }

    /// Ends a step that was run here rather than streamed.
    fn end(&self, ok: bool, text: &str) -> bool {
        self.say(text);
        (self.sink)(DeployEvent::StepEnd { ok, code: None });
        ok
    }

    fn text(&self) -> String {
        self.log.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
}

impl Engine {
    /// Copies a folder of this computer into a project's folder on the server,
    /// without what the server makes itself and without `.env` files.
    pub(super) async fn project_upload(&self, s: &Arc<SshSession>, folder: &str, dir: &str) -> Result<TransferReport> {
        let from = local_source(folder)?;
        self.audited(
            s,
            Category::File,
            "project.upload",
            Some(dir),
            None,
            s.upload_tree_without(&from, dir, project::skip_local),
        )
        .await
    }

    /// Puts the code into `/srv/<name>`: from `url` (with this project's own
    /// key when `with_key`), or from `folder` on this computer. A repository
    /// that needs a key answers with one to add to it.
    pub async fn project_fetch(
        &self,
        sid: &str,
        name: &str,
        url: Option<&str>,
        branch: Option<&str>,
        with_key: bool,
        folder: Option<&str>,
    ) -> Result<Fetched> {
        let s = self.session(sid).await?;
        let deny = |e| self.refused_as(&s, Category::Config, "project.fetch", name, e);
        let dir = project::project_dir(name).map_err(deny)?;
        let branch = branch.map(str::trim).filter(|b| !b.is_empty());
        let url = url.map(project::clean_url).transpose().map_err(deny)?;
        match (&url, folder) {
            (Some(_), None) => {}
            (None, Some(f)) => {
                local_source(f).map_err(deny)?;
            }
            _ => return Err(deny(Error::InvalidInput("give a repository's address or a folder".into()))),
        }
        progress::step(format!("Making {dir} …"));
        let script = project::prepare_script(name, &s.profile.username).map_err(deny)?;
        let o = self.system_exec_quiet(&s, "project.prepare", &dir, &script, SHORT).await?;
        // One that was started before but never worked may be fetched again.
        if o.exit_code == 3 {
            let apps = deploy::list_apps(&self.db, &s.profile.id)?;
            let ours = apps.iter().any(|a| a.path == dir || a.path.starts_with(&format!("{dir}/")));
            return Err(Error::InvalidInput(if ours {
                format!("{name} already runs on this server; update it in Deploy, or choose another name")
            } else {
                format!("{dir} is already on the server and wasn't made by this window; choose another name")
            }));
        }
        o.check()?;
        let Some(url) = url else {
            progress::step("Copying your files …");
            self.project_upload(&s, folder.unwrap_or_default(), &dir).await?;
            return Ok(Fetched { key: None });
        };

        if !s.exec("command -v git").await?.ok() {
            progress::step("Installing git …");
            self.system_exec(
                &s,
                "software.install",
                "git",
                &project::packages_script("git", "git"),
                Duration::from_secs(1800),
            )
            .await?
            .check()?;
        }
        let ssh = project::ssh_form(&url);
        let from = match (&ssh, with_key) {
            (Some((u, _)), true) => u.clone(),
            _ => url.clone(),
        };
        progress::step("Getting the code …");
        let cmd = project::clone_script(name, &from, branch, with_key).map_err(deny)?;
        let o = progress::with_output(s.exec_with_input(&cmd, None, FETCH)).await?;
        self.record_exec(&s, Category::Config, "project.fetch", &format!("{name} ({url})"), &cmd, &o);
        if o.ok() {
            return Ok(Fetched { key: None });
        }
        let said = o.combined();
        if project::is_private(&said) {
            if let Some((url, page)) = ssh {
                progress::step("Making a key for this project …");
                let cmd = project::key_script(name)?;
                let k = s.exec(&cmd).await?;
                self.record_exec(&s, Category::Config, "project.key", name, &cmd, &k);
                let public = k.check()?.stdout.trim().to_string();
                return Ok(Fetched {
                    key: Some(DeployKey { public, url, page }),
                });
            }
        }
        let why = said
            .lines()
            .rev()
            .find_map(|l| l.trim().strip_prefix("fatal: "))
            .map(str::to_string)
            .unwrap_or_else(|| tail(&said, 3));
        Err(Error::InvalidInput(format!("git couldn't get the code: {why}")))
    }

    /// What the fetched project is and how it could run. Read-only.
    pub async fn project_read(&self, sid: &str, name: &str, sub: &str, folder: Option<&str>) -> Result<ProjectRead> {
        let s = self.session(sid).await?;
        let dir = project::inside(name, sub)?;
        let local = match folder {
            Some(f) => local_env(&local_source(f)?.join(sub.trim().trim_matches('/'))),
            None => vec![],
        };
        let o = s.exec(&project::read_script(&dir)?).await?;
        if o.exit_code == 3 {
            return Err(Error::NotFound(format!("{dir} isn't on the server")));
        }
        let mut found = project::parse(&o.check()?.stdout);
        found.user = s.profile.username.clone();
        let plan = project::plan(&dir, &found, &local);
        let unknown = plan.ways.is_empty().then(|| project::unknown_reason(&found));
        Ok(ProjectRead { plan, unknown })
    }

    /// Installs what is missing, builds, starts and checks the project. A step
    /// that fails is told in the answer, with what it printed, and the same
    /// call with corrected settings starts over where nothing is lost.
    pub async fn project_start<F>(&self, sid: &str, spec: &StartSpec, sink: F) -> Result<Started>
    where
        F: Fn(DeployEvent) + Send + Sync + 'static,
    {
        let s = self.session(sid).await?;
        let (spec, installs) =
            project::validate(spec).map_err(|e| self.refused_as(&s, Category::Config, "project.start", &spec.name, e))?;
        let lock = format!("{}:{}", s.profile.id, spec.name);
        if !self.deploying.lock().await.insert(lock.clone()) {
            return Err(Error::InvalidInput(format!("{} is already being started", spec.name)));
        }
        let run = Run {
            s: &s,
            name: &spec.name,
            sink: Arc::new(sink),
            log: Arc::default(),
        };
        let started = Instant::now();
        let r = self.project_start_inner(&run, &spec, &installs).await;
        self.deploying.lock().await.remove(&lock);
        let (ok, failed) = match &r {
            Ok(d) => (d.ok, d.failed.clone()),
            Err(e) => (false, Some(e.to_string())),
        };
        self.record(
            Some(&s),
            NewEvent {
                category: Some(Category::Config),
                action: "project.start".into(),
                target: Some(spec.name.clone()),
                outcome: Some(if ok { Outcome::Success } else { Outcome::Failure }),
                duration_ms: Some(started.elapsed().as_millis() as i64),
                // The names of its settings, never their values.
                details: Some(serde_json::json!({
                    "kind": spec.kind, "build": spec.build, "start": spec.start, "port": spec.port,
                    "settings": spec.env.iter().map(|(k, _)| k).collect::<Vec<_>>(), "stoppedAt": failed,
                })),
                ..Default::default()
            },
        );
        r
    }

    /// A step run as root with its output shown, recorded with its command.
    async fn project_root_step<F>(&self, run: &Run<'_, F>, title: &str, action: &str, target: &str, cmd: &str) -> bool
    where
        F: Fn(DeployEvent) + Send + Sync + 'static,
    {
        let t = Instant::now();
        let ok = self.deploy_step(run.s, title, cmd, true, &run.sink, &run.log).await;
        self.record(
            Some(run.s),
            NewEvent {
                category: Some(Category::Command),
                action: action.into(),
                target: Some(target.into()),
                command: Some(run.s.privileged_command(cmd)),
                outcome: Some(if ok { Outcome::Success } else { Outcome::Failure }),
                duration_ms: Some(t.elapsed().as_millis() as i64),
                ..Default::default()
            },
        );
        ok
    }

    async fn project_start_inner<F>(&self, run: &Run<'_, F>, spec: &StartSpec, installs: &[Install]) -> Result<Started>
    where
        F: Fn(DeployEvent) + Send + Sync + 'static,
    {
        let s = run.s;
        let dir = project::inside(&spec.name, &spec.sub)?;
        let qdir = crate::shell::quote(&dir);
        let mut done = Started::default();
        let stopped = |mut d: Started, at: &str| {
            d.failed = Some(at.into());
            d.output = tail(&run.text(), 60);
            Ok(d)
        };
        if !s.exec(&format!("test -d {qdir}")).await?.ok() {
            return Err(Error::NotFound(format!("{dir} isn't on the server")));
        }

        for i in installs {
            let (title, target, cmd) = match i {
                Install::Node(m) => (format!("Install Node.js {m}"), format!("nodejs {m}"), project::node_script(*m)),
                Install::Python => (
                    "Install Python's tools".into(),
                    "python3".into(),
                    project::packages_script("python3 python3-venv python3-pip", "python3 python3-pip"),
                ),
                Install::Docker => {
                    // Docker may be there and only its Compose part missing.
                    let docker = crate::install::script(crate::install::find("docker")?);
                    (
                        "Install Docker".into(),
                        "docker".into(),
                        format!(
                            "if ! command -v docker >/dev/null 2>&1; then\n{docker}\nfi\nif ! docker compose version >/dev/null 2>&1; then\n{}\nfi",
                            crate::install::plugins_script()
                        ),
                    )
                }
            };
            if !self.project_root_step(run, &title, "software.install", &target, &cmd).await {
                return stopped(done, &title);
            }
        }
        if let Some(mb) = spec.swap_mb {
            let title = format!("Add {mb} MB of swap");
            let have = s.exec("awk 'NR > 1' /proc/swaps | grep -q .").await?.ok();
            if !have
                && !self
                    .project_root_step(run, &title, "swap.add", &format!("{mb} MB"), &crate::swap::add_script(mb)?)
                    .await
            {
                return stopped(done, &title);
            }
        }

        if spec.kind != Kind::Pages || !spec.env.is_empty() {
            run.step("Save the settings");
            let cmd = project::write_env_script(&dir)?;
            // Nothing set and no file yet: none is made, unless Compose asks for it.
            let cmd = if spec.env.is_empty() && spec.kind != Kind::Docker {
                format!("[ -f {qdir}/.env ] || exit 0; {cmd}")
            } else {
                cmd
            };
            let text = project::render_env(&spec.env)?;
            let o = s.exec_with_input(&cmd, Some(text.as_bytes()), SHORT).await?;
            self.record_exec(s, Category::File, "project.env", &format!("{dir}/.env"), &cmd, &o);
            if !run.end(o.ok(), &o.combined()) {
                return stopped(done, "Save the settings");
            }
        }
        if spec.kind == Kind::Docker {
            let title = format!("Write {}", project::COMPOSE_FILE);
            run.step(&title);
            let text = project::compose_file(&spec.name, spec.port.unwrap_or(3000), spec.inner_port.unwrap_or(3000));
            let cmd = project::write_file_script(&dir, project::COMPOSE_FILE)?;
            let o = s.exec_with_input(&cmd, Some(text.as_bytes()), SHORT).await?;
            self.record_exec(
                s,
                Category::File,
                "file.write",
                &format!("{dir}/{}", project::COMPOSE_FILE),
                &cmd,
                &o,
            );
            if !run.end(o.ok(), &o.combined()) {
                return stopped(done, &title);
            }
        }
        for (name, cmd) in deploy::build_steps(&dir, &spec.build)? {
            if !self.deploy_step(s, &name, &cmd, false, &run.sink, &run.log).await {
                return stopped(done, &name);
            }
        }

        let up = project::up_command(spec.kind);
        let unit = format!("{}.service", spec.name);
        match spec.kind {
            Kind::Service => {
                let title = format!("Start {unit}");
                run.step(&title);
                // A service of Orbital's with this name may belong to something else.
                let (o, _) = s
                    .exec_inspect(&format!(
                        "systemctl show -p WorkingDirectory --value -- {}",
                        crate::shell::quote(&unit)
                    ))
                    .await?;
                let at = o.stdout.trim().trim_start_matches('!');
                if !at.is_empty() && at != dir {
                    run.end(
                        false,
                        &format!("There is already a service named {unit}, for {at}. Choose another name."),
                    );
                    return stopped(done, &title);
                }
                let svc = crate::units::ServiceSpec {
                    name: spec.name.clone(),
                    description: format!("{} (put online with Orbital)", spec.name),
                    command: spec.start.clone(),
                    workdir: Some(dir.clone()),
                    user: Some(s.profile.username.clone()),
                    restart: crate::units::Restart::Always,
                    env: project::service_env(spec, &dir),
                    env_file: Some(format!("{dir}/.env")),
                };
                match self.create_service(&s.id, &svc).await {
                    // Whether it stays up is what the check below finds out.
                    Ok((_, text)) => run.end(true, &text),
                    Err(e) => {
                        run.end(false, &e.to_string());
                        return stopped(done, &title);
                    }
                };
                done.unit = Some(unit.clone());
            }
            Kind::Docker | Kind::Compose => {
                let cmd = deploy::custom_restart_command(&dir, &up)?;
                if !self
                    .deploy_step(s, "Build and start the containers", &cmd, false, &run.sink, &run.log)
                    .await
                {
                    return stopped(done, "Build and start the containers");
                }
            }
            Kind::Pages => {}
        }

        // From here it is an app of this server: Deploy can update it, even if
        // it still needs a correction.
        let known = deploy::list_apps(&self.db, &s.profile.id)?.into_iter().find(|a| a.path == dir);
        let input = AppInput {
            name: spec.name.clone(),
            path: dir.clone(),
            branch: spec.branch.clone().unwrap_or_else(|| "main".into()),
            build: spec.build.clone(),
            restart_kind: match spec.kind {
                Kind::Service => RestartKind::Service,
                Kind::Docker | Kind::Compose => RestartKind::Command,
                Kind::Pages => RestartKind::None,
            },
            restart_target: match spec.kind {
                Kind::Service => Some(unit.clone()),
                Kind::Docker | Kind::Compose => Some(up),
                Kind::Pages => None,
            },
            local_folder: spec.local_folder.clone(),
        };
        let app = self.save_app(&s.profile.id, known.as_ref().map(|a| a.id.as_str()), input)?;
        done.app_id = Some(app.id.clone());
        let run_id = deploy::record_start(&self.db, &app.id, "deploy", None)?;

        let title = if spec.kind == Kind::Pages {
            "Find the pages"
        } else {
            "Check that it works"
        };
        run.step(title);
        let checked = self.project_check(s, spec, &dir, &unit, &mut done).await;
        let (ok, text) = match checked {
            Ok(v) => v,
            Err(e) => (false, e.to_string()),
        };
        run.end(ok, &text);
        done.ok = ok;
        if ok {
            let o = self
                .system_exec_quiet(s, "project.settled", run.name, &project::settled_script(&spec.name)?, SHORT)
                .await;
            drop(o);
        } else {
            done.failed = Some(title.into());
            done.output = tail(&text, 60);
        }
        let head = s.deploy_read(&deploy::head_command(&dir)?).await.ok();
        let head = head
            .map(|o| o.stdout.trim().to_string())
            .filter(|h| h.len() >= 7 && spec.local_folder.is_none());
        let summary = if ok { "Put online" } else { "Started, but it doesn't work yet" };
        deploy::record_finish(&self.db, &run_id, ok, head.as_deref(), summary, &tail(&run.text(), 800))?;
        Ok(done)
    }

    /// Is it up, and where does it listen? Fills `done`; the text is for the user.
    async fn project_check(
        &self,
        s: &Arc<SshSession>,
        spec: &StartSpec,
        dir: &str,
        unit: &str,
        done: &mut Started,
    ) -> Result<(bool, String)> {
        if spec.kind == Kind::Pages {
            let o = s.exec(&project::find_pages_script(dir, &spec.output)?).await?;
            let Some(rel) = o.stdout.lines().find_map(|l| l.strip_prefix("@@root ")) else {
                return Ok((false, o.combined()));
            };
            let root = match rel.trim().trim_start_matches("./") {
                "." | "" => dir.to_string(),
                r => format!("{dir}/{r}"),
            };
            let text = format!("The pages are in {root}");
            done.root = Some(root);
            return Ok((true, text));
        }
        let script = match spec.kind {
            Kind::Service => project::service_check_script(unit, spec.port.is_some())?,
            k => project::compose_check_script(dir, k)?,
        };
        let (o, _) = s.exec_inspect(&script).await?;
        let c = project::parse_check(&o.stdout);
        let main = c.main_port(spec.port);
        if let Some((port, open, http)) = main {
            done.port = Some(port);
            done.open = open;
            done.http = http;
            done.moved = spec.port.is_some_and(|p| p != port);
        }
        let listens = spec.kind != Kind::Service || spec.port.is_none() || main.is_some();
        let ok = c.active && listens;
        if !c.active && spec.kind == Kind::Service {
            // Not left crashing every few seconds while the settings are corrected.
            let cmd = format!("systemctl stop -- {}", crate::shell::quote(unit));
            self.system_exec_quiet(s, "service.stop", unit, &cmd, SHORT).await?;
        }
        let said = match (ok, main) {
            (true, Some((p, _, Some(code)))) => format!("It answers on port {p} (HTTP {code})"),
            (true, Some((p, _, None))) => format!("It listens on port {p}"),
            (true, None) => "It keeps running".to_string(),
            (false, _) if c.active => format!("{}\nIt runs, but doesn't listen on any port.", c.log),
            (false, _) => format!("{}\nIt stopped right after the start.", c.log),
        };
        Ok((ok, said))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_projects_own_folder_is_copied() {
        let home = crate::ssh::home_dir().unwrap();
        for bad in [home.as_path(), home.parent().unwrap(), Path::new("/"), Path::new("/no/such/folder")] {
            assert!(local_source(&bad.to_string_lossy()).is_err(), "{bad:?}");
        }
        let typed = local_source("~/").unwrap_err().to_string();
        assert!(typed.contains("home folder"), "~ is understood: {typed}");
        let d = tempfile::tempdir().unwrap();
        assert!(local_source(&d.path().to_string_lossy()).is_ok());
        std::fs::write(d.path().join(".env"), "A=1\nB=2\n").unwrap();
        std::fs::write(d.path().join(".env.production"), "B='3'\n").unwrap();
        assert_eq!(local_env(d.path()), [("A".to_string(), "1".to_string()), ("B".into(), "3".into())]);
    }
}
