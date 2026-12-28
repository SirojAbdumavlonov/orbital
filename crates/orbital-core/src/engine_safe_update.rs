//! Engine calls for safe updates (`safeupdate`, `releasenotes`). A child module of `engine`,
//! so it uses the same audit plumbing.

use super::*;
use crate::releasenotes::{self, Notes};
use crate::safeupdate::{self as su, ImageFacts, Look, Meta, Patience, SafeUpdate, UpdateStage};
use std::time::Duration;

/// Copying a lot of data takes long; the script itself has no such limit.
const FOLLOW: Duration = Duration::from_secs(6 * 3600);

fn words(phase: &str, detail: &str) -> Option<String> {
    Some(match phase {
        "stop" => "Stopping the app …".into(),
        "copy" => format!("Copying {detail} …"),
        "switch" => "Starting the new version …".into(),
        "watch" => "Watching the new version …".into(),
        "back" if detail.is_empty() => "Putting the old version back …".into(),
        "back" => format!("Putting the old version back: {detail}"),
        "restore" => "Putting the data back …".into(),
        _ => return None,
    })
}

impl Engine {
    async fn look(&self, s: &SshSession, project: &str, service: &str) -> Result<(su::Plan, Look)> {
        let (o, _) = s.exec_inspect(&su::look_script(project)?).await?;
        let (plan, mut look) = su::parse_look(&o.stdout, project, service)?;
        let cmd = su::sizes_script(&plan, &look)?;
        // Measuring big folders takes up to a minute for each four of them.
        let o = s.exec_privileged_with(&cmd, None, Duration::from_secs(900)).await?;
        su::apply_sizes(&mut look, &o.stdout);
        Ok((plan, look))
    }

    /// What updating this service would touch: its data and sizes, the versions, and what is
    /// in the way. Read-only.
    pub async fn safe_update_look(&self, sid: &str, project: &str, service: &str) -> Result<Look> {
        let s = self.session(sid).await?;
        Ok(self.look(&s, project, service).await?.1)
    }

    /// Downloads the tag's newest image beside the one in use. The app isn't touched.
    pub async fn safe_update_download(&self, sid: &str, project: &str, service: &str) -> Result<Look> {
        let s = self.session(sid).await?;
        let (plan, look) = self.look(&s, project, service).await?;
        let target = format!("{project}/{service}");
        let cmd = su::download_script(&plan, &su::slug(project, service))
            .map_err(|e| self.refused_as(&s, Category::Docker, "update.download", &target, e))?;
        progress::step(format!("Downloading {} …", look.image));
        self.docker_exec(&s, "update.download", &target, &cmd, Duration::from_secs(3600))
            .await?;
        Ok(self.look(&s, project, service).await?.1)
    }

    /// The release notes between two versions, from the project's public page.
    pub async fn update_notes(&self, image: &str, from: &ImageFacts, to: &ImageFacts) -> Notes {
        releasenotes::fetch(image, from, to).await
    }

    /// Updates the app, or puts the old version back when the new one doesn't work. `skip`
    /// are the data folders not to copy. The script goes on when this connection drops;
    /// [`safe_updates`](Self::safe_updates) then says how it ended.
    pub async fn safe_update(&self, sid: &str, project: &str, service: &str, skip: &[String]) -> Result<SafeUpdate> {
        self.safe_update_with(sid, project, service, skip, Patience::default()).await
    }

    pub async fn safe_update_with(
        &self,
        sid: &str,
        project: &str,
        service: &str,
        skip: &[String],
        patience: Patience,
    ) -> Result<SafeUpdate> {
        const ACTION: &str = "update.start";
        let s = self.session(sid).await?;
        let target = format!("{project}/{service}");
        let refuse = |e: Error| self.refused_as(&s, Category::Docker, ACTION, &target, e);
        progress::step("Checking the app …");
        if self
            .safe_updates(sid)
            .await?
            .iter()
            .any(|u| u.meta.project == project && u.stage == UpdateStage::Running)
        {
            return Err(refuse(Error::InvalidInput(format!("{project} is being updated already"))));
        }
        let (plan, look) = self.look(&s, project, service).await?;
        if let Some(why) = &look.blocked {
            return Err(refuse(Error::PreflightFailed {
                check: "update".into(),
                output: why.clone(),
            }));
        }
        let copy = su::choose(&look, skip).map_err(refuse)?;
        let meta = Meta {
            id: uuid::Uuid::new_v4().simple().to_string()[..12].to_string(),
            project: project.into(),
            service: service.into(),
            image: look.image.clone(),
            from: look.now.version.clone(),
            to: look.next.as_ref().and_then(|n| n.version.clone()),
            at: chrono::Utc::now().timestamp(),
            skipped: look
                .data
                .iter()
                .filter(|d| !copy.iter().any(|c| c.path == d.path))
                .map(|d| d.label.clone())
                .collect(),
        };
        let run = su::run_script(&plan, &look, &meta.id, &copy, patience).map_err(refuse)?;
        self.docker_exec(&s, ACTION, &target, &su::install_script(&meta, &run)?, Duration::from_secs(60))
            .await?;
        self.follow_update(&s, &meta.id, 0, "update.end").await
    }

    /// Reports each step of an update until it ends. Stopping the job asks the script to go back.
    async fn follow_update(&self, s: &SshSession, id: &str, seen: usize, action: &str) -> Result<SafeUpdate> {
        let r = self.follow_steps(s, id, seen, action).await;
        if matches!(r, Err(Error::Cancelled)) {
            let stop = su::stop_script(id)?;
            progress::after_stop(s.exec_privileged(&stop)).await?.check()?;
        }
        r
    }

    async fn follow_steps(&self, s: &SshSession, id: &str, seen: usize, action: &str) -> Result<SafeUpdate> {
        let (t, mut seen) = (Instant::now(), seen);
        loop {
            progress::check()?;
            tokio::time::sleep(Duration::from_millis(1500)).await;
            let (o, _) = s.exec_inspect(su::LIST_SCRIPT).await?;
            let Some(u) = su::parse_list(&o.stdout).into_iter().find(|u| u.meta.id == id) else {
                return Err(Error::Other("the update's folder on the server is gone".into()));
            };
            for e in u.events.iter().skip(seen) {
                if let Some(w) = words(&e.phase, &e.detail) {
                    progress::step(w);
                }
            }
            let fresh = u.events.len() > seen;
            seen = seen.max(u.events.len());
            // Going back adds to an update that had already ended.
            let started = fresh || t.elapsed() > Duration::from_secs(20) || action == "update.end";
            if u.stage != UpdateStage::Running && started {
                self.record(
                    Some(s),
                    NewEvent {
                        category: Some(Category::Docker),
                        action: action.into(),
                        target: Some(format!("{}/{}", u.meta.project, u.meta.service)),
                        outcome: Some(match (action, u.stage) {
                            ("update.end", UpdateStage::Done) | ("update.back_end", UpdateStage::Undone | UpdateStage::Unchanged) => {
                                Outcome::Success
                            }
                            _ => Outcome::Failure,
                        }),
                        duration_ms: Some(t.elapsed().as_millis() as i64),
                        details: Some(serde_json::json!({
                            "stage": u.stage, "from": u.meta.from, "to": u.meta.to,
                            "reason": u.events.last().map(|e| e.detail.clone()).filter(|d| !d.is_empty()),
                        })),
                        ..Default::default()
                    },
                );
                return Ok(u);
            }
            if t.elapsed() > FOLLOW {
                return Err(Error::Other("it is still running on the server; look again later".into()));
            }
        }
    }

    /// The updates whose copies are still on the server, newest first. Read-only.
    pub async fn safe_updates(&self, sid: &str) -> Result<Vec<SafeUpdate>> {
        let s = self.session(sid).await?;
        let (o, _) = s.exec_inspect(su::LIST_SCRIPT).await?;
        Ok(su::parse_list(&o.stdout))
    }

    /// Puts the old version and its copied data back; what the app saved since is lost.
    pub async fn safe_update_back(&self, sid: &str, id: &str) -> Result<SafeUpdate> {
        const ACTION: &str = "update.back";
        let s = self.session(sid).await?;
        let all = self.safe_updates(sid).await?;
        let Some(u) = all.iter().find(|u| u.meta.id == id) else {
            return Err(self.refused_as(
                &s,
                Category::Docker,
                ACTION,
                id,
                Error::NotFound("that update's copy is no longer on the server".into()),
            ));
        };
        let target = format!("{}/{}", u.meta.project, u.meta.service);
        let busy = all
            .iter()
            .any(|x| x.meta.project == u.meta.project && x.stage == UpdateStage::Running);
        if busy || matches!(u.stage, UpdateStage::Undone | UpdateStage::Unchanged) {
            let why = if busy {
                "it is still running"
            } else {
                "the old version is back already"
            };
            return Err(self.refused_as(&s, Category::Docker, ACTION, &target, Error::InvalidInput(why.into())));
        }
        self.docker_exec(&s, ACTION, &target, &su::back_script(id)?, Duration::from_secs(60))
            .await?;
        self.follow_update(&s, id, u.events.len(), "update.back_end").await
    }

    /// Deletes an update's copies: the new version stays, and going back isn't possible any more.
    pub async fn safe_update_forget(&self, sid: &str, id: &str) -> Result<()> {
        const ACTION: &str = "update.forget";
        let s = self.session(sid).await?;
        let cmd = su::forget_script(id).map_err(|e| self.refused_as(&s, Category::Docker, ACTION, id, e))?;
        if self
            .safe_updates(sid)
            .await?
            .iter()
            .any(|u| u.meta.id == id && u.stage == UpdateStage::Running)
        {
            return Err(self.refused_as(&s, Category::Docker, ACTION, id, Error::InvalidInput("it is still running".into())));
        }
        self.docker_exec(&s, ACTION, id, &cmd, Duration::from_secs(300)).await?;
        Ok(())
    }

    async fn docker_exec(&self, s: &SshSession, action: &str, target: &str, cmd: &str, limit: Duration) -> Result<ExecOutput> {
        let sent = s.privileged_command(cmd);
        match progress::with_output(s.exec_privileged_with(cmd, None, limit)).await {
            Ok(o) => {
                self.record_exec(s, Category::Docker, action, target, &sent, &o);
                o.check()
            }
            Err(e) => {
                self.record_error(s, Category::Docker, action, target, Some(sent), &e);
                Err(e)
            }
        }
    }
}
