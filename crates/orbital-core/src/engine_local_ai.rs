//! "Ask your AI" (a child of `engine`): opens the user's own AI program in a
//! terminal, connected to Orbital's local door. See `localai.rs`.

use super::Engine;
use crate::audit::{Category, NewEvent, Outcome};
use crate::error::{Error, Result};
use crate::localai::{self, Found};
use crate::localpty::LocalPty;
use crate::terminal::{TermEvent, Terminal};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

static DIRS: tokio::sync::OnceCell<Vec<PathBuf>> = tokio::sync::OnceCell::const_new();

/// The shell is asked once per launch; the folders are looked through every time.
async fn dirs() -> &'static [PathBuf] {
    DIRS.get_or_init(|| async { tokio::task::spawn_blocking(localai::search_dirs).await.unwrap_or_default() })
        .await
}

impl Engine {
    /// The AI programs on this computer that Orbital can open.
    pub async fn ai_programs(&self) -> Vec<Found> {
        localai::find_in(dirs().await)
    }

    async fn ai_program(&self, id: &str) -> Result<Found> {
        let k = localai::known(id)?;
        self.ai_programs()
            .await
            .into_iter()
            .find(|f| f.known == k)
            .ok_or_else(|| Error::NotFound(format!("{} isn't on this computer any more", k.name)))
    }

    /// The door's address for a program, and its key. Agent access must be on.
    fn ai_door(&self, id: &str) -> Result<(String, String)> {
        let st = self.agent_access_state();
        match (st.running, st.token) {
            (true, Some(token)) => Ok((format!("http://127.0.0.1:{}/mcp/{id}", st.port), token)),
            _ => Err(Error::InvalidInput(st.error.unwrap_or_else(|| {
                "AI agent access is turned off in Orbital (Settings, AI agents)".into()
            }))),
        }
    }

    fn record_ai_program(&self, action: &str, target: &str, ok: bool) {
        self.record(
            None,
            NewEvent {
                category: Some(Category::Agent),
                action: action.into(),
                target: Some(target.into()),
                outcome: Some(if ok { Outcome::Success } else { Outcome::Failure }),
                ..Default::default()
            },
        );
    }

    /// Opens the program with a first question, in `folder` (kept for it, and empty).
    /// The terminal is written to, resized and closed like any other.
    pub async fn open_ai_program<F>(&self, id: &str, question: &str, folder: &Path, size: (u32, u32), sink: F) -> Result<String>
    where
        F: Fn(TermEvent) + Send + Sync + 'static,
    {
        let found = self.ai_program(id).await?;
        let (url, token) = self.ai_door(id)?;
        let start = localai::start(found.known, question, &url, folder)?;
        std::fs::create_dir_all(folder)?;
        if let Some((path, text)) = &start.file {
            std::fs::write(path, text)?;
        }
        let mut env = start.env;
        env.push((localai::TOKEN_VAR, token));
        if let Ok(path) = std::env::join_paths(dirs().await) {
            // The program may need node, which isn't on the short PATH of an app.
            env.push(("PATH", path.to_string_lossy().into_owned()));
        }
        let opened = LocalPty::open(&found.path, &start.args, &env, folder, size, sink);
        self.record_ai_program("agent.open", found.known.name, opened.is_ok());
        let (pty, done) = opened?;
        let t = Terminal::local(pty, done);
        let tid = t.id.clone();
        // On no server: "" never matches a session.
        self.terminals.lock().await.insert(tid.clone(), (String::new(), Arc::new(t)));
        Ok(tid)
    }

    /// Adds Orbital to the program's own settings, for using it outside Orbital.
    pub async fn connect_ai_program(&self, id: &str) -> Result<()> {
        let found = self.ai_program(id).await?;
        let (url, token) = self.ai_door(id)?;
        let [remove, add] = localai::connect_args(found.known, &url, &token)
            .ok_or_else(|| Error::InvalidInput(format!("{} has to be connected by hand", found.known.name)))?;
        let path = std::env::join_paths(dirs().await).unwrap_or_default();
        let run = |args: Vec<String>| {
            let mut c = tokio::process::Command::new(&found.path);
            c.args(args)
                .env("PATH", &path)
                .stdin(std::process::Stdio::null())
                .kill_on_drop(true);
            async move { tokio::time::timeout(Duration::from_secs(20), c.output()).await }
        };
        // An older key may be there; that there is none is fine.
        let _ = run(remove).await;
        let name = found.known.name;
        let r = match run(add).await {
            Ok(Ok(o)) if o.status.success() => Ok(()),
            Ok(Ok(o)) => {
                let said =
                    format!("{}\n{}", String::from_utf8_lossy(&o.stderr), String::from_utf8_lossy(&o.stdout)).replace(&token, "[hidden]");
                Err(Error::InvalidInput(format!("{name} said: {}", said.trim())))
            }
            Ok(Err(e)) => Err(Error::InvalidInput(format!("{name} didn't start: {e}"))),
            Err(_) => Err(Error::InvalidInput(format!("{name} didn't answer within 20 seconds"))),
        };
        self.record_ai_program("agent.connect", name, r.is_ok());
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::secrets::MemoryStore;

    #[tokio::test]
    async fn an_ai_program_opens_only_through_an_open_door() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
        let e = Engine::new(db, Arc::new(MemoryStore::default()));
        assert!(e.ai_door("codex").unwrap_err().to_string().contains("turned off"));
        let err = e.open_ai_program("rm", "hello", dir.path(), (80, 24), |_| {}).await.unwrap_err();
        assert!(err.to_string().contains("can't open"), "{err}");
    }

    /// By hand, with Claude Code installed: it starts in a terminal and asks about its
    /// new folder, before anything is sent.
    /// `cargo test -p orbital-core opens_the_real_program -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn opens_the_real_program() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
        let secrets = crate::vault::VaultStore::open(dir.path()).unwrap();
        let e = Arc::new(Engine::new(db, Arc::new(secrets)));
        e.set_agent_access_port(0);
        e.set_agent_access(true).await.unwrap();
        println!("found: {:?}", e.ai_programs().await);
        let said = Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
        let heard = said.clone();
        let tid = e
            .open_ai_program("claude-code", "Say hello.", &dir.path().join("ai"), (100, 30), move |ev| {
                if let TermEvent::Data(d) = ev {
                    heard.lock().unwrap().extend(d);
                }
            })
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_secs(6)).await;
        let text = String::from_utf8_lossy(&said.lock().unwrap()).into_owned();
        e.terminal_resize(&tid, 90, 30).await.unwrap();
        e.terminal_close(&tid).await.unwrap();
        println!("{text}");
        assert!(text.to_lowercase().contains("trust"));
    }
}
