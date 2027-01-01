//! SSH session: connect, verify host key, authenticate, run commands.

use crate::connecting::{self, AuthDetail, CertProblem, ConnectCause, KeyProblem};
use crate::db::Database;
use crate::error::{Error, Result};
use crate::known_hosts::{self, HostKeyStatus};
use crate::profiles::{AuthMethod, Profile, SudoMode};
use crate::secondfactor::Answers;
use crate::secrets::{secret_key, Secret, SecretKind, SecretStore};
use crate::securitykey::Problem as SkProblem;
use crate::shell::quote;
use russh::client::{self, Handle, KeyboardInteractiveAuthResponse};
use russh::keys::agent::AgentIdentity;
use russh::keys::{PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate};
use russh::{ChannelMsg, Disconnect};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Mutex as AsyncMutex;
use zeroize::Zeroizing;

/// Hard cap on captured command output, so a runaway command can't exhaust memory.
const MAX_OUTPUT: usize = 32 * 1024 * 1024;

#[derive(Clone, Default)]
pub struct ConnectOptions {
    /// Fingerprint the user explicitly confirmed in the trust dialog.
    pub accept_fingerprint: Option<String>,
    /// The host and port that dialog was shown for. The fingerprint is only
    /// ever pinned for exactly this endpoint; when absent it applies to the
    /// target server and never to a jump host.
    pub accept_host: Option<(String, u16)>,
    /// Password / passphrase typed into the login prompt for the target server.
    pub secret: Option<String>,
    /// Secrets typed for other profiles on the route (jump hosts), by profile id.
    pub hop_secrets: HashMap<String, String>,
    /// One-time codes typed for servers on the route, by profile id, and a
    /// security key's PIN as `pin:<profile id>`. Used once, never saved.
    pub codes: HashMap<String, String>,
    /// Save typed secrets to the Keychain on successful login.
    pub remember: bool,
    pub timeout: Option<Duration>,
}

// Hand-written so typed secrets can never end up in a log line.
impl std::fmt::Debug for ConnectOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectOptions")
            .field("accept_fingerprint", &self.accept_fingerprint)
            .field("accept_host", &self.accept_host)
            .field("secret", &self.secret.as_ref().map(|_| "<redacted>"))
            .field("hop_secrets", &self.hop_secrets.keys().collect::<Vec<_>>())
            .field("codes", &self.codes.keys().collect::<Vec<_>>())
            .field("remember", &self.remember)
            .field("timeout", &self.timeout)
            .finish()
    }
}

impl ConnectOptions {
    /// The confirmed fingerprint, if it was confirmed for this very endpoint.
    fn accepted_fingerprint(&self, profile: &Profile, is_target: bool) -> Option<String> {
        let applies = match &self.accept_host {
            Some((host, port)) => *host == profile.host && *port == profile.port,
            None => is_target,
        };
        self.accept_fingerprint.clone().filter(|_| applies)
    }

    /// The secret the user typed for this profile, if any.
    pub(crate) fn typed_for(&self, profile: &Profile, is_target: bool) -> Option<Secret> {
        self.hop_secrets
            .get(&profile.id)
            .or(if is_target { self.secret.as_ref() } else { None })
            .map(|s| Zeroizing::new(s.clone()))
    }
}

/// Which saved secrets connecting to `profile` would read from the store.
/// Must mirror [`SshSession::authenticate`]; the engine uses it to decide
/// whether the user has to be verified first.
pub(crate) fn saved_secrets_wanted(profile: &Profile, has_typed: bool, is_target: bool) -> Vec<SecretKind> {
    let mut kinds = Vec::new();
    // File-storage connections (FTP, WebDAV, S3) read one secret: the password
    // or S3 secret key, in `Engine::connect_storage`.
    if !profile.protocol.is_ssh() {
        return if has_typed { kinds } else { vec![SecretKind::Password] };
    }
    match profile.auth_method {
        AuthMethod::Password if !has_typed => kinds.push(SecretKind::Password),
        AuthMethod::Key if !has_typed => kinds.push(SecretKind::KeyPassphrase),
        _ => {}
    }
    if is_target && profile.sudo_mode == SudoMode::Password {
        kinds.push(SecretKind::SudoPassword);
        if profile.auth_method == AuthMethod::Password && !has_typed && !kinds.contains(&SecretKind::Password) {
            kinds.push(SecretKind::Password);
        }
    }
    kinds
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
    pub duration_ms: i64,
}

impl ExecOutput {
    pub fn ok(&self) -> bool {
        self.exit_code == 0
    }
    pub fn check(self) -> Result<Self> {
        if self.ok() {
            Ok(self)
        } else {
            let msg = if self.stderr.trim().is_empty() {
                self.stdout.clone()
            } else {
                self.stderr.clone()
            };
            Err(Error::Remote {
                code: self.exit_code,
                stderr: msg.trim().to_string(),
            })
        }
    }
    pub fn combined(&self) -> String {
        format!("{}{}", self.stdout, self.stderr).trim().to_string()
    }
}

pub struct ClientHandler {
    db: Arc<Database>,
    host: String,
    port: u16,
    accept_fingerprint: Option<String>,
    rejection: Arc<Mutex<Option<Error>>>,
    /// The user turned agent forwarding on for this server.
    forward_agent: bool,
}

impl client::Handler for ClientHandler {
    type Error = russh::Error;

    /// russh accepts these by default; a server Orbital didn't offer the agent to gets a refusal.
    async fn server_channel_open_agent_forward(
        &mut self,
        channel: russh::Channel<client::Msg>,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> std::result::Result<(), Self::Error> {
        if self.forward_agent {
            reply.accept().await;
            tokio::spawn(crate::agentforward::serve(channel));
        } else {
            reply.reject(russh::ChannelOpenFailure::AdministrativelyProhibited).await;
        }
        Ok(())
    }

    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> std::result::Result<bool, Self::Error> {
        let key: PublicKey = match key {
            PublicKeyOrCertificate::PublicKey { key, .. } => key.clone(),
            PublicKeyOrCertificate::Certificate(cert) => PublicKey::new(cert.public_key().clone(), ""),
        };
        let fp = known_hosts::fingerprint(&key);
        let status = match known_hosts::check(&self.db, &self.host, self.port, &key) {
            Ok(s) => s,
            Err(e) => {
                *self.rejection.lock().unwrap_or_else(|p| p.into_inner()) = Some(e);
                return Ok(false);
            }
        };
        match status {
            HostKeyStatus::Trusted => Ok(true),
            HostKeyStatus::Unknown if self.accept_fingerprint.as_deref() == Some(fp.as_str()) => {
                // User confirmed exactly this fingerprint -> pin it.
                if let Err(e) = known_hosts::trust(&self.db, &self.host, self.port, &key) {
                    *self.rejection.lock().unwrap_or_else(|p| p.into_inner()) = Some(e);
                    return Ok(false);
                }
                Ok(true)
            }
            HostKeyStatus::Unknown => {
                *self.rejection.lock().unwrap_or_else(|p| p.into_inner()) = Some(Error::UnknownHostKey {
                    host: self.host.clone(),
                    port: self.port,
                    algorithm: known_hosts::algorithm(&key),
                    fingerprint: fp,
                });
                Ok(false)
            }
            // A changed key is NEVER silently accepted: the user must remove the
            // old pin explicitly in Settings → Known Hosts.
            HostKeyStatus::Mismatch { expected } => {
                *self.rejection.lock().unwrap_or_else(|p| p.into_inner()) = Some(Error::HostKeyMismatch {
                    host: self.host.clone(),
                    port: self.port,
                    expected,
                    actual: fp,
                });
                Ok(false)
            }
        }
    }
}

pub struct SshSession {
    pub id: String,
    pub profile: Profile,
    handle: Handle<ClientHandler>,
    pub(crate) sudo_password: Option<Secret>,
    /// The session this one is tunnelled through (ProxyJump). Kept alive for
    /// as long as this session exists and closed together with it.
    jump: Option<Box<SshSession>>,
    pub(crate) sftp: AsyncMutex<Option<Arc<russh_sftp::client::SftpSession>>>,
    pub connected_at: chrono::DateTime<chrono::Utc>,
    /// Terminals on this connection offer this computer's SSH agent.
    pub(crate) forward_agent: bool,
    /// See [`SshSession::terminal_limit`].
    pub(crate) terminal_limit: tokio::sync::OnceCell<usize>,
    /// See [`SshSession::container_runtime`].
    pub(crate) runtime: std::sync::Mutex<Option<crate::docker::Runtime>>,
    /// The server's own address, when this computer is connected straight to it.
    pub(crate) peer: Option<std::net::IpAddr>,
}

/// The user's home folder: `HOME` on macOS and Linux, `USERPROFILE` on Windows.
pub fn home_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|h| !h.is_empty())
        .map(std::path::PathBuf::from)
}

pub(crate) fn expand_tilde(p: &str) -> String {
    if let Some(rest) = p.strip_prefix("~/").or_else(|| p.strip_prefix("~\\")) {
        if let Some(home) = home_dir() {
            return home.join(rest).to_string_lossy().into_owned();
        }
    }
    p.to_string()
}

fn endpoint(p: &Profile) -> String {
    format!("{}@{}:{}", p.username, p.host, p.port)
}

impl SshSession {
    /// Connect straight to `profile`.
    pub async fn connect(db: Arc<Database>, secrets: &dyn SecretStore, profile: Profile, opts: ConnectOptions) -> Result<Self> {
        Self::connect_route(db, secrets, vec![profile], opts).await
    }

    /// Connect along `route` (see [`crate::profiles::chain`]): jump hosts
    /// first, the target last. Each hop is a full SSH session — host key
    /// checked against its own pin, authenticated with its own credentials —
    /// carried inside a direct-tcpip channel of the previous hop, so a jump
    /// host only ever sees ciphertext for the hops behind it.
    pub async fn connect_route(db: Arc<Database>, secrets: &dyn SecretStore, route: Vec<Profile>, opts: ConnectOptions) -> Result<Self> {
        let last = route.len().saturating_sub(1);
        let mut session: Option<SshSession> = None;
        for (i, profile) in route.into_iter().enumerate() {
            let via = session.take();
            session = Some(Self::connect_hop(db.clone(), secrets, profile, via, &opts, i == last).await?);
        }
        session.ok_or_else(|| Error::InvalidInput("empty route".into()))
    }

    async fn connect_hop(
        db: Arc<Database>,
        secrets: &dyn SecretStore,
        profile: Profile,
        via: Option<SshSession>,
        opts: &ConnectOptions,
        is_target: bool,
    ) -> Result<Self> {
        // Only the server you connect to: never a jump host on the way there.
        let forward_agent = is_target && crate::agentforward::get(&db, &profile.id).unwrap_or(false);
        match Self::open(db, secrets, &profile, via.as_ref(), opts, is_target).await {
            Ok((handle, sudo_password, peer)) => Ok(Self {
                peer,
                id: uuid::Uuid::new_v4().to_string(),
                profile,
                handle,
                sudo_password,
                jump: via.map(Box::new),
                sftp: AsyncMutex::new(None),
                connected_at: chrono::Utc::now(),
                forward_agent,
                terminal_limit: Default::default(),
                runtime: Default::default(),
            }),
            Err(e) => {
                // Don't leave half a route connected.
                if let Some(j) = via {
                    j.close().await;
                }
                Err(e)
            }
        }
    }

    /// Transport + host-key check for one hop, then authentication.
    async fn open(
        db: Arc<Database>,
        secrets: &dyn SecretStore,
        profile: &Profile,
        via: Option<&SshSession>,
        opts: &ConnectOptions,
        is_target: bool,
    ) -> Result<(Handle<ClientHandler>, Option<Secret>, Option<std::net::IpAddr>)> {
        let config = Arc::new(client::Config {
            inactivity_timeout: None,
            keepalive_interval: Some(Duration::from_secs(20)),
            keepalive_max: 3,
            nodelay: true,
            ..Default::default()
        });
        let proxy_db = db.clone();
        let rejection = Arc::new(Mutex::new(None));
        // The handler verifies the key against the pin for *this* hop's
        // host:port, whether the bytes arrive over TCP or through a tunnel.
        // Only the server you connect to: never a jump host on the way there.
        let forward_agent = is_target && crate::agentforward::get(&db, &profile.id).unwrap_or(false);
        let handler = ClientHandler {
            forward_agent,
            db,
            host: profile.host.clone(),
            port: profile.port,
            accept_fingerprint: opts.accepted_fingerprint(profile, is_target),
            rejection: rejection.clone(),
        };
        let timeout = opts.timeout.unwrap_or(Duration::from_secs(15));
        let progress = connecting::Progress::default();
        // A saved proxy applies to the first hop only (a jump host is reached through the proxy,
        // and the hops after it through the jump host).
        let proxy = if via.is_none() {
            crate::proxy::get(&proxy_db, &profile.id).unwrap_or(None)
        } else {
            None
        };
        let fail = |f: connecting::Failure| {
            connecting::failed::<std::convert::Infallible>(f, &profile.host, profile.port, &profile.id).unwrap_err()
        };
        // Set when something that isn't an SSH server answered.
        let other = std::sync::OnceLock::new();
        let mut peer = None;
        let transport = async {
            match via {
                None => match match &proxy {
                    Some(p) => crate::proxy::dial_through(p, &profile.host, profile.port, &progress).await,
                    None => connecting::dial(&profile.host, profile.port, &progress).await,
                } {
                    Ok(tcp) => {
                        if proxy.is_none() {
                            peer = tcp.peer_addr().ok().map(|a| a.ip().to_canonical());
                        }
                        let (tcp, flag) = connecting::Listening::new(tcp);
                        let _ = other.set(flag);
                        client::connect_stream(config, tcp, handler).await
                    }
                    Err(f) => {
                        *rejection.lock().unwrap_or_else(|p| p.into_inner()) = Some(fail(f));
                        Err(russh::Error::Disconnect)
                    }
                },
                Some(jump) => {
                    progress.opening();
                    let channel = jump
                        .handle
                        .channel_open_direct_tcpip(profile.host.clone(), profile.port as u32, "127.0.0.1", 0)
                        .await
                        .map_err(|e| {
                            let said = format!(
                                "jump host {} couldn't open a connection to {}:{}: {e}",
                                jump.label(),
                                profile.host,
                                profile.port
                            );
                            fail((connecting::jump_cause(&e), said))
                        });
                    match channel {
                        Ok(ch) => {
                            progress.speaking();
                            let (ch, flag) = connecting::Listening::new(ch.into_stream());
                            let _ = other.set(flag);
                            client::connect_stream(config, ch, handler).await
                        }
                        Err(e) => {
                            *rejection.lock().unwrap_or_else(|p| p.into_inner()) = Some(e);
                            Err(russh::Error::Disconnect)
                        }
                    }
                }
            }
        };
        let not_ssh = || other.get().is_some_and(|f| f.load(std::sync::atomic::Ordering::Relaxed));
        let mut handle = match tokio::time::timeout(timeout, transport).await {
            Err(_) if not_ssh() => return Err(fail((Some(ConnectCause::NotSsh), "something else answered".into()))),
            Err(_) => {
                return Err(fail((
                    Some(progress.timed_out()),
                    format!("no answer within {} seconds", timeout.as_secs()),
                )))
            }
            Ok(Err(e)) => {
                if let Some(rej) = rejection.lock().unwrap_or_else(|p| p.into_inner()).take() {
                    return Err(rej);
                }
                return Err(fail((connecting::handshake_cause(&e, not_ssh()), e.to_string())));
            }
            Ok(Ok(h)) => h,
        };
        let sudo_password = Self::authenticate(&mut handle, secrets, profile, opts, is_target).await?;
        Ok((handle, sudo_password, peer))
    }

    /// Authenticate one hop. Returns the sudo password for the target (jump
    /// hosts never get one). Keep [`saved_secrets_wanted`] in sync with the
    /// store reads here.
    async fn authenticate(
        handle: &mut Handle<ClientHandler>,
        secrets: &dyn SecretStore,
        profile: &Profile,
        opts: &ConnectOptions,
        is_target: bool,
    ) -> Result<Option<Secret>> {
        let user = profile.username.clone();
        let needs = |what: &str| Error::CredentialsRequired {
            what: what.into(),
            user: user.clone(),
            host: profile.host.clone(),
            profile_id: profile.id.clone(),
            rejected: false,
        };
        let typed: Option<Secret> = opts.typed_for(profile, is_target);
        let mut detail = AuthDetail::default();

        let code: Option<Secret> = opts.codes.get(&profile.id).map(|c| Zeroizing::new(c.clone()));
        let code = code.as_ref().map(|c| c.as_str());
        // A question only the user can answer: stop, and be called again with the answer.
        let ask = |question: String, rejected: bool| Error::CodeRequired {
            question,
            rejected,
            security_key: false,
            user: user.clone(),
            host: profile.host.clone(),
            profile_id: profile.id.clone(),
        };

        let (authed, used_secret_kind) = match profile.auth_method {
            AuthMethod::Password => {
                let pw = match typed.clone() {
                    Some(p) => p,
                    None => secrets
                        .get(&secret_key(&profile.id, SecretKind::Password))?
                        .ok_or_else(|| needs("Password"))?,
                };
                let r = handle.authenticate_password(user.clone(), pw.as_str()).await?;
                detail.refused(&r);
                let mut ok = r.success();
                if !ok {
                    // Accepted as a first step: only the second is left to answer.
                    let first = (!detail.partial).then(|| pw.as_str());
                    let answers = Answers { password: first, code };
                    match keyboard_interactive(handle, &user, answers, &mut detail).await {
                        Ok(Kbd::In) => ok = true,
                        Ok(Kbd::Ask(question)) => return Err(ask(question, false)),
                        Ok(Kbd::Refused {
                            code_question: Some(question),
                        }) => return Err(ask(question, true)),
                        // The password was refused already: a server that hangs up now only confirms it.
                        Ok(Kbd::Refused { code_question: None }) | Err(_) => {}
                    }
                }
                (ok, Some(SecretKind::Password))
            }
            AuthMethod::Key => {
                let path = expand_tilde(profile.key_path.as_deref().unwrap_or(""));
                let pass = match typed.clone() {
                    Some(p) => Some(p),
                    None => secrets.get(&secret_key(&profile.id, SecretKind::KeyPassphrase))?,
                };
                let key = match connecting::load_key(&path, pass.as_ref().map(|p| p.as_str())) {
                    Ok(k) => k,
                    Err(KeyProblem::Passphrase { wrong }) => {
                        let mut e = needs("Key passphrase");
                        if let Error::CredentialsRequired { rejected, .. } = &mut e {
                            *rejected = wrong;
                        }
                        return Err(e);
                    }
                    Err(KeyProblem::Cause(cause, why)) => {
                        let said = if why.is_empty() { path } else { format!("{path}: {why}") };
                        return connecting::failed((Some(cause), said), &profile.host, profile.port, &profile.id);
                    }
                };
                let key = Arc::new(key);
                let mut ok = false;
                let pin = opts.codes.get(&format!("pin:{}", profile.id));
                let mut device = crate::securitykey::Signer::new(&key, &profile.host, pin.map(String::as_str));
                let sk_failed = |p: SkProblem| match p {
                    SkProblem::Pin { wrong } => Error::CodeRequired {
                        question: "PIN of your security key".into(),
                        rejected: wrong,
                        security_key: true,
                        user: user.clone(),
                        host: profile.host.clone(),
                        profile_id: profile.id.clone(),
                    },
                    p => match connecting::failed::<()>((Some(p.cause()), p.detail()), &profile.host, profile.port, &profile.id) {
                        Err(e) => e,
                        Ok(()) => Error::Other("the security key reported a problem".into()),
                    },
                };
                if device.as_ref().is_some_and(|d| d.needs_pin()) {
                    return Err(sk_failed(SkProblem::Pin { wrong: false }));
                }
                // A certificate beside the key goes first, as with ssh; the plain key is the fallback.
                match connecting::load_certificate(&path, &key, connecting::unix_now()) {
                    Ok(Some(cert)) => {
                        let r = match &mut device {
                            Some(d) => handle
                                .authenticate_certificate_with(user.clone(), cert, None, d)
                                .await
                                .map_err(sk_failed)?,
                            None => handle.authenticate_openssh_cert(user.clone(), key.clone(), cert).await?,
                        };
                        detail.refused(&r);
                        ok = r.success();
                        if !ok && !detail.partial {
                            detail.certificate = Some(CertProblem::Refused);
                        }
                    }
                    Ok(None) => {}
                    Err(why) => detail.certificate = Some(why),
                }
                // Accepted as a first step: what is left is the second, not another key.
                if !ok && !detail.partial {
                    let r = match &mut device {
                        Some(d) => handle
                            .authenticate_publickey_with(user.clone(), key.public_key().clone(), None, d)
                            .await
                            .map_err(sk_failed)?,
                        None => {
                            let hash = handle.best_supported_rsa_hash().await?.flatten();
                            handle
                                .authenticate_publickey(user.clone(), PrivateKeyWithHashAlg::new(key, hash))
                                .await?
                        }
                    };
                    detail.refused(&r);
                    ok = r.success();
                }
                detail.keys_tried = 1;
                (ok, typed.as_ref().map(|_| SecretKind::KeyPassphrase))
            }
            AuthMethod::Agent => match agent_auth(handle, &user, &mut detail).await? {
                Ok(ok) => (ok, None),
                Err((cause, why)) => return connecting::failed((Some(cause), why), &profile.host, profile.port, &profile.id),
            },
        };
        let mut authed = authed;
        // The key was accepted and the server wants a second step: its questions.
        if !authed
            && profile.auth_method != AuthMethod::Password
            && detail.partial
            && detail.accepts.iter().any(|m| m == "keyboard-interactive")
        {
            match keyboard_interactive(handle, &user, Answers { password: None, code }, &mut detail).await? {
                Kbd::In => authed = true,
                Kbd::Ask(question) => return Err(ask(question, false)),
                Kbd::Refused {
                    code_question: Some(question),
                } => return Err(ask(question, true)),
                Kbd::Refused { code_question: None } => {}
            }
        }
        if !authed {
            return Err(Error::AuthFailed {
                user,
                host: profile.host.clone(),
                profile_id: profile.id.clone(),
                detail,
            });
        }
        if opts.remember {
            if let (Some(s), Some(kind)) = (&typed, used_secret_kind) {
                secrets.set(&secret_key(&profile.id, kind), s)?;
            }
        }

        if !is_target || profile.sudo_mode != SudoMode::Password {
            return Ok(None);
        }
        Ok(match secrets.get(&secret_key(&profile.id, SecretKind::SudoPassword))? {
            Some(s) => Some(s),
            None if profile.auth_method == AuthMethod::Password => match typed {
                Some(t) => Some(t),
                None => secrets.get(&secret_key(&profile.id, SecretKind::Password))?,
            },
            None => None,
        })
    }

    /// Jump hosts this session is tunnelled through, outermost first.
    pub fn via(&self) -> Vec<String> {
        let mut hops = Vec::new();
        let mut cur = self.jump.as_deref();
        while let Some(j) = cur {
            hops.push(endpoint(&j.profile));
            cur = j.jump.as_deref();
        }
        hops.reverse();
        hops
    }

    pub fn label(&self) -> String {
        let p = &self.profile;
        if p.port == 22 {
            format!("{}@{}", p.username, p.host)
        } else {
            format!("{}@{}:{}", p.username, p.host, p.port)
        }
    }

    pub fn is_closed(&self) -> bool {
        self.handle.is_closed()
    }

    pub(crate) fn handle(&self) -> &Handle<ClientHandler> {
        &self.handle
    }

    pub async fn exec(&self, cmd: &str) -> Result<ExecOutput> {
        self.exec_with_input(cmd, None, Duration::from_secs(120)).await
    }

    /// A channel for one command. A server allows only so many at once
    /// (`MaxSessions`), so a refusal is waited out briefly before giving up.
    async fn open_exec_channel(&self) -> Result<russh::Channel<russh::client::Msg>> {
        let mut tries = 0;
        loop {
            match self.handle.channel_open_session().await {
                Ok(ch) => return Ok(ch),
                Err(russh::Error::ChannelOpenFailure(_)) if tries < 10 => {
                    tries += 1;
                    tokio::time::sleep(Duration::from_millis(300)).await;
                }
                Err(e) => return Err(e.into()),
            }
        }
    }

    pub async fn exec_with_input(&self, cmd: &str, input: Option<&[u8]>, timeout: Duration) -> Result<ExecOutput> {
        let started = Instant::now();
        let run = async {
            let mut ch = self.open_exec_channel().await?;
            ch.exec(true, cmd).await?;
            if let Some(data) = input {
                ch.data(data).await?;
            }
            ch.eof().await?;
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let mut code: Option<i32> = None;
            // Inside a job that shows command output, each line goes to the UI
            // as it is printed (see `progress`).
            // One buffer per stream, so a partial line on one isn't joined to the other's.
            let pw = self.sudo_password.as_ref().map(|p| p.as_str());
            let mut lines = crate::progress::live().then(|| (crate::progress::Lines::new(pw), crate::progress::Lines::new(pw)));
            loop {
                // A stopped job ends the command: SIGTERM (sudo passes it on), then close.
                let msg = tokio::select! {
                    m = ch.wait() => m,
                    _ = crate::progress::cancelled() => {
                        let _ = ch.signal(russh::Sig::TERM).await;
                        let _ = ch.close().await;
                        return Err(Error::Cancelled);
                    }
                };
                let Some(msg) = msg else { break };
                match msg {
                    ChannelMsg::Data { data } => {
                        if let Some((l, _)) = lines.as_mut() {
                            l.push(&data);
                        }
                        if out.len() < MAX_OUTPUT {
                            out.extend_from_slice(&data);
                        }
                    }
                    ChannelMsg::ExtendedData { data, ext: 1 } => {
                        if let Some((_, l)) = lines.as_mut() {
                            l.push(&data);
                        }
                        if err.len() < MAX_OUTPUT {
                            err.extend_from_slice(&data);
                        }
                    }
                    ChannelMsg::ExitStatus { exit_status } => code = Some(exit_status as i32),
                    ChannelMsg::ExitSignal { .. } => code = code.or(Some(255)),
                    _ => {}
                }
            }
            if let Some((out, err)) = lines.as_mut() {
                out.finish();
                err.finish();
            }
            Ok::<_, Error>(ExecOutput {
                stdout: String::from_utf8_lossy(&out).into_owned(),
                stderr: String::from_utf8_lossy(&err).into_owned(),
                exit_code: code.unwrap_or(-1),
                duration_ms: started.elapsed().as_millis() as i64,
            })
        };
        tokio::time::timeout(timeout, run)
            .await
            .map_err(|_| Error::Ssh(format!("command timed out after {}s", timeout.as_secs())))?
    }

    pub fn elevation_needed(&self) -> bool {
        match self.profile.sudo_mode {
            SudoMode::Never => false,
            SudoMode::Auto => self.profile.username != "root",
            SudoMode::NoPassword | SudoMode::Password => true,
        }
    }

    /// The command line that will actually be sent (for audit / preview). Never contains secrets.
    pub fn privileged_command(&self, cmd: &str) -> String {
        if !self.elevation_needed() {
            return cmd.to_string();
        }
        match self.profile.sudo_mode {
            SudoMode::Password => format!("sudo -k -S -p '' -- sh -c {}", quote(cmd)),
            _ => format!("sudo -n -- sh -c {}", quote(cmd)),
        }
    }

    /// What a privileged command's stdin must start with: the sudo password
    /// line when the profile uses one, else nothing. For commands whose stdin
    /// is streamed (server-to-server copies).
    pub(crate) fn sudo_input(&self) -> Result<Zeroizing<Vec<u8>>> {
        let mut v = Zeroizing::new(Vec::new());
        match (self.elevation_needed(), self.profile.sudo_mode, &self.sudo_password) {
            (true, SudoMode::Password, Some(pw)) => {
                v.extend_from_slice(pw.as_bytes());
                v.push(b'\n');
            }
            (true, SudoMode::Password, None) => {
                return Err(Error::CredentialsRequired {
                    what: "Sudo password".into(),
                    user: self.profile.username.clone(),
                    host: self.profile.host.clone(),
                    profile_id: self.profile.id.clone(),
                    rejected: false,
                })
            }
            _ => {}
        }
        Ok(v)
    }

    /// Run with root privileges according to the profile's sudo policy. The sudo
    /// password goes through stdin (never the command line, never the audit log).
    pub async fn exec_privileged(&self, cmd: &str) -> Result<ExecOutput> {
        self.exec_privileged_with(cmd, None, Duration::from_secs(300)).await
    }

    /// Like [`exec_privileged`], with data for the command's stdin (for example a
    /// new password for `chpasswd`, which must never be on the command line) and
    /// a timeout of the caller's choosing (backups can take long).
    ///
    /// sudo reads its own password a byte at a time up to the newline, so what
    /// follows that line reaches the command untouched.
    pub async fn exec_privileged_with(&self, cmd: &str, input: Option<&[u8]>, timeout: Duration) -> Result<ExecOutput> {
        let full = self.privileged_command(cmd);
        let mut stdin: Zeroizing<Vec<u8>> = Zeroizing::new(Vec::new());
        match (self.elevation_needed(), self.profile.sudo_mode, &self.sudo_password) {
            (true, SudoMode::Password, Some(pw)) => {
                stdin.extend_from_slice(pw.as_bytes());
                stdin.push(b'\n');
            }
            (true, SudoMode::Password, None) => {
                return Err(Error::CredentialsRequired {
                    what: "Sudo password".into(),
                    user: self.profile.username.clone(),
                    host: self.profile.host.clone(),
                    profile_id: self.profile.id.clone(),
                    rejected: false,
                })
            }
            _ => {}
        }
        if let Some(data) = input {
            stdin.extend_from_slice(data);
        }
        let out = self
            .exec_with_input(&full, (!stdin.is_empty()).then_some(stdin.as_slice()), timeout)
            .await?;
        if out.exit_code != 0 && self.elevation_needed() && is_sudo_failure(&out.stderr) {
            return Err(Error::PermissionDenied(format!("sudo refused: {}", out.stderr.trim())));
        }
        Ok(out)
    }

    /// Run a read-only inspection command as root when the profile allows it,
    /// falling back to the login user when sudo is unavailable or refused.
    /// The flag says whether it ran with root's view of the system.
    pub async fn exec_inspect(&self, cmd: &str) -> Result<(ExecOutput, bool)> {
        if self.elevation_needed() {
            if let Ok(o) = self.exec_privileged(cmd).await {
                return Ok((o, true));
            }
        }
        let root = self.profile.username == "root";
        Ok((self.exec(cmd).await?, root))
    }

    /// Disconnect this session and every jump host under it, innermost first.
    pub async fn close(&self) {
        let mut cur = Some(self);
        while let Some(s) = cur {
            let _ = s.handle.disconnect(Disconnect::ByApplication, "bye", "en").await;
            cur = s.jump.as_deref();
        }
    }
}

fn is_sudo_failure(stderr: &str) -> bool {
    let s = stderr.to_lowercase();
    s.contains("sudo:")
        && (s.contains("password is required")
            || s.contains("incorrect password")
            || s.contains("not in the sudoers")
            || s.contains("no password was provided")
            || s.contains("not allowed to execute")
            || s.contains("may not run sudo"))
}

async fn keyboard_interactive(
    handle: &mut Handle<ClientHandler>,
    user: &str,
    mut answers: Answers<'_>,
    detail: &mut AuthDetail,
) -> Result<Kbd> {
    let mut resp = handle.authenticate_keyboard_interactive_start(user.to_string(), None).await?;
    // The question the code answered, to ask it again if the server refuses.
    let mut code_question = None;
    for _ in 0..5 {
        match resp {
            KeyboardInteractiveAuthResponse::Success => return Ok(Kbd::In),
            KeyboardInteractiveAuthResponse::Failure {
                remaining_methods,
                partial_success,
            } => {
                detail.add(&remaining_methods, partial_success);
                return Ok(Kbd::Refused { code_question });
            }
            KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. } => {
                let questions: Vec<String> = prompts.into_iter().map(|p| p.prompt).collect();
                let had_code = answers.code.is_some();
                let replies = match answers.reply(&questions) {
                    Ok(r) => r,
                    Err(question) => return Ok(Kbd::Ask(question)),
                };
                if had_code && answers.code.is_none() {
                    code_question = questions.last().map(|q| crate::secondfactor::clean_question(q));
                }
                resp = handle.authenticate_keyboard_interactive_respond(replies).await?;
            }
        }
    }
    Ok(Kbd::Refused { code_question })
}

enum Kbd {
    In,
    /// `code_question` is set when a typed code was among what got refused.
    Refused {
        code_question: Option<String>,
    },
    /// The user has to answer this.
    Ask(String),
}

type AgentClient = russh::keys::agent::client::AgentClient<Box<dyn russh::keys::agent::client::AgentStream + Send + Unpin>>;

/// The ssh-agent named by `SSH_AUTH_SOCK` (1Password, Secretive, …).
#[cfg(not(windows))]
async fn open_agent() -> Result<AgentClient> {
    let a = russh::keys::agent::client::AgentClient::connect_env()
        .await
        .map_err(|e| Error::Ssh(format!("ssh-agent not available (is SSH_AUTH_SOCK set?): {e}")))?;
    Ok(AgentClient::connect(a.into_inner()))
}

/// Windows: the OpenSSH agent service's pipe (or the pipe `SSH_AUTH_SOCK`
/// names, as 1Password sets), then Pageant (PuTTY's agent).
#[cfg(windows)]
async fn open_agent() -> Result<AgentClient> {
    use russh::keys::agent::client::AgentClient as Client;
    let pipe = std::env::var("SSH_AUTH_SOCK")
        .ok()
        .filter(|p| p.starts_with(r"\\.\pipe\"))
        .unwrap_or_else(|| r"\\.\pipe\openssh-ssh-agent".into());
    if let Ok(a) = Client::connect_named_pipe(&pipe).await {
        return Ok(AgentClient::connect(a.into_inner()));
    }
    match Client::connect_pageant().await {
        Ok(a) => Ok(AgentClient::connect(a.into_inner())),
        Err(e) => Err(Error::Ssh(format!(
            "no SSH agent found: start the \"OpenSSH Authentication Agent\" service or Pageant ({e})"
        ))),
    }
}

/// Fingerprints (`SHA256:…`) of the keys the SSH agent holds; empty without an agent.
pub(crate) async fn agent_fingerprints() -> Vec<String> {
    let Ok(mut agent) = open_agent().await else { return vec![] };
    let Ok(ids) = agent.request_identities().await else { return vec![] };
    ids.into_iter()
        .filter_map(|id| match id {
            russh::keys::agent::AgentIdentity::PublicKey { key, .. } => Some(key.fingerprint(russh::keys::HashAlg::Sha256).to_string()),
            _ => None,
        })
        .collect()
}

/// Offer the agent's keys one by one. The inner error is a problem with the
/// agent on this computer; the outer one, with the connection.
async fn agent_auth(
    handle: &mut Handle<ClientHandler>,
    user: &str,
    detail: &mut AuthDetail,
) -> Result<std::result::Result<bool, (ConnectCause, String)>> {
    let mut agent = match open_agent().await {
        Ok(a) => a,
        Err(e) => return Ok(Err((ConnectCause::AgentMissing, e.to_string()))),
    };
    let identities = match agent.request_identities().await {
        Ok(i) => i,
        Err(e) => return Ok(Err((ConnectCause::AgentMissing, e.to_string()))),
    };
    if identities.is_empty() {
        return Ok(Err((ConnectCause::AgentEmpty, "the agent has no keys (run ssh-add)".into())));
    }
    let hash = handle.best_supported_rsa_hash().await?.flatten();
    for id in identities {
        // An agent holds plain keys and certificates (`ssh-add`, step, Vault); each is offered as it is.
        let tried = match id {
            AgentIdentity::PublicKey { key, .. } => handle.authenticate_publickey_with(user.to_string(), key, hash, &mut agent).await,
            AgentIdentity::Certificate { certificate, .. } => {
                if let Err(why) = connecting::certificate_in_time(&certificate, connecting::unix_now()) {
                    detail.certificate = Some(why);
                    continue;
                }
                handle
                    .authenticate_certificate_with(user.to_string(), certificate, hash, &mut agent)
                    .await
            }
        };
        detail.keys_tried += 1;
        match tried {
            Ok(r) if r.success() => return Ok(Ok(true)),
            Ok(r) => {
                detail.refused(&r);
                // This key was accepted: what's left is another step, not another key.
                if detail.partial {
                    break;
                }
            }
            // The agent may refuse one key (a declined Touch ID) while the
            // server still listens; one that hung up won't hear the rest.
            Err(_) if handle.is_closed() => {
                detail.cut_off = true;
                break;
            }
            Err(_) => {}
        }
    }
    Ok(Ok(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(id: &str, host: &str, auth: AuthMethod, sudo: SudoMode) -> Profile {
        Profile {
            id: id.into(),
            name: id.into(),
            host: host.into(),
            port: 22,
            username: "deploy".into(),
            auth_method: auth,
            key_path: None,
            sudo_mode: sudo,
            group_name: None,
            color: None,
            initial_path: None,
            jump_profile_id: None,
            protocol: Default::default(),
            region: None,
            path_style: false,
            created_at: String::new(),
            last_connected_at: None,
        }
    }

    #[test]
    fn fingerprint_acceptance_is_bound_to_one_endpoint() {
        let bastion = profile("b", "bastion.example", AuthMethod::Agent, SudoMode::Never);
        let web = profile("w", "10.0.0.5", AuthMethod::Agent, SudoMode::Never);
        let fp = Some("SHA256:abc".to_string());

        // Confirmed for the bastion: never applied to the target behind it.
        let o = ConnectOptions {
            accept_fingerprint: fp.clone(),
            accept_host: Some(("bastion.example".into(), 22)),
            ..Default::default()
        };
        assert_eq!(o.accepted_fingerprint(&bastion, false), fp);
        assert_eq!(o.accepted_fingerprint(&web, true), None);
        // Same host, different port is a different endpoint.
        let o2 = ConnectOptions {
            accept_host: Some(("bastion.example".into(), 2222)),
            ..o.clone()
        };
        assert_eq!(o2.accepted_fingerprint(&bastion, false), None);

        // No endpoint given: target only, never a jump host.
        let legacy = ConnectOptions {
            accept_fingerprint: fp.clone(),
            ..Default::default()
        };
        assert_eq!(legacy.accepted_fingerprint(&bastion, false), None);
        assert_eq!(legacy.accepted_fingerprint(&web, true), fp);
    }

    #[test]
    fn typed_secrets_go_to_the_right_hop_and_are_not_debug_printed() {
        let bastion = profile("b", "bastion.example", AuthMethod::Password, SudoMode::Never);
        let web = profile("w", "10.0.0.5", AuthMethod::Password, SudoMode::Never);
        let o = ConnectOptions {
            secret: Some("target-pass".into()),
            hop_secrets: HashMap::from([("b".to_string(), "bastion-pass".to_string())]),
            ..Default::default()
        };
        assert_eq!(o.typed_for(&bastion, false).unwrap().as_str(), "bastion-pass");
        assert_eq!(o.typed_for(&web, true).unwrap().as_str(), "target-pass");
        // The target's password is never offered to a jump host.
        let only_target = ConnectOptions {
            secret: Some("target-pass".into()),
            ..Default::default()
        };
        assert!(only_target.typed_for(&bastion, false).is_none());

        let dbg = format!("{o:?}");
        assert!(!dbg.contains("target-pass") && !dbg.contains("bastion-pass"), "{dbg}");
    }

    #[test]
    fn saved_secrets_wanted_matches_auth_flow() {
        use SecretKind::*;
        let p = |a, s| profile("p", "h", a, s);
        assert_eq!(saved_secrets_wanted(&p(AuthMethod::Agent, SudoMode::Auto), false, true), vec![]);
        assert_eq!(
            saved_secrets_wanted(&p(AuthMethod::Password, SudoMode::Auto), false, true),
            vec![Password]
        );
        assert_eq!(saved_secrets_wanted(&p(AuthMethod::Password, SudoMode::Auto), true, true), vec![]);
        assert_eq!(
            saved_secrets_wanted(&p(AuthMethod::Key, SudoMode::Auto), false, true),
            vec![KeyPassphrase]
        );
        assert_eq!(
            saved_secrets_wanted(&p(AuthMethod::Agent, SudoMode::Password), false, true),
            vec![SudoPassword]
        );
        // The sudo password is only fetched for the target, not for jump hosts.
        assert_eq!(
            saved_secrets_wanted(&p(AuthMethod::Agent, SudoMode::Password), false, false),
            vec![]
        );
        // Typed login password still reads a saved sudo password.
        assert_eq!(
            saved_secrets_wanted(&p(AuthMethod::Password, SudoMode::Password), true, true),
            vec![SudoPassword]
        );
        assert!(saved_secrets_wanted(&p(AuthMethod::Password, SudoMode::Password), false, true).contains(&Password));
    }
}
