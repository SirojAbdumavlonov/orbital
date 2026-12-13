//! Requests tab: what reached this server's web servers, and what it is
//! talking to now. Incoming requests come from the access logs of nginx,
//! Apache, Caddy and Traefik (files, or the logs of such containers): who asked
//! (address), for which site (domain), what (method, path, protocol), and what
//! came back (status, size, time), with the raw line as written. Connections
//! come from `ss`: who is connected to a port here, and which addresses this
//! server's programs are connected to (with a reverse-DNS name where one exists).
//! Access logs hold no headers or bodies, and HTTPS is encrypted on the wire, so
//! that is all that can be shown without capturing traffic. One fixed, read-only
//! script; parsed here. Section markers carry a random token, so a log line can't
//! pose as one.

use serde::Serialize;
use std::collections::{HashMap, HashSet};

pub const MAX_REQUESTS: usize = 5000;
pub const MAX_CONNECTIONS: usize = 600;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    /// As written in the log ("13/Dec/2026:10:09:52 +0000").
    pub time: String,
    /// Unix seconds, when the time could be read.
    pub ts: Option<i64>,
    pub ip: String,
    pub user: String,
    /// The site: from the log line, the nginx server block that owns the file, or the file's name ("" if unknown).
    pub host: String,
    pub method: String,
    pub path: String,
    pub protocol: String,
    pub status: u16,
    pub bytes: u64,
    pub referer: String,
    pub agent: String,
    /// The log file, or "container:NAME".
    pub source: String,
    pub raw: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    pub local: String,
    pub local_port: u16,
    pub remote: String,
    pub remote_port: u16,
    /// "in": someone connected to a port this server listens on; "out": this server connected out.
    pub direction: String,
    /// The program, when it can be seen ("" without root).
    pub process: String,
    /// Reverse-DNS name of the remote address, when it has one.
    pub name: String,
    /// The other end is this machine itself.
    pub loopback: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub path: String,
    pub host: String,
    pub lines: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrafficReport {
    /// Newest first.
    pub requests: Vec<Request>,
    pub connections: Vec<Connection>,
    pub sources: Vec<Source>,
    /// More lines were read than are kept.
    pub truncated: bool,
}

pub const SCRIPT: &str = r#"export LC_ALL=C
T=$(od -An -N6 -tx1 /dev/urandom 2>/dev/null | tr -d ' \n')
[ -n "$T" ] || T="x$$"
echo "@@token $T"
find /var/log/nginx /var/log/apache2 /var/log/httpd /var/log/caddy /var/log/traefik -maxdepth 2 -type f \( -name '*access*.log' -o -name 'access.log' \) -size +0 2>/dev/null | head -n 30 | while IFS= read -r f; do
  echo "@@$T file $f"
  tail -n 3000 "$f" 2>/dev/null
done
if command -v docker >/dev/null 2>&1; then
  docker ps --format '{{.Names}} {{.Image}}' 2>/dev/null | grep -iE ' [^ ]*(nginx|httpd|apache|caddy|traefik)' | head -n 10 | while read -r n i; do
    echo "@@$T container $n"
    docker logs --tail 3000 "$n" 2>&1 | grep -E '" [0-9][0-9][0-9] '
  done
fi
if command -v nginx >/dev/null 2>&1; then
  echo "@@$T nginx"
  nginx -T 2>/dev/null | grep -E '^[[:space:]]*(server[[:space:]]*\{|server_name[[:space:]]|access_log[[:space:]])'
fi
echo "@@$T listen"
ss -H -tln 2>/dev/null
echo "@@$T conns"
ss -H -tnp state established 2>/dev/null | head -n 700
echo "@@$T dns"
ss -H -tn state established 2>/dev/null | awk '{print $4}' | sed -E 's/:[0-9]+$//; s/^\[//; s/\]$//' | sort -u | head -n 40 | ( while read -r ip; do ( n=$(timeout 2 getent hosts "$ip" 2>/dev/null | awk '{print $2; exit}'); [ -n "$n" ] && echo "$ip $n" ) & done; wait )
true"#;

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// "13/Dec/2026:10:09:52 +0000" as Unix seconds.
pub fn parse_time(t: &str) -> Option<i64> {
    let (date, zone) = t.trim().split_once(' ').unwrap_or((t.trim(), "+0000"));
    let mut p = date.split(['/', ':']);
    let d: i64 = p.next()?.parse().ok()?;
    let mon = p.next()?;
    let y: i64 = p.next()?.parse().ok()?;
    let h: i64 = p.next()?.parse().ok()?;
    let mi: i64 = p.next()?.parse().ok()?;
    let s: i64 = p.next()?.parse().ok()?;
    let m = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
        .iter()
        .position(|x| x.eq_ignore_ascii_case(mon))? as i64
        + 1;
    if !(1..=31).contains(&d) || !(0..24).contains(&h) || !(0..60).contains(&mi) || !(0..62).contains(&s) || !(1970..=2200).contains(&y) {
        return None;
    }
    let z = zone.trim();
    let off = if z.len() == 5 && (z.starts_with('+') || z.starts_with('-')) {
        let hh: i64 = z[1..3].parse().ok()?;
        let mm: i64 = z[3..5].parse().ok()?;
        (hh * 3600 + mm * 60) * if z.starts_with('-') { -1 } else { 1 }
    } else {
        0
    };
    Some(days_from_civil(y, m, d) * 86400 + h * 3600 + mi * 60 + s - off)
}

fn looks_like_address(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 45
        && s.chars().all(|c| c.is_ascii_hexdigit() || c == '.' || c == ':')
        && (s.contains('.') || s.contains(':'))
}

/// A quoted field starting at `s`: its text and what follows the closing quote.
fn quoted(s: &str) -> Option<(String, &str)> {
    let s = s.trim_start();
    let rest = s.strip_prefix('"')?;
    let mut out = String::new();
    let mut esc = false;
    for (i, c) in rest.char_indices() {
        if esc {
            out.push(c);
            esc = false;
        } else if c == '\\' {
            out.push(c);
            esc = true;
        } else if c == '"' {
            return Some((out, &rest[i + 1..]));
        } else {
            out.push(c);
        }
    }
    None
}

/// One line of an nginx/Apache/Caddy "combined" access log (Apache's `vhost_combined`
/// adds "host:port" in front). `source` and `default_host` say where it came from.
pub fn parse_line(line: &str, source: &str, default_host: &str) -> Option<Request> {
    let line = line.trim_end_matches(['\r', '\n']);
    let open = line.find('[')?;
    let close = open + line[open..].find(']')?;
    let head: Vec<&str> = line[..open].split_whitespace().collect();
    let (vhost, ip, user) = match head.as_slice() {
        [ip, _ident, user] => (None, *ip, *user),
        [host, ip, _ident, user] => (Some(*host), *ip, *user),
        _ => return None,
    };
    if !looks_like_address(ip) && !ip.contains('.') && !ip.contains(':') {
        return None;
    }
    let time = line[open + 1..close].to_string();
    let (request, rest) = quoted(&line[close + 1..])?;
    let mut tail = rest.split_whitespace();
    let status: u16 = tail.next()?.parse().ok().filter(|s| (100..=599).contains(s))?;
    let bytes: u64 = tail.next().map(|b| b.parse().unwrap_or(0)).unwrap_or(0);
    // Referer and agent follow as quoted strings (absent in the "common" format).
    let after_bytes = {
        let r = rest.trim_start();
        let r = r.split_once(char::is_whitespace).map(|x| x.1).unwrap_or("").trim_start();
        r.split_once(char::is_whitespace).map(|x| x.1).unwrap_or("")
    };
    let (referer, after_ref) = quoted(after_bytes).unwrap_or_default();
    let (agent, _) = quoted(after_ref).unwrap_or_default();
    let mut parts = request.splitn(3, ' ');
    let (method, path, protocol) = match (parts.next(), parts.next(), parts.next()) {
        (Some(m), Some(p), Some(v)) if !m.is_empty() && m.chars().all(|c| c.is_ascii_uppercase()) => {
            (m.to_string(), p.to_string(), v.to_string())
        }
        _ => (String::new(), request.clone(), String::new()),
    };
    let host = vhost
        .map(|h| {
            h.rsplit_once(':')
                .filter(|(_, p)| p.chars().all(|c| c.is_ascii_digit()))
                .map(|x| x.0)
                .unwrap_or(h)
        })
        .unwrap_or(default_host)
        .to_string();
    Some(Request {
        ts: parse_time(&time),
        time,
        ip: ip.to_string(),
        user: if user == "-" { String::new() } else { user.to_string() },
        host,
        method,
        path,
        protocol,
        status,
        bytes,
        referer: if referer == "-" { String::new() } else { referer },
        agent: if agent == "-" { String::new() } else { agent },
        source: source.to_string(),
        raw: line.chars().take(2000).collect(),
    })
}

/// A site name from a log file name: "example.com.access.log", "example.com_access.log", "example.com-access.log".
pub fn host_from_file(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    let stem = name.trim_end_matches(".log");
    for suffix in [".access", "_access", "-access", ".access_log", "_access_log"] {
        if let Some(h) = stem.strip_suffix(suffix) {
            if h.contains('.') {
                return h.to_string();
            }
        }
    }
    String::new()
}

/// Log file → the site that writes to it, from the `server_name` and `access_log` lines of `nginx -T`.
/// A file shared by several sites maps to nothing.
pub fn nginx_hosts(text: &str) -> HashMap<String, String> {
    let mut found: HashMap<String, Option<String>> = HashMap::new();
    let mut names: Vec<String> = vec![];
    let mut logs: Vec<String> = vec![];
    let mut flush = |names: &mut Vec<String>, logs: &mut Vec<String>| {
        let name = names
            .iter()
            .find(|n| n.as_str() != "_" && !n.starts_with('~') && !n.starts_with('*') && n.contains('.'))
            .cloned();
        for l in logs.drain(..) {
            match (found.get(&l), &name) {
                (None, Some(n)) => {
                    found.insert(l, Some(n.clone()));
                }
                (Some(Some(old)), Some(n)) if old != n => {
                    found.insert(l, None);
                }
                (None, None) => {
                    found.insert(l, None);
                }
                _ => {}
            }
        }
        names.clear();
    };
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with("server") && line.contains('{') && line.trim_start_matches("server").trim_start().starts_with('{') {
            flush(&mut names, &mut logs);
        } else if let Some(rest) = line.strip_prefix("server_name") {
            names.extend(rest.trim_end_matches(';').split_whitespace().map(str::to_string));
        } else if let Some(rest) = line.strip_prefix("access_log") {
            if let Some(p) = rest.trim_end_matches(';').split_whitespace().next() {
                if p.starts_with('/') {
                    logs.push(p.to_string());
                }
            }
        }
    }
    flush(&mut names, &mut logs);
    found.into_iter().filter_map(|(k, v)| v.map(|v| (k, v))).collect()
}

fn split_hostport(s: &str) -> Option<(String, u16)> {
    let (h, p) = s.rsplit_once(':')?;
    let port = p.parse().ok()?;
    let h = h.trim_start_matches('[').trim_end_matches(']');
    let h = h.split('%').next().unwrap_or(h);
    let h = h.strip_prefix("::ffff:").unwrap_or(h);
    if h.is_empty() {
        None
    } else {
        Some((h.to_string(), port))
    }
}

fn is_loopback(ip: &str) -> bool {
    ip.starts_with("127.") || ip == "::1"
}

fn process_name(rest: &str) -> String {
    rest.find("((\"")
        .and_then(|i| rest[i + 3..].split('"').next())
        .unwrap_or("")
        .to_string()
}

/// The open TCP connections of `ss -tnp state established`, told apart by whether the local port is one this server listens on.
pub fn parse_connections(listen: &str, conns: &str, dns: &str) -> Vec<Connection> {
    let ports: HashSet<u16> = listen
        .lines()
        .filter_map(|l| l.split_whitespace().nth(3).and_then(split_hostport).map(|x| x.1))
        .collect();
    let names: HashMap<&str, &str> = dns.lines().filter_map(|l| l.split_once(' ')).collect();
    let mut out = vec![];
    for line in conns.lines() {
        let t: Vec<&str> = line.split_whitespace().collect();
        if t.len() < 4 {
            continue;
        }
        let (Some((local, lp)), Some((remote, rp))) = (split_hostport(t[2]), split_hostport(t[3])) else {
            continue;
        };
        let process = if t.len() > 4 {
            process_name(&t[4..].join(" "))
        } else {
            String::new()
        };
        out.push(Connection {
            direction: if ports.contains(&lp) { "in" } else { "out" }.into(),
            name: names.get(remote.as_str()).map(|s| s.to_string()).unwrap_or_default(),
            loopback: is_loopback(&remote),
            local,
            local_port: lp,
            remote,
            remote_port: rp,
            process,
        });
        if out.len() >= MAX_CONNECTIONS {
            break;
        }
    }
    out
}

pub fn parse(out: &str) -> TrafficReport {
    let mut lines = out.lines();
    let marker = match lines.next().and_then(|l| l.strip_prefix("@@token ")) {
        Some(t) if !t.trim().is_empty() => format!("@@{} ", t.trim()),
        _ => return TrafficReport::default(),
    };
    enum Sec {
        None,
        File,
        Nginx,
        Listen,
        Conns,
        Dns,
    }
    let mut sec = Sec::None;
    let mut files: Vec<(String, Vec<String>)> = vec![];
    let (mut nginx, mut listen, mut conns, mut dns) = (String::new(), String::new(), String::new(), String::new());
    for l in lines {
        if let Some(cmd) = l.strip_prefix(&marker) {
            sec = match cmd.split_once(' ') {
                Some(("file", p)) => {
                    files.push((p.to_string(), vec![]));
                    Sec::File
                }
                Some(("container", n)) => {
                    let p = format!("container:{n}");
                    files.push((p.clone(), vec![]));
                    Sec::File
                }
                None if cmd == "nginx" => Sec::Nginx,
                None if cmd == "listen" => Sec::Listen,
                None if cmd == "conns" => Sec::Conns,
                None if cmd == "dns" => Sec::Dns,
                _ => Sec::None,
            };
            continue;
        }
        match &sec {
            Sec::File => {
                if let Some((_, v)) = files.last_mut() {
                    v.push(l.to_string());
                }
            }
            Sec::Nginx => {
                nginx.push_str(l);
                nginx.push('\n');
            }
            Sec::Listen => {
                listen.push_str(l);
                listen.push('\n');
            }
            Sec::Conns => {
                conns.push_str(l);
                conns.push('\n');
            }
            Sec::Dns => {
                dns.push_str(l);
                dns.push('\n');
            }
            Sec::None => {}
        }
    }
    let map = nginx_hosts(&nginx);
    let mut requests = vec![];
    let mut sources = vec![];
    for (path, lines) in &files {
        let host = map.get(path).cloned().unwrap_or_else(|| host_from_file(path));
        let mut n = 0;
        for l in lines {
            if let Some(r) = parse_line(l, path, &host) {
                requests.push(r);
                n += 1;
            }
        }
        sources.push(Source {
            path: path.clone(),
            host,
            lines: n,
        });
    }
    requests.sort_by_key(|r| std::cmp::Reverse(r.ts));
    let truncated = requests.len() > MAX_REQUESTS;
    requests.truncate(MAX_REQUESTS);
    TrafficReport {
        requests,
        connections: parse_connections(&listen, &conns, &dns),
        sources,
        truncated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMBINED: &str =
        r#"203.0.113.9 - - [13/Dec/2026:10:09:52 +0000] "GET /boaform/admin/login.asp HTTP/1.0" 502 166 "-" "Mozilla/5.0""#;

    #[test]
    fn a_combined_line_is_read_in_full() {
        let r = parse_line(COMBINED, "/var/log/nginx/access.log", "example.com").unwrap();
        assert_eq!(
            (r.ip.as_str(), r.method.as_str(), r.path.as_str(), r.protocol.as_str()),
            ("203.0.113.9", "GET", "/boaform/admin/login.asp", "HTTP/1.0")
        );
        assert_eq!((r.status, r.bytes), (502, 166));
        assert_eq!(
            (r.referer.as_str(), r.agent.as_str(), r.host.as_str(), r.user.as_str()),
            ("", "Mozilla/5.0", "example.com", "")
        );
        assert_eq!(r.ts, Some(1_797_156_592));
        assert_eq!(r.raw, COMBINED);
    }

    #[test]
    fn vhost_prefix_ipv6_users_and_odd_requests() {
        let l = r#"shop.example.com:443 2001:db8::7 - alice [01/Jan/2027:00:00:01 +0200] "POST /cart?a=1 HTTP/2.0" 200 12 "https://shop.example.com/" "curl/8 \"x\"""#;
        let r = parse_line(l, "f", "").unwrap();
        assert_eq!(
            (r.host.as_str(), r.ip.as_str(), r.user.as_str(), r.method.as_str()),
            ("shop.example.com", "2001:db8::7", "alice", "POST")
        );
        assert_eq!(r.referer, "https://shop.example.com/");
        assert_eq!(r.agent, r#"curl/8 \"x\""#);
        assert_eq!(r.ts, Some(1_798_754_401));
        let bad = r#"198.51.100.1 - - [13/Dec/2026:10:00:00 +0000] "\x16\x03\x01" 400 150 "-" "-""#;
        let r = parse_line(bad, "f", "").unwrap();
        assert_eq!((r.method.as_str(), r.path.as_str(), r.status), ("", r#"\x16\x03\x01"#, 400));
        let common = r#"198.51.100.1 - - [13/Dec/2026:10:00:00 +0000] "HEAD / HTTP/1.1" 301 0"#;
        assert_eq!(parse_line(common, "f", "").unwrap().agent, "");
    }

    #[test]
    fn lines_that_are_not_requests_are_skipped() {
        assert!(parse_line("garbage", "f", "").is_none());
        assert!(parse_line("2026/12/13 09:55:16 [error] 1#1: *1 connect() failed", "f", "").is_none());
        assert!(parse_line(r#"1.2.3.4 - - [13/Dec/2026:10:00:00 +0000] "GET / HTTP/1.1" 999 1"#, "f", "").is_none());
    }

    #[test]
    fn times_and_file_names() {
        assert_eq!(parse_time("01/Jan/1970:00:00:00 +0000"), Some(0));
        assert_eq!(parse_time("29/Feb/2028:12:00:00 -0130"), Some(1_835_438_400 + 5400));
        assert_eq!(parse_time("32/Jan/2027:00:00:00 +0000"), None);
        assert_eq!(parse_time("x"), None);
        assert_eq!(host_from_file("/var/log/nginx/shop.example.com.access.log"), "shop.example.com");
        assert_eq!(host_from_file("/var/log/nginx/shop.example.com_access.log"), "shop.example.com");
        assert_eq!(host_from_file("/var/log/nginx/access.log"), "");
    }

    #[test]
    fn nginx_server_blocks_name_their_log_files() {
        let t = "server {\n server_name shop.example.com www.shop.example.com;\n access_log /var/log/nginx/shop.log main;\n}\nserver {\n access_log /var/log/nginx/shared.log;\n server_name a.example.com;\n}\nserver{\n server_name b.example.com;\n access_log /var/log/nginx/shared.log;\n access_log off;\n}\nserver {\n server_name _;\n access_log /var/log/nginx/other.log;\n}\n";
        let m = nginx_hosts(t);
        assert_eq!(m.get("/var/log/nginx/shop.log").map(String::as_str), Some("shop.example.com"));
        assert!(
            !m.contains_key("/var/log/nginx/shared.log"),
            "a file two sites write to belongs to neither"
        );
        assert!(!m.contains_key("/var/log/nginx/other.log"));
    }

    #[test]
    fn connections_are_told_in_from_out_with_names() {
        let listen = "LISTEN 0 511 0.0.0.0:443 0.0.0.0:*\nLISTEN 0 128 [::]:22 [::]:*\n";
        let conns = "0 0 192.0.2.10:443 203.0.113.9:51514 users:((\"nginx\",pid=7,fd=5))\n0 0 192.0.2.10:40222 198.51.100.4:443 users:((\"curl\",pid=9,fd=3))\n0 0 [::ffff:192.0.2.10]:22 [::ffff:203.0.113.5]:50000\n0 0 127.0.0.1:5432 127.0.0.1:41000\nshort\n";
        let c = parse_connections(listen, conns, "198.51.100.4 api.example.com\n");
        assert_eq!(c.len(), 4);
        assert_eq!(
            (c[0].direction.as_str(), c[0].process.as_str(), c[0].remote.as_str()),
            ("in", "nginx", "203.0.113.9")
        );
        assert_eq!(
            (c[1].direction.as_str(), c[1].name.as_str(), c[1].remote_port),
            ("out", "api.example.com", 443)
        );
        assert_eq!(
            (c[2].direction.as_str(), c[2].remote.as_str(), c[2].process.as_str()),
            ("in", "203.0.113.5", "")
        );
        assert!(c[3].loopback);
    }

    #[test]
    fn a_report_is_assembled_and_a_log_line_cannot_pose_as_a_marker() {
        let out = format!(
            "@@token abc123\n@@abc123 file /var/log/nginx/shop.example.com.access.log\n{COMBINED}\n@@abc123 file x\n@@file /etc/passwd\n@@abc123 listen\nLISTEN 0 1 0.0.0.0:80 0.0.0.0:*\n@@abc123 conns\n0 0 192.0.2.1:80 203.0.113.1:1 users:((\"nginx\",pid=1,fd=1))\n@@abc123 dns\n203.0.113.1 client.example.org\n"
        );
        let r = parse(&out);
        assert_eq!(r.requests.len(), 1);
        assert_eq!(r.requests[0].host, "shop.example.com");
        assert_eq!(r.sources.len(), 2);
        assert_eq!(r.connections.len(), 1);
        assert_eq!(r.connections[0].name, "client.example.org");
        assert!(parse("no token here\n").requests.is_empty());
    }
}
