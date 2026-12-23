//! "Why is it down?": facts about one website, gathered from this computer and from the
//! server it should be on, and a pure `judge` that turns them into one answer.

use crate::nginx;
use crate::shell::quote;
use serde::Serialize;

/// The read-only script run on the server. `host` must have passed `netcheck::validate_host`.
/// nginx's own dump comes last, so nothing in it can pose as another section.
pub fn script(host: &str) -> String {
    let https = quote(&format!("{host}:443:127.0.0.1"));
    let http = quote(&format!("{host}:80:127.0.0.1"));
    let secure = quote(&format!("https://{host}/"));
    let plain = quote(&format!("http://{host}/"));
    format!(
        r#"echo '@@disk'
df -P / 2>/dev/null | awk 'NR==2 {{gsub(/%/, "", $5); print $5}}'
echo '@@ports'
ss -tlnH 2>/dev/null | awk '{{p=$4; sub(/.*:/, "", p); print p}}'
echo '@@ufw'
command -v ufw >/dev/null 2>&1 && ufw status verbose 2>/dev/null
if command -v firewall-cmd >/dev/null 2>&1 && firewall-cmd --state >/dev/null 2>&1; then
  echo 'Status: active'
  for p in $(firewall-cmd --list-ports; for x in $(firewall-cmd --list-services); do firewall-cmd --info-service="$x" | sed -n 's/^  ports: //p'; done); do echo "$(echo "$p" | tr - :) ALLOW IN Anywhere"; done
fi
echo '@@nginx'
if command -v nginx >/dev/null 2>&1; then
  if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ]; then systemctl is-active nginx 2>/dev/null
  elif pgrep -x nginx >/dev/null 2>&1; then echo active; else echo inactive; fi
fi
echo '@@containers'
if command -v docker >/dev/null 2>&1; then
  for c in $(docker ps -aq 2>/dev/null); do
    docker inspect -f '{{{{.Name}}}}|{{{{.State.Status}}}}|{{{{.State.OOMKilled}}}}|{{{{.State.ExitCode}}}}|{{{{.State.FinishedAt}}}}|{{{{range $p, $b := .HostConfig.PortBindings}}}}{{{{range $b}}}}{{{{.HostPort}}}} {{{{end}}}}{{{{end}}}}' "$c" 2>/dev/null
  done
fi
echo '@@local'
if command -v curl >/dev/null 2>&1; then
  printf 'https '; curl -sk -o /dev/null -w '%{{http_code}}' --max-time 8 --resolve {https} {secure} 2>/dev/null; echo
  printf 'http '; curl -s -o /dev/null -w '%{{http_code}}' --max-time 8 --resolve {http} {plain} 2>/dev/null; echo
fi
echo '@@dump'
command -v nginx >/dev/null 2>&1 && nginx -T 2>&1
exit 0
"#
    )
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Container {
    pub name: String,
    pub status: String,
    pub oom: bool,
    pub exit: i64,
    pub finished: String,
    pub ports: Vec<u16>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Facts {
    pub disk_pct: Option<u8>,
    pub listening: Vec<u16>,
    /// `None`: no ufw, or it couldn't be read. `Some(None)`: off.
    pub firewall: Option<Option<Vec<String>>>,
    /// `None`: nginx isn't installed on the server itself.
    pub nginx: Option<String>,
    pub containers: Vec<Container>,
    pub local_https: Option<u16>,
    pub local_http: Option<u16>,
    pub config: Option<nginx::NginxConfig>,
}

pub fn parse(out: &str) -> Facts {
    let mut f = Facts::default();
    let (head, dump) = out.split_once("@@dump\n").unwrap_or((out, ""));
    let mut at = "";
    let mut ufw = String::new();
    for line in head.lines() {
        if let Some(s) = line.strip_prefix("@@") {
            at = s;
            continue;
        }
        let t = line.trim();
        match at {
            "disk" => f.disk_pct = t.parse().ok().or(f.disk_pct),
            "ports" => f.listening.extend(t.parse::<u16>().ok()),
            "ufw" => {
                ufw.push_str(t);
                ufw.push('\n');
            }
            "nginx" if !t.is_empty() => f.nginx = Some(t.to_string()),
            "containers" => {
                let p: Vec<&str> = t.split('|').collect();
                if let [name, status, oom, exit, finished, ports] = p[..] {
                    f.containers.push(Container {
                        name: name.trim_start_matches('/').to_string(),
                        status: status.to_string(),
                        oom: oom == "true",
                        exit: exit.parse().unwrap_or(0),
                        finished: finished.chars().take(16).collect::<String>().replace('T', " "),
                        ports: ports.split_whitespace().filter_map(|p| p.parse().ok()).collect(),
                    });
                }
            }
            "local" => {
                if let Some((scheme, code)) = t.split_once(' ') {
                    let code = code.trim().parse::<u16>().ok();
                    match scheme {
                        "https" => f.local_https = code,
                        "http" => f.local_http = code,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    if ufw.contains("Status: inactive") && !ufw.contains("Status: active") {
        f.firewall = Some(None);
    } else if ufw.contains("Status: active") {
        let allows = ufw
            .lines()
            .filter(|l| l.contains("ALLOW") && !l.contains("ALLOW OUT"))
            .map(|l| l.split("ALLOW").next().unwrap_or("").trim().to_string())
            .collect();
        f.firewall = Some(Some(allows));
    }
    if !dump.trim().is_empty() {
        f.config = Some(nginx::parse_dump(dump, dump.contains("test is successful")));
    }
    f
}

/// What this computer saw when it tried the site itself.
#[derive(Debug, Clone, Default)]
pub struct Outside {
    pub addresses: Vec<String>,
    pub server_addresses: Vec<String>,
    /// HTTP status, or why there was none.
    pub answer: Option<std::result::Result<u16, String>>,
    /// Why a browser would refuse the certificate. `Some(None)`: it is fine.
    pub certificate: Option<Option<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Ok,
    Warn,
    Bad,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub title: String,
    pub state: State,
    pub detail: String,
}

/// Something Orbital can do about the answer, through its usual audited calls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fix {
    /// `service` or `container`.
    pub kind: String,
    pub name: String,
    pub action: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnosis {
    pub host: String,
    pub up: bool,
    pub answer: String,
    pub steps: Vec<Step>,
    pub fix: Option<Fix>,
}

fn name_matches(pattern: &str, host: &str) -> bool {
    let (p, h) = (pattern.to_ascii_lowercase(), host.to_ascii_lowercase());
    match p.strip_prefix("*.").or_else(|| p.strip_prefix('.')) {
        Some(rest) => h.ends_with(&format!(".{rest}")) || (p.starts_with('.') && h == rest),
        None => p == h,
    }
}

/// The port on this server a `proxy_pass` leads to, if it leads to this server.
fn local_port(target: &str, upstreams: &[nginx::NginxUpstream]) -> Option<u16> {
    let rest = target.split_once("://")?.1;
    let authority = rest.split('/').next()?;
    let resolved = match upstreams.iter().find(|u| u.name == authority) {
        Some(u) => u.servers.first()?.split_whitespace().next()?.to_string(),
        None => authority.to_string(),
    };
    let (host, port) = resolved.rsplit_once(':')?;
    matches!(host, "127.0.0.1" | "localhost" | "[::1]" | "0.0.0.0").then(|| port.parse().ok())?
}

fn web_port_open(allows: &[String], port: u16) -> bool {
    allows.iter().any(|to| {
        let t = to.to_ascii_lowercase();
        if t.contains("nginx full") || t.contains("apache full") || t.contains("www full") {
            return true;
        }
        if (t.contains("nginx https") || t.contains("apache secure") || t.contains("www secure")) && port == 443 {
            return true;
        }
        if (t.contains("nginx http") && !t.contains("https") || t == "apache" || t == "www") && port == 80 {
            return true;
        }
        let spec = t.split_whitespace().next().unwrap_or("");
        let spec = spec.split('/').next().unwrap_or("");
        spec.split(',').any(|p| match p.split_once(':') {
            Some((a, b)) => a.parse::<u16>().is_ok_and(|a| a <= port) && b.parse::<u16>().is_ok_and(|b| b >= port),
            None => p.parse::<u16>() == Ok(port),
        }) || t == "anywhere"
    })
}

fn http_words(code: u16) -> &'static str {
    match code {
        500 => "the app crashed while answering",
        502 => "the web server is running, but the app behind it isn't answering",
        503 => "the service says it is unavailable",
        504 => "the app behind the web server took too long to answer",
        520..=530 => "the proxy in front of the server couldn't get an answer from it",
        _ => "the server answered with an error",
    }
}

pub fn judge(host: &str, out: &Outside, f: &Facts) -> Diagnosis {
    let mut steps = Vec::new();
    // The answer is the first cause found; `fix` belongs to it.
    let mut cause: Option<(String, Option<Fix>)> = None;
    let mut add = |title: &str, state: State, detail: String, why: Option<(String, Option<Fix>)>| {
        if state == State::Bad && cause.is_none() {
            cause = why;
        }
        steps.push(Step {
            title: title.into(),
            state,
            detail,
        });
    };

    if out.addresses.is_empty() {
        add(
            "Domain name",
            State::Bad,
            "no address was found for it".into(),
            Some((
                format!("{host} doesn't point anywhere. Check its DNS records, and that the domain hasn't expired."),
                None,
            )),
        );
    } else {
        let here = out.addresses.iter().any(|a| out.server_addresses.contains(a));
        if here || out.server_addresses.is_empty() {
            add("Domain name", State::Ok, out.addresses.join(", "), None);
        } else {
            add(
                "Domain name",
                State::Warn,
                format!(
                    "points to {}, this server is {}. That is expected behind Cloudflare or a load balancer.",
                    out.addresses.join(", "),
                    out.server_addresses.join(", ")
                ),
                None,
            );
        }
    }

    if let Some(p) = f.disk_pct {
        match p {
            98.. => add(
                "Disk space",
                State::Bad,
                format!("{p}% used"),
                Some((
                    "The server's disk is full, so programs on it can't write anything. Free some space first (Disk cleanup).".into(),
                    None,
                )),
            ),
            90..=97 => add("Disk space", State::Warn, format!("{p}% used, getting full"), None),
            _ => add("Disk space", State::Ok, format!("{p}% used"), None),
        }
    }

    match &f.firewall {
        Some(Some(allows)) => {
            let closed: Vec<String> = [80u16, 443]
                .into_iter()
                .filter(|p| !web_port_open(allows, *p))
                .map(|p| p.to_string())
                .collect();
            if closed.len() == 2 {
                add(
                    "Firewall",
                    State::Bad,
                    "ports 80 and 443 are closed".into(),
                    Some((
                        "The firewall isn't letting web traffic in: ports 80 and 443 are closed. Allow them in the Firewall tab.".into(),
                        None,
                    )),
                );
            } else if closed.len() == 1 {
                add("Firewall", State::Warn, format!("port {} is closed", closed[0]), None);
            } else {
                add("Firewall", State::Ok, "ports 80 and 443 are open".into(), None);
            }
        }
        Some(None) => add("Firewall", State::Ok, "the firewall is off".into(), None),
        None => {}
    }

    let web_listening = f.listening.contains(&80) || f.listening.contains(&443);
    let fix_nginx = |action: &str, label: &str| {
        Some(Fix {
            kind: "service".into(),
            name: "nginx.service".into(),
            action: action.into(),
            label: label.into(),
        })
    };
    match f.nginx.as_deref() {
        Some("active") => add("Web server", State::Ok, "nginx is running".into(), None),
        Some(state) if !web_listening => {
            let broken = f.config.as_ref().filter(|c| !c.test_ok);
            match broken {
                Some(c) => {
                    let line = c
                        .test_output
                        .lines()
                        .find(|l| l.contains("[emerg]"))
                        .unwrap_or("its configuration has an error")
                        .trim()
                        .to_string();
                    add(
                        "Web server",
                        State::Bad,
                        line.clone(),
                        Some((
                            format!("nginx is stopped, and it can't start because its configuration is broken: {line}"),
                            None,
                        )),
                    );
                }
                None => add(
                    "Web server",
                    State::Bad,
                    format!("nginx is {state}"),
                    Some(("nginx, the web server, is not running.".into(), fix_nginx("start", "Start nginx"))),
                ),
            }
        }
        _ if web_listening => add("Web server", State::Ok, "something is answering on port 80 or 443".into(), None),
        _ => {
            let stopped = f
                .containers
                .iter()
                .find(|c| c.status != "running" && c.ports.iter().any(|p| *p == 80 || *p == 443));
            match stopped {
                Some(c) => add(
                    "Web server",
                    State::Bad,
                    format!("container {} is {}", c.name, c.status),
                    Some((container_words(c), start_fix(c))),
                ),
                None => add(
                    "Web server",
                    State::Bad,
                    "nothing is listening on port 80 or 443".into(),
                    Some((
                        "No web server is running on this server: nothing is listening on port 80 or 443.".into(),
                        None,
                    )),
                ),
            }
        }
    }

    if let Some(c) = &f.config {
        if c.test_ok {
            let site = c.sites.iter().find(|s| s.server_names.iter().any(|n| name_matches(n, host)));
            match site {
                None => add("Site settings", State::Warn, format!("no nginx site is set up for {host}"), None),
                Some(s) => {
                    add("Site settings", State::Ok, s.file.clone(), None);
                    let root = s.locations.iter().find(|l| l.path == "/").and_then(|l| l.proxy_pass.as_deref());
                    if let Some(port) = root.and_then(|t| local_port(t, &c.upstreams)) {
                        if f.listening.contains(&port) {
                            add("The app", State::Ok, format!("listening on port {port}"), None);
                        } else {
                            match f.containers.iter().find(|x| x.ports.contains(&port)) {
                                Some(x) => add(
                                    "The app",
                                    State::Bad,
                                    format!("container {} is {}", x.name, x.status),
                                    Some((container_words(x), start_fix(x))),
                                ),
                                None => add(
                                    "The app",
                                    State::Bad,
                                    format!("nothing is listening on port {port}"),
                                    Some((
                                        format!("nginx passes {host} to port {port}, but nothing is running there. The app has stopped."),
                                        None,
                                    )),
                                ),
                            }
                        }
                    }
                }
            }
        } else if f.nginx.as_deref() == Some("active") {
            add(
                "Site settings",
                State::Warn,
                "nginx's configuration has an error; it keeps running on the old one until it is restarted".into(),
                None,
            );
        }
    }

    let local = match (f.local_https, f.local_http) {
        (Some(c), _) if c > 0 => Some(c),
        (_, Some(c)) if c > 0 => Some(c),
        (None, None) => None,
        _ => Some(0),
    };
    match local {
        Some(0) => add(
            "Asked on the server",
            State::Bad,
            "no answer".into(),
            Some((
                format!("{host} doesn't answer even from the server itself. Look at the web server's and the app's logs."),
                None,
            )),
        ),
        Some(c) if c >= 500 => add(
            "Asked on the server",
            State::Bad,
            format!("HTTP {c}"),
            Some((
                format!("{host} answers with error {c}: {}. Look at the app's logs.", http_words(c)),
                None,
            )),
        ),
        Some(c) => add("Asked on the server", State::Ok, format!("HTTP {c}"), None),
        None => {}
    }

    if let Some(problem) = &out.certificate {
        match problem {
            Some(p) => add(
                "Certificate",
                State::Bad,
                p.clone(),
                Some((format!("Browsers refuse {host}'s certificate: {p}"), None)),
            ),
            None => add("Certificate", State::Ok, "browsers accept it".into(), None),
        }
    }

    let mut up = false;
    match &out.answer {
        Some(Ok(c)) if *c < 500 => {
            up = true;
            add("Asked from your computer", State::Ok, format!("HTTP {c}"), None);
        }
        Some(Ok(c)) => add("Asked from your computer", State::Bad, format!("HTTP {c}"), Some((format!("{host} answers with error {c}: {}.", http_words(*c)), None))),
        Some(Err(e)) => add("Asked from your computer", State::Bad, e.clone(), Some((format!("Everything Orbital can see on the server looks fine, but {host} can't be reached from your computer ({e}). Check the provider's firewall and the DNS records."), None))),
        None => {}
    }

    let bad_certificate = matches!(out.certificate, Some(Some(_)));
    let up = up && !bad_certificate;
    let (answer, fix) = if up {
        (format!("{host} is up."), None)
    } else {
        cause.unwrap_or((format!("Orbital couldn't find what is wrong with {host}."), None))
    };
    Diagnosis {
        host: host.into(),
        up,
        answer,
        steps,
        fix,
    }
}

fn container_words(c: &Container) -> String {
    let when = if c.finished.starts_with("0001") || c.finished.is_empty() {
        String::new()
    } else {
        format!(" at {}", c.finished)
    };
    if c.oom {
        format!("The {} container ran out of memory{when} and was stopped.", c.name)
    } else if c.status == "exited" && c.exit != 0 {
        format!(
            "The {} container crashed{when} (exit code {}). Its logs in the Docker tab should say why.",
            c.name, c.exit
        )
    } else {
        format!("The {} container is not running ({}{when}).", c.name, c.status)
    }
}

fn start_fix(c: &Container) -> Option<Fix> {
    let action = if c.status == "restarting" || c.status == "running" {
        "restart"
    } else {
        "start"
    };
    Some(Fix {
        kind: "container".into(),
        name: c.name.clone(),
        action: action.into(),
        label: format!("{} {}", if action == "start" { "Start" } else { "Restart" }, c.name),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DUMP: &str = "nginx: configuration file /etc/nginx/nginx.conf test is successful\n# configuration file /etc/nginx/nginx.conf:\nhttp {\n  upstream api { server 127.0.0.1:4000; }\n  server {\n    listen 443 ssl;\n    server_name example.com;\n    location / { proxy_pass http://api; }\n  }\n}\n";

    fn facts(ports: &str, containers: &str, code: &str) -> Facts {
        parse(&format!("@@disk\n41\n@@ports\n{ports}@@ufw\nStatus: active\n80/tcp ALLOW IN Anywhere\n443/tcp ALLOW IN Anywhere\n@@nginx\nactive\n@@containers\n{containers}@@local\nhttps {code}\nhttp 301\n@@dump\n{DUMP}"))
    }

    fn outside(code: u16) -> Outside {
        Outside {
            addresses: vec!["203.0.113.7".into()],
            server_addresses: vec!["203.0.113.7".into()],
            answer: Some(Ok(code)),
            certificate: Some(None),
        }
    }

    #[test]
    fn a_container_that_ran_out_of_memory_is_the_answer() {
        let f = facts("80\n443\n", "/api|exited|true|137|2026-03-04T03:12:09Z|4000 \n", "502");
        let d = judge("example.com", &outside(502), &f);
        assert!(!d.up);
        assert_eq!(d.answer, "The api container ran out of memory at 2026-03-04 03:12 and was stopped.");
        let fix = d.fix.unwrap();
        assert_eq!(
            (fix.kind.as_str(), fix.name.as_str(), fix.action.as_str()),
            ("container", "api", "start")
        );
    }

    #[test]
    fn a_healthy_site_is_up() {
        let d = judge("example.com", &outside(200), &facts("80\n443\n4000\n", "", "200"));
        assert!(d.up, "{d:?}");
        assert!(d.steps.iter().all(|s| s.state == State::Ok), "{:?}", d.steps);
    }

    #[test]
    fn nothing_on_the_apps_port_names_the_port() {
        let d = judge("example.com", &outside(502), &facts("80\n443\n", "", "502"));
        assert!(d.answer.contains("port 4000"), "{}", d.answer);
    }

    #[test]
    fn a_stopped_nginx_can_be_started_but_a_broken_one_cannot() {
        let mut f = facts("4000\n", "", "000");
        f.nginx = Some("inactive".into());
        let d = judge("example.com", &outside(200), &f);
        let mut out = outside(200);
        out.answer = Some(Err("connection refused".into()));
        let down = judge("example.com", &out, &f);
        assert_eq!(down.fix.unwrap().label, "Start nginx");
        assert!(d.up, "what visitors see wins");
        f.config = Some(nginx::parse_dump("nginx: [emerg] unknown directive \"srver\" in /etc/nginx/sites-enabled/x:3\nnginx: configuration file /etc/nginx/nginx.conf test failed\n", false));
        let broken = judge("example.com", &out, &f);
        assert!(broken.answer.contains("unknown directive"));
        assert!(broken.fix.is_none());
    }

    #[test]
    fn a_closed_firewall_a_full_disk_no_dns_and_a_bad_certificate() {
        let mut f = facts("80\n443\n4000\n", "", "200");
        f.firewall = Some(Some(vec!["22/tcp".into()]));
        let mut out = outside(0);
        out.answer = Some(Err("timed out".into()));
        assert!(judge("example.com", &out, &f).answer.contains("firewall"));
        f.disk_pct = Some(100);
        assert!(judge("example.com", &out, &f).answer.contains("disk is full"));
        out.addresses.clear();
        assert!(judge("example.com", &out, &f).answer.contains("doesn't point anywhere"));
        let mut out = outside(200);
        out.certificate = Some(Some("it expired 3 days ago".into()));
        let d = judge("example.com", &out, &facts("80\n443\n4000\n", "", "200"));
        assert!(!d.up && d.answer.contains("expired 3 days ago"));
    }

    #[test]
    fn firewall_rules_that_open_the_web_ports() {
        let open = |rules: &[&str], p| web_port_open(&rules.iter().map(|r| r.to_string()).collect::<Vec<_>>(), p);
        assert!(open(&["Nginx Full"], 443));
        assert!(open(&["80,443/tcp"], 443));
        assert!(open(&["1:1024/tcp"], 80));
        assert!(!open(&["Nginx HTTP"], 443));
        assert!(!open(&["22/tcp", "8080"], 80));
    }

    #[test]
    fn names_match_like_nginx() {
        assert!(name_matches("*.example.com", "api.example.com"));
        assert!(name_matches(".example.com", "example.com"));
        assert!(!name_matches("*.example.com", "example.com"));
        assert!(!name_matches("example.com", "badexample.com"));
    }

    #[test]
    fn the_script_is_valid_sh() {
        let s = std::process::Command::new("sh")
            .arg("-n")
            .arg("-c")
            .arg(script("example.com"))
            .status()
            .unwrap();
        assert!(s.success());
    }
}
