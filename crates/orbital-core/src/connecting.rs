//! Getting to a server, step by step, so a failure says which step failed and
//! why: look the name up, open the port, speak SSH, load the key. The UI turns
//! each [`ConnectCause`] into an explanation and things to try
//! (`src/lib/connectHelp.ts`); raw system text is only a detail.

use crate::error::{Error, Result};
use russh::keys::{Certificate, PrivateKey};
use serde::Serialize;
use std::io::ErrorKind;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use zeroize::Zeroizing;

/// Why a connection couldn't be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ConnectCause {
    /// The host name has no address.
    NameNotFound,
    /// The machine answered: nothing listens on this port.
    Refused,
    /// No answer at all: wrong address, off, or a firewall dropping packets.
    TimedOut,
    /// This computer's network has no way there.
    Unreachable,
    /// The port opened and closed again before SSH was set up.
    Dropped,
    /// The port opened, but no SSH server spoke in time.
    Silent,
    /// Something answered that isn't an SSH server.
    NotSsh,
    /// No encryption method both sides know (a very old or very strict server).
    NoCommonAlgorithm,
    /// The jump host doesn't allow forwarding.
    JumpForbidden,
    /// The jump host couldn't reach the server.
    JumpCantReach,
    KeyMissing,
    KeyUnreadable,
    /// The public half (`.pub`) was chosen.
    KeyIsPublic,
    /// Not a private key Orbital can read.
    KeyInvalid,
    AgentMissing,
    AgentEmpty,
    /// The key file belongs to a security key that isn't plugged in.
    SecurityKeyMissing,
    /// Another security key is plugged in.
    SecurityKeyOther,
    SecurityKeyNotTouched,
    SecurityKeyPinBlocked,
    /// Windows leaves security keys to its own SSH agent.
    SecurityKeyUnsupported,
    SecurityKeyFailed,
}

impl ConnectCause {
    /// One plain sentence, for the activity log and messages without more room.
    pub fn sentence(self, host: &str, port: u16) -> String {
        match self {
            Self::NameNotFound => format!("{host} couldn't be found (no address for that name)"),
            Self::Refused => format!("{host} answered, but nothing accepts connections on port {port}"),
            Self::TimedOut => format!("{host}:{port} didn't answer"),
            Self::Unreachable => format!("this computer can't reach {host}"),
            Self::Dropped => format!("{host}:{port} closed the connection before it was set up"),
            Self::Silent => format!("{host}:{port} accepted the connection, but no SSH server answered"),
            Self::NotSsh => format!("{host}:{port} isn't an SSH server"),
            Self::NoCommonAlgorithm => format!("{host} and Orbital have no encryption method in common"),
            Self::JumpForbidden => format!("the jump host doesn't allow connections through it to {host}:{port}"),
            Self::JumpCantReach => format!("the jump host couldn't reach {host}:{port}"),
            Self::KeyMissing => "the private key file doesn't exist".into(),
            Self::KeyUnreadable => "the private key file can't be opened".into(),
            Self::KeyIsPublic => "the chosen file is the public key, not the private one".into(),
            Self::KeyInvalid => "the chosen file isn't a private key Orbital can read".into(),
            Self::AgentMissing => "no SSH agent is running on this computer".into(),
            Self::AgentEmpty => "the SSH agent has no keys".into(),
            Self::SecurityKeyMissing => "the security key isn't plugged in".into(),
            Self::SecurityKeyOther => "the security key that's plugged in isn't the one this key was made on".into(),
            Self::SecurityKeyNotTouched => "the security key wasn't touched in time".into(),
            Self::SecurityKeyPinBlocked => "the security key is locked after too many wrong PINs".into(),
            Self::SecurityKeyUnsupported => "on Windows, security keys work through the SSH agent".into(),
            Self::SecurityKeyFailed => "the security key reported a problem".into(),
        }
    }
}

/// What the server said when it refused a sign-in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthDetail {
    /// Methods it accepts (`password`, `publickey`, `keyboard-interactive`); empty when it didn't say.
    pub accepts: Vec<String>,
    /// The sign-in was right, but the server wants another step (a one-time code).
    pub partial: bool,
    /// How many keys were offered (SSH agent).
    pub keys_tried: usize,
    /// It hung up before every key was tried.
    pub cut_off: bool,
    /// What happened with the key's SSH certificate; None when there is none.
    pub certificate: Option<CertProblem>,
}

/// Why an SSH certificate didn't get us in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CertProblem {
    Expired,
    NotYet,
    /// It belongs to another key.
    OtherKey,
    Unreadable,
    /// The server looked at it and said no (an unknown CA, or not for this user).
    Refused,
}

impl AuthDetail {
    /// Note one refused attempt.
    pub(crate) fn refused(&mut self, r: &russh::client::AuthResult) {
        if let russh::client::AuthResult::Failure {
            remaining_methods,
            partial_success,
        } = r
        {
            self.add(remaining_methods, *partial_success);
        }
    }

    pub(crate) fn add(&mut self, methods: &russh::MethodSet, partial: bool) {
        self.partial |= partial;
        let names: Vec<String> = methods
            .iter()
            .map(|m| <&'static str>::from(m).to_string())
            .filter(|m| m != "none")
            .collect();
        if !names.is_empty() {
            self.accepts = names;
        }
    }
}

/// How far a connection got, to explain a timeout.
#[derive(Default)]
pub(crate) struct Progress(AtomicU8);

impl Progress {
    const LOOKUP: u8 = 0;
    const OPEN: u8 = 1;
    const SSH: u8 = 2;

    pub(crate) fn opening(&self) {
        self.0.store(Self::OPEN, Ordering::Relaxed);
    }
    pub(crate) fn speaking(&self) {
        self.0.store(Self::SSH, Ordering::Relaxed);
    }
    /// What running out of time means at this point.
    pub(crate) fn timed_out(&self) -> ConnectCause {
        match self.0.load(Ordering::Relaxed) {
            Self::LOOKUP => ConnectCause::NameNotFound,
            Self::OPEN => ConnectCause::TimedOut,
            _ => ConnectCause::Silent,
        }
    }
}

/// The cause behind a refused or failed TCP connection, if it's a usual one.
fn tcp_cause(e: &std::io::Error) -> Option<ConnectCause> {
    match e.kind() {
        ErrorKind::ConnectionRefused => Some(ConnectCause::Refused),
        ErrorKind::TimedOut => Some(ConnectCause::TimedOut),
        ErrorKind::HostUnreachable | ErrorKind::NetworkUnreachable | ErrorKind::NetworkDown | ErrorKind::AddrNotAvailable => {
            Some(ConnectCause::Unreachable)
        }
        ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted => Some(ConnectCause::Dropped),
        _ => None,
    }
}

/// Of several addresses' failures, the one that says most: a machine that
/// refused is there; an IPv6 address without a route says little.
fn tells_more(new: ConnectCause, old: ConnectCause) -> bool {
    let rank = |c| match c {
        ConnectCause::Refused => 4,
        ConnectCause::Dropped => 3,
        ConnectCause::TimedOut => 2,
        _ => 1,
    };
    rank(new) > rank(old)
}

pub(crate) type Failure = (Option<ConnectCause>, String);

/// Look `host` up and open the port, trying each address like `TcpStream::connect` does.
pub(crate) async fn dial(host: &str, port: u16, progress: &Progress) -> std::result::Result<TcpStream, Failure> {
    let addrs: Vec<_> = match tokio::net::lookup_host((host, port)).await {
        Ok(a) => a.collect(),
        Err(e) => return Err((Some(ConnectCause::NameNotFound), e.to_string())),
    };
    if addrs.is_empty() {
        return Err((Some(ConnectCause::NameNotFound), "the name has no addresses".into()));
    }
    progress.opening();
    let mut worst: Option<Failure> = None;
    for a in addrs {
        match TcpStream::connect(a).await {
            Ok(s) => {
                let _ = s.set_nodelay(true);
                progress.speaking();
                return Ok(s);
            }
            Err(e) => {
                let cause = tcp_cause(&e);
                let better = match (&worst, cause) {
                    (None, _) | (Some((None, _)), Some(_)) => true,
                    (Some((Some(old), _)), Some(new)) => tells_more(new, *old),
                    _ => false,
                };
                if better {
                    worst = Some((cause, e.to_string()));
                }
            }
        }
    }
    Err(worst.unwrap_or((None, "no address could be reached".into())))
}

/// Passes a connection through and notices whether what answers is an SSH
/// server, by its first bytes: a web server on the wrong port otherwise looks
/// like one that hangs up. The bytes are only compared, never kept or shown.
pub(crate) struct Listening<S> {
    inner: S,
    first: Vec<u8>,
    done: bool,
    other: Arc<AtomicBool>,
}

/// An SSH server may send some lines before its `SSH-` line; this much is looked at.
const FIRST: usize = 1024;

impl<S> Listening<S> {
    /// The connection, and a flag that's true while only something other than SSH has answered.
    pub(crate) fn new(inner: S) -> (Self, Arc<AtomicBool>) {
        let other = Arc::new(AtomicBool::new(false));
        let me = Self {
            inner,
            first: Vec::new(),
            done: false,
            other: other.clone(),
        };
        (me, other)
    }

    fn heard(&mut self, bytes: &[u8]) {
        if self.done || bytes.is_empty() {
            return;
        }
        let room = FIRST - self.first.len();
        self.first.extend_from_slice(&bytes[..bytes.len().min(room)]);
        let ssh = self.first.windows(4).any(|w| w == b"SSH-");
        // A few bytes could still become "SSH-".
        self.other.store(!ssh && self.first.len() >= 4, Ordering::Relaxed);
        if ssh || self.first.len() >= FIRST {
            self.done = true;
            self.first = Vec::new();
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Listening<S> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let r = Pin::new(&mut self.inner).poll_read(cx, buf);
        if !self.done && matches!(r, Poll::Ready(Ok(()))) {
            self.heard(&buf.filled()[before..]);
        }
        r
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Listening<S> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
    fn poll_write_vectored(mut self: Pin<&mut Self>, cx: &mut Context<'_>, bufs: &[std::io::IoSlice<'_>]) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write_vectored(cx, bufs)
    }
    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }
}

/// The cause behind a failed SSH handshake, if it's a usual one. `other`:
/// something that isn't an SSH server answered (see [`Listening`]).
pub(crate) fn handshake_cause(e: &russh::Error, other: bool) -> Option<ConnectCause> {
    if other {
        return Some(ConnectCause::NotSsh);
    }
    match e {
        russh::Error::Version => Some(ConnectCause::NotSsh),
        russh::Error::NoCommonAlgo { .. } | russh::Error::UnknownAlgo => Some(ConnectCause::NoCommonAlgorithm),
        russh::Error::HUP | russh::Error::Disconnect => Some(ConnectCause::Dropped),
        russh::Error::ConnectionTimeout | russh::Error::KeepaliveTimeout => Some(ConnectCause::Silent),
        russh::Error::IO(io) => match io.kind() {
            ErrorKind::UnexpectedEof | ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted | ErrorKind::BrokenPipe => {
                Some(ConnectCause::Dropped)
            }
            _ => None,
        },
        _ => None,
    }
}

/// Why a jump host couldn't open the next hop, if it's a usual reason.
pub(crate) fn jump_cause(e: &russh::Error) -> Option<ConnectCause> {
    match e {
        russh::Error::ChannelOpenFailure(russh::ChannelOpenFailure::AdministrativelyProhibited) => Some(ConnectCause::JumpForbidden),
        russh::Error::ChannelOpenFailure(russh::ChannelOpenFailure::ConnectFailed) => Some(ConnectCause::JumpCantReach),
        _ => None,
    }
}

/// What's wrong with a key file.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum KeyProblem {
    /// It needs a passphrase; `wrong` when one was given and doesn't open it.
    Passphrase {
        wrong: bool,
    },
    Cause(ConnectCause, String),
}

/// Load a private key, telling a missing file, a public key, a damaged file
/// and a wrong passphrase apart. Never puts file contents in an error.
/// The certificate beside a key (`id_ed25519-cert.pub`, as ssh-keygen, step and Vault write it),
/// when it is for this key. `Err` says why one that is there can't be used now.
pub(crate) fn load_certificate(path: &str, key: &PrivateKey, now: u64) -> std::result::Result<Option<Certificate>, CertProblem> {
    let Ok(text) = std::fs::read_to_string(format!("{path}-cert.pub")) else {
        return Ok(None);
    };
    let Ok(cert) = Certificate::from_openssh(text.trim()) else {
        return Err(CertProblem::Unreadable);
    };
    if cert.public_key() != key.public_key().key_data() {
        return Err(CertProblem::OtherKey);
    }
    certificate_in_time(&cert, now).map(|()| Some(cert))
}

/// Whether a certificate may be used at `now` (Unix seconds).
pub(crate) fn certificate_in_time(cert: &Certificate, now: u64) -> std::result::Result<(), CertProblem> {
    if now >= cert.valid_before() {
        Err(CertProblem::Expired)
    } else if now < cert.valid_after() {
        Err(CertProblem::NotYet)
    } else {
        Ok(())
    }
}

/// Unix seconds now.
pub(crate) fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(crate) fn load_key(path: &str, passphrase: Option<&str>) -> std::result::Result<PrivateKey, KeyProblem> {
    let bytes = std::fs::read(path).map(Zeroizing::new).map_err(|e| {
        let cause = match e.kind() {
            // Windows says "not found" for a folder whose path ends in a backslash.
            ErrorKind::NotFound if !std::path::Path::new(path).is_dir() => ConnectCause::KeyMissing,
            _ => ConnectCause::KeyUnreadable,
        };
        KeyProblem::Cause(cause, e.to_string())
    })?;
    let invalid = |why: &str| KeyProblem::Cause(ConnectCause::KeyInvalid, why.into());
    let text = std::str::from_utf8(&bytes).map_err(|_| invalid("it isn't a text file"))?;
    let start = text.trim_start();
    if [
        "ssh-",
        "ecdsa-sha2-",
        "sk-ssh-",
        "sk-ecdsa-",
        "---- BEGIN SSH2 PUBLIC KEY",
        "-----BEGIN PUBLIC KEY",
        "-----BEGIN RSA PUBLIC KEY",
    ]
    .iter()
    .any(|p| start.starts_with(p))
    {
        return Err(KeyProblem::Cause(ConnectCause::KeyIsPublic, String::new()));
    }
    let ppk = start.starts_with("PuTTY-User-Key-File-");
    let old_pem = text.contains("Proc-Type: 4,ENCRYPTED");
    if old_pem && !text.contains("DEK-Info: AES-128-CBC") {
        return Err(invalid(
            "its old encryption isn't supported; convert it with: ssh-keygen -p -f <key file>",
        ));
    }
    let locked = old_pem
        || text.contains("-----BEGIN ENCRYPTED PRIVATE KEY-----")
        || (ppk
            && text
                .lines()
                .any(|l| l.starts_with("Encryption:") && l["Encryption:".len()..].trim() != "none"));
    // An empty passphrase opens nothing; treat it as not given.
    let passphrase = passphrase.filter(|p| !p.is_empty());
    if locked && passphrase.is_none() {
        return Err(KeyProblem::Passphrase { wrong: false });
    }
    match russh::keys::decode_secret_key(text, passphrase) {
        Ok(k) => Ok(k),
        Err(russh::keys::Error::KeyIsEncrypted) => Err(KeyProblem::Passphrase { wrong: false }),
        Err(_) if locked => Err(KeyProblem::Passphrase { wrong: true }),
        Err(russh::keys::Error::SshKey(russh::keys::ssh_key::Error::Crypto)) if passphrase.is_some() => {
            Err(KeyProblem::Passphrase { wrong: true })
        }
        Err(e) => Err(invalid(&e.to_string())),
    }
}

/// `Err` with a cause, or the old plain error when there's no usual cause.
pub(crate) fn failed<T>(failure: Failure, host: &str, port: u16, profile_id: &str) -> Result<T> {
    let (cause, detail) = failure;
    Err(match cause {
        Some(cause) => Error::ConnectFailed {
            cause,
            host: host.into(),
            port,
            profile_id: profile_id.into(),
            detail,
        },
        None => Error::Ssh(detail),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn temp(name: &str, text: &[u8]) -> String {
        let dir = std::env::temp_dir().join(format!("orbital-key-{}-{name}", uuid::Uuid::new_v4()));
        std::fs::write(&dir, text).unwrap();
        dir.to_string_lossy().into_owned()
    }

    fn cause<T: std::fmt::Debug>(r: std::result::Result<T, KeyProblem>) -> ConnectCause {
        match r {
            Err(KeyProblem::Cause(c, _)) => c,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn key_files_say_what_is_wrong() {
        assert_eq!(cause(load_key("/no/such/key", None)), ConnectCause::KeyMissing);
        assert_eq!(
            cause(load_key(&temp("pub", b"ssh-ed25519 AAAAC3Nza me@here\n"), None)),
            ConnectCause::KeyIsPublic
        );
        assert_eq!(cause(load_key(&temp("junk", b"hello"), None)), ConnectCause::KeyInvalid);
        assert_eq!(cause(load_key(&temp("bin", &[0xff, 0xfe, 0]), Some("x"))), ConnectCause::KeyInvalid);
        assert_ne!(
            cause(load_key(&std::env::temp_dir().to_string_lossy(), None)),
            ConnectCause::KeyMissing
        );
        let old = b"-----BEGIN RSA PRIVATE KEY-----\nProc-Type: 4,ENCRYPTED\nDEK-Info: DES-EDE3-CBC,0011\n\nAAAA\n-----END RSA PRIVATE KEY-----\n";
        assert_eq!(cause(load_key(&temp("3des", old), Some("x"))), ConnectCause::KeyInvalid);
    }

    #[test]
    fn a_wrong_passphrase_is_not_a_broken_key() {
        let dir = std::env::temp_dir().join(format!("orbital-keys-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        crate::sshkeys::generate(&dir, "id_locked", "t", Some("right horse")).unwrap();
        crate::sshkeys::generate(&dir, "id_open", "t", None).unwrap();
        let locked = dir.join("id_locked").to_string_lossy().into_owned();
        let open = dir.join("id_open").to_string_lossy().into_owned();
        assert_eq!(load_key(&locked, None).unwrap_err(), KeyProblem::Passphrase { wrong: false });
        assert_eq!(load_key(&locked, Some("")).unwrap_err(), KeyProblem::Passphrase { wrong: false });
        assert_eq!(
            load_key(&locked, Some("wrong")).unwrap_err(),
            KeyProblem::Passphrase { wrong: true }
        );
        assert!(load_key(&locked, Some("right horse")).is_ok());
        assert!(load_key(&open, None).is_ok());
        assert!(
            load_key(&open, Some("not needed")).is_ok(),
            "a passphrase saved for an open key does no harm"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_most_telling_failure_wins() {
        assert!(tells_more(ConnectCause::Refused, ConnectCause::Unreachable));
        assert!(tells_more(ConnectCause::TimedOut, ConnectCause::Unreachable));
        assert!(!tells_more(ConnectCause::Unreachable, ConnectCause::Refused));
        let p = Progress::default();
        assert_eq!(p.timed_out(), ConnectCause::NameNotFound);
        p.opening();
        assert_eq!(p.timed_out(), ConnectCause::TimedOut);
        p.speaking();
        assert_eq!(p.timed_out(), ConnectCause::Silent);
    }

    #[test]
    fn an_ssh_server_is_known_by_its_first_bytes() {
        let hears = |parts: &[&[u8]]| {
            let (mut l, other) = Listening::new(());
            parts.iter().for_each(|p| l.heard(p));
            (other.load(Ordering::Relaxed), l.first.len())
        };
        assert_eq!(hears(&[b"SSH-2.0-OpenSSH_9.6\r\n"]), (false, 0), "known at once, nothing kept");
        assert_eq!(hears(&[b"SS", b"H-2.0-x"]), (false, 0), "split across reads");
        assert_eq!(
            hears(&[b"Welcome to example\r\n", b"SSH-2.0-x\r\n"]),
            (false, 0),
            "lines before it are allowed"
        );
        assert!(!hears(&[b"SS"]).0, "too little to tell");
        assert!(hears(&[b"HTTP/1.1 400 Bad Request"]).0);
        assert_eq!(hears(&[&[b'x'; 5000]]), (true, 0), "stops looking, keeps nothing");
    }

    #[tokio::test]
    async fn names_and_closed_ports() {
        let p = Progress::default();
        let (c, _) = dial("no-such-host.invalid", 22, &p).await.unwrap_err();
        assert_eq!(c, Some(ConnectCause::NameNotFound));
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        assert!(dial("127.0.0.1", port, &p).await.is_ok());
        drop(l);
        let (c, _) = dial("127.0.0.1", port, &p).await.unwrap_err();
        assert_eq!(c, Some(ConnectCause::Refused));
    }

    /// Connects the way the app does to a fake server and returns why it failed.
    async fn against<F, Fut>(serve: F) -> (Error, u16)
    where
        F: FnOnce(TcpStream) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        use crate::profiles::{AuthMethod, ProfileInput};
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            serve(s).await;
        });
        let db = std::sync::Arc::new(crate::db::Database::in_memory().unwrap());
        let p = crate::profiles::create(
            &db,
            ProfileInput {
                name: "t".into(),
                host: "127.0.0.1".into(),
                port: Some(port),
                username: "u".into(),
                auth_method: AuthMethod::Password,
                key_path: None,
                sudo_mode: None,
                group_name: None,
                color: None,
                initial_path: None,
                jump_profile_id: None,
                protocol: Default::default(),
                region: None,
                path_style: false,
            },
        )
        .unwrap();
        let opts = crate::ssh::ConnectOptions {
            timeout: Some(Duration::from_millis(1500)),
            ..Default::default()
        };
        let store = crate::secrets::MemoryStore::default();
        match crate::ssh::SshSession::connect(db, &store, p, opts).await {
            Err(e) => (e, port),
            Ok(_) => panic!("a fake server can't sign anyone in"),
        }
    }

    fn cause_of(e: &Error) -> ConnectCause {
        match e {
            Error::ConnectFailed { cause, .. } => *cause,
            other => panic!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn servers_that_hang_up_stay_silent_or_are_not_ssh() {
        let (e, port) = against(|s| async move { drop(s) }).await;
        assert_eq!(cause_of(&e), ConnectCause::Dropped, "{e:?}");
        assert!(e.to_string().contains(&format!("127.0.0.1:{port}")));

        let (e, _) = against(|s| async move {
            tokio::time::sleep(Duration::from_secs(5)).await;
            drop(s);
        })
        .await;
        assert_eq!(cause_of(&e), ConnectCause::Silent, "{e:?}");

        let (e, _) = against(|mut s| async move {
            let mut buf = [0u8; 256];
            let _ = s.read(&mut buf).await;
            let _ = s
                .write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n<html>bad</html>\r\n")
                .await;
            let _ = s.shutdown().await;
            tokio::time::sleep(Duration::from_millis(300)).await;
        })
        .await;
        assert_eq!(cause_of(&e), ConnectCause::NotSsh, "{e:?}");
    }
}
