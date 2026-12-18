//! A proxy to reach a server through: SOCKS5 or HTTP CONNECT, one per server, without sign-in.
//! Kept in its own table so a profile's fields don't change. Only the TCP connection goes through
//! it; the SSH conversation (host-key check, keys, passwords) is the same as without one.

use crate::connecting::{ConnectCause, Failure, Progress};
use crate::db::Database;
use crate::error::{Error, Result};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProxyKind {
    Socks5,
    Http,
}

impl ProxyKind {
    fn as_str(self) -> &'static str {
        match self {
            ProxyKind::Socks5 => "socks5",
            ProxyKind::Http => "http",
        }
    }
    fn parse(s: &str) -> Option<Self> {
        match s {
            "socks5" => Some(ProxyKind::Socks5),
            "http" => Some(ProxyKind::Http),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Proxy {
    pub kind: ProxyKind,
    pub host: String,
    pub port: u16,
}

/// A proxy as typed: trimmed, a host without spaces or control characters, a real port.
pub fn clean(p: &Proxy) -> Result<Proxy> {
    let host = p.host.trim().to_string();
    if host.is_empty() || host.len() > 253 || host.chars().any(|c| c.is_whitespace() || c.is_control() || c == '/' || c == '@') {
        return Err(Error::InvalidInput(
            "the proxy's address is a name or an IP address, like proxy.example.com".into(),
        ));
    }
    if p.port == 0 {
        return Err(Error::InvalidInput("the proxy's port must be between 1 and 65535".into()));
    }
    Ok(Proxy {
        kind: p.kind,
        host,
        port: p.port,
    })
}

pub fn all(db: &Database) -> Result<BTreeMap<String, Proxy>> {
    let conn = db.conn();
    let mut st = conn.prepare("SELECT profile_id, kind, host, port FROM profile_proxy")?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })?;
    let mut map = BTreeMap::new();
    for r in rows {
        let (id, kind, host, port) = r?;
        if let (Some(kind), Ok(port)) = (ProxyKind::parse(&kind), u16::try_from(port)) {
            map.insert(id, Proxy { kind, host, port });
        }
    }
    Ok(map)
}

pub fn get(db: &Database, profile_id: &str) -> Result<Option<Proxy>> {
    let conn = db.conn();
    let row = conn
        .query_row(
            "SELECT kind, host, port FROM profile_proxy WHERE profile_id = ?1",
            params![profile_id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)),
        )
        .optional()?;
    Ok(row.and_then(|(kind, host, port)| {
        Some(Proxy {
            kind: ProxyKind::parse(&kind)?,
            host,
            port: u16::try_from(port).ok()?,
        })
    }))
}

/// Saves a server's proxy, or removes it with `None`.
pub fn set(db: &Database, profile_id: &str, proxy: Option<&Proxy>) -> Result<Option<Proxy>> {
    let proxy = proxy.map(clean).transpose()?;
    crate::profiles::get(db, profile_id)?;
    let conn = db.conn();
    match &proxy {
        Some(p) => {
            conn.execute(
                "INSERT INTO profile_proxy (profile_id, kind, host, port) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(profile_id) DO UPDATE SET kind = ?2, host = ?3, port = ?4",
                params![profile_id, p.kind.as_str(), p.host, p.port as i64],
            )?;
        }
        None => {
            conn.execute("DELETE FROM profile_proxy WHERE profile_id = ?1", params![profile_id])?;
        }
    }
    Ok(proxy)
}

// ---------- the protocols (pure, tested) ----------

/// SOCKS5, no sign-in: the greeting offering only "no authentication".
pub(crate) const SOCKS_GREETING: [u8; 3] = [5, 1, 0];

/// The CONNECT request for `host:port`, by name (the proxy looks the name up, so DNS
/// that only the proxy's network knows works).
pub(crate) fn socks_request(host: &str, port: u16) -> Result<Vec<u8>> {
    if host.is_empty() || host.len() > 255 {
        return Err(Error::InvalidInput("the server's address is too long for a SOCKS proxy".into()));
    }
    let mut v = vec![5, 1, 0, 3, host.len() as u8];
    v.extend_from_slice(host.as_bytes());
    v.extend_from_slice(&port.to_be_bytes());
    Ok(v)
}

/// What a SOCKS5 reply code means, in words.
pub(crate) fn socks_reply_text(code: u8) -> &'static str {
    match code {
        1 => "the proxy failed",
        2 => "the proxy's rules don't allow this connection",
        3 => "the proxy has no route to the server's network",
        4 => "the proxy couldn't find the server's address",
        5 => "the server refused the connection",
        6 => "the connection timed out at the proxy",
        7 => "the proxy doesn't support this request",
        8 => "the proxy doesn't support this kind of address",
        _ => "the proxy refused the request",
    }
}

pub(crate) fn connect_request(host: &str, port: u16) -> Result<String> {
    if host.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(Error::InvalidInput("the server's address has characters a proxy can't take".into()));
    }
    let target = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    Ok(format!(
        "CONNECT {target} HTTP/1.1\r\nHost: {target}\r\nProxy-Connection: Keep-Alive\r\n\r\n"
    ))
}

/// The status of an HTTP proxy's answer: `Ok` for 2xx, otherwise what it said.
pub(crate) fn connect_status(head: &str) -> std::result::Result<(), String> {
    let line = head.lines().next().unwrap_or("").trim();
    let mut parts = line.splitn(3, ' ');
    let version = parts.next().unwrap_or("");
    let code = parts.next().and_then(|c| c.parse::<u16>().ok());
    match (version.starts_with("HTTP/"), code) {
        (true, Some(c)) if (200..300).contains(&c) => Ok(()),
        (true, Some(407)) => Err("the proxy wants a sign-in, which Orbital doesn't send yet".into()),
        (true, Some(c)) => Err(format!("the proxy answered {c} {}", parts.next().unwrap_or("").trim())
            .trim()
            .to_string()),
        _ => Err("what answered isn't an HTTP proxy".into()),
    }
}

// ---------- connecting ----------

fn fail(msg: impl Into<String>) -> Failure {
    (None, format!("proxy: {}", msg.into()))
}

/// Opens `host:port` through the proxy and hands back the stream, ready for SSH.
pub(crate) async fn dial_through(proxy: &Proxy, host: &str, port: u16, progress: &Progress) -> std::result::Result<TcpStream, Failure> {
    let (cause, text) = match crate::connecting::dial(&proxy.host, proxy.port, progress).await {
        Ok(mut s) => {
            let r = match proxy.kind {
                ProxyKind::Socks5 => socks5(&mut s, host, port).await,
                ProxyKind::Http => http_connect(&mut s, host, port).await,
            };
            return match r {
                Ok(()) => Ok(s),
                Err(f) => Err(f),
            };
        }
        Err(f) => f,
    };
    // The proxy itself couldn't be reached: say so, so the server isn't blamed.
    let cause = match cause {
        Some(ConnectCause::NameNotFound) => None,
        c => c,
    };
    Err((cause, format!("couldn't reach the proxy {}:{}: {text}", proxy.host, proxy.port)))
}

async fn socks5(s: &mut TcpStream, host: &str, port: u16) -> std::result::Result<(), Failure> {
    let io = |e: std::io::Error| fail(format!("the proxy hung up ({e})"));
    s.write_all(&SOCKS_GREETING).await.map_err(io)?;
    let mut hello = [0u8; 2];
    s.read_exact(&mut hello).await.map_err(io)?;
    if hello[0] != 5 {
        return Err(fail("what answered isn't a SOCKS5 proxy"));
    }
    if hello[1] != 0 {
        return Err(fail("it wants a sign-in, which Orbital doesn't send yet"));
    }
    s.write_all(&socks_request(host, port).map_err(|e| fail(e.to_string()))?)
        .await
        .map_err(io)?;
    let mut head = [0u8; 4];
    s.read_exact(&mut head).await.map_err(io)?;
    if head[0] != 5 {
        return Err(fail("what answered isn't a SOCKS5 proxy"));
    }
    if head[1] != 0 {
        return Err(fail(socks_reply_text(head[1])));
    }
    // The address the proxy bound to: read past it so the SSH banner is next.
    let rest = match head[3] {
        1 => 4,
        4 => 16,
        3 => {
            let mut n = [0u8; 1];
            s.read_exact(&mut n).await.map_err(io)?;
            n[0] as usize
        }
        _ => return Err(fail("the proxy's answer isn't one Orbital knows")),
    };
    let mut skip = vec![0u8; rest + 2];
    s.read_exact(&mut skip).await.map_err(io)?;
    Ok(())
}

async fn http_connect(s: &mut TcpStream, host: &str, port: u16) -> std::result::Result<(), Failure> {
    let io = |e: std::io::Error| fail(format!("the proxy hung up ({e})"));
    s.write_all(connect_request(host, port).map_err(|e| fail(e.to_string()))?.as_bytes())
        .await
        .map_err(io)?;
    // Read byte by byte up to the blank line: nothing of the SSH banner may be taken.
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() > 8192 {
            return Err(fail("the proxy's answer is too long"));
        }
        s.read_exact(&mut b).await.map_err(io)?;
        head.push(b[0]);
    }
    connect_status(&String::from_utf8_lossy(&head)).map_err(fail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    fn p(kind: ProxyKind, host: &str, port: u16) -> Proxy {
        Proxy {
            kind,
            host: host.into(),
            port,
        }
    }

    #[test]
    fn proxies_are_checked() {
        assert!(clean(&p(ProxyKind::Socks5, " proxy.example.com ", 1080)).is_ok());
        assert_eq!(clean(&p(ProxyKind::Http, " 203.0.113.9", 8080)).unwrap().host, "203.0.113.9");
        for bad in ["", "a b", "user@host", "host/path", "x\ny"] {
            assert!(clean(&p(ProxyKind::Http, bad, 8080)).is_err(), "{bad:?}");
        }
        assert!(clean(&p(ProxyKind::Http, "proxy.example.com", 0)).is_err());
    }

    #[test]
    fn protocol_messages() {
        let r = socks_request("srv.example.com", 22).unwrap();
        assert_eq!(&r[..5], &[5, 1, 0, 3, 15]);
        assert_eq!(&r[5..20], b"srv.example.com");
        assert_eq!(&r[20..], &[0, 22]);
        assert!(socks_request(&"a".repeat(256), 22).is_err());
        assert_eq!(
            connect_request("198.51.100.4", 2222).unwrap(),
            "CONNECT 198.51.100.4:2222 HTTP/1.1\r\nHost: 198.51.100.4:2222\r\nProxy-Connection: Keep-Alive\r\n\r\n"
        );
        assert!(connect_request("::1", 22).unwrap().starts_with("CONNECT [::1]:22 "));
        assert!(connect_request("a b", 22).is_err());
        assert!(connect_status("HTTP/1.1 200 Connection established\r\n\r\n").is_ok());
        assert!(connect_status("HTTP/1.0 407 Proxy Authentication Required\r\n\r\n")
            .unwrap_err()
            .contains("sign-in"));
        assert!(connect_status("HTTP/1.1 403 Forbidden\r\n\r\n")
            .unwrap_err()
            .contains("403 Forbidden"));
        assert!(connect_status("SSH-2.0-OpenSSH\r\n").unwrap_err().contains("isn't an HTTP proxy"));
    }

    /// A tiny proxy of each kind on loopback: the request is what we expect, and then the
    /// "server" behind it talks through, byte for byte.
    #[tokio::test]
    async fn dials_through_both_kinds() {
        for kind in [ProxyKind::Socks5, ProxyKind::Http] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let server = tokio::spawn(async move {
                let (mut c, _) = listener.accept().await.unwrap();
                let mut seen = String::new();
                if kind == ProxyKind::Socks5 {
                    let mut g = [0u8; 3];
                    c.read_exact(&mut g).await.unwrap();
                    assert_eq!(g, SOCKS_GREETING);
                    c.write_all(&[5, 0]).await.unwrap();
                    let mut h = [0u8; 5];
                    c.read_exact(&mut h).await.unwrap();
                    let mut rest = vec![0u8; h[4] as usize + 2];
                    c.read_exact(&mut rest).await.unwrap();
                    seen = String::from_utf8_lossy(&rest[..h[4] as usize]).to_string();
                    c.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 80]).await.unwrap();
                } else {
                    let mut head = Vec::new();
                    let mut b = [0u8; 1];
                    while !head.ends_with(b"\r\n\r\n") {
                        c.read_exact(&mut b).await.unwrap();
                        head.push(b[0]);
                    }
                    if String::from_utf8_lossy(&head).starts_with("CONNECT srv.example.com:22 ") {
                        seen = "srv.example.com".into();
                    }
                    c.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await.unwrap();
                }
                c.write_all(b"SSH-2.0-test\r\n").await.unwrap();
                seen
            });
            let mut s = dial_through(&p(kind, "127.0.0.1", port), "srv.example.com", 22, &Progress::default())
                .await
                .unwrap();
            let mut got = [0u8; 14];
            s.read_exact(&mut got).await.unwrap();
            assert_eq!(&got, b"SSH-2.0-test\r\n", "{kind:?}: nothing of the banner is lost");
            assert_eq!(server.await.unwrap(), "srv.example.com");
        }
    }

    #[tokio::test]
    async fn refusals_are_explained() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut c, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 3];
            c.read_exact(&mut buf).await.unwrap();
            c.write_all(&[5, 0]).await.unwrap();
            let mut req = [0u8; 64];
            let _ = c.read(&mut req).await.unwrap();
            c.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]).await.unwrap();
        });
        let (_, msg) = dial_through(
            &p(ProxyKind::Socks5, "127.0.0.1", port),
            "srv.example.com",
            22,
            &Progress::default(),
        )
        .await
        .unwrap_err();
        assert!(msg.contains("proxy") && msg.contains("refused"), "{msg}");
        // Nothing listening on the proxy's port: the proxy is blamed, not the server.
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let dead = l.local_addr().unwrap().port();
        drop(l);
        let (cause, msg) = dial_through(&p(ProxyKind::Http, "127.0.0.1", dead), "srv.example.com", 22, &Progress::default())
            .await
            .unwrap_err();
        assert_eq!(cause, Some(ConnectCause::Refused));
        assert!(msg.contains("couldn't reach the proxy"), "{msg}");
    }

    #[test]
    fn stored_and_removed() {
        let db = crate::db::Database::in_memory().unwrap();
        let prof = crate::profiles::create(
            &db,
            crate::profiles::ProfileInput {
                name: "a".into(),
                host: "203.0.113.5".into(),
                port: None,
                username: "root".into(),
                auth_method: crate::profiles::AuthMethod::Agent,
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
        assert!(get(&db, &prof.id).unwrap().is_none());
        set(&db, &prof.id, Some(&p(ProxyKind::Socks5, "proxy.example.com", 1080))).unwrap();
        assert_eq!(get(&db, &prof.id).unwrap().unwrap().port, 1080);
        set(&db, &prof.id, Some(&p(ProxyKind::Http, "proxy.example.com", 3128))).unwrap();
        assert_eq!(all(&db).unwrap().get(&prof.id).unwrap().kind, ProxyKind::Http);
        assert!(set(&db, "missing", Some(&p(ProxyKind::Http, "proxy.example.com", 3128))).is_err());
        set(&db, &prof.id, None).unwrap();
        assert!(all(&db).unwrap().is_empty());
    }
}
