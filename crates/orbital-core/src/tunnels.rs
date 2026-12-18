//! Port forwarding: a port on this Mac (127.0.0.1 only) that leads to a port
//! on, or reachable from, the server, through the SSH connection already
//! open. So a database, Redis or an admin page that listens only on the
//! server's localhost can be used from Mac apps without opening the firewall.

use crate::error::{Error, Result};
use crate::ssh::SshSession;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use std::net::IpAddr;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TunnelInfo {
    pub id: String,
    pub session_id: String,
    /// Always 127.0.0.1: tunnels never listen on the Mac's network interfaces.
    pub local_port: u16,
    pub remote_host: String,
    pub remote_port: u16,
    pub open_connections: usize,
    pub total_connections: u64,
    pub bytes: u64,
    pub label: Option<String>,
    /// A SOCKS5 proxy: each connection names its own destination, reached
    /// from the server (`remote_host`/`remote_port` are unused).
    #[serde(default)]
    pub socks: bool,
    /// Why the server refused the last connection, in plain words (None while it works).
    pub last_error: Option<String>,
}

pub struct Tunnel {
    pub info: TunnelInfo,
    open: Arc<AtomicUsize>,
    total: Arc<AtomicU64>,
    bytes: Arc<AtomicU64>,
    last_error: Arc<std::sync::Mutex<Option<String>>>,
    task: JoinHandle<()>,
}

impl Tunnel {
    pub fn info(&self) -> TunnelInfo {
        TunnelInfo {
            open_connections: self.open.load(Ordering::Relaxed),
            total_connections: self.total.load(Ordering::Relaxed),
            bytes: self.bytes.load(Ordering::Relaxed),
            last_error: self.last_error.lock().map(|e| e.clone()).unwrap_or(None),
            ..self.info.clone()
        }
    }

    pub fn close(&self) {
        self.task.abort();
    }
}

static HOST_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9]([A-Za-z0-9.\-]{0,252})$").unwrap());

/// Where the server should connect: `localhost`, a host name or an IP address.
pub fn validate_target(host: &str) -> Result<String> {
    let h = host.trim();
    if h.parse::<IpAddr>().is_ok() || HOST_RE.is_match(h) {
        Ok(h.to_string())
    } else {
        Err(Error::InvalidInput(format!("{host:?} is not a host name or IP address")))
    }
}

/// Bind 127.0.0.1 on `wanted`, or on the same number as the remote port when
/// that is free and unprivileged, or on any free port.
pub async fn bind_local(wanted: Option<u16>, remote_port: u16) -> Result<TcpListener> {
    if let Some(p) = wanted {
        return TcpListener::bind(("127.0.0.1", p))
            .await
            .map_err(|e| Error::InvalidInput(format!("port {p} on this Mac is not available: {e}")));
    }
    if remote_port >= 1024 {
        if let Ok(l) = TcpListener::bind(("127.0.0.1", remote_port)).await {
            return Ok(l);
        }
    }
    Ok(TcpListener::bind(("127.0.0.1", 0)).await?)
}

/// Why the server refused a `direct-tcpip` channel, in plain words.
pub fn refusal(e: &Error, host: &str, port: u16) -> String {
    let t = e.to_string();
    if t.contains("AdministrativelyProhibited") || t.contains("administratively") || t.contains("prohibited") {
        "the server's SSH settings don't allow port forwarding (AllowTcpForwarding is off in /etc/ssh/sshd_config)".into()
    } else if t.contains("ConnectFailed") || t.contains("Connect failed") || t.contains("connect failed") || t.contains("refused") {
        format!("nothing answers on {host}:{port} on the server: is the program running, and listening on that address?")
    } else if t.contains("UnknownChannelType") || t.contains("ResourceShortage") {
        format!("the server couldn't open the connection ({t})")
    } else {
        format!("the server refused the connection to {host}:{port} ({t})")
    }
}

/// Open one connection to `host:port` through the server and close it again,
/// so a tunnel that can't work says why when it's opened, not later in a browser.
pub async fn probe(session: &SshSession, host: &str, port: u16) -> Result<()> {
    match session
        .handle()
        .channel_open_direct_tcpip(host.to_string(), port as u32, "127.0.0.1".to_string(), 0)
        .await
    {
        Ok(ch) => {
            let _ = ch.close().await;
            Ok(())
        }
        Err(e) => Err(Error::InvalidInput(refusal(&e.into(), host, port))),
    }
}

/// Start forwarding: every connection to the local listener becomes a
/// `direct-tcpip` channel to `remote_host:remote_port` as seen from the server.
pub fn start(
    session: Arc<SshSession>,
    listener: TcpListener,
    remote_host: String,
    remote_port: u16,
    label: Option<String>,
) -> Result<Tunnel> {
    let local_port = listener.local_addr()?.port();
    let open = Arc::new(AtomicUsize::new(0));
    let total = Arc::new(AtomicU64::new(0));
    let bytes = Arc::new(AtomicU64::new(0));
    let last_error = Arc::new(std::sync::Mutex::new(None));
    let (o, t, b, host, le) = (open.clone(), total.clone(), bytes.clone(), remote_host.clone(), last_error.clone());
    let task = tokio::spawn(async move {
        while let Ok((mut sock, peer)) = listener.accept().await {
            let (s, o, b, host, le) = (session.clone(), o.clone(), b.clone(), host.clone(), le.clone());
            t.fetch_add(1, Ordering::Relaxed);
            tokio::spawn(async move {
                let ch = match s
                    .handle()
                    .channel_open_direct_tcpip(host.clone(), remote_port as u32, peer.ip().to_string(), peer.port() as u32)
                    .await
                {
                    Ok(ch) => {
                        if let Ok(mut l) = le.lock() {
                            *l = None;
                        }
                        ch
                    }
                    Err(e) => {
                        let why = refusal(&e.into(), &host, remote_port);
                        tracing::warn!("tunnel to {host}:{remote_port}: {why}");
                        if let Ok(mut l) = le.lock() {
                            *l = Some(why);
                        }
                        return;
                    }
                };
                o.fetch_add(1, Ordering::Relaxed);
                let mut remote = ch.into_stream();
                if let Ok((up, down)) = tokio::io::copy_bidirectional(&mut sock, &mut remote).await {
                    b.fetch_add(up + down, Ordering::Relaxed);
                }
                o.fetch_sub(1, Ordering::Relaxed);
            });
        }
    });
    Ok(Tunnel {
        info: TunnelInfo {
            id: uuid::Uuid::new_v4().to_string(),
            session_id: String::new(),
            local_port,
            remote_host,
            remote_port,
            open_connections: 0,
            total_connections: 0,
            bytes: 0,
            label,
            socks: false,
            last_error: None,
        },
        open,
        total,
        bytes,
        last_error,
        task,
    })
}

/// The client half of a SOCKS5 CONNECT with no sign-in: asks the proxy on
/// `s` for `host:port` (an IPv4 address) and returns the proxy's reply code
/// (0 = connected). Used by the tunnel check, which is its own client.
pub async fn socks_connect<S: AsyncRead + AsyncWrite + Unpin>(s: &mut S, ip: [u8; 4], port: u16) -> Result<u8> {
    s.write_all(&[5, 1, 0]).await?;
    let mut answer = [0u8; 2];
    s.read_exact(&mut answer).await?;
    if answer != [5, 0] {
        return Err(Error::InvalidInput("the proxy didn't accept a connection without sign-in".into()));
    }
    let mut req = vec![5, 1, 0, 1];
    req.extend_from_slice(&ip);
    req.extend_from_slice(&port.to_be_bytes());
    s.write_all(&req).await?;
    let mut reply = [0u8; 10];
    s.read_exact(&mut reply).await?;
    Ok(reply[1])
}

/// What the SOCKS reply code means, in plain words.
pub fn socks_code_text(code: u8) -> &'static str {
    match code {
        0 => "connected",
        2 => "the server's SSH settings don't allow port forwarding",
        4 => "the server couldn't reach that address",
        5 => "nothing answers there on the server",
        7 | 8 => "the proxy refused the request",
        _ => "the proxy gave an unexpected answer",
    }
}

/// Test a running tunnel end to end, step by step: the listener on this
/// computer, then (for a forward) a connection to its target as the server
/// sees it, or (for a proxy) a CONNECT through it to the server's own SSH
/// port. Returns a sentence saying what worked; the error says which step failed.
pub async fn check(info: &TunnelInfo, session: &SshSession) -> Result<String> {
    use std::time::Duration;
    let local = tokio::time::timeout(
        Duration::from_secs(3),
        tokio::net::TcpStream::connect(("127.0.0.1", info.local_port)),
    )
    .await
    .map_err(|_| Error::InvalidInput(format!("nothing answers on 127.0.0.1:{} on this computer", info.local_port)))?
    .map_err(|e| {
        Error::InvalidInput(format!(
            "nothing is listening on 127.0.0.1:{} on this computer ({e})",
            info.local_port
        ))
    })?;
    if info.socks {
        let mut local = local;
        let port = session.profile.port;
        let code = tokio::time::timeout(Duration::from_secs(8), socks_connect(&mut local, [127, 0, 0, 1], port))
            .await
            .map_err(|_| Error::InvalidInput("the proxy didn't answer in time".into()))??;
        if code != 0 {
            return Err(Error::InvalidInput(format!(
                "the proxy is listening, but {}",
                socks_code_text(code)
            )));
        }
        Ok("The proxy is listening and reaches the server's own network.".into())
    } else {
        drop(local);
        tokio::time::timeout(Duration::from_secs(8), probe(session, &info.remote_host, info.remote_port))
            .await
            .map_err(|_| {
                Error::InvalidInput(format!(
                    "the server didn't answer for {}:{} in time",
                    info.remote_host, info.remote_port
                ))
            })??;
        Ok(format!(
            "Listening here, and the server reaches {}:{}.",
            info.remote_host, info.remote_port
        ))
    }
}

/// The first SOCKS port tried for a proxy (the usual one), then any free one.
pub const SOCKS_PORT: u16 = 1080;

/// Read a SOCKS5 greeting (no authentication: the listener is on 127.0.0.1
/// only) and a CONNECT request; answers the greeting. Returns where the
/// client wants to go: a host name or IP address and a port.
pub async fn socks_request<S: AsyncRead + AsyncWrite + Unpin>(s: &mut S) -> Result<(String, u16)> {
    let bad = |m: &str| Error::InvalidInput(format!("SOCKS: {m}"));
    let mut head = [0u8; 2];
    s.read_exact(&mut head).await?;
    if head[0] != 5 {
        return Err(bad("only SOCKS5 is spoken here (set the proxy type to SOCKS5)"));
    }
    let mut methods = vec![0u8; head[1] as usize];
    s.read_exact(&mut methods).await?;
    if !methods.contains(&0) {
        s.write_all(&[5, 0xff]).await?;
        return Err(bad(
            "the client wants a password; this proxy has none (it only listens on this computer)",
        ));
    }
    s.write_all(&[5, 0]).await?;
    let mut req = [0u8; 4];
    s.read_exact(&mut req).await?;
    if req[0] != 5 || req[1] != 1 {
        socks_reply(s, 7).await?;
        return Err(bad("only CONNECT is supported"));
    }
    let host = match req[3] {
        1 => {
            let mut a = [0u8; 4];
            s.read_exact(&mut a).await?;
            std::net::Ipv4Addr::from(a).to_string()
        }
        3 => {
            let len = s.read_u8().await? as usize;
            let mut name = vec![0u8; len];
            s.read_exact(&mut name).await?;
            let name = String::from_utf8(name).map_err(|_| bad("the host name isn't text"))?;
            validate_target(&name)?
        }
        4 => {
            let mut a = [0u8; 16];
            s.read_exact(&mut a).await?;
            std::net::Ipv6Addr::from(a).to_string()
        }
        _ => {
            socks_reply(s, 8).await?;
            return Err(bad("unknown address type"));
        }
    };
    let port = s.read_u16().await?;
    Ok((host, port))
}

/// Answer a CONNECT: 0 succeeded, 2 not allowed, 4 host unreachable,
/// 5 refused, 7 command not supported, 8 address type not supported.
pub async fn socks_reply<S: AsyncWrite + Unpin>(s: &mut S, code: u8) -> Result<()> {
    s.write_all(&[5, code, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
    Ok(())
}

/// The SOCKS reply code for a refused `direct-tcpip` channel.
fn socks_code(e: &Error) -> u8 {
    let t = e.to_string();
    if t.contains("rohibited") {
        2
    } else if t.contains("onnect") || t.contains("refused") {
        5
    } else {
        4
    }
}

/// A SOCKS5 proxy on 127.0.0.1: browsers and other programs set to use it
/// reach the internet (or the server's private network) from the server.
pub fn start_socks(session: Arc<SshSession>, listener: TcpListener, label: Option<String>) -> Result<Tunnel> {
    let local_port = listener.local_addr()?.port();
    let open = Arc::new(AtomicUsize::new(0));
    let total = Arc::new(AtomicU64::new(0));
    let bytes = Arc::new(AtomicU64::new(0));
    let last_error = Arc::new(std::sync::Mutex::new(None));
    let (o, t, b, le) = (open.clone(), total.clone(), bytes.clone(), last_error.clone());
    let task = tokio::spawn(async move {
        while let Ok((mut sock, peer)) = listener.accept().await {
            let (s, o, b, le) = (session.clone(), o.clone(), b.clone(), le.clone());
            t.fetch_add(1, Ordering::Relaxed);
            tokio::spawn(async move {
                let (host, port) = match socks_request(&mut sock).await {
                    Ok(v) => v,
                    Err(e) => {
                        if let Ok(mut l) = le.lock() {
                            *l = Some(e.to_string());
                        }
                        return;
                    }
                };
                let ch = match s
                    .handle()
                    .channel_open_direct_tcpip(host.clone(), port as u32, peer.ip().to_string(), peer.port() as u32)
                    .await
                {
                    Ok(ch) => ch,
                    Err(e) => {
                        let e: Error = e.into();
                        let _ = socks_reply(&mut sock, socks_code(&e)).await;
                        if let Ok(mut l) = le.lock() {
                            *l = Some(refusal(&e, &host, port));
                        }
                        return;
                    }
                };
                if socks_reply(&mut sock, 0).await.is_err() {
                    return;
                }
                if let Ok(mut l) = le.lock() {
                    *l = None;
                }
                o.fetch_add(1, Ordering::Relaxed);
                let mut remote = ch.into_stream();
                if let Ok((up, down)) = tokio::io::copy_bidirectional(&mut sock, &mut remote).await {
                    b.fetch_add(up + down, Ordering::Relaxed);
                }
                o.fetch_sub(1, Ordering::Relaxed);
            });
        }
    });
    Ok(Tunnel {
        info: TunnelInfo {
            id: uuid::Uuid::new_v4().to_string(),
            session_id: String::new(),
            local_port,
            remote_host: String::new(),
            remote_port: 0,
            open_connections: 0,
            total_connections: 0,
            bytes: 0,
            label,
            socks: true,
            last_error: None,
        },
        open,
        total,
        bytes,
        last_error,
        task,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_socks_check_talks_to_our_own_proxy_half() {
        for (reply, want) in [(0u8, 0u8), (5, 5)] {
            let (mut client, mut server) = tokio::io::duplex(256);
            let srv = tokio::spawn(async move {
                let (host, port) = socks_request(&mut server).await.unwrap();
                assert_eq!((host.as_str(), port), ("127.0.0.1", 22));
                socks_reply(&mut server, reply).await.unwrap();
            });
            assert_eq!(socks_connect(&mut client, [127, 0, 0, 1], 22).await.unwrap(), want);
            srv.await.unwrap();
        }
        assert!(socks_code_text(5).contains("nothing answers"));
        assert!(socks_code_text(2).contains("forwarding"));
    }

    #[test]
    fn refusals_in_plain_words() {
        let e = |t: &str| Error::Ssh(t.into());
        assert!(refusal(&e("Channel open failure: AdministrativelyProhibited"), "127.0.0.1", 9000).contains("AllowTcpForwarding"));
        assert!(refusal(&e("Channel open failure: ConnectFailed"), "127.0.0.1", 9000).starts_with("nothing answers on 127.0.0.1:9000"));
        assert!(refusal(&e("something odd"), "db", 5432).contains("db:5432"));
    }

    #[test]
    fn targets() {
        assert_eq!(validate_target(" localhost ").unwrap(), "localhost");
        assert!(validate_target("10.0.0.5").is_ok());
        assert!(validate_target("::1").is_ok());
        assert!(validate_target("db.internal.example.com").is_ok());
        for bad in ["", "-oProxyCommand=x", "a b", "host;id", "$(id)"] {
            assert!(validate_target(bad).is_err(), "{bad}");
        }
    }

    #[tokio::test]
    async fn binds_only_to_loopback() {
        let l = bind_local(None, 22).await.unwrap();
        let addr = l.local_addr().unwrap();
        assert!(addr.ip().is_loopback() && addr.port() != 22);
        let taken = addr.port();
        assert!(bind_local(Some(taken), 5432).await.is_err(), "a port in use is refused");
    }
    #[tokio::test]
    async fn speaks_socks5() {
        let (mut client, mut server) = tokio::io::duplex(256);
        let srv = tokio::spawn(async move { socks_request(&mut server).await.map(|r| (r, server)) });
        // greeting: version 5, one method, "no authentication"
        client.write_all(&[5, 1, 0]).await.unwrap();
        let mut ans = [0u8; 2];
        client.read_exact(&mut ans).await.unwrap();
        assert_eq!(ans, [5, 0]);
        // CONNECT example.com:443 by name
        let mut req = vec![5, 1, 0, 3, 11];
        req.extend_from_slice(b"example.com");
        req.extend_from_slice(&443u16.to_be_bytes());
        client.write_all(&req).await.unwrap();
        let ((host, port), mut server) = srv.await.unwrap().unwrap();
        assert_eq!((host.as_str(), port), ("example.com", 443));
        socks_reply(&mut server, 0).await.unwrap();
        let mut rep = [0u8; 10];
        client.read_exact(&mut rep).await.unwrap();
        assert_eq!(&rep[..2], &[5, 0]);

        // IPv4 and IPv6 addresses
        for (atyp, addr, want) in [
            (1u8, vec![198, 51, 100, 7], "198.51.100.7"),
            (
                4,
                {
                    let mut v = vec![0u8; 16];
                    v[15] = 1;
                    v
                },
                "::1",
            ),
        ] {
            let (mut c, mut sv) = tokio::io::duplex(256);
            let h = tokio::spawn(async move { socks_request(&mut sv).await });
            let mut msg = vec![5, 1, 0, 5, 1, 0, atyp];
            msg.extend(addr);
            msg.extend_from_slice(&22u16.to_be_bytes());
            c.write_all(&msg).await.unwrap();
            assert_eq!(h.await.unwrap().unwrap(), (want.to_string(), 22));
        }

        // SOCKS4, a password-only client and a bad host name are refused
        let refused = |bytes: Vec<u8>| async move {
            let (mut c, mut sv) = tokio::io::duplex(256);
            let h = tokio::spawn(async move { socks_request(&mut sv).await });
            c.write_all(&bytes).await.unwrap();
            h.await.unwrap()
        };
        assert!(refused(vec![4, 1, 0, 80, 1, 2, 3, 4, 0]).await.is_err());
        assert!(refused(vec![5, 1, 2]).await.is_err());
        let mut evil = vec![5, 1, 0, 5, 1, 0, 3, 7];
        evil.extend_from_slice(b"a;b c$x");
        evil.extend_from_slice(&80u16.to_be_bytes());
        assert!(refused(evil).await.is_err());
    }
}
