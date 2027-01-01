//! Interactive PTY shells over the existing SSH connection — no separate
//! Terminal.app / iTerm needed. Output is pushed to a sink (the UI channel).
//!
//! When the profile can use sudo, a terminal can open as root: the shell is
//! `sudo -i` (or `sudo -s` to stay in a chosen folder). With a saved sudo
//! password, sudo asks with a marker prompt; the reader hides the marker and
//! answers once with the password, which sudo reads with echo off, so it is
//! never shown on screen, sent through the UI, or logged. Keys typed before
//! sudo has accepted it are held back (`InputGate`): sudo would otherwise read
//! them as the password, and the real password would then reach the shell.

use crate::error::{Error, Result};
use crate::profiles::SudoMode;
use crate::secrets::Secret;
use crate::shell::quote;
use crate::ssh::SshSession;
use russh::client::Msg;
use russh::{ChannelMsg, ChannelWriteHalf};
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinHandle;
use zeroize::Zeroizing;

pub enum TermEvent {
    Data(Vec<u8>),
    Exit(Option<u32>),
    /// Mosh only: nothing has been heard from the server for a while (true), or it is back.
    Quiet(bool),
}

/// How keys reach the shell.
enum Line {
    Ssh {
        writer: Arc<ChannelWriteHalf<Msg>>,
        gate: Arc<tokio::sync::Mutex<InputGate>>,
    },
    Mosh(tokio::sync::mpsc::UnboundedSender<crate::mosh::Ask>),
    /// A program on this computer.
    Local(crate::localpty::LocalPty),
}

pub struct Terminal {
    pub id: String,
    pub cwd: Option<String>,
    /// The shell runs as root (through sudo).
    pub root: bool,
    line: Line,
    reader_task: JoinHandle<()>,
}

impl Terminal {
    pub(crate) fn local(pty: crate::localpty::LocalPty, done: tokio::sync::oneshot::Receiver<()>) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            cwd: None,
            root: false,
            line: Line::Local(pty),
            reader_task: tokio::spawn(async move { drop(done.await) }),
        }
    }

    /// It has its own way to the server, so it goes on without the SSH connection
    /// (and takes none of its channels).
    pub fn independent(&self) -> bool {
        matches!(self.line, Line::Mosh(_))
    }

    /// Whether the shell has ended, so its channel no longer counts against the server's limit.
    pub fn ended(&self) -> bool {
        self.reader_task.is_finished()
    }

    pub async fn write(&self, data: &[u8]) -> Result<()> {
        match &self.line {
            Line::Ssh { writer, gate } => {
                // The lock is held while writing, so held keys always go out first.
                let mut gate = gate.lock().await;
                if let Some(now) = gate.push(data) {
                    writer.data(&now[..]).await?;
                }
            }
            // It fails only when the shell has ended.
            Line::Mosh(ask) => drop(ask.send(crate::mosh::Ask::Keys(data.to_vec()))),
            Line::Local(pty) => pty.write(data),
        }
        Ok(())
    }

    pub async fn resize(&self, cols: u32, rows: u32) -> Result<()> {
        match &self.line {
            Line::Ssh { writer, .. } => writer.window_change(cols.max(1), rows.max(1), 0, 0).await?,
            Line::Mosh(ask) => drop(ask.send(crate::mosh::Ask::Size(cols, rows))),
            Line::Local(pty) => pty.resize(cols, rows),
        }
        Ok(())
    }

    pub async fn close(&self) {
        match &self.line {
            Line::Ssh { writer, .. } => {
                let _ = writer.eof().await;
                let _ = writer.close().await;
                self.reader_task.abort();
            }
            // Its task says goodbye to the server and then ends by itself.
            Line::Mosh(ask) => drop(ask.send(crate::mosh::Ask::Close)),
            Line::Local(pty) => pty.kill(),
        }
    }
}

/// The prompt sudo prints when Orbital will answer it. Never shown to the user.
pub(crate) const SUDO_MARKER: &str = "[orbital:sudo]";
/// What the user sees instead, if they have to type the password themselves.
const SUDO_PROMPT: &str = "[sudo] password: ";

/// The command a terminal runs. `None` is the account's own login shell.
pub(crate) fn shell_command(cwd: Option<&str>, root: Option<SudoMode>) -> Option<String> {
    let cd = cwd.map(|d| format!("cd -- {} 2>/dev/null || cd; ", quote(d)));
    // -s keeps the folder for "Open terminal here"; -i is a full root login otherwise.
    let flag = if cwd.is_some() { "-s" } else { "-i" };
    match root {
        None => cd.map(|cd| format!("{cd}exec \"${{SHELL:-/bin/sh}}\" -l")),
        Some(SudoMode::Password) => Some(format!("{}exec sudo -p {} {flag}", cd.unwrap_or_default(), quote(SUDO_MARKER))),
        // Passwordless sudo: if it doesn't work after all, say so and stay as the user.
        Some(_) => Some(format!(
            "{}if sudo -n true 2>/dev/null; then exec sudo -n {flag}; fi; \
             printf '%s\\r\\n' 'Orbital: sudo needs a password here, so this shell runs as your own user.'; \
             exec \"${{SHELL:-/bin/sh}}\" -l",
            cd.unwrap_or_default()
        )),
    }
}

/// What a terminal runs.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Launch {
    /// The login shell (or a root shell).
    #[default]
    Shell,
    /// A tmux session, created or reattached by name: it keeps running when
    /// Orbital disconnects, and the next terminal with that name picks it up.
    /// With `window` (tmux's own number, `@3`), only that window of it.
    Tmux {
        session: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        window: Option<u32>,
    },
    /// A shell inside a Docker container (bash when it has one, else sh).
    Container { id: String },
    /// A login shell over Mosh (see mosh.rs).
    Mosh,
}

/// tmux session names Orbital accepts: letters, digits, `-`, `_` and `.`.
pub fn validate_tmux_name(n: &str) -> Result<&str> {
    let ok = !n.is_empty() && n.len() <= 40 && n.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) && !n.starts_with('-');
    if ok {
        Ok(n)
    } else {
        Err(Error::InvalidInput(
            "a tmux session name is letters, digits, '-', '_' or '.' (up to 40)".into(),
        ))
    }
}

const NO_TMUX: &str = "Orbital: tmux is not installed on this server (apt install tmux, or dnf install tmux), so this is a plain shell.";

/// The command a terminal runs, or None for the login shell as it is.
pub(crate) fn launch_command(cwd: Option<&str>, root: Option<SudoMode>, launch: &Launch) -> Result<Option<String>> {
    // How root commands are started: sudo with Orbital's marker prompt (answered
    // with the saved password), or passwordless sudo.
    let sudo = |cmd: &str| match root {
        None => format!("exec {cmd}"),
        Some(SudoMode::Password) => format!("exec sudo -p {} {cmd}", quote(SUDO_MARKER)),
        Some(_) => format!("exec sudo -n {cmd}"),
    };
    let cd = cwd.map(|d| format!("cd -- {} 2>/dev/null || cd; ", quote(d))).unwrap_or_default();
    match launch {
        Launch::Shell => Ok(shell_command(cwd, root)),
        Launch::Tmux {
            session,
            window: Some(window),
        } => {
            validate_tmux_name(session)?;
            Ok(Some(sudo(&format!("sh -c {}", quote(&window_script(session, *window))))))
        }
        Launch::Tmux { session, window: None } => {
            let name = quote(validate_tmux_name(session)?);
            let fallback = shell_command(cwd, root).unwrap_or_else(|| "exec \"${SHELL:-/bin/sh}\" -l".into());
            // The fallback repeats the cd; harmless.
            let fallback = fallback.split("; ").last().unwrap_or(&fallback).to_string();
            Ok(Some(format!(
                "{cd}if command -v tmux >/dev/null 2>&1; then {}; fi; printf '%s\\r\\n' {}; {fallback}",
                sudo(&format!("tmux new-session -A -s {name}")),
                quote(NO_TMUX)
            )))
        }
        Launch::Mosh => Err(Error::InvalidInput("Mosh doesn't run over the SSH connection".into())),
        Launch::Container { id } => {
            let id = crate::shell::validate_container(id)?;
            let inner = quote("command -v bash >/dev/null 2>&1 && exec bash || exec sh");
            Ok(Some(sudo(&format!("docker exec -it {} sh -c {inner}", quote(id)))))
        }
    }
}

/// Views Orbital opens on single windows; never listed.
const VIEW: &str = "orbital-view-";

/// Shows one window of a session, without tmux's own bar. The view is a second
/// session in the same group, so every tab can be on a different window. It goes
/// when the tab closes (the windows stay), and closes itself when its window does.
fn window_script(session: &str, window: u32) -> String {
    let gone = quote("Orbital: this tmux window has been closed.");
    format!(
        "has() {{ tmux list-windows -t '={session}' -F '#{{window_id}}' 2>/dev/null | grep -qx '@{window}'; }}; \
         if ! has; then printf '%s\\r\\n' {gone}; exit 0; fi; v={VIEW}{window}-$$; \
         exec tmux new-session -t '={session}' -s \"$v\" \\; set-option destroy-unattached on \\; set-option status off \\; \
         set-hook -t \"$v\" window-unlinked \"if-shell \\\"tmux list-windows -t =$v -F '##{{window_id}}' | grep -qx @{window}\\\" '' 'kill-session -t =$v'\" \\; \
         select-window -t '@{window}'"
    )
}

/// A window of a tmux session.
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TmuxWindow {
    /// tmux's number for it, which never changes.
    pub id: u32,
    pub index: u32,
    pub name: String,
    pub active: bool,
}

/// A tmux session on the server.
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TmuxSession {
    pub name: String,
    pub windows: u32,
    pub open: Vec<TmuxWindow>,
    /// Shown in another terminal right now.
    pub attached: bool,
    /// Unix seconds.
    pub created: Option<i64>,
}

pub(crate) const TMUX_LIST: &str =
    "tmux ls -F '#{session_name}|#{session_windows}|#{session_attached}|#{session_created}' 2>/dev/null; echo '--windows--'; \
     tmux list-windows -a -F '#{session_name}|#{window_id}|#{window_index}|#{window_active}|#{window_name}' 2>/dev/null; true";

fn parse_tmux_window(l: &str) -> Option<(&str, TmuxWindow)> {
    let mut f = l.splitn(5, '|');
    let session = f.next()?;
    let w = TmuxWindow {
        id: f.next()?.strip_prefix('@')?.parse().ok()?,
        index: f.next()?.parse().ok()?,
        active: f.next()? == "1",
        name: f.next()?.trim().to_string(),
    };
    Some((session, w))
}

pub fn parse_tmux_ls(out: &str) -> Vec<TmuxSession> {
    let (sessions, windows) = out.split_once("--windows--").unwrap_or((out, ""));
    let windows: Vec<_> = windows.lines().filter_map(parse_tmux_window).collect();
    let windows_of = |name: &str| windows.iter().filter(|(s, _)| *s == name).map(|(_, w)| w.clone()).collect();
    sessions
        .lines()
        .filter(|l| !l.starts_with(VIEW))
        .filter_map(|l| {
            let mut f = l.split('|');
            let name = f.next()?.trim();
            let windows = f.next()?.trim().parse().ok()?;
            let attached = f.next()?.trim() != "0";
            let created = f.next().and_then(|c| c.trim().parse().ok());
            (!name.is_empty()).then(|| TmuxSession {
                name: name.to_string(),
                windows,
                open: windows_of(name),
                attached,
                created,
            })
        })
        .collect()
}

/// Keys typed while a root shell is still being set up. Most of the time it
/// is open and passes everything through.
pub(crate) struct InputGate {
    held: Option<Vec<u8>>,
}

/// Type-ahead beyond this is dropped rather than kept without limit.
const MAX_HELD: usize = 64 * 1024;

impl InputGate {
    pub(crate) fn new(hold: bool) -> Self {
        Self { held: hold.then(Vec::new) }
    }

    /// What to send now: `None` while the gate is closed (the keys are kept).
    pub(crate) fn push(&mut self, data: &[u8]) -> Option<Vec<u8>> {
        match &mut self.held {
            Some(buf) => {
                if buf.len() + data.len() <= MAX_HELD {
                    buf.extend_from_slice(data);
                }
                None
            }
            None => Some(data.to_vec()),
        }
    }

    /// Open the gate and hand back what was typed meanwhile, to send.
    pub(crate) fn open(&mut self) -> Vec<u8> {
        self.held.take().unwrap_or_default()
    }

    /// Open the gate and forget what was typed: sudo now wants the password
    /// from the user, and earlier keys would be taken as a wrong one.
    pub(crate) fn open_discarding(&mut self) {
        self.held = None;
    }
}

/// Remove `secret` from terminal output: a last guard in case a terminal
/// echoed the password after all.
pub(crate) fn redact(data: &[u8], secret: &[u8]) -> Vec<u8> {
    if secret.is_empty() || data.len() < secret.len() {
        return data.to_vec();
    }
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        if data[i..].starts_with(secret) {
            i += secret.len();
        } else {
            out.push(data[i]);
            i += 1;
        }
    }
    out
}

/// After the password was sent: has sudo accepted it? Decided on the first
/// output that isn't only line breaks.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Undecided,
    Accepted,
    Refused,
}

pub(crate) fn verdict(out: &[u8]) -> Verdict {
    if out.iter().all(|b| b.is_ascii_whitespace()) {
        return Verdict::Undecided;
    }
    let text = String::from_utf8_lossy(out);
    if text.contains(SUDO_MARKER) || text.contains("Sorry, try again") || text.contains("incorrect password") {
        Verdict::Refused
    } else {
        Verdict::Accepted
    }
}

/// Holds back output until sudo's marker prompt appears (or it is clear none
/// will), so the marker is never displayed.
pub(crate) struct PromptFilter {
    pending: Vec<u8>,
    waiting: bool,
}

pub(crate) enum Filtered {
    /// Show this; keep waiting.
    Hold,
    /// Show this.
    Show(Vec<u8>),
    /// The marker was found: show this, and answer the prompt.
    Answer(Vec<u8>),
}

impl PromptFilter {
    pub(crate) fn new(waiting: bool) -> Self {
        Self {
            pending: Vec::new(),
            waiting,
        }
    }

    pub(crate) fn feed(&mut self, data: &[u8]) -> Filtered {
        if !self.waiting {
            return Filtered::Show(data.to_vec());
        }
        self.pending.extend_from_slice(data);
        let marker = SUDO_MARKER.as_bytes();
        if let Some(i) = self.pending.windows(marker.len()).position(|w| w == marker) {
            self.waiting = false;
            let mut out = self.pending[..i].to_vec();
            out.extend_from_slice(&self.pending[i + marker.len()..]);
            self.pending.clear();
            return Filtered::Answer(out);
        }
        // A part of the marker may still be on its way; anything long is not a prompt.
        if self.pending.len() > 4096 {
            return Filtered::Show(self.flush());
        }
        Filtered::Hold
    }

    /// Stop waiting (no prompt came) and release what was held back.
    pub(crate) fn flush(&mut self) -> Vec<u8> {
        self.waiting = false;
        std::mem::take(&mut self.pending)
    }

    /// Later prompts (a wrong password) are the user's to answer: show sudo's usual text.
    pub(crate) fn relabel(data: &[u8]) -> Vec<u8> {
        let marker = SUDO_MARKER.as_bytes();
        let mut out = Vec::with_capacity(data.len());
        let mut i = 0;
        while i < data.len() {
            if data[i..].starts_with(marker) {
                out.extend_from_slice(SUDO_PROMPT.as_bytes());
                i += marker.len();
            } else {
                out.push(data[i]);
                i += 1;
            }
        }
        out
    }
}

/// Channels left free for files and everything else Orbital does on the server.
const RESERVED_CHANNELS: u32 = 3;
/// Terminals one connection may hold when the server's `MaxSessions` can't be
/// read: OpenSSH's default of 10, less the reserved ones.
pub const DEFAULT_TERMINALS: usize = 7;
/// However high `MaxSessions` is set, no more than this.
pub const MOST_TERMINALS: usize = 32;

/// Terminals one connection may hold on a server with this `MaxSessions`.
pub fn terminals_for(max_sessions: Option<u32>) -> usize {
    match max_sessions {
        Some(n) => (n.saturating_sub(RESERVED_CHANNELS) as usize).clamp(1, MOST_TERMINALS),
        None => DEFAULT_TERMINALS,
    }
}

/// Ask sshd for its effective settings for this user and address, so `Match`
/// blocks count. Older versions want all of `user`, `host` and `addr`.
fn max_sessions_command(user: &str, addr: Option<std::net::IpAddr>) -> String {
    let whole = match addr {
        Some(a) => format!("sshd -T -C {} 2>/dev/null || ", quote(&format!("user={user},host={a},addr={a}"))),
        None => String::new(),
    };
    format!("PATH=\"$PATH:/usr/sbin:/sbin\"; {whole}sshd -T 2>/dev/null")
}

fn parse_max_sessions(out: &str) -> Option<u32> {
    out.lines().find_map(|l| {
        let (key, value) = l.trim().split_once(' ')?;
        key.eq_ignore_ascii_case("maxsessions").then(|| value.trim().parse().ok()).flatten()
    })
}

impl SshSession {
    /// How many terminals this connection may hold, from the server's
    /// `MaxSessions`. Reading it needs root; without, the default applies.
    /// Asked once: sshd fixes the number when a connection starts.
    pub async fn terminal_limit(&self) -> usize {
        let ask = async {
            let from = self.exec("printf %s \"${SSH_CONNECTION%% *}\"").await?;
            let addr = from.stdout.trim().parse().ok();
            let (o, _) = self.exec_inspect(&max_sessions_command(&self.profile.username, addr)).await?;
            Ok::<_, Error>(terminals_for(parse_max_sessions(&o.stdout)))
        };
        // A command that failed is asked again next time.
        self.terminal_limit
            .get_or_try_init(|| ask)
            .await
            .copied()
            .unwrap_or(DEFAULT_TERMINALS)
    }

    /// Whether terminals on this connection can open as root.
    pub fn terminal_root_available(&self) -> bool {
        self.elevation_needed()
    }

    /// A new window in a session, without showing it there.
    pub async fn tmux_new_window(&self, session: &str, root: bool) -> Result<TmuxWindow> {
        let name = validate_tmux_name(session)?;
        let cmd = format!("tmux new-window -d -P -F '#{{session_name}}|#{{window_id}}|#{{window_index}}|0|#{{window_name}}' -t '={name}:'");
        let out = if root && self.elevation_needed() {
            self.exec_privileged(&cmd).await?
        } else {
            self.exec(&cmd).await?
        };
        out.stdout
            .lines()
            .find_map(parse_tmux_window)
            .map(|(_, w)| w)
            .ok_or_else(|| Error::Other(format!("tmux didn't open a window: {}", out.stderr.trim())))
    }

    /// tmux sessions on the server (root's when `root` and sudo works).
    pub async fn tmux_sessions(&self, root: bool) -> Result<Vec<TmuxSession>> {
        let out = if root && self.elevation_needed() {
            self.exec_privileged(TMUX_LIST).await?
        } else {
            self.exec(TMUX_LIST).await?
        };
        Ok(parse_tmux_ls(&out.stdout))
    }

    async fn open_mosh<F>(&self, cols: u32, rows: u32, cwd: Option<String>, as_root: bool, sink: F) -> Result<Terminal>
    where
        F: Fn(TermEvent) + Send + Sync + 'static,
    {
        if as_root && self.elevation_needed() {
            return Err(Error::InvalidInput(
                "a Mosh terminal opens as your own user; run sudo -i in it".into(),
            ));
        }
        let Some(ip) = self.peer else {
            return Err(Error::InvalidInput(
                "Mosh needs a direct way to the server over UDP, and this connection goes through a jump host or a proxy. Use tmux here instead.".into(),
            ));
        };
        let out = Zeroizing::new(self.exec(&crate::mosh::start_script(cwd.as_deref())).await?.stdout);
        if out.contains(crate::mosh::NOT_INSTALLED) {
            return Err(Error::InvalidInput("Mosh isn't installed on this server".into()));
        }
        let ticket = crate::mosh::parse_ticket(&out)
            .ok_or_else(|| Error::Other(format!("mosh-server didn't start: {}", crate::mosh::complaint(&out))))?;
        let (ask, reader_task) = crate::mosh::open_session((ip, ticket.port).into(), &ticket, cols, rows, sink).await?;
        Ok(Terminal {
            id: uuid::Uuid::new_v4().to_string(),
            cwd,
            root: self.profile.username == "root",
            line: Line::Mosh(ask),
            reader_task,
        })
    }

    pub async fn open_terminal<F>(
        &self,
        cols: u32,
        rows: u32,
        cwd: Option<String>,
        as_root: bool,
        launch: &Launch,
        sink: F,
    ) -> Result<Terminal>
    where
        F: Fn(TermEvent) + Send + Sync + 'static,
    {
        if *launch == Launch::Mosh {
            return self.open_mosh(cols, rows, cwd, as_root, sink).await;
        }
        // With Podman a container belongs to one user: open it as that one.
        let as_root = match launch {
            Launch::Container { .. } => match self.container_runtime().await {
                crate::docker::Runtime::Docker => as_root,
                r => r == crate::docker::Runtime::PodmanRoot,
            },
            _ => as_root,
        };
        let root_mode = (as_root && self.elevation_needed()).then_some(self.profile.sudo_mode);
        // Logged in as root already: a plain shell is root.
        let root = root_mode.is_some() || self.profile.username == "root";
        let ch = match self.handle().channel_open_session().await {
            Err(russh::Error::ChannelOpenFailure(_)) => {
                return Err(Error::InvalidInput(
                    "the server refused another channel on this connection (its MaxSessions setting). Close a terminal first.".into(),
                ))
            }
            other => other?,
        };
        ch.request_pty(true, "xterm-256color", cols.max(1), rows.max(1), 0, 0, &[]).await?;
        ch.set_env(true, "COLORTERM", "truecolor").await.ok();
        if self.forward_agent {
            // No reply asked for: a server that forbids it just has no agent in the shell.
            ch.agent_forward(false).await.ok();
        }
        match launch_command(cwd.as_deref(), root_mode, launch)? {
            Some(cmd) => ch.exec(true, cmd).await?,
            None => ch.request_shell(true).await?,
        }
        let (mut read, writer) = ch.split();
        let writer = Arc::new(writer);
        let gate = Arc::new(tokio::sync::Mutex::new(InputGate::new(root_mode == Some(SudoMode::Password))));
        let answer: Option<Secret> = match root_mode {
            Some(SudoMode::Password) => self.sudo_password.clone(),
            _ => None,
        };
        let mut filter = PromptFilter::new(root_mode == Some(SudoMode::Password));
        let w = writer.clone();
        let g = gate.clone();
        let reader_task = tokio::spawn(async move {
            // Send what was typed while the gate was closed, and open it.
            let release = |keep: bool| {
                let (g, w) = (g.clone(), w.clone());
                async move {
                    let mut gate = g.lock().await;
                    if keep {
                        let held = gate.open();
                        if !held.is_empty() {
                            let _ = w.data(&held[..]).await;
                        }
                    } else {
                        gate.open_discarding();
                    }
                }
            };
            let mut answer = answer;
            // The password just sent, until sudo has accepted or refused it.
            let mut sent: Option<Secret> = None;
            // Whether typed keys may still be held back.
            let mut gated = filter.waiting;
            let mut code = None;
            loop {
                // While waiting for sudo's prompt, give up after a moment (cached
                // credentials or a NOPASSWD rule mean there won't be one). While
                // waiting for its verdict, give up after longer (PAM delays).
                let wait = if filter.waiting {
                    Some(Duration::from_secs(3))
                } else if sent.is_some() {
                    Some(Duration::from_secs(10))
                } else {
                    None
                };
                let msg = match wait {
                    Some(d) => match tokio::time::timeout(d, read.wait()).await {
                        Ok(m) => m,
                        Err(_) => {
                            let held = filter.flush();
                            if !held.is_empty() {
                                sink(TermEvent::Data(held));
                            }
                            sent = None;
                            gated = false;
                            release(true).await;
                            continue;
                        }
                    },
                    None => read.wait().await,
                };
                let Some(msg) = msg else { break };
                match msg {
                    ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => match filter.feed(&data) {
                        Filtered::Hold => {}
                        Filtered::Show(out) => {
                            let out = match &sent {
                                Some(pw) => {
                                    let out = redact(&out, pw.as_bytes());
                                    match verdict(&out) {
                                        Verdict::Undecided => {}
                                        Verdict::Accepted => {
                                            sent = None;
                                            release(true).await;
                                        }
                                        // The user answers the next prompt; held keys would be read as the password.
                                        Verdict::Refused => {
                                            sent = None;
                                            release(false).await;
                                        }
                                    }
                                    out
                                }
                                None => out,
                            };
                            sink(TermEvent::Data(PromptFilter::relabel(&out)))
                        }
                        Filtered::Answer(out) => {
                            if !out.is_empty() {
                                sink(TermEvent::Data(out));
                            }
                            match answer.take() {
                                Some(pw) => {
                                    let mut line = zeroize::Zeroizing::new(pw.as_bytes().to_vec());
                                    line.push(b'\n');
                                    let _ = w.data(&line[..]).await;
                                    sent = Some(pw);
                                }
                                // No saved password: let the user type it (earlier keys are dropped,
                                // or sudo would take them as a wrong password).
                                None => {
                                    release(false).await;
                                    sink(TermEvent::Data(SUDO_PROMPT.as_bytes().to_vec()));
                                }
                            }
                        }
                    },
                    ChannelMsg::ExitStatus { exit_status } => code = Some(exit_status),
                    ChannelMsg::Close => break,
                    _ => {}
                }
                // No prompt to answer and no verdict pending (sudo needed no
                // password, or the output wasn't a prompt): stop holding keys.
                // `release` is idempotent, so the paths above may have done it.
                if gated && !filter.waiting && sent.is_none() {
                    gated = false;
                    release(true).await;
                }
            }
            sink(TermEvent::Exit(code));
        });
        Ok(Terminal {
            id: uuid::Uuid::new_v4().to_string(),
            cwd,
            root,
            line: Line::Ssh { writer, gate },
            reader_task,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_limit_follows_max_sessions() {
        let dump = "port 22\nmaxauthtries 6\nmaxsessions 20\nmaxstartups 10:30:100\n";
        assert_eq!(parse_max_sessions(dump), Some(20));
        assert_eq!(parse_max_sessions("permission denied\n"), None);
        assert_eq!(terminals_for(Some(10)), 7);
        assert_eq!(terminals_for(Some(20)), 17);
        assert_eq!(terminals_for(Some(4)), 1);
        assert_eq!(terminals_for(Some(0)), 1);
        assert_eq!(terminals_for(Some(1000)), MOST_TERMINALS);
        assert_eq!(terminals_for(None), DEFAULT_TERMINALS);
        let cmd = max_sessions_command("alex", Some("203.0.113.7".parse().unwrap()));
        assert!(cmd.contains("user=alex,host=203.0.113.7,addr=203.0.113.7"), "{cmd}");
        assert!(!max_sessions_command("alex", None).contains("-C"));
    }

    #[test]
    fn launch_commands() {
        let tmux = |n: &str| Launch::Tmux {
            session: n.into(),
            window: None,
        };
        let user = launch_command(None, None, &tmux("work")).unwrap().unwrap();
        assert!(
            user.starts_with("if command -v tmux >/dev/null 2>&1; then exec tmux new-session -A -s work; fi;"),
            "{user}"
        );
        assert!(user.ends_with("exec \"${SHELL:-/bin/sh}\" -l"), "falls back to a shell: {user}");
        let root = launch_command(Some("/srv/app"), Some(SudoMode::Password), &tmux("deploy-1"))
            .unwrap()
            .unwrap();
        assert!(root.starts_with("cd -- /srv/app 2>/dev/null || cd; if command -v tmux"), "{root}");
        assert!(
            root.contains("exec sudo -p '[orbital:sudo]' tmux new-session -A -s deploy-1"),
            "{root}"
        );
        assert!(launch_command(None, None, &tmux("x; rm -rf /")).is_err());
        assert!(launch_command(None, None, &tmux("-t")).is_err());

        let c = launch_command(None, Some(SudoMode::NoPassword), &Launch::Container { id: "shop-web-1".into() })
            .unwrap()
            .unwrap();
        assert_eq!(
            c,
            "exec sudo -n docker exec -it shop-web-1 sh -c 'command -v bash >/dev/null 2>&1 && exec bash || exec sh'"
        );
        assert!(launch_command(None, None, &Launch::Container { id: "a;b".into() }).is_err());
        assert_eq!(launch_command(None, None, &Launch::Shell).unwrap(), None);
    }

    #[test]
    fn parses_tmux_ls() {
        let two = parse_tmux_ls("work|2|0|5\norbital-view-3-812|2|1|6\n--windows--\nwork|@3|0|1|logs|x\nwork|@7|2|0|vim\norbital-view-3-812|@3|0|1|logs\nbad|3|0|1|x\n");
        assert_eq!(two.len(), 1, "Orbital's own views aren't listed");
        assert_eq!(
            two[0]
                .open
                .iter()
                .map(|w| (w.id, w.index, w.active, w.name.as_str()))
                .collect::<Vec<_>>(),
            [(3, 0, true, "logs|x"), (7, 2, false, "vim")]
        );
        let s = parse_tmux_ls("work|3|1|1763300000\nbuild|1|0|1763303600\n\nnoise\n");
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].name.as_str(), s[0].windows, s[0].attached), ("work", 3, true));
        assert_eq!(
            (s[1].name.as_str(), s[1].attached, s[1].created),
            ("build", false, Some(1763303600))
        );
    }

    #[test]
    fn shell_commands() {
        assert_eq!(shell_command(None, None), None);
        assert_eq!(
            shell_command(Some("/srv/my app"), None).unwrap(),
            "cd -- '/srv/my app' 2>/dev/null || cd; exec \"${SHELL:-/bin/sh}\" -l"
        );
        assert_eq!(
            shell_command(None, Some(SudoMode::Password)).unwrap(),
            "exec sudo -p '[orbital:sudo]' -i"
        );
        assert_eq!(
            shell_command(Some("/etc"), Some(SudoMode::Password)).unwrap(),
            "cd -- /etc 2>/dev/null || cd; exec sudo -p '[orbital:sudo]' -s"
        );
        let nopw = shell_command(None, Some(SudoMode::NoPassword)).unwrap();
        assert!(nopw.starts_with("if sudo -n true 2>/dev/null; then exec sudo -n -i; fi;"));
        assert!(nopw.ends_with("exec \"${SHELL:-/bin/sh}\" -l"));
    }

    #[test]
    fn prompt_filter_hides_the_marker_even_when_split() {
        let mut f = PromptFilter::new(true);
        assert!(matches!(f.feed(b"Last login: today\r\n[orbital"), Filtered::Hold));
        match f.feed(b":sudo]") {
            Filtered::Answer(out) => assert_eq!(out, b"Last login: today\r\n"),
            _ => panic!("marker not found"),
        }
        // After answering, everything passes; a second prompt (wrong password) is relabelled.
        match f.feed(b"Sorry, try again.\r\n[orbital:sudo]") {
            Filtered::Show(out) => assert_eq!(PromptFilter::relabel(&out), b"Sorry, try again.\r\n[sudo] password: "),
            _ => panic!(),
        }
        // Not waiting at all: straight through.
        let mut plain = PromptFilter::new(false);
        assert!(matches!(plain.feed(b"$ "), Filtered::Show(_)));
        // A long output without a prompt is released.
        let mut long = PromptFilter::new(true);
        assert!(matches!(long.feed(&[b'x'; 5000]), Filtered::Show(v) if v.len() == 5000));
        let mut held = PromptFilter::new(true);
        assert!(matches!(held.feed(b"root@web:~# "), Filtered::Hold));
        assert_eq!(held.flush(), b"root@web:~# ");
    }

    #[test]
    fn input_gate_holds_type_ahead_until_opened() {
        let mut open = InputGate::new(false);
        assert_eq!(open.push(b"ls\n"), Some(b"ls\n".to_vec()));

        let mut g = InputGate::new(true);
        assert_eq!(g.push(b"echo "), None);
        assert_eq!(g.push(b"hi\n"), None);
        assert_eq!(g.open(), b"echo hi\n");
        assert_eq!(g.push(b"x"), Some(b"x".to_vec()), "open after release");

        let mut refused = InputGate::new(true);
        refused.push(b"whoami\n");
        refused.open_discarding();
        assert_eq!(refused.open(), b"", "dropped keys never reach sudo");

        let mut big = InputGate::new(true);
        big.push(&vec![b'a'; MAX_HELD]);
        big.push(b"more");
        assert_eq!(big.open().len(), MAX_HELD);
    }

    #[test]
    fn sudo_verdict_and_redaction() {
        assert_eq!(verdict(b"\r\n"), Verdict::Undecided);
        assert_eq!(verdict(b"\r\nroot@web:/tmp# "), Verdict::Accepted);
        assert_eq!(verdict(b"Sorry, try again.\r\n"), Verdict::Refused);
        assert_eq!(verdict(b"[orbital:sudo]"), Verdict::Refused);
        assert_eq!(verdict(b"sudo: 3 incorrect password attempts\r\n"), Verdict::Refused);
        assert_eq!(redact(b"s3cret-Pass\r\nSorry", b"s3cret-Pass"), b"\r\nSorry");
        assert_eq!(redact(b"abc", b""), b"abc");
        assert_eq!(redact(b"ab", b"abc"), b"ab");
    }
}
