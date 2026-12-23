//! firewalld, the firewall of RHEL, Rocky, Alma, Fedora and CentOS: read its
//! zones, and build the commands that change them.
//!
//! A change is made to the running firewall and to the saved one, so it holds
//! at once and after a restart, without a reload (which would drop whatever
//! Docker and others added). While firewalld is off, `firewall-offline-cmd`
//! edits the saved rules. Like with ufw, [`ssh_reachable`] answers "would this
//! still let me in?" before anything is sent.

use crate::error::{Error, Result};
use crate::firewall::{from_matches, validate_address};
use crate::shell::quote;
use crate::ssh::SshSession;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::net::IpAddr;

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Zone {
    pub name: String,
    /// What happens to traffic no rule matches: `default` and `%%REJECT%%` refuse it, `DROP`, `ACCEPT`.
    pub target: String,
    pub interfaces: Vec<String>,
    pub sources: Vec<String>,
    pub services: Vec<String>,
    /// `8080/tcp`, `6000-6007/udp`.
    pub ports: Vec<String>,
    pub rich_rules: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FirewalldStatus {
    pub active: bool,
    pub default_zone: String,
    pub zones: Vec<Zone>,
    /// The ports of the services in use: `ssh` → `22/tcp`.
    pub service_ports: BTreeMap<String, Vec<String>>,
    /// Every service a rule can name.
    pub services: Vec<String>,
    /// The zone this SSH connection comes through.
    pub zone: String,
    /// The zone that traffic from the internet comes through.
    pub outside_zone: String,
}

/// What to add, as the user describes it in the form.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FirewalldRule {
    pub zone: String,
    pub action: Action,
    /// Either a service or `port` (`22`, `80,443`, `6000-6007`).
    pub service: Option<String>,
    pub port: Option<String>,
    pub protocol: Protocol,
    /// Only from this address or network; `None`: from anywhere.
    pub address: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Allow,
    Drop,
    Reject,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Protocol {
    Tcp,
    Udp,
    Both,
}

/// One entry of a zone, as listed: what a rule becomes, and what is removed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", tag = "kind", content = "value")]
pub enum Item {
    Service(String),
    Port(String),
    Rich(String),
}

impl Item {
    fn arg(&self, add: bool, offline: bool) -> String {
        let verb = if add { "add" } else { "remove" };
        match self {
            // Offline, `--remove-service` is an older option that ignores the zone.
            Item::Service(s) if !add && offline => format!("--remove-service-from-zone={}", quote(s)),
            Item::Service(s) => format!("--{verb}-service={}", quote(s)),
            Item::Port(p) => format!("--{verb}-port={}", quote(p)),
            Item::Rich(r) => format!("--{verb}-rich-rule={}", quote(r)),
        }
    }

    pub fn text(&self) -> &str {
        match self {
            Item::Service(s) | Item::Port(s) | Item::Rich(s) => s,
        }
    }
}

// ---------- reading ----------

/// Prints the zones with whichever tool can read them: the running firewall, or its saved rules.
pub(crate) const STATUS_SCRIPT: &str = "export LC_ALL=C\n\
command -v firewall-cmd >/dev/null 2>&1 || { echo @@missing; exit 0; }\n\
f=firewall-offline-cmd; if firewall-cmd --state >/dev/null 2>&1; then f=firewall-cmd; echo @@running; fi\n\
echo @@default; $f --get-default-zone 2>&1\n\
echo @@zones; z=$($f --list-all-zones 2>&1); printf '%s\\n' \"$z\"\n\
for s in $(printf '%s\\n' \"$z\" | sed -n 's/^  services: //p' | tr ' ' '\\n' | sort -u) ssh; do\n\
  echo \"@@service $s $($f --info-service=\"$s\" 2>/dev/null | sed -n 's/^  ports: //p')\"\n\
done\n\
echo @@services; $f --get-services 2>/dev/null\n\
echo @@addr; ip -o addr 2>/dev/null\n";

/// `None` when firewalld isn't installed. `client` and `server`: the two ends of the SSH connection.
pub fn parse_status(out: &str, client: Option<IpAddr>, server: Option<IpAddr>) -> Option<FirewalldStatus> {
    let mut st = FirewalldStatus::default();
    let mut section = "";
    let mut rich = false;
    let mut interface = None;
    let words = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
    for line in out.lines() {
        if let Some(rest) = line.strip_prefix("@@") {
            let mut w = rest.split_whitespace();
            match w.next().unwrap_or("") {
                "missing" => return None,
                "running" => st.active = true,
                "service" => {
                    if let Some(name) = w.next() {
                        st.service_ports.insert(name.into(), w.map(String::from).collect());
                    }
                }
                "default" => section = "default",
                "zones" => section = "zones",
                "services" => section = "services",
                "addr" => section = "addr",
                _ => section = "",
            }
            continue;
        }
        match section {
            "default" if st.default_zone.is_empty() => st.default_zone = line.trim().into(),
            "services" => st.services.extend(words(line)),
            "addr" => {
                // "2: eth0    inet 10.0.0.5/24 …"
                let w: Vec<&str> = line.split_whitespace().collect();
                let ip = w.get(3).and_then(|a| a.split('/').next()).and_then(|a| a.parse::<IpAddr>().ok());
                if ip.is_some() && ip == server {
                    interface = w.get(1).map(|i| i.trim_end_matches(':').to_string());
                }
            }
            "zones" => {
                if line.starts_with(|c: char| c.is_ascii_alphanumeric()) {
                    // "public (active)", newer: "public (default, active)"
                    let name = line.split_whitespace().next().unwrap_or("").to_string();
                    st.zones.push(Zone {
                        name,
                        ..Default::default()
                    });
                    rich = false;
                    continue;
                }
                let Some(z) = st.zones.last_mut() else { continue };
                let l = line.trim();
                if rich && l.starts_with("rule") {
                    z.rich_rules.push(l.into());
                    continue;
                }
                let Some((k, v)) = l.split_once(':') else { continue };
                match k {
                    "target" => z.target = v.trim().into(),
                    "interfaces" => z.interfaces = words(v),
                    "sources" => z.sources = words(v),
                    "services" => z.services = words(v),
                    "ports" => z.ports = words(v),
                    "rich rules" => rich = true,
                    _ => {}
                }
            }
            _ => {}
        }
    }
    let by_interface = st
        .zones
        .iter()
        .find(|z| interface.as_ref().is_some_and(|i| z.interfaces.contains(i)))
        .map(|z| z.name.clone());
    st.outside_zone = by_interface.unwrap_or_else(|| st.default_zone.clone());
    // A zone bound to an address goes before the one of the interface.
    let by_source = client.and_then(|c| {
        st.zones
            .iter()
            .find(|z| z.sources.iter().any(|s| s != "0.0.0.0/0" && from_matches(s, Some(c))))
    });
    st.zone = by_source.map_or_else(|| st.outside_zone.clone(), |z| z.name.clone());
    Some(st)
}

static ATTR_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r#"(\w[\w-]*)=\"([^\"]*)\""#).unwrap());

/// The parts of a rich rule that decide whether it touches a connection.
struct Rich<'a> {
    allow: bool,
    /// "", or `NOT …`, which matches everyone but this address.
    not: bool,
    address: Option<&'a str>,
    port: Option<(&'a str, &'a str)>,
    service: Option<&'a str>,
    /// It is about something else: ICMP, forwarding, another protocol, a set of addresses.
    other: bool,
}

fn rich(rule: &str) -> Rich<'_> {
    let bare = ATTR_RE.replace_all(rule, "").to_string();
    let has = |w: &str| bare.split_whitespace().any(|x| x == w);
    let after = |element: &str, key: &str| {
        // The attributes that follow an element's name, up to the next bare word.
        let start = rule.find(&format!(" {element} "))? + element.len() + 1;
        let rest = &rule[start..];
        ATTR_RE
            .captures_iter(rest)
            .find(|c| c.get(1).is_some_and(|k| k.as_str() == key))
            .and_then(|c| c.get(2))
            .map(|m| {
                let at = start + m.start();
                &rule[at..at + m.len()]
            })
    };
    Rich {
        allow: has("accept"),
        not: rule.contains(" NOT ") || rule.contains("invert="),
        address: if has("source") { after("source", "address") } else { None },
        port: if has("port") {
            after("port", "port").zip(after("port", "protocol"))
        } else {
            None
        },
        service: if has("service") { after("service", "name") } else { None },
        other: !(has("accept") || has("drop") || has("reject"))
            || [
                "icmp-block",
                "icmp-type",
                "forward-port",
                "masquerade",
                "protocol",
                "source-port",
                "destination",
            ]
            .iter()
            .any(|w| has(w))
            || rule.contains("ipset=")
            || rule.contains("mac="),
    }
}

/// `6000-6007/tcp` covers 6003 tcp.
fn covers(spec: &str, port: u16, proto: &str) -> bool {
    let Some((ports, p)) = spec.split_once('/') else { return false };
    let (from, to) = ports.split_once('-').unwrap_or((ports, ports));
    p == proto && matches!((from.parse::<u16>(), to.parse::<u16>()), (Ok(a), Ok(b)) if (a..=b).contains(&port))
}

impl FirewalldStatus {
    pub fn zone_named(&self, name: &str) -> Option<&Zone> {
        self.zones.iter().find(|z| z.name == name)
    }

    fn service_covers(&self, service: &str, port: u16, proto: &str) -> bool {
        self.service_ports
            .get(service)
            .is_some_and(|l| l.iter().any(|p| covers(p, port, proto)))
    }

    /// What `zone` does with a connection to `port`: `open`, `blocked`, or `restricted` (some
    /// addresses only, when no client is given). Refusing rules go before allowing ones.
    pub fn verdict(&self, zone: &Zone, port: u16, proto: &str, client: Option<IpAddr>) -> &'static str {
        let mut some = false;
        let (mut allowed, mut refused) = (false, false);
        for r in zone.rich_rules.iter().map(|r| rich(r)).filter(|r| !r.other) {
            let what = match (r.port, r.service) {
                (Some((p, pr)), _) => covers(&format!("{p}/{pr}"), port, proto),
                (_, Some(s)) => self.service_covers(s, port, proto),
                _ => true,
            };
            if !what {
                continue;
            }
            let hits = match r.address {
                None => true,
                Some(a) => {
                    let m = client.is_some() && from_matches(a, client);
                    if r.not {
                        client.is_some() && !m
                    } else {
                        m
                    }
                }
            };
            match (r.allow, hits) {
                (true, true) => allowed = true,
                (false, true) => refused = true,
                (true, false) => some = true,
                (false, false) => {}
            }
        }
        let open = allowed
            || zone.target == "ACCEPT"
            || zone.ports.iter().any(|p| covers(p, port, proto))
            || zone.services.iter().any(|s| self.service_covers(s, port, proto));
        match (refused, open, some) {
            (true, ..) => "blocked",
            (_, true, _) => "open",
            (_, _, true) => "restricted",
            _ => "blocked",
        }
    }

    /// The same firewall with `items` added to or removed from `zone`, for the check before it's done.
    pub fn after(&self, zone: &str, items: &[Item], add: bool) -> Self {
        let mut st = self.clone();
        if let Some(z) = st.zones.iter_mut().find(|z| z.name == zone) {
            for i in items {
                let list = match i {
                    Item::Service(_) => &mut z.services,
                    Item::Port(_) => &mut z.ports,
                    Item::Rich(_) => &mut z.rich_rules,
                };
                list.retain(|x| x != i.text());
                if add {
                    list.push(i.text().into());
                }
            }
        }
        st
    }

    /// Whether SSH on `port` still gets in from `client`.
    pub fn ssh_reachable(&self, port: u16, client: Option<IpAddr>) -> bool {
        match self.zone_named(&self.zone) {
            // Without knowing the client, "some addresses" may leave it out.
            Some(z) => self.verdict(z, port, "tcp", client) == "open",
            None => false,
        }
    }

    pub fn has(&self, zone: &str, item: &Item) -> bool {
        self.zone_named(zone).is_some_and(|z| match item {
            Item::Service(s) => z.services.contains(s),
            Item::Port(p) => z.ports.contains(p),
            Item::Rich(r) => z.rich_rules.contains(r),
        })
    }
}

// ---------- building commands ----------

static NAME_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9_.-]{0,63}$").unwrap());
static PORT_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\d{1,5}(?:-\d{1,5})?$").unwrap());

fn name(n: &str, what: &str) -> Result<String> {
    let n = n.trim();
    if NAME_RE.is_match(n) {
        Ok(n.into())
    } else {
        Err(Error::InvalidInput(format!("{n:?} is not a {what}")))
    }
}

/// `80,443` or `6000:6007` → each port or range as firewalld writes it.
fn ports(spec: &str) -> Result<Vec<String>> {
    spec.split(',')
        .map(|p| {
            let p = p.trim().replace(':', "-");
            let nums: Vec<u32> = p.split('-').map(|n| n.parse().unwrap_or(0)).collect();
            if !PORT_RE.is_match(&p) || nums.iter().any(|&n| n == 0 || n > 65535) || (nums.len() == 2 && nums[0] >= nums[1]) {
                return Err(Error::InvalidInput(format!(
                    "port must look like 22, 80,443 or 6000-6007 (got {spec:?})"
                )));
            }
            Ok(p)
        })
        .collect()
}

/// The entries a rule from the form becomes.
pub fn items(r: &FirewalldRule) -> Result<Vec<Item>> {
    name(&r.zone, "zone")?;
    let given = |v: &Option<String>| v.as_deref().map(str::trim).filter(|x| !x.is_empty()).map(String::from);
    let address = given(&r.address);
    let source = match &address {
        Some(a) => {
            validate_address(a)?;
            let family = if a.contains(':') { "ipv6" } else { "ipv4" };
            format!(" family=\"{family}\" source address=\"{a}\"")
        }
        None => String::new(),
    };
    let act = match r.action {
        Action::Allow => "accept",
        Action::Drop => "drop",
        Action::Reject => "reject",
    };
    let plain = r.action == Action::Allow && address.is_none();
    match (given(&r.service), given(&r.port)) {
        (Some(s), None) => {
            let s = name(&s, "service")?;
            Ok(vec![if plain {
                Item::Service(s)
            } else {
                Item::Rich(format!("rule{source} service name=\"{s}\" {act}"))
            }])
        }
        (None, Some(p)) => {
            let protocols: &[&str] = match r.protocol {
                Protocol::Tcp => &["tcp"],
                Protocol::Udp => &["udp"],
                Protocol::Both => &["tcp", "udp"],
            };
            let mut out = Vec::new();
            for p in ports(&p)? {
                for proto in protocols {
                    out.push(if plain {
                        Item::Port(format!("{p}/{proto}"))
                    } else {
                        Item::Rich(format!("rule{source} port port=\"{p}\" protocol=\"{proto}\" {act}"))
                    });
                }
            }
            Ok(out)
        }
        _ => Err(Error::InvalidInput("choose a service or a port".into())),
    }
}

/// Adds or removes `items` in `zone`: now and for the next start, or only the saved rules while it's off.
pub fn change_command(active: bool, zone: &str, items: &[Item], add: bool) -> Result<String> {
    let zone = quote(&name(zone, "zone")?);
    if items.is_empty() || items.iter().any(|i| i.text().contains(['\n', '\0'])) {
        return Err(Error::InvalidInput("nothing to change".into()));
    }
    let args = |offline| items.iter().map(|i| i.arg(add, offline)).collect::<Vec<_>>().join(" ");
    Ok(if active {
        let a = args(false);
        format!("firewall-cmd --zone={zone} {a} && firewall-cmd --permanent --zone={zone} {a}")
    } else {
        format!("firewall-offline-cmd --zone={zone} {}", args(true))
    })
}

/// The zone whose addresses are dropped, whatever else is open: firewalld's own `drop`.
const BLOCK_ZONE: &str = "drop";

pub fn block_command(ip: &str, block: bool) -> Result<String> {
    let ip: IpAddr = ip
        .trim()
        .parse()
        .map_err(|_| Error::InvalidInput(format!("{ip:?} is not an IP address")))?;
    let a = format!("--zone={BLOCK_ZONE} --{}-source={ip}", if block { "add" } else { "remove" });
    Ok(format!("firewall-cmd {a} && firewall-cmd --permanent {a}"))
}

pub fn blocked(st: &FirewalldStatus) -> Vec<String> {
    st.zone_named(BLOCK_ZONE)
        .map(|z| z.sources.iter().filter(|s| s.parse::<IpAddr>().is_ok()).cloned().collect())
        .unwrap_or_default()
}

/// Refuse one port to everyone in the zone the internet comes through, whatever else allows it.
pub fn port_block_command(zone: &str, port: u16, protocol: &str, block: bool) -> Result<String> {
    if port == 0 || !matches!(protocol, "tcp" | "udp") {
        return Err(Error::InvalidInput("choose a TCP or UDP port".into()));
    }
    let rule = Item::Rich(format!("rule port port=\"{port}\" protocol=\"{protocol}\" drop"));
    change_command(true, zone, &[rule], block)
}

impl SshSession {
    /// Read firewalld. Needs root.
    pub async fn firewalld_status(&self) -> Result<FirewalldStatus> {
        let ends = self
            .exec("printf '%s' \"$SSH_CONNECTION\"")
            .await
            .map(|o| o.stdout)
            .unwrap_or_default();
        let ip = |n: usize| ends.split_whitespace().nth(n).and_then(|x| x.parse().ok());
        let (o, root) = self.exec_inspect(STATUS_SCRIPT).await?;
        let st =
            parse_status(&o.stdout, ip(0), ip(2)).ok_or_else(|| Error::NotFound("firewalld is not installed on this server".into()))?;
        if st.zones.is_empty() || (!root && !st.active) {
            return Err(Error::PermissionDenied(
                "reading the firewall needs root: turn on sudo in this server's settings (with the sudo password if it asks for one), then reconnect".into(),
            ));
        }
        Ok(st)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUT: &str = "@@running
@@default
public
@@zones
drop (active)
  target: DROP
  interfaces: 
  sources: 203.0.113.9 198.51.100.0/24
  services: 
  ports: 
  rich rules: 

office (active)
  target: default
  interfaces: 
  sources: 10.1.0.0/16
  services: cockpit
  ports: 
  rich rules: 

public (default, active)
  target: default
  icmp-block-inversion: no
  interfaces: eth0
  sources: 
  services: http ssh
  ports: 8000-8010/tcp 53/udp
  forward-ports: 
  source-ports: 
  rich rules: 
\trule family=\"ipv4\" source address=\"10.0.0.0/8\" port port=\"5432\" protocol=\"tcp\" accept
\trule port port=\"8005\" protocol=\"tcp\" drop
@@service cockpit 9090/tcp
@@service http 80/tcp
@@service ssh 22/tcp
@@services
cockpit http https ssh
@@addr
1: lo    inet 127.0.0.1/8 scope host lo
2: eth0    inet 192.0.2.5/24 scope global eth0
";

    fn ip(s: &str) -> Option<IpAddr> {
        s.parse().ok()
    }

    fn st(client: &str) -> FirewalldStatus {
        parse_status(OUT, ip(client), ip("192.0.2.5")).unwrap()
    }

    #[test]
    fn reads_zones_and_finds_the_connections_own() {
        let s = st("203.0.113.50");
        assert!(s.active && s.services.len() == 4);
        assert_eq!(
            s.zones.iter().map(|z| z.name.as_str()).collect::<Vec<_>>(),
            ["drop", "office", "public"]
        );
        assert_eq!((s.zone.as_str(), s.outside_zone.as_str()), ("public", "public"));
        let p = s.zone_named("public").unwrap();
        assert_eq!((p.ports.len(), p.rich_rules.len(), p.services.len()), (2, 2, 2));
        assert_eq!(st("10.1.2.3").zone, "office", "an address's own zone goes first");
        assert_eq!(blocked(&s), ["203.0.113.9"], "networks someone else put there aren't Orbital's");
        assert!(parse_status("@@missing\n", None, None).is_none());
        // Interfaces that belong to no zone use the default one.
        let s = parse_status(&OUT.replace("interfaces: eth0", "interfaces: "), None, ip("192.0.2.5")).unwrap();
        assert_eq!(s.zone, "public");
    }

    #[test]
    fn says_what_a_zone_lets_in() {
        let s = st("203.0.113.50");
        let z = s.zone_named("public").unwrap();
        let v = |p, proto, c| s.verdict(z, p, proto, c);
        assert_eq!(v(22, "tcp", None), "open");
        assert_eq!(v(8001, "tcp", None), "open");
        assert_eq!(v(8005, "tcp", None), "blocked", "a refusing rule wins over the range");
        assert_eq!(v(8001, "udp", None), "blocked");
        assert_eq!(v(5432, "tcp", None), "restricted");
        assert_eq!(v(5432, "tcp", ip("10.9.9.9")), "open");
        assert_eq!(v(443, "tcp", None), "blocked");
    }

    #[test]
    fn sees_a_change_that_would_lock_you_out() {
        let s = st("203.0.113.50");
        let me = ip("203.0.113.50");
        assert!(s.ssh_reachable(22, me) && !s.ssh_reachable(2222, me));
        let gone = s.after("public", &[Item::Service("ssh".into())], false);
        assert!(!gone.ssh_reachable(22, me));
        assert!(gone.after("public", &[Item::Port("22/tcp".into())], true).ssh_reachable(22, me));
        for (rule, ok) in [
            ("rule port port=\"22\" protocol=\"tcp\" drop", false),
            ("rule service name=\"ssh\" reject", false),
            ("rule family=\"ipv4\" source address=\"203.0.113.0/24\" drop", false),
            (
                "rule family=\"ipv4\" source NOT address=\"203.0.113.50\" port port=\"22\" protocol=\"tcp\" drop",
                true,
            ),
            (
                "rule family=\"ipv4\" source address=\"198.51.100.1\" service name=\"ssh\" drop",
                true,
            ),
            ("rule protocol value=\"gre\" drop", true),
        ] {
            assert_eq!(
                s.after("public", &[Item::Rich(rule.into())], true).ssh_reachable(22, me),
                ok,
                "{rule}"
            );
        }
        // The office zone doesn't name ssh, so someone from there is already refused.
        assert!(!st("10.1.2.3").ssh_reachable(22, ip("10.1.2.3")));
    }

    fn rule(port: &str, address: Option<&str>, action: Action) -> FirewalldRule {
        FirewalldRule {
            zone: "public".into(),
            action,
            service: None,
            port: Some(port.into()),
            protocol: Protocol::Tcp,
            address: address.map(String::from),
        }
    }

    #[test]
    fn builds_rules_and_commands() {
        assert_eq!(
            items(&rule("80, 6000:6007", None, Action::Allow)).unwrap(),
            [Item::Port("80/tcp".into()), Item::Port("6000-6007/tcp".into())]
        );
        let i = items(&rule("5432", Some("10.0.0.0/8"), Action::Allow)).unwrap();
        assert_eq!(
            i,
            [Item::Rich(
                "rule family=\"ipv4\" source address=\"10.0.0.0/8\" port port=\"5432\" protocol=\"tcp\" accept".into()
            )]
        );
        assert_eq!(
            items(&rule("25", None, Action::Drop)).unwrap(),
            [Item::Rich("rule port port=\"25\" protocol=\"tcp\" drop".into())]
        );
        let s = Item::Service("ssh".into());
        assert_eq!(
            change_command(true, "public", std::slice::from_ref(&s), false).unwrap(),
            "firewall-cmd --zone=public --remove-service=ssh && firewall-cmd --permanent --zone=public --remove-service=ssh"
        );
        assert_eq!(
            change_command(false, "public", &[s], false).unwrap(),
            "firewall-offline-cmd --zone=public --remove-service-from-zone=ssh"
        );
        for bad in ["", "0", "70000", "9-3", "22;id", "a"] {
            assert!(items(&rule(bad, None, Action::Allow)).is_err(), "{bad}");
        }
        assert!(items(&rule("22", Some("x\" accept"), Action::Allow)).is_err());
        assert!(change_command(true, "a b", &i, true).is_err());
        assert!(block_command("203.0.113.9; id", true).is_err() && block_command("10.0.0.0/8", true).is_err());
        assert_eq!(
            block_command("2001:db8::5", true).unwrap(),
            "firewall-cmd --zone=drop --add-source=2001:db8::5 && firewall-cmd --permanent --zone=drop --add-source=2001:db8::5"
        );
    }

    #[cfg(unix)]
    #[test]
    fn scripts_are_valid_sh() {
        for s in [STATUS_SCRIPT.to_string(), port_block_command("public", 25, "tcp", true).unwrap()] {
            let o = std::process::Command::new("sh").arg("-n").arg("-c").arg(&s).output().unwrap();
            assert!(o.status.success(), "{s}");
        }
    }
}
