//! DNS: what the public resolvers answer for a name.
//!
//! Checking a name needs no account: it asks public DNS-over-HTTPS
//! resolvers, the same answer a browser or Let's Encrypt would get. Orbital
//! no longer connects to DNS providers or changes records.

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::net::IpAddr;
use std::time::Duration;

/// Public resolvers asked when checking a name: (label, JSON DoH endpoint).
/// By IP address, not name: the check must not depend on this Mac's own DNS
/// (which may cache the old answer, or not resolve `dns.google` at all, as on
/// some networks). Both certificates cover these IPs, so TLS still verifies.
pub const RESOLVERS: &[(&str, &str)] = &[
    ("Cloudflare 1.1.1.1", "https://1.1.1.1/dns-query"),
    ("Google 8.8.8.8", "https://8.8.8.8/resolve"),
];

/// reqwest's message plus its causes ("… (Connect) <- operation timed out"),
/// shortened to what a person can act on.
pub fn net_error(e: &reqwest::Error) -> String {
    let mut causes = Vec::new();
    let mut src = std::error::Error::source(e);
    while let Some(s) = src {
        causes.push(s.to_string());
        src = s.source();
    }
    let last = causes.last().cloned().unwrap_or_default().to_lowercase();
    if e.is_timeout() || last.contains("timed out") {
        "no answer (timed out); the network may block this resolver".into()
    } else if e.is_connect() {
        format!("couldn't connect: {}", causes.last().cloned().unwrap_or_else(|| e.to_string()))
    } else {
        causes.last().cloned().unwrap_or_else(|| e.to_string())
    }
}

/// The record types Orbital creates and checks.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum RecordType {
    A,
    AAAA,
    CNAME,
    TXT,
    MX,
}

impl RecordType {
    pub fn as_str(self) -> &'static str {
        match self {
            RecordType::A => "A",
            RecordType::AAAA => "AAAA",
            RecordType::CNAME => "CNAME",
            RecordType::TXT => "TXT",
            RecordType::MX => "MX",
        }
    }
    /// The number DNS uses for the type.
    fn code(self) -> u64 {
        match self {
            RecordType::A => 1,
            RecordType::CNAME => 5,
            RecordType::MX => 15,
            RecordType::TXT => 16,
            RecordType::AAAA => 28,
        }
    }
}

// ---------- names and values ----------

fn valid_hostname(name: &str, wildcard: bool) -> bool {
    if name.is_empty() || name.len() > 253 {
        return false;
    }
    name.split('.').enumerate().all(|(i, label)| {
        (wildcard && i == 0 && label == "*")
            || (!label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
    })
}

/// One value in comparable form: IPs canonical, names lowercase without the
/// final dot, TXT strings unquoted and joined.
pub fn normalize(rtype: RecordType, value: &str) -> String {
    let v = value.trim();
    match rtype {
        RecordType::A | RecordType::AAAA => v.parse::<IpAddr>().map(|ip| ip.to_string()).unwrap_or_else(|_| v.into()),
        RecordType::CNAME => v.trim_end_matches('.').to_ascii_lowercase(),
        RecordType::MX => {
            let mut parts = v.split_whitespace();
            match (parts.next(), parts.next()) {
                (Some(p), Some(h)) => format!("{p} {}", h.trim_end_matches('.').to_ascii_lowercase()),
                _ => v.trim_end_matches('.').to_ascii_lowercase(),
            }
        }
        RecordType::TXT => unquote_txt(v),
    }
}

/// `"abc" "def"` → `abcdef`; an unquoted value stays as it is.
fn unquote_txt(v: &str) -> String {
    if !v.starts_with('"') {
        return v.to_string();
    }
    let mut out = String::new();
    let mut inside = false;
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => inside = !inside,
            '\\' if inside => {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            }
            c if inside => out.push(c),
            _ => {}
        }
    }
    out
}

// ---------- checking what resolvers answer ----------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ResolverAnswer {
    pub resolver: String,
    /// `NOERROR`, `NXDOMAIN` (the name doesn't exist), `SERVFAIL`, …
    pub status: String,
    pub values: Vec<String>,
    pub ok: bool,
    pub error: Option<String>,
    /// Seconds this resolver keeps serving the answer it gave (its cache
    /// time left): how long an old answer can still be seen after a change.
    pub ttl: Option<u32>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DnsCheck {
    pub name: String,
    #[serde(rename = "type")]
    pub rtype: RecordType,
    /// What the answer should contain; empty means "any answer".
    pub expected: Vec<String>,
    pub answers: Vec<ResolverAnswer>,
    /// Every resolver gave the expected answer.
    pub verified: bool,
    pub checked_at: String,
}

fn status_name(code: u64) -> String {
    match code {
        0 => "NOERROR".into(),
        1 => "FORMERR".into(),
        2 => "SERVFAIL".into(),
        3 => "NXDOMAIN".into(),
        5 => "REFUSED".into(),
        n => format!("RCODE {n}"),
    }
}

/// A JSON DoH answer → (status, values of `rtype`). CNAMEs on the way to an
/// A answer are skipped unless CNAME was asked for.
pub fn parse_doh(body: &[u8], rtype: RecordType) -> Result<(String, Vec<String>)> {
    let v: Value = serde_json::from_slice(body).map_err(|e| Error::Other(format!("unexpected DNS answer: {e}")))?;
    let status = status_name(v["Status"].as_u64().unwrap_or(2));
    let values = v["Answer"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|r| r["type"].as_u64() == Some(rtype.code()))
                .filter_map(|r| r["data"].as_str())
                .map(|d| normalize(rtype, d))
                .collect()
        })
        .unwrap_or_default();
    Ok((status, values))
}

/// The shortest TTL in a DoH answer (a CNAME chain counts too): when the
/// resolver will next ask the domain's own servers.
pub fn doh_ttl(body: &[u8]) -> Option<u32> {
    let v: Value = serde_json::from_slice(body).ok()?;
    v["Answer"]
        .as_array()?
        .iter()
        .filter_map(|r| r["TTL"].as_u64())
        .min()
        .map(|t| t.min(u32::MAX as u64) as u32)
}

/// `all`: every expected value must be answered (checking a record).
/// Otherwise any one is enough (checking a name points at a server with several addresses).
pub fn matches(rtype: RecordType, expected: &[String], values: &[String], all: bool) -> bool {
    if expected.is_empty() {
        return !values.is_empty();
    }
    let want: Vec<String> = expected.iter().map(|e| normalize(rtype, e)).collect();
    if all {
        want.iter().all(|w| values.contains(w))
    } else {
        want.iter().any(|w| values.contains(w))
    }
}

pub fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(12))
        .user_agent(concat!("Orbital/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| Error::Other(e.to_string()))
}

/// Ask each resolver for `name` and compare with `expected`.
pub async fn check(
    http: &reqwest::Client,
    resolvers: &[(String, String)],
    name: &str,
    rtype: RecordType,
    expected: &[String],
    all: bool,
) -> Result<DnsCheck> {
    let name = name.trim().trim_end_matches('.').to_ascii_lowercase();
    if !valid_hostname(&name, false) {
        return Err(Error::InvalidInput(format!("{name:?} isn't a valid DNS name")));
    }
    let asks = resolvers.iter().map(|(label, url)| {
        let req = http
            .get(url)
            .query(&[("name", name.as_str()), ("type", rtype.as_str())])
            .header("accept", "application/dns-json");
        async move {
            let r = async {
                let resp = req.send().await.map_err(|e| Error::Other(net_error(&e)))?;
                if !resp.status().is_success() {
                    return Err(Error::Other(format!("HTTP {}", resp.status())));
                }
                let body = resp.bytes().await.map_err(|e| Error::Other(net_error(&e)))?;
                parse_doh(&body, rtype).map(|(st, vals)| (st, vals, doh_ttl(&body)))
            }
            .await;
            match r {
                Ok((status, values, ttl)) => ResolverAnswer {
                    resolver: label.clone(),
                    ok: status == "NOERROR" && matches(rtype, expected, &values, all),
                    status,
                    values,
                    error: None,
                    ttl,
                },
                Err(e) => ResolverAnswer {
                    resolver: label.clone(),
                    status: "ERROR".into(),
                    values: vec![],
                    ok: false,
                    error: Some(e.to_string()),
                    ttl: None,
                },
            }
        }
    });
    // All resolvers at once; results keep the resolvers' order.
    let answers = futures_util::future::join_all(asks).await;
    Ok(DnsCheck {
        verified: !answers.is_empty() && answers.iter().all(|a| a.ok),
        name,
        rtype,
        expected: expected.iter().map(|e| normalize(rtype, e)).collect(),
        answers,
        checked_at: chrono::Utc::now().to_rfc3339(),
    })
}

/// Addresses that can be reached from the internet (no private, loopback,
/// link-local or shared carrier ranges).
pub fn is_public(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let o = v.octets();
            !(v.is_private()
                || v.is_loopback()
                || v.is_link_local()
                || v.is_unspecified()
                || v.is_broadcast()
                || v.is_multicast()
                || (o[0] == 100 && (64..128).contains(&o[1])))
        }
        IpAddr::V6(v) => {
            let s = v.segments();
            !(v.is_loopback() || v.is_unspecified() || v.is_multicast() || (s[0] & 0xfe00) == 0xfc00 || (s[0] & 0xffc0) == 0xfe80)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_how_long_resolvers_keep_an_answer() {
        let body = br#"{"Status":0,"Answer":[{"name":"www.example.com.","type":5,"TTL":3412,"data":"example.com."},{"name":"example.com.","type":1,"TTL":288,"data":"203.0.113.10"}]}"#;
        assert_eq!(doh_ttl(body), Some(288));
        assert_eq!(doh_ttl(br#"{"Status":3}"#), None);
    }

    #[test]
    fn normalizes_answers() {
        assert_eq!(normalize(RecordType::CNAME, "Host.Example.NET."), "host.example.net");
        assert_eq!(normalize(RecordType::MX, "10 Mail.example.com."), "10 mail.example.com");
        assert_eq!(normalize(RecordType::TXT, "\"v=spf1 \" \"-all\""), "v=spf1 -all");
        assert_eq!(normalize(RecordType::TXT, "\"say \\\"hi\\\"\""), "say \"hi\"");
        assert_eq!(normalize(RecordType::AAAA, "2001:0db8::0001"), "2001:db8::1");
    }

    #[test]
    fn parses_doh_answers() {
        let body = br#"{"Status":0,"Answer":[
            {"name":"www.example.com.","type":5,"TTL":300,"data":"example.com."},
            {"name":"example.com.","type":1,"TTL":300,"data":"203.0.113.10"},
            {"name":"example.com.","type":1,"TTL":300,"data":"203.0.113.11"}]}"#;
        let (status, v) = parse_doh(body, RecordType::A).unwrap();
        assert_eq!(status, "NOERROR");
        assert_eq!(v, vec!["203.0.113.10", "203.0.113.11"]);
        let (_, c) = parse_doh(body, RecordType::CNAME).unwrap();
        assert_eq!(c, vec!["example.com"]);
        let (status, v) = parse_doh(br#"{"Status":3}"#, RecordType::A).unwrap();
        assert_eq!((status.as_str(), v.len()), ("NXDOMAIN", 0));
        assert!(parse_doh(b"<html>", RecordType::A).is_err());
    }

    #[test]
    fn matching() {
        let got = vec!["203.0.113.10".to_string(), "203.0.113.11".to_string()];
        assert!(matches(RecordType::A, &["203.0.113.10".into()], &got, true));
        assert!(!matches(RecordType::A, &["203.0.113.10".into(), "198.51.100.1".into()], &got, true));
        assert!(matches(RecordType::A, &["198.51.100.1".into(), "203.0.113.11".into()], &got, false));
        assert!(matches(RecordType::A, &[], &got, true));
        assert!(!matches(RecordType::A, &[], &[], true));
    }

    #[test]
    fn public_addresses() {
        for ip in [
            "10.0.0.1",
            "192.168.1.5",
            "172.16.0.1",
            "127.0.0.1",
            "100.64.0.1",
            "169.254.1.1",
            "fd00::1",
            "fe80::1",
            "::1",
        ] {
            assert!(!is_public(&ip.parse().unwrap()), "{ip}");
        }
        for ip in ["203.0.113.10", "8.8.8.8", "2a01:4f8::1"] {
            assert!(is_public(&ip.parse().unwrap()), "{ip}");
        }
    }

    #[tokio::test]
    #[ignore]
    async fn real_resolvers() {
        let http = http_client().unwrap();
        for (label, url) in RESOLVERS {
            let r = http
                .get(*url)
                .query(&[("name", "example.com"), ("type", "A")])
                .header("accept", "application/dns-json")
                .send()
                .await;
            match r {
                Ok(resp) => println!(
                    "{label}: HTTP {} {:?}",
                    resp.status(),
                    resp.bytes()
                        .await
                        .map(|b| String::from_utf8_lossy(&b).chars().take(120).collect::<String>())
                ),
                Err(e) => {
                    let mut msg = e.to_string();
                    let mut src = std::error::Error::source(&e);
                    while let Some(s) = src {
                        msg.push_str(&format!(" <- {s}"));
                        src = s.source();
                    }
                    println!("{label}: ERROR {msg}");
                }
            }
        }
        let resolvers: Vec<(String, String)> = RESOLVERS.iter().map(|(l, u)| (l.to_string(), u.to_string())).collect();
        for name in ["example.com", "example.org"] {
            let c = check(&http, &resolvers, name, RecordType::A, &[], true).await.unwrap();
            println!(
                "check {name}: verified={} {:?}",
                c.verified,
                c.answers.iter().map(|a| (&a.status, &a.values, &a.error)).collect::<Vec<_>>()
            );
        }
    }
}
