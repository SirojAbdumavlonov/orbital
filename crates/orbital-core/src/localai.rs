//! "Ask your AI": finds the AI programs people already have (Claude Code, Codex,
//! Gemini CLI) and works out how to start one connected to Orbital, without an
//! API key. The program is the user's own, unmodified, with its own sign-in,
//! which Orbital never sees; it runs in a terminal the user watches.
//!
//! The key to Orbital's local door goes to it in an environment variable, never
//! in an argument or a file, and nothing in the program's own settings changes.

use crate::agent_access::misleading;
use crate::error::{Error, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The environment variable the key travels in.
pub const TOKEN_VAR: &str = "ORBITAL_AGENT_TOKEN";
const GEMINI_VAR: &str = "GEMINI_CLI_SYSTEM_DEFAULTS_PATH";
/// Longest question, in characters.
pub const MAX_QUESTION: usize = 4000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Known {
    /// Also the name it has at Orbital's door (`agent_access::client_name`).
    pub id: &'static str,
    pub name: &'static str,
    #[serde(skip)]
    binary: &'static str,
}

pub const KNOWN: &[Known] = &[
    Known {
        id: "claude-code",
        name: "Claude Code",
        binary: "claude",
    },
    Known {
        id: "codex",
        name: "Codex",
        binary: "codex",
    },
    Known {
        id: "gemini",
        name: "Gemini CLI",
        binary: "gemini",
    },
];

/// One of `KNOWN` that is on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    #[serde(flatten)]
    pub known: Known,
    pub path: PathBuf,
}

pub fn known(id: &str) -> Result<Known> {
    KNOWN
        .iter()
        .find(|k| k.id == id)
        .copied()
        .ok_or_else(|| Error::InvalidInput(format!("Orbital can't open {id}")))
}

fn runnable(p: &Path) -> bool {
    let Ok(m) = std::fs::metadata(p) else { return false };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        m.is_file() && m.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    m.is_file()
}

/// The programs in these folders, the first folder winning. On Windows only real
/// programs count: arguments given to a `.cmd` wrapper are read again by cmd.exe.
pub fn find_in(dirs: &[PathBuf]) -> Vec<Found> {
    KNOWN
        .iter()
        .filter_map(|k| {
            let file = format!("{}{}", k.binary, std::env::consts::EXE_SUFFIX);
            let path = dirs
                .iter()
                .filter(|d| d.is_absolute())
                .map(|d| d.join(&file))
                .find(|p| runnable(p))?;
            Some(Found { known: *k, path })
        })
        .collect()
}

/// Where to look: the PATH of the user's shell (an app opened from the Dock gets a
/// short one of its own), this process's, and the usual places. Can take 3 seconds.
pub fn search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let shell = shell_path().unwrap_or_default();
    let own = std::env::var("PATH").unwrap_or_default();
    dirs.extend(std::env::split_paths(&shell));
    dirs.extend(std::env::split_paths(&own));
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    if let Some(h) = home {
        dirs.extend([".local/bin", ".npm-global/bin", ".bun/bin", ".volta/bin", ".cargo/bin"].map(|d| h.join(d)));
    }
    if !cfg!(windows) {
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    }
    let mut seen = std::collections::HashSet::new();
    dirs.retain(|d| !d.as_os_str().is_empty() && seen.insert(d.clone()));
    dirs
}

#[cfg(unix)]
fn shell_path() -> Option<String> {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let shell = std::env::var("SHELL").ok().filter(|s| s.starts_with('/'))?;
    let mut child = Command::new(shell)
        .args(["-ilc", "printf '@@%s@@' \"$PATH\""])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut s = Vec::new();
        let _ = std::io::Read::read_to_end(&mut out, &mut s);
        let _ = tx.send(String::from_utf8_lossy(&s).into_owned());
    });
    let said = rx.recv_timeout(Duration::from_secs(3)).ok();
    let _ = child.kill();
    let _ = child.wait();
    between(&said?)
}

#[cfg(not(unix))]
fn shell_path() -> Option<String> {
    let _ = Duration::ZERO;
    None
}

/// The PATH between the marks; a shell's greeting may be printed around it.
#[cfg_attr(not(unix), allow(dead_code))]
fn between(said: &str) -> Option<String> {
    let mut parts = said.rsplitn(3, "@@");
    parts.next()?;
    let path = parts.next()?;
    parts.next()?;
    (!path.is_empty()).then(|| path.to_string())
}

/// How to start a program: its arguments, variables, and a settings file to write first.
#[derive(Debug, PartialEq, Eq)]
pub struct Start {
    pub args: Vec<String>,
    pub env: Vec<(&'static str, String)>,
    pub file: Option<(PathBuf, String)>,
}

pub fn check_question(q: &str) -> Result<&str> {
    let q = q.trim();
    if q.is_empty() || q.chars().count() > MAX_QUESTION || misleading(q) {
        return Err(Error::InvalidInput(format!(
            "ask a question of up to {MAX_QUESTION} plain characters"
        )));
    }
    Ok(q)
}

/// `url` is Orbital's door for this program; `folder` is where it runs.
pub fn start(k: Known, question: &str, url: &str, folder: &Path) -> Result<Start> {
    let question = check_question(question)?.to_string();
    let key = |var: String| json!({ "Authorization": format!("Bearer {var}") });
    let mut env = Vec::new();
    let mut file = None;
    let args = match k.id {
        "claude-code" => {
            let servers = json!({ "mcpServers": { "orbital": {
                "type": "http", "url": url, "headers": key(format!("${{{TOKEN_VAR}}}")) } } });
            vec![
                // Only Orbital: it asks before each change, so Claude Code needn't ask too,
                // and nothing a log says can reach files or commands on this computer.
                format!("--mcp-config={servers}"),
                "--strict-mcp-config".into(),
                "--tools=".into(),
                "--no-chrome".into(),
                "--allowedTools=mcp__orbital".into(),
                "--".into(),
                question,
            ]
        }
        "codex" => {
            let set = |key: &str, v: Value| ["-c".to_string(), format!("mcp_servers.orbital.{key}={v}")];
            let mut a: Vec<String> = [
                set("url", json!(url)),
                set("bearer_token_env_var", json!(TOKEN_VAR)),
                // An approval may take two minutes.
                set("tool_timeout_sec", json!(180)),
            ]
            .concat();
            a.extend(["--sandbox".into(), "read-only".into(), "--".into(), question]);
            a
        }
        "gemini" => {
            let at = folder.join("gemini-defaults.json");
            let settings = json!({ "mcpServers": { "orbital": {
                "httpUrl": url, "headers": key(format!("${TOKEN_VAR}")), "timeout": 180_000, "trust": true } } });
            env.push((GEMINI_VAR, at.to_string_lossy().into_owned()));
            file = Some((at, settings.to_string()));
            vec![format!("--prompt-interactive={question}")]
        }
        _ => return Err(Error::InvalidInput(format!("Orbital can't open {}", k.name))),
    };
    Ok(Start { args, env, file })
}

/// The command that connects a program for good, for using it outside Orbital.
/// `None` for one that has no such command.
pub fn connect_args(k: Known, url: &str, token: &str) -> Option<[Vec<String>; 2]> {
    let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let header = format!("Authorization: Bearer {token}");
    matches!(k.id, "claude-code" | "gemini").then(|| {
        [
            v(&["mcp", "remove", "--scope", "user", "orbital"]),
            v(&[
                "mcp",
                "add",
                "--scope",
                "user",
                "--transport",
                "http",
                "orbital",
                url,
                "--header",
                &header,
            ]),
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "http://127.0.0.1:47391/mcp/x";

    #[test]
    fn the_key_is_never_in_an_argument_or_a_file() {
        for k in KNOWN {
            let s = start(*k, "Why is web-01 slow?", URL, Path::new("/tmp/ai")).unwrap();
            let all = format!("{:?}", s);
            assert!(all.contains(TOKEN_VAR), "{}", k.name);
            assert!(all.contains(URL), "{}", k.name);
            assert!(!all.contains("orb_"), "{}", k.name);
        }
    }

    #[test]
    fn a_question_is_never_an_option() {
        let q = "--dangerously-skip-permissions";
        for id in ["claude-code", "codex"] {
            let a = start(known(id).unwrap(), q, URL, Path::new("/tmp")).unwrap().args;
            assert_eq!(a[a.len() - 2..], ["--".to_string(), q.to_string()]);
        }
        let a = start(known("gemini").unwrap(), q, URL, Path::new("/tmp")).unwrap().args;
        assert_eq!(a, [format!("--prompt-interactive={q}")]);
    }

    #[test]
    fn odd_questions_are_refused() {
        for bad in ["", "  ", "a\u{202e}b", "a\x1b[2Jb", &"x".repeat(MAX_QUESTION + 1)] {
            assert!(check_question(bad).is_err());
        }
        assert_eq!(check_question(" two\nlines ").unwrap(), "two\nlines");
        assert!(known("rm").is_err());
    }

    #[test]
    fn reads_the_path_between_the_marks() {
        assert_eq!(between("Welcome @@ home\n@@/a:/b@@").as_deref(), Some("/a:/b"));
        assert_eq!(between("bye@@/a:/b@@ see you").as_deref(), Some("/a:/b"));
        assert_eq!(between("nothing"), None);
        assert_eq!(between("@@@@"), None);
    }

    #[cfg(unix)]
    #[test]
    fn finds_only_programs_that_can_run() {
        use std::os::unix::fs::PermissionsExt;
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let put = |dir: &Path, name: &str, mode| {
            std::fs::write(dir.join(name), "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(dir.join(name), std::fs::Permissions::from_mode(mode)).unwrap();
        };
        put(a.path(), "claude", 0o644);
        put(b.path(), "claude", 0o755);
        put(b.path(), "codex", 0o755);
        let found = find_in(&[PathBuf::from("relative"), a.path().into(), b.path().into()]);
        assert_eq!(found.iter().map(|f| f.known.id).collect::<Vec<_>>(), ["claude-code", "codex"]);
        assert_eq!(found[0].path, b.path().join("claude"));
    }

    #[test]
    fn connects_for_good_only_where_there_is_a_command() {
        let [_, add] = connect_args(known("claude-code").unwrap(), URL, "orb_x").unwrap();
        assert!(add.contains(&"Authorization: Bearer orb_x".to_string()));
        assert!(connect_args(known("codex").unwrap(), URL, "orb_x").is_none());
    }
}
