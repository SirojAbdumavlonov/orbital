//! AI coding programs (Claude Code, Codex, …) running on the server inside
//! tmux, so they go on when Orbital disconnects. Nothing is changed in the
//! programs' own settings: whether one is working, waiting for an answer or
//! done is read from its screen and from when it last wrote to it.

use crate::error::{Error, Result};
use crate::shell::quote;
use crate::ssh::SshSession;
use crate::terminal::validate_tmux_name;
use serde::Serialize;

/// A program Orbital can start.
pub struct Program {
    pub id: &'static str,
    pub name: &'static str,
    pub bin: &'static str,
    /// What goes before a first task on its command line (joined to it when it ends in
    /// "="), so that a task starting with "-" stays a task; None when it takes none.
    task: Option<&'static str>,
    /// The maker's own install command, run by the user in a terminal.
    pub install: &'static str,
}

pub const PROGRAMS: &[Program] = &[
    Program {
        id: "claude",
        name: "Claude Code",
        bin: "claude",
        task: Some("--"),
        install: "curl -fsSL https://claude.ai/install.sh | bash",
    },
    Program {
        id: "codex",
        name: "Codex",
        bin: "codex",
        task: Some("--"),
        install: "curl -fsSL https://chatgpt.com/codex/install.sh | sh",
    },
    Program {
        id: "opencode",
        name: "OpenCode",
        bin: "opencode",
        task: Some("--prompt="),
        install: "curl -fsSL https://opencode.ai/v2/install | bash",
    },
    Program {
        id: "antigravity",
        name: "Antigravity CLI",
        bin: "agy",
        task: None,
        install: "curl -fsSL https://antigravity.google/cli/install.sh | bash",
    },
];

fn program(id: &str) -> Result<&'static Program> {
    PROGRAMS
        .iter()
        .find(|p| p.id == id)
        .ok_or_else(|| Error::InvalidInput(format!("unknown AI program: {id}")))
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AiProgram {
    pub id: String,
    pub name: String,
    pub installed: bool,
    pub takes_task: bool,
    pub install: String,
}

/// What can be started here.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AiSetup {
    pub tmux: bool,
    pub programs: Vec<AiProgram>,
    /// Folders with a Git repository in them, to choose from.
    pub folders: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum AiState {
    Working,
    /// It asks something: a permission, a choice, a sign-in.
    Waiting,
    /// It is quiet: done, and ready for the next task.
    Ready,
    /// The program has ended; its terminal is a plain shell now.
    Ended,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AiSession {
    /// tmux's own number for the pane (`%5`).
    pub pane: String,
    pub session: String,
    pub window: u32,
    /// A program's id; "gemini" too for one started by hand.
    pub program: String,
    pub name: String,
    /// Started by Orbital, not by hand in some tmux.
    pub ours: bool,
    pub state: AiState,
    pub folder: String,
    /// What the program says it is doing, when it sets the terminal's title.
    pub title: Option<String>,
    /// Unix seconds.
    pub created: Option<i64>,
    /// The last lines on its screen.
    pub screen: Vec<String>,
}

const PREFIX: &str = "orbital-ai-";
/// Lines of the screen kept to show and to judge by.
const LINES: usize = 14;
/// A program that is busy redraws its clock or spinner every second or so.
const QUIET_SECS: i64 = 6;

/// Where installers put programs that a command over SSH doesn't have on its PATH.
const FIND: &str = r#"find_ai() {
  p=$(command -v "$1" 2>/dev/null); case "$p" in /*) printf '%s\n' "$p"; return;; esac
  for d in "$HOME/.local/bin" "$HOME/.claude/local" "$HOME/.opencode/bin" "$HOME/.npm-global/bin" "$HOME/.bun/bin" "$HOME/.volta/bin" "$HOME"/.nvm/versions/node/*/bin /usr/local/bin /home/linuxbrew/.linuxbrew/bin; do
    [ -f "$d/$1" ] && [ -x "$d/$1" ] && { printf '%s\n' "$d/$1"; return; }
  done
}
"#;

fn sh(script: &str) -> String {
    format!("sh -c {}", quote(script))
}

pub(crate) fn setup_script() -> String {
    let bins: Vec<&str> = PROGRAMS.iter().map(|p| p.bin).collect();
    sh(&format!(
        "{FIND}command -v tmux >/dev/null 2>&1 && echo tmux\n\
         for b in {}; do [ -n \"$(find_ai \"$b\")\" ] && echo \"bin $b\"; done\n\
         find \"$HOME\" /srv /opt /var/www -maxdepth 4 \\( -name node_modules -o -name .cache \\) -prune -o -name .git -print 2>/dev/null | head -n 40 | sed 's/^/git /'\n\
         true",
        bins.join(" ")
    ))
}

pub fn parse_setup(out: &str) -> AiSetup {
    let has = |line: &str| out.lines().any(|l| l == line);
    let mut folders: Vec<String> = out
        .lines()
        .filter_map(|l| l.strip_prefix("git ")?.strip_suffix("/.git"))
        // Tools keep clones of their own in hidden folders.
        .filter(|f| f.starts_with('/') && !f.contains("/."))
        .map(str::to_string)
        .collect();
    folders.sort();
    folders.dedup();
    AiSetup {
        tmux: has("tmux"),
        programs: PROGRAMS
            .iter()
            .map(|p| AiProgram {
                id: p.id.into(),
                name: p.name.into(),
                installed: has(&format!("bin {}", p.bin)),
                takes_task: p.task.is_some(),
                install: p.install.into(),
            })
            .collect(),
        folders,
    }
}

/// Every tmux pane, then the screens of those that hold an AI program.
/// Titles and paths may hold anything, so they come last.
pub(crate) fn list_script() -> String {
    sh(r#"command -v tmux >/dev/null 2>&1 || exit 0
echo "now $(date +%s)"; echo "host $(uname -n)"
L=$(tmux -u list-panes -a -F 'pane #{pane_id}|#{session_name}|#{window_id}|#{window_activity}|#{session_created}|#{pane_current_command}|#{@orbital_ai}|#{@orbital_ended}|#{pane_current_path}|#{pane_title}' 2>/dev/null)
printf '%s\n' "$L" | while IFS='|' read -r id s w act made cmd ai rest; do
  id=${id#pane }
  case "$s" in orbital-view-*|'') continue;; esac
  case "$ai|$cmd" in
    ?*'|'*|'|claude'|'|codex'|'|opencode'|'|agy'|'|gemini')
      printf '%s\n' "pane $id|$s|$w|$act|$made|$cmd|$ai|$rest"
      tmux -u capture-pane -p -t "$id" 2>/dev/null | grep -v '^[[:space:]]*$' | tail -n 14 | sed 's/^/ /';;
  esac
done
true"#)
}

pub fn parse_list(out: &str) -> Vec<AiSession> {
    let value = |k: &str| out.lines().find_map(|l| l.strip_prefix(k));
    let now: i64 = value("now ").and_then(|v| v.trim().parse().ok()).unwrap_or(0);
    let host = value("host ").unwrap_or("").trim().to_string();
    let mut found: Vec<(AiSession, i64, bool)> = Vec::new();
    for line in out.lines() {
        if let Some(rest) = line.strip_prefix("pane ") {
            found.extend(parse_pane(rest, &host));
        } else if let (Some(text), Some((s, ..))) = (line.strip_prefix(' '), found.last_mut()) {
            s.screen.push(text.trim_end().to_string());
        }
    }
    found
        .into_iter()
        .map(|(mut s, active, ended)| {
            s.state = state(&s.screen, now - active, ended);
            s
        })
        .collect()
}

fn parse_pane(line: &str, host: &str) -> Option<(AiSession, i64, bool)> {
    let mut f = line.splitn(10, '|');
    let pane = f.next()?.to_string();
    pane_id(&pane).ok()?;
    let session = f.next()?.to_string();
    let window = f.next()?.strip_prefix('@')?.parse().ok()?;
    let active = f.next()?.parse().ok()?;
    let created = f.next()?.parse().ok();
    let command = f.next()?;
    let ours = f.next()?;
    let ended = f.next()? == "1";
    let folder = f.next()?.to_string();
    let title = f.next().unwrap_or("");
    let known = PROGRAMS
        .iter()
        .find(|p| if ours.is_empty() { p.bin == command } else { p.id == ours });
    let (program, name) = match known {
        Some(p) => (p.id, p.name),
        None if command == "gemini" => ("gemini", "Gemini CLI"),
        None => return None,
    };
    // Programs put a spinner or a star before the title.
    let title = title.trim_start_matches(|c: char| !c.is_alphanumeric()).trim();
    let says = !title.is_empty() && title != host && title != name && title != command && !ended;
    Some((
        AiSession {
            pane,
            session,
            window,
            program: program.into(),
            name: name.into(),
            ours: !ours.is_empty(),
            state: AiState::Ready,
            folder,
            title: says.then(|| title.chars().take(120).collect()),
            created,
            screen: Vec::new(),
        },
        active,
        ended,
    ))
}

fn state(screen: &[String], quiet: i64, ended: bool) -> AiState {
    if ended {
        return AiState::Ended;
    }
    if asks(screen) {
        return AiState::Waiting;
    }
    let busy = screen.iter().any(|l| {
        let l = l.to_lowercase();
        l.contains("esc to interrupt") || l.contains("esc interrupt")
    });
    if busy || quiet < QUIET_SECS {
        AiState::Working
    } else {
        AiState::Ready
    }
}

/// Whether the end of the screen is a question: a numbered choice with a marker
/// on one of its lines, a menu's key help, "(y/n)", or buttons to allow or refuse something.
fn asks(screen: &[String]) -> bool {
    let end = &screen[screen.len().saturating_sub(LINES)..];
    let bare: Vec<&str> = end
        .iter()
        .map(|l| l.trim_matches(|c: char| c.is_whitespace() || "│┃|║".contains(c)))
        .collect();
    let number = |l: &str| -> Option<u32> {
        let digits = l.len() - l.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        l[digits..].starts_with(['.', ')']).then(|| l[..digits].parse().ok()).flatten()
    };
    let marked = |l: &str| l.strip_prefix(['❯', '›', '▶', '●', '>']).and_then(|r| number(r.trim_start()));
    let choice = bare.iter().enumerate().any(|(i, l)| {
        marked(l).is_some_and(|n| {
            // A list needs a second entry; longer entries wrap over a few lines.
            let near = &bare[i.saturating_sub(4)..(i + 5).min(bare.len())];
            near.iter().filter_map(|x| number(x)).any(|m| m.abs_diff(n) == 1)
        })
    });
    let text = bare.join("\n").to_lowercase();
    // The line under a menu says how to choose: "enter to continue", "enter select".
    let menu = bare.iter().rev().take(2).any(|l| {
        let l = l.to_lowercase().replace("enter to ", "enter ");
        ["continue", "select", "confirm"].iter().any(|w| l.contains(&format!("enter {w}")))
    });
    choice
        || menu
        || ["(y/n)", "[y/n]", "(yes/no)"]
            .iter()
            .any(|q| bare.iter().rev().take(3).any(|l| l.to_lowercase().contains(q)))
        || (text.contains("allow once") && (text.contains("reject") || text.contains("deny")))
}

fn pane_id(pane: &str) -> Result<&str> {
    let ok = pane
        .strip_prefix('%')
        .is_some_and(|n| !n.is_empty() && n.len() < 10 && n.bytes().all(|b| b.is_ascii_digit()));
    ok.then_some(pane).ok_or_else(|| Error::InvalidInput("not a tmux pane".into()))
}

/// The folder as shell text: absolute, or under the home folder.
fn folder_expr(folder: &str) -> Result<String> {
    let f = folder.trim();
    if f.is_empty() || f == "~" {
        return Ok("\"$HOME\"".into());
    }
    if f.contains(['\n', '\r', '\0']) || !(f.starts_with('/') || f.starts_with("~/")) {
        return Err(Error::InvalidInput("the folder has to be a full path, or start with ~/".into()));
    }
    Ok(match f.strip_prefix("~/") {
        Some(rest) => format!("\"$HOME\"/{}", quote(rest)),
        None => quote(f),
    })
}

/// What the tmux window runs: the program in the user's login environment, then a
/// shell, so that what it printed last can still be read. $1 is the program.
const RUN: &str = r#"p=$1; shift; trap : INT
case "${SHELL##*/}" in
  bash|zsh|sh|dash|ksh) "$SHELL" -l -c 'PATH="${0%/*}:$PATH"; export PATH; exec "$0" "$@"' "$p" "$@";;
  *) PATH="${p%/*}:$PATH"; export PATH; "$p" "$@";;
esac
tmux set-option -w -t "$TMUX_PANE" @orbital_ended 1
exec "${SHELL:-/bin/sh}" -l"#;

const MAX_TASK: usize = 8000;

pub(crate) fn start_script(id: &str, session: &str, folder: &str, task: &str) -> Result<String> {
    let p = program(id)?;
    validate_tmux_name(session)?;
    let task = task.trim();
    if task.len() > MAX_TASK || task.contains('\0') {
        return Err(Error::InvalidInput(format!("the task is too long (at most {MAX_TASK} characters)")));
    }
    let args = match (task.is_empty(), p.task) {
        (true, _) => String::new(),
        (false, Some(before)) if before.ends_with('=') => format!(" {}", quote(&format!("{before}{task}"))),
        (false, Some(before)) => format!(" {before} {}", quote(task)),
        (false, None) => return Err(Error::InvalidInput(format!("{} can't be given a first task", p.name))),
    };
    Ok(sh(&format!(
        "{FIND}command -v tmux >/dev/null 2>&1 || {{ echo no-tmux; exit 1; }}\n\
         d={folder}; [ -d \"$d\" ] && [ -x \"$d\" ] || {{ echo no-folder; exit 1; }}\n\
         p=$(find_ai {bin}); [ -n \"$p\" ] || {{ echo no-program; exit 1; }}\n\
         tmux -u new-session -d -s {session} -x 120 -y 36 -c \"$d\" sh -c {run} sh \"$p\"{args} || exit 1\n\
         tmux set-option -w -t '={session}:' @orbital_ai {id}\n\
         echo started",
        folder = folder_expr(folder)?,
        bin = p.bin,
        run = quote(RUN),
    )))
}

/// Ends a pane, if it is still the one that was shown: tmux counts from zero again after a restart.
pub(crate) fn stop_script(pane: &str, session: &str) -> Result<String> {
    let pane = pane_id(pane)?;
    Ok(sh(&format!(
        "tmux list-panes -a -F '#{{pane_id}}|#{{session_name}}' 2>/dev/null | grep -qxF {} || exit 0\ntmux kill-pane -t '{pane}'",
        quote(&format!("{pane}|{session}"))
    )))
}

/// "Claude Code in ~/shop", for the activity log. The task stays out: it may hold anything.
pub(crate) fn describe(id: &str, folder: &str) -> String {
    let name = PROGRAMS.iter().find(|p| p.id == id).map_or(id, |p| p.name);
    let f = folder.trim();
    format!("{name} in {}", if f.is_empty() { "~" } else { f })
}

impl SshSession {
    pub async fn ai_setup(&self) -> Result<AiSetup> {
        Ok(parse_setup(&self.exec(&setup_script()).await?.stdout))
    }

    pub async fn ai_sessions(&self) -> Result<Vec<AiSession>> {
        Ok(parse_list(&self.exec(&list_script()).await?.stdout))
    }

    pub async fn start_ai_session(&self, id: &str, folder: &str, task: &str) -> Result<AiSession> {
        let p = program(id)?;
        let tag = uuid::Uuid::new_v4().simple().to_string();
        let session = format!("{PREFIX}{id}-{}", &tag[..6]);
        let out = self.exec(&start_script(id, &session, folder, task)?).await?;
        let said = |w: &str| out.stdout.lines().any(|l| l == w);
        if !said("started") {
            return Err(Error::Other(if said("no-tmux") {
                "tmux is not installed on this server".into()
            } else if said("no-folder") {
                format!(
                    "there is no folder {folder} on this server, or {} can't open it",
                    self.profile.username
                )
            } else if said("no-program") {
                format!("{} is not installed for {} on this server", p.name, self.profile.username)
            } else {
                format!("tmux couldn't start it: {}", out.stderr.trim())
            }));
        }
        self.ai_sessions()
            .await?
            .into_iter()
            .find(|s| s.session == session)
            .ok_or_else(|| Error::Other(format!("{} ended at once", p.name)))
    }

    pub async fn stop_ai_session(&self, pane: &str, session: &str) -> Result<Vec<AiSession>> {
        let out = self.exec(&stop_script(pane, session)?).await?;
        if out.exit_code != 0 {
            return Err(Error::Other(format!("tmux couldn't stop it: {}", out.stderr.trim())));
        }
        self.ai_sessions().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(s: &str) -> Vec<String> {
        s.lines().map(str::to_string).collect()
    }

    #[test]
    fn setup_lists_programs_and_repositories() {
        let s = parse_setup("tmux\nbin claude\nbin agy\ngit /srv/shop/.git\ngit /home/a/.oh-my-zsh/.git\ngit /srv/shop/.git\nnoise\n");
        assert!(s.tmux);
        let on: Vec<_> = s.programs.iter().filter(|p| p.installed).map(|p| p.id.as_str()).collect();
        assert_eq!(on, ["claude", "antigravity"]);
        assert_eq!(s.folders, ["/srv/shop"]);
        assert!(!parse_setup("").tmux);
    }

    #[test]
    fn lists_ours_and_those_started_by_hand() {
        let out = "now 1000\nhost web-1\n\
            pane %3|orbital-ai-claude-ab12cd|@4|999|500|claude|claude||/srv/shop|✳ Fix the | checkout\n hello\n  esc to interrupt\n\
            pane %5|work|@6|900|400|codex|||/srv/api|web-1\n done\n\
            pane %7|orbital-ai-codex-aa11bb|@8|990|400|bash|codex|1|/srv|x\n $\n\
            pane %8|other|@9|990|400|vim|||/srv|x\n\
            pane 9|bad|@9|990|400|claude|||/srv|x\n";
        let l = parse_list(out);
        assert_eq!(l.len(), 3, "{l:?}");
        assert_eq!(
            (l[0].pane.as_str(), l[0].window, l[0].ours, l[0].state),
            ("%3", 4, true, AiState::Working)
        );
        assert_eq!(l[0].title.as_deref(), Some("Fix the | checkout"));
        assert_eq!(l[0].screen, ["hello", " esc to interrupt"]);
        assert_eq!(
            (l[1].name.as_str(), l[1].ours, l[1].state, &l[1].title),
            ("Codex", false, AiState::Ready, &None)
        );
        assert_eq!(l[2].state, AiState::Ended);
    }

    #[test]
    fn knows_a_question_from_an_answer() {
        let claude =
            " Bash command\n   npm test\n Do you want to proceed?\n ❯ 1. Yes\n   2. Yes, and don't ask again\n   3. No\n Esc to cancel";
        let codex = "  Would you like to run the following command?\n  $ make\n› 1. Yes, proceed (y)\n  2. No, and tell Codex what to do differently (esc)";
        let boxed = "│ Allow execution? │\n│ ● 1. Yes, allow once │\n│   2. No │";
        let second = "  1. Yes\n❯ 2. No";
        let buttons = "Permission required\n Allow once   Allow always   Reject";
        let menu = " ❯ ✔ Auto (match terminal)\n     Dark mode\n ↑/↓ to navigate · enter to continue · ctrl+t to disable highlighting";
        for s in [claude, codex, boxed, second, buttons, menu, "Continue? (y/n)"] {
            assert!(asks(&lines(s)), "{s}");
            assert_eq!(state(&lines(s), 1, false), AiState::Waiting);
        }
        let done = "● Done. What I changed:\n  1. The price\n  2. The tax\n╭────╮\n❯ \n╰────╯\n ? for shortcuts";
        for s in [done, "❯ 1. fix the price", "", "› Write tests for @filename"] {
            assert!(!asks(&lines(s)), "{s}");
            assert_eq!(state(&lines(s), 60, false), AiState::Ready);
            assert_eq!(state(&lines(s), 1, false), AiState::Working);
        }
        // A long command is silent, but the program still says it can be interrupted.
        assert_eq!(state(&lines("✻ Running… (3m · esc to interrupt)"), 90, false), AiState::Working);
    }

    #[test]
    fn nothing_typed_reaches_the_shell_unquoted() {
        let s = start_script("claude", "orbital-ai-claude-1", "~/my app; id", "fix $(reboot) 'now'").unwrap();
        assert!(!s.contains("; id\"") && s.contains("my app; id"), "{s}");
        // Undo the outer quoting: what sh gets still has both as single words.
        let words = shell_words(&s);
        assert!(words.contains("\"$HOME\"/'my app; id'"), "{words}");
        assert!(words.contains("'fix $(reboot) "), "{words}");
        for bad in ["relative", "", "/a\nb"] {
            assert_eq!(folder_expr(bad).is_ok(), bad.is_empty(), "{bad:?}");
        }
        assert!(start_script("nope", "a", "~", "").is_err());
        assert!(start_script("antigravity", "a", "~", "task").is_err());
        assert!(start_script("claude", "a b", "~", "").is_err());
        assert!(stop_script("%1; reboot", "a").is_err() && stop_script("%", "a").is_err() && stop_script("%12", "a").is_ok());
        assert_eq!(describe("codex", " "), "Codex in ~");
    }

    /// The script inside `sh -c '…'`, as sh reads it.
    fn shell_words(s: &str) -> String {
        let o = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!("printf %s {}", s.strip_prefix("sh -c ").unwrap()))
            .output()
            .unwrap();
        String::from_utf8(o.stdout).unwrap()
    }
}
