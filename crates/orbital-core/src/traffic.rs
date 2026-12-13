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
    /// Milliseconds nginx took (only in Orbital's own request log).
    pub duration_ms: Option<u64>,
    /// The backend nginx passed the request to ("127.0.0.1:4280"), and what it answered (only in Orbital's own log).
    pub upstream: String,
    pub upstream_status: String,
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
    /// nginx is installed here.
    pub nginx: bool,
    /// Orbital's own nginx log (with the site name, time and backend) is switched on.
    pub site_logging: bool,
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
echo "@@$T site"
command -v nginx >/dev/null 2>&1 && echo nginx
[ -f /etc/nginx/conf.d/orbital-requests.conf ] && echo on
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
    let (agent, after_agent) = quoted(after_ref).unwrap_or_default();
    let (duration_ms, upstream, upstream_status) = extras(after_agent);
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
        duration_ms,
        upstream,
        upstream_status,
        source: source.to_string(),
        raw: line.chars().take(2000).collect(),
    })
}

/// `rt=0.004 ua="127.0.0.1:4280" us="502"` at the end of a line of Orbital's own nginx log.
fn extras(rest: &str) -> (Option<u64>, String, String) {
    let duration = rest
        .split_whitespace()
        .find_map(|t| t.strip_prefix("rt="))
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v >= 0.0 && *v < 1e7)
        .map(|v| (v * 1000.0).round() as u64);
    let field = |key: &str| -> String {
        let Some(i) = rest.find(key) else { return String::new() };
        let v = rest[i + key.len()..].split('"').next().unwrap_or("").trim();
        if v == "-" {
            String::new()
        } else {
            v.chars().take(120).collect()
        }
    };
    (duration, field("ua=\""), field("us=\""))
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
        Site,
        Listen,
        Conns,
        Dns,
    }
    let mut sec = Sec::None;
    let mut files: Vec<(String, Vec<String>)> = vec![];
    let (mut nginx, mut listen, mut conns, mut dns, mut site) = (String::new(), String::new(), String::new(), String::new(), String::new());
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
                None if cmd == "site" => Sec::Site,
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
            Sec::Site => site.push_str(l.trim()),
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
    // Orbital's own log repeats what the server's usual log holds, with the site name added: keep that copy.
    let own: HashSet<(Option<i64>, String, String, String, u16, u64)> = requests
        .iter()
        .filter(|r| r.source.ends_with(SITE_LOG_NAME))
        .map(|r| (r.ts, r.ip.clone(), r.method.clone(), r.path.clone(), r.status, r.bytes))
        .collect();
    if !own.is_empty() {
        requests.retain(|r| {
            r.source.ends_with(SITE_LOG_NAME) || !own.contains(&(r.ts, r.ip.clone(), r.method.clone(), r.path.clone(), r.status, r.bytes))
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
        nginx: site.contains("nginx"),
        site_logging: site.ends_with("on"),
    }
}

pub const SITE_LOG_NAME: &str = "orbital-requests.log";
const MARK: &str = "# Written by Orbital (Requests tab).";

/// nginx writes one more access log with the site name (`$host`), the time taken and
/// the backend's answer. It sits in its own conf.d file; sites with an `access_log` of
/// their own keep writing only there (their file name or server block already says which site).
pub fn site_log_conf() -> String {
    format!(
        "{MARK}\n# Delete this file (or use Requests > Turn off) to stop it.\nlog_format orbital_requests '$host $remote_addr - $remote_user [$time_local] \"$request\" $status $body_bytes_sent \"$http_referer\" \"$http_user_agent\" rt=$request_time ua=\"$upstream_addr\" us=\"$upstream_status\"';\naccess_log /var/log/nginx/{SITE_LOG_NAME} orbital_requests;\n"
    )
}

/// Switches the log on: only into our own file, `nginx -t` before and after, our file removed again if nginx refuses it.
pub fn enable_site_log_script() -> String {
    format!(
        r#"export LC_ALL=C
F=/etc/nginx/conf.d/orbital-requests.conf
command -v nginx >/dev/null 2>&1 || {{ echo "nginx isn't installed here" >&2; exit 3; }}
nginx -T 2>/dev/null | grep -Eq 'include[[:space:]]+/etc/nginx/conf\.d/\*\.conf' || {{ echo "nginx doesn't read /etc/nginx/conf.d here, so Orbital can't add its log file" >&2; exit 4; }}
if [ -e "$F" ] && ! head -n 1 "$F" | grep -q 'Written by Orbital'; then echo "$F exists and isn't Orbital's" >&2; exit 5; fi
nginx -t >/dev/null 2>&1 || {{ echo "nginx's configuration already has errors: fix them first" >&2; exit 6; }}
cat > "$F" <<'ORBITAL_EOF'
{conf}ORBITAL_EOF
if ! nginx -t >/dev/null 2>&1; then rm -f "$F"; echo "nginx refused the new log file; nothing was changed" >&2; exit 7; fi
(nginx -s reload 2>/dev/null || systemctl reload nginx 2>/dev/null) || {{ rm -f "$F"; nginx -s reload 2>/dev/null; echo "nginx couldn't reload; the log file was removed" >&2; exit 8; }}
echo done"#,
        conf = site_log_conf()
    )
}

pub const DISABLE_SITE_LOG_SCRIPT: &str = r#"export LC_ALL=C
F=/etc/nginx/conf.d/orbital-requests.conf
[ -e "$F" ] || { echo done; exit 0; }
if ! head -n 1 "$F" | grep -q 'Written by Orbital'; then echo "$F isn't Orbital's: not removed" >&2; exit 5; fi
rm -f "$F"
nginx -t >/dev/null 2>&1 || { echo "nginx's configuration has errors (not caused by this)" >&2; exit 6; }
(nginx -s reload 2>/dev/null || systemctl reload nginx 2>/dev/null)
echo done"#;

// ---------- watching names (tcpdump) ----------

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeenName {
    /// The domain: the TLS server name (SNI) or the HTTP `Host` header.
    pub name: String,
    /// "tls" (HTTPS handshake) or "http".
    pub kind: String,
    /// "in": asked of a port on this server; "out": this server asked someone else.
    pub direction: String,
    pub count: u32,
    /// A few of the addresses it was sent to (outgoing) or came from (incoming).
    pub addresses: Vec<String>,
    /// For plain HTTP: the first request line seen ("GET /path").
    pub sample: String,
    pub last: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureReport {
    pub names: Vec<SeenName>,
    /// HTTPS handshakes and HTTP requests counted.
    pub packets: u32,
    pub seconds: u32,
    /// What tcpdump said when it couldn't run ("" if it ran).
    pub problem: String,
}

pub const MIN_CAPTURE: u32 = 5;
pub const MAX_CAPTURE: u32 = 120;

/// Records only the first packet of HTTPS connections (the TLS ClientHello holds the site's name) and
/// plain HTTP requests on ports 443 and 80 (IPv4), for `secs` seconds, and prints the capture as hex.
pub fn capture_script(secs: u32) -> String {
    let secs = secs.clamp(MIN_CAPTURE, MAX_CAPTURE);
    format!(
        r#"export LC_ALL=C
command -v tcpdump >/dev/null 2>&1 || {{ echo "tcpdump isn't installed on this server (for example: sudo apt install tcpdump)" >&2; exit 3; }}
E=$(mktemp 2>/dev/null || echo /tmp/orbital-tcpdump.$$)
echo "@@local"
ip -o addr show 2>/dev/null | awk '{{print $4}}' | sed 's#/.*##'
echo "@@pcap"
timeout {secs} tcpdump -i any -nn -s 700 -c 6000 -U -w - 'ip and tcp and (dst port 443 or dst port 80) and ((tcp[((tcp[12:1] & 0xf0) >> 2):1] = 0x16 and tcp[((tcp[12:1] & 0xf0) >> 2)+5:1] = 0x01) or tcp[((tcp[12:1] & 0xf0) >> 2):4] = 0x47455420 or tcp[((tcp[12:1] & 0xf0) >> 2):4] = 0x504f5354 or tcp[((tcp[12:1] & 0xf0) >> 2):4] = 0x48454144)' 2>"$E" | od -An -v -tx1 | tr -d ' 
'
echo
echo "@@err"
head -n 3 "$E" 2>/dev/null
rm -f "$E"
true"#
    )
}

fn hex_bytes(h: &str) -> Vec<u8> {
    let b = h.as_bytes();
    let val = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    b.windows(2).step_by(2).filter_map(|p| Some(val(p[0])? << 4 | val(p[1])?)).collect()
}

fn be16(p: &[u8], i: usize) -> Option<usize> {
    Some((*p.get(i)? as usize) << 8 | *p.get(i + 1)? as usize)
}

fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 253 && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_') && n.contains('.')
}

/// The server name in a TLS ClientHello (the start of a TCP payload), if there is one.
pub fn tls_server_name(p: &[u8]) -> Option<String> {
    if *p.first()? != 0x16 || *p.get(5)? != 1 {
        return None;
    }
    let mut i = 5 + 4 + 2 + 32;
    i += 1 + *p.get(i)? as usize; // session id
    i += 2 + be16(p, i)?; // cipher suites
    i += 1 + *p.get(i)? as usize; // compression
    let end = (i + 2 + be16(p, i)?).min(p.len());
    i += 2;
    while i + 4 <= end {
        let ty = be16(p, i)?;
        let len = be16(p, i + 2)?;
        if ty == 0 {
            // server_name_list: list length (2), name type (1), name length (2), name
            let nl = be16(p, i + 7)?;
            let name = p.get(i + 9..i + 9 + nl)?;
            let name = std::str::from_utf8(name).ok()?.to_ascii_lowercase();
            return valid_name(&name).then_some(name);
        }
        i += 4 + len;
    }
    None
}

/// `Host` and the request line of a plain HTTP request.
pub fn http_host(p: &[u8]) -> Option<(String, String)> {
    let text = String::from_utf8_lossy(p.get(..p.len().min(700))?);
    let first = text.lines().next()?.trim().to_string();
    let host = text
        .lines()
        .find_map(|l| l.strip_prefix("Host:").or_else(|| l.strip_prefix("host:")))?
        .trim()
        .to_ascii_lowercase();
    let host = host
        .rsplit_once(':')
        .filter(|(_, p)| p.chars().all(|c| c.is_ascii_digit()))
        .map(|x| x.0.to_string())
        .unwrap_or(host);
    valid_name(&host).then_some((host, first.chars().take(120).collect()))
}

/// Reads a classic pcap file (as tcpdump -w writes it) and counts the names in it.
pub fn parse_pcap(data: &[u8], local: &HashSet<String>) -> (Vec<SeenName>, u32) {
    if data.len() < 24 {
        return (vec![], 0);
    }
    let (big, ok) = match data[..4] {
        [0xa1, 0xb2, 0xc3, 0xd4] | [0xa1, 0xb2, 0x3c, 0x4d] => (true, true),
        [0xd4, 0xc3, 0xb2, 0xa1] | [0x4d, 0x3c, 0xb2, 0xa1] => (false, true),
        _ => (false, false),
    };
    if !ok {
        return (vec![], 0);
    }
    let u32at = |i: usize| -> Option<u32> {
        let b: [u8; 4] = data.get(i..i + 4)?.try_into().ok()?;
        Some(if big { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) })
    };
    let link = u32at(20).unwrap_or(0);
    let l2 = match link {
        1 => 14,
        113 => 16,
        276 => 20,
        101 | 12 | 228 => 0,
        _ => return (vec![], 0),
    };
    let mut seen: HashMap<(String, String, String), SeenName> = HashMap::new();
    let mut total = 0u32;
    let mut pos = 24;
    while let (Some(ts), Some(incl)) = (u32at(pos), u32at(pos + 8)) {
        let start = pos + 16;
        let Some(pkt) = data.get(start..start.saturating_add(incl as usize)) else {
            break;
        };
        pos = start + incl as usize;
        let Some(ip) = pkt.get(l2..) else { continue };
        if ip.first().map(|b| b >> 4) != Some(4) {
            continue;
        }
        let ihl = (ip[0] & 0x0f) as usize * 4;
        if ip.len() < ihl + 20 || ip[9] != 6 || ihl < 20 {
            continue;
        }
        let addr = |o: usize| format!("{}.{}.{}.{}", ip[o], ip[o + 1], ip[o + 2], ip[o + 3]);
        let (src, dst) = (addr(12), addr(16));
        let tcp = &ip[ihl..];
        let off = (tcp[12] >> 4) as usize * 4;
        let Some(payload) = tcp.get(off..) else { continue };
        if payload.is_empty() {
            continue;
        }
        let dport = be16(tcp, 2).unwrap_or(0);
        let (name, kind, sample) = if dport == 443 {
            match tls_server_name(payload) {
                Some(n) => (n, "tls", String::new()),
                None => continue,
            }
        } else {
            match http_host(payload) {
                Some((h, line)) => (h, "http", line),
                None => continue,
            }
        };
        let incoming = local.contains(&dst);
        let direction = if incoming { "in" } else { "out" };
        let other = if incoming { src } else { dst };
        total += 1;
        let e = seen
            .entry((name.clone(), kind.to_string(), direction.to_string()))
            .or_insert_with(|| SeenName {
                name,
                kind: kind.to_string(),
                direction: direction.to_string(),
                count: 0,
                addresses: vec![],
                sample,
                last: None,
            });
        e.count += 1;
        if e.addresses.len() < 3 && !e.addresses.contains(&other) {
            e.addresses.push(other);
        }
        e.last = Some(ts as i64).max(e.last);
    }
    let mut names: Vec<SeenName> = seen.into_values().collect();
    names.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then(a.name.cmp(&b.name))
            .then(a.kind.cmp(&b.kind))
            .then(a.direction.cmp(&b.direction))
    });
    (names, total)
}

pub fn parse_capture(out: &str, seconds: u32) -> CaptureReport {
    let (mut local, mut hex, mut err) = (HashSet::new(), String::new(), String::new());
    let mut sec = 0;
    for l in out.lines() {
        match l.trim() {
            "@@local" => sec = 1,
            "@@pcap" => sec = 2,
            "@@err" => sec = 3,
            t => match sec {
                1 => {
                    local.insert(t.to_string());
                }
                2 => hex.push_str(t),
                3 => {
                    err.push_str(t);
                    err.push('\n');
                }
                _ => {}
            },
        }
    }
    let (names, packets) = parse_pcap(&hex_bytes(&hex), &local);
    let problem = if packets == 0 && (err.contains("ermission") || err.contains("not permitted") || err.contains("No such device")) {
        err.trim().to_string()
    } else {
        String::new()
    };
    CaptureReport {
        names,
        packets,
        seconds,
        problem,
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

    /// A TLS ClientHello carrying `name` as its server name.
    fn client_hello(name: &str) -> Vec<u8> {
        let mut ext = vec![];
        let n = name.as_bytes();
        let list_len = (n.len() + 3) as u16;
        ext.extend([0, 0]); // type: server_name
        ext.extend((list_len + 2).to_be_bytes());
        ext.extend(list_len.to_be_bytes());
        ext.push(0);
        ext.extend((n.len() as u16).to_be_bytes());
        ext.extend(n);
        let mut body = vec![3, 3];
        body.extend([7u8; 32]);
        body.push(0); // session id
        body.extend([0, 2, 0x13, 0x01]); // one cipher suite
        body.extend([1, 0]); // compression
        body.extend((ext.len() as u16).to_be_bytes());
        body.extend(ext);
        let mut hs = vec![1, 0, (body.len() >> 8) as u8, body.len() as u8];
        hs.extend(body);
        let mut rec = vec![0x16, 3, 1, (hs.len() >> 8) as u8, hs.len() as u8];
        rec.extend(hs);
        rec
    }

    /// A pcap file (Linux "cooked" link type) with one IPv4 TCP packet per payload.
    fn pcap(packets: &[(&str, &str, u16, Vec<u8>)]) -> Vec<u8> {
        let mut f = vec![0xd4, 0xc3, 0xb2, 0xa1, 2, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0, 0];
        f.extend(113u32.to_le_bytes());
        for (i, (src, dst, port, payload)) in packets.iter().enumerate() {
            let ip = |a: &str| a.split('.').map(|x| x.parse::<u8>().unwrap()).collect::<Vec<_>>();
            let mut pkt = vec![0u8; 16]; // cooked header
            pkt.extend([0x45, 0, 0, 0, 0, 0, 0, 0, 64, 6, 0, 0]);
            pkt.extend(ip(src));
            pkt.extend(ip(dst));
            pkt.extend([0xc0, 0x01]);
            pkt.extend(port.to_be_bytes());
            pkt.extend([0u8; 8]);
            pkt.extend([0x50, 0x18, 0, 0, 0, 0, 0, 0]);
            pkt.extend(payload);
            f.extend((1_800_000_000u32 + i as u32).to_le_bytes());
            f.extend(0u32.to_le_bytes());
            f.extend((pkt.len() as u32).to_le_bytes());
            f.extend((pkt.len() as u32).to_le_bytes());
            f.extend(pkt);
        }
        f
    }

    #[test]
    fn server_names_are_read_from_tls_and_http() {
        assert_eq!(
            tls_server_name(&client_hello("Shop.Example.com")).as_deref(),
            Some("shop.example.com")
        );
        assert_eq!(tls_server_name(&client_hello("nodots")), None, "not a domain");
        let hello = client_hello("a.example.com");
        for cut in 0..hello.len() {
            let _ = tls_server_name(&hello[..cut]); // cut anywhere: no panic
        }
        let (h, line) = http_host(b"GET /x?y=1 HTTP/1.1\r\nHost: Api.Example.com:8080\r\nAccept: */*\r\n\r\n").unwrap();
        assert_eq!((h.as_str(), line.as_str()), ("api.example.com", "GET /x?y=1 HTTP/1.1"));
        assert!(http_host(b"GET / HTTP/1.1\r\n\r\n").is_none());
    }

    #[test]
    fn a_capture_is_counted_by_name_and_direction() {
        let file = pcap(&[
            ("192.0.2.10", "198.51.100.4", 443, client_hello("api.example.net")),
            ("192.0.2.10", "198.51.100.4", 443, client_hello("api.example.net")),
            ("203.0.113.8", "192.0.2.10", 443, client_hello("shop.example.com")),
            (
                "203.0.113.9",
                "192.0.2.10",
                80,
                b"GET /cart HTTP/1.1\r\nHost: shop.example.com\r\n\r\n".to_vec(),
            ),
            ("203.0.113.9", "192.0.2.10", 443, b"not tls".to_vec()),
        ]);
        let hex: String = file.iter().map(|b| format!("{b:02x}")).collect();
        let out = format!("@@local\n192.0.2.10\n127.0.0.1\n@@pcap\n{hex}\n@@err\n");
        let r = parse_capture(&out, 30);
        assert_eq!(r.packets, 4);
        assert_eq!(r.seconds, 30);
        let get = |n: &str, d: &str| r.names.iter().find(|x| x.name == n && x.direction == d && x.kind == "tls").unwrap();
        assert_eq!(get("api.example.net", "out").count, 2);
        assert_eq!(get("api.example.net", "out").addresses, ["198.51.100.4"]);
        assert_eq!(get("shop.example.com", "in").kind, "tls");
        assert_eq!(get("shop.example.com", "in").addresses, ["203.0.113.8"]);
        assert_eq!(r.names.iter().find(|x| x.kind == "http").unwrap().sample, "GET /cart HTTP/1.1");
        assert!(parse_capture(
            "@@pcap\n\n@@err\ntcpdump: any: You don't have permission to capture on that device\n",
            5
        )
        .problem
        .contains("permission"));
        assert!(parse_pcap(&[1, 2, 3], &HashSet::new()).0.is_empty());
    }

    #[test]
    fn orbital_own_log_adds_site_time_and_backend_and_hides_the_duplicate() {
        let own = r#"shop.example.com 203.0.113.9 - - [13/Dec/2026:10:09:52 +0000] "GET /a HTTP/1.1" 502 166 "-" "Mozilla/5.0" rt=0.004 ua="127.0.0.1:4280" us="502""#;
        let plain = r#"203.0.113.9 - - [13/Dec/2026:10:09:52 +0000] "GET /a HTTP/1.1" 502 166 "-" "Mozilla/5.0""#;
        let other = r#"203.0.113.7 - - [13/Dec/2026:10:09:53 +0000] "GET /b HTTP/1.1" 200 1 "-" "x""#;
        let r = parse_line(own, "f", "").unwrap();
        assert_eq!(
            (r.host.as_str(), r.upstream.as_str(), r.upstream_status.as_str(), r.duration_ms),
            ("shop.example.com", "127.0.0.1:4280", "502", Some(4))
        );
        let out = format!("@@token t\n@@t file /var/log/nginx/access.log\n{plain}\n{other}\n@@t file /var/log/nginx/{SITE_LOG_NAME}\n{own}\n@@t site\nnginx\non\n");
        let rep = parse(&out);
        assert_eq!(rep.requests.len(), 2, "the plain copy of the same request is dropped");
        assert!(rep.requests.iter().any(|q| q.path == "/a" && q.host == "shop.example.com"));
        assert!(rep.nginx && rep.site_logging);
        assert!(!parse("@@token t\n@@t site\nnginx\n").site_logging);
    }

    #[test]
    fn the_nginx_log_file_and_scripts_are_ours_only() {
        let conf = site_log_conf();
        assert!(conf.starts_with("# Written by Orbital"));
        assert!(
            conf.contains("log_format orbital_requests")
                && conf.contains("access_log /var/log/nginx/orbital-requests.log orbital_requests;")
        );
        let on = enable_site_log_script();
        assert!(on.contains("nginx -t") && on.contains("rm -f \"$F\"") && on.contains(&conf));
        assert!(
            !on.contains("nginx.conf") && !on.contains("sites-enabled"),
            "stock files are never touched"
        );
        assert!(DISABLE_SITE_LOG_SCRIPT.contains("Written by Orbital"));
        assert!(capture_script(1).contains("timeout 5 ") && capture_script(9999).contains("timeout 120 "));
    }

    #[test]
    fn the_scripts_are_valid_sh() {
        for (name, script) in [
            ("read", SCRIPT.to_string()),
            ("enable", enable_site_log_script()),
            ("disable", DISABLE_SITE_LOG_SCRIPT.to_string()),
            ("capture", capture_script(30)),
        ] {
            let mut c = std::process::Command::new("sh")
                .arg("-n")
                .stdin(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            use std::io::Write;
            c.stdin.take().unwrap().write_all(script.as_bytes()).unwrap();
            let o = c.wait_with_output().unwrap();
            assert!(o.status.success(), "{name}: {}", String::from_utf8_lossy(&o.stderr));
        }
    }
}
