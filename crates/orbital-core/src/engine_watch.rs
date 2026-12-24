//! Engine calls for Server alerts (watch.rs): install the watcher with a
//! Telegram channel's bot, test it, pause it, update and remove it. A child
//! module of `engine`, so it uses the same audit plumbing. The bot token goes
//! to the server on stdin only and is never recorded.

use super::*;
use crate::notify::{self as nt, ChannelConfig};
use crate::watch::{self as w, WatchSetup, WatchStatus};

/// After installing or changing the settings: the watcher's state, and
/// whether the server itself could message Telegram.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchInstalled {
    pub status: WatchStatus,
    /// Why the test message from the server didn't arrive (installed anyway).
    pub test_error: Option<String>,
}

impl Engine {
    /// The watcher's state on a server (read-only).
    pub async fn watch_status(&self, sid: &str) -> Result<WatchStatus> {
        self.session(sid).await?.watch_status().await
    }

    /// The Telegram channel's chat, name and token (from the vault).
    pub(crate) fn watch_channel(&self, id: &str) -> Result<(String, String, crate::secrets::Secret)> {
        let c = nt::get(&self.db, id)?;
        let ChannelConfig::Telegram { chat_id, .. } = &c.config else {
            return Err(Error::InvalidInput(
                "server alerts go to Telegram: pick a Telegram channel (email and the AI agent can't be used here)".into(),
            ));
        };
        let token = self.secrets.get(&nt::secret_key(&c.id))?.ok_or_else(|| {
            Error::InvalidInput(format!(
                "the bot token of {} is missing: edit it in Settings → Notifications and paste it again",
                c.name
            ))
        })?;
        Ok((chat_id.clone(), c.name.clone(), token))
    }

    /// Install the watcher (or change its settings): Python if missing, the
    /// script, its root-only config with the bot token (stdin), the timer,
    /// then a test message from the server itself.
    pub async fn watch_install(&self, sid: &str, setup: &WatchSetup) -> Result<WatchInstalled> {
        let s = self.session(sid).await?;
        let refuse = |e: Error| self.refused_as(&s, Category::Command, "watch.install", "server alerts", e);
        w::validate(setup).map_err(refuse)?;
        let before = s.watch_status().await.ok().filter(|st| st.installed);
        // A newer Orbital on another computer may have put a newer watcher there.
        let newer = before
            .as_ref()
            .is_some_and(|st| st.version.is_some() && !st.update_available && st.version.as_deref() != Some(w::VERSION));
        // Channels belong to one computer. The server's own id coming back from
        // a computer that doesn't have it means: keep the bot that's there.
        let there = before
            .as_ref()
            .filter(|st| st.channel_id.as_deref() == Some(setup.channel_id.as_str()) && st.config_error.is_none())
            .filter(|_| nt::get(&self.db, &setup.channel_id).is_err());
        let (target, write, config) = if let Some(st) = there {
            let channel = st.channel.clone().unwrap_or_else(|| "the bot on the server".into());
            (
                format!("Telegram: {channel}"),
                w::MERGE_CONFIG,
                w::settings_patch(setup).map_err(refuse)?,
            )
        } else {
            let (chat_id, channel, token) = self.watch_channel(&setup.channel_id).map_err(refuse)?;
            progress::step("Checking the bot with Telegram …");
            let base = self.telegram_base();
            // A revoked token is caught here, in words, before anything changes on the server.
            if let Err(e) = nt::telegram_bot(&base, token.as_str()).await {
                if matches!(e, Error::InvalidInput(_)) {
                    return Err(refuse(e));
                }
            }
            // What was changed on the server itself stays (ignored problems, daily summary).
            let keep = before.as_ref().map_or_else(w::Kept::default, |st| w::Kept {
                ignore: st.ignore.clone(),
                daily: st.daily.clone(),
            });
            let config = w::config_json(setup, token.as_str(), &chat_id, &channel, &s.profile.name, &base, &keep).map_err(refuse)?;
            (format!("Telegram: {channel}"), w::WRITE_CONFIG, config)
        };
        let short = std::time::Duration::from_secs(60);
        progress::step("Preparing the server …");
        self.system_exec_quiet(&s, "watch.prepare", &target, w::PREPARE_SCRIPT, std::time::Duration::from_secs(600))
            .await?
            .check()?;
        if !newer {
            progress::step("Installing the watcher …");
            self.system_exec_with(&s, "watch.upload", &target, w::WRITE_SCRIPT, Some(w::WATCH_PY.as_bytes()), short)
                .await?
                .check()?;
        }
        progress::step("Saving its settings …");
        self.system_exec_with(&s, "watch.configure", &target, write, Some(config.as_bytes()), short)
            .await?
            .check()?;
        progress::step("Starting the checks …");
        self.system_exec_quiet(&s, "watch.schedule", &target, &w::schedule_script(setup.interval), short)
            .await?
            .check()?;
        if setup.checks.cron && s.watch_status().await.ok().and_then(|st| st.cron_log).as_deref() == Some("off") {
            progress::step("Asking cron to record failed jobs …");
            // The rest is watched even if this doesn't work: the tab says so, and why is in the Activity log.
            let _ = self.record_cron_failures(&s).await;
        }
        progress::step("Sending a test message from the server …");
        let test_error = self.watch_test_inner(&s).await.err().map(|e| e.to_string());
        Ok(WatchInstalled {
            status: s.watch_status().await?,
            test_error,
        })
    }

    async fn watch_test_inner(&self, s: &SshSession) -> Result<bool> {
        let o = self
            .system_exec(s, "watch.test", "Telegram", w::TEST_COMMAND, std::time::Duration::from_secs(60))
            .await?;
        w::parse_test(&o.stdout, &o.stderr)
    }

    /// A test message from the server. When it arrives, sending that had
    /// stopped (bot blocked, chat gone) starts again. Returns whether it did.
    pub async fn watch_test(&self, sid: &str) -> Result<bool> {
        let s = self.session(sid).await?;
        self.watch_test_inner(&s).await
    }

    /// Pause (no checks, no messages) or resume.
    pub async fn watch_set_active(&self, sid: &str, on: bool) -> Result<WatchStatus> {
        let s = self.session(sid).await?;
        let (action, cmd) = if on {
            ("watch.resume", w::RESUME)
        } else {
            ("watch.pause", w::PAUSE)
        };
        self.system_exec(&s, action, "server alerts", cmd, std::time::Duration::from_secs(60))
            .await?
            .check()?;
        s.watch_status().await
    }

    /// Install this Orbital's version of the watcher, keeping its settings.
    pub async fn watch_update(&self, sid: &str) -> Result<WatchStatus> {
        let s = self.session(sid).await?;
        let short = std::time::Duration::from_secs(60);
        progress::step("Updating the watcher …");
        self.system_exec_quiet(
            &s,
            "watch.prepare",
            "server alerts",
            w::PREPARE_SCRIPT,
            std::time::Duration::from_secs(600),
        )
        .await?
        .check()?;
        let found = s.watch_status().await.ok().and_then(|st| st.version);
        if found.is_none() || found.as_deref() == Some(w::VERSION) || w::version_older(found.as_deref(), w::VERSION) {
            self.system_exec_with(
                &s,
                "watch.upload",
                "server alerts",
                w::WRITE_SCRIPT,
                Some(w::WATCH_PY.as_bytes()),
                short,
            )
            .await?
            .check()?;
        }
        let st = s.watch_status().await?;
        if st.active || st.scheduler.as_deref() == Some("none") {
            // Keep the chosen interval; watchers from before the choice ran every minute.
            let every = if st.interval == 0 { 1 } else { st.interval };
            self.system_exec_quiet(&s, "watch.schedule", "server alerts", &w::schedule_script(every), short)
                .await?
                .check()?;
        }
        s.watch_status().await
    }

    /// After Orbital itself was updated: bring the watcher on this server to
    /// this Orbital's version, if it's there and older. Writes one line to the
    /// Activity log (`alerts.update`); `opened` says Orbital opened the
    /// connection just for this, so the line says so. Never raises for a failed
    /// update: the answer carries the error, and the old watcher keeps running.
    pub async fn watch_auto_update(&self, sid: &str, opened: bool) -> Result<w::AutoUpdate> {
        let s = self.session(sid).await?;
        let st = s.watch_status().await?;
        let mut out = w::AutoUpdate {
            installed: st.installed,
            updated: false,
            from: st.version.clone(),
            to: w::VERSION.into(),
            note: None,
            error: None,
        };
        if !st.installed || !st.update_available {
            return Ok(out);
        }
        let t = Instant::now();
        let r = self.watch_update(sid).await;
        let r = match r {
            Ok(after) if after.version.as_deref() == Some(w::VERSION) => Ok(()),
            Ok(after) => Err(Error::Other(match after.broken {
                Some(b) => b,
                None => format!(
                    "the server still reports version {}",
                    after.version.unwrap_or_else(|| "unknown".into())
                ),
            })),
            Err(e) => Err(e),
        };
        let err = r.as_ref().err().map(|e| e.to_string());
        let note = w::auto_update_note(opened, st.version.as_deref(), err.as_deref().map_or(Ok(()), Err));
        self.record(
            Some(&s),
            NewEvent {
                category: Some(Category::Command),
                action: "alerts.update".into(),
                target: Some(note.clone()),
                outcome: Some(if r.is_ok() { Outcome::Success } else { Outcome::Failure }),
                duration_ms: Some(t.elapsed().as_millis() as i64),
                details: Some(serde_json::json!({ "from": st.version, "to": w::VERSION, "openedConnection": opened, "error": err })),
                ..Default::default()
            },
        );
        out.updated = r.is_ok();
        out.note = Some(note);
        out.error = err;
        Ok(out)
    }

    /// No connection could be opened to update the watcher on a server (it
    /// needs a password, a confirmation, or is unreachable): logged, so the
    /// Activity log says why that server still runs the old one.
    pub fn watch_update_missed(&self, profile_id: &str, reason: &str) -> Result<String> {
        let p = profiles::get(&self.db, profile_id)?;
        let note = w::missed_note(reason);
        let server = if p.port == 22 {
            format!("{}@{}", p.username, p.host)
        } else {
            format!("{}@{}:{}", p.username, p.host, p.port)
        };
        self.record(
            None,
            NewEvent {
                profile_id: Some(p.id.clone()),
                server: Some(server),
                category: Some(Category::Command),
                action: "alerts.update".into(),
                target: Some(note.clone()),
                outcome: Some(Outcome::Failure),
                details: Some(serde_json::json!({ "to": w::VERSION, "error": reason })),
                ..Default::default()
            },
        );
        Ok(note)
    }

    /// New warning limits for an installed watcher (no reinstall).
    pub async fn watch_set_limits(&self, sid: &str, limits: &w::WatchThresholds) -> Result<()> {
        let s = self.session(sid).await?;
        let cmd = w::limits_command(limits).map_err(|e| self.refused_as(&s, Category::Command, "watch.limits", "server alerts", e))?;
        self.system_exec_quiet(&s, "watch.limits", "server alerts", &cmd, std::time::Duration::from_secs(60))
            .await?
            .check()?;
        Ok(())
    }

    /// Stop (or start again) messages about one problem, e.g. a certificate no longer used.
    pub async fn watch_ignore(&self, sid: &str, key: &str, ignore: bool) -> Result<WatchStatus> {
        let s = self.session(sid).await?;
        let cmd = w::ignore_command(key, ignore).map_err(|e| self.refused_as(&s, Category::Command, "watch.ignore", key, e))?;
        let action = if ignore { "watch.ignore" } else { "watch.unignore" };
        self.system_exec(&s, action, key.trim(), &cmd, std::time::Duration::from_secs(60))
            .await?
            .check()?;
        s.watch_status().await
    }

    /// A daily summary at a time of day (server time), or none.
    pub async fn watch_set_daily(&self, sid: &str, time: Option<&str>) -> Result<WatchStatus> {
        let s = self.session(sid).await?;
        let cmd = w::daily_command(time).map_err(|e| self.refused_as(&s, Category::Command, "watch.daily", time.unwrap_or("off"), e))?;
        self.system_exec(&s, "watch.daily", time.unwrap_or("off"), &cmd, std::time::Duration::from_secs(60))
            .await?
            .check()?;
        s.watch_status().await
    }

    /// Remove the watcher, its settings (with the token), state and log.
    pub async fn watch_remove(&self, sid: &str) -> Result<()> {
        let s = self.session(sid).await?;
        self.system_exec(&s, "watch.remove", "server alerts", w::REMOVE, std::time::Duration::from_secs(60))
            .await?
            .check()?;
        Ok(())
    }
}
