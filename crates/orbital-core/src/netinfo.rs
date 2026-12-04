//! Network (Network check tab): interfaces, addresses, routes and DNS
//! servers. One fixed, read-only script.

use crate::error::Result;
use crate::ssh::SshSession;
use serde::Serialize;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Interface {
    pub name: String,
    pub up: bool,
    pub mac: String,
    pub mtu: u32,
    pub addresses: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Route {
    pub to: String,
    pub via: String,
    pub interface: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetInfo {
    pub interfaces: Vec<Interface>,
    pub routes: Vec<Route>,
    pub dns: Vec<String>,
}

pub const SCRIPT: &str = r#"export LC_ALL=C
echo @@link; ip -o link show 2>/dev/null
echo @@addr; ip -o addr show 2>/dev/null
echo @@route; ip route show 2>/dev/null; ip -6 route show 2>/dev/null | grep -v '^fe80'
echo @@dns
{ resolvectl dns 2>/dev/null | sed 's/^[^:]*://' | tr ' ' '\n'; awk '/^nameserver/ {print $2}' /etc/resolv.conf 2>/dev/null; }
true"#;

fn after<'a>(words: &[&'a str], key: &str) -> Option<&'a str> {
    words.iter().position(|w| *w == key).and_then(|i| words.get(i + 1)).copied()
}

pub fn parse(out: &str) -> NetInfo {
    let mut n = NetInfo::default();
    let mut section = "";
    for line in out.lines() {
        if let Some(s) = line.strip_prefix("@@") {
            section = match s.trim() {
                "link" => "link",
                "addr" => "addr",
                "route" => "route",
                "dns" => "dns",
                _ => "",
            };
            continue;
        }
        let w: Vec<&str> = line.split_whitespace().collect();
        match section {
            // 2: eth0@if3: <BROADCAST,UP,LOWER_UP> mtu 1500 … link/ether aa:bb …
            "link" if w.len() > 2 => {
                let name = w[1].trim_end_matches(':').split('@').next().unwrap_or_default().to_string();
                let flags = w[2].trim_matches(|c| c == '<' || c == '>');
                n.interfaces.push(Interface {
                    name,
                    up: flags.split(',').any(|f| f == "UP"),
                    mac: after(&w, "link/ether").unwrap_or_default().to_string(),
                    mtu: after(&w, "mtu").and_then(|m| m.parse().ok()).unwrap_or(0),
                    addresses: vec![],
                });
            }
            "addr" if w.len() > 3 && (w[2] == "inet" || w[2] == "inet6") => {
                if let Some(i) = n.interfaces.iter_mut().find(|i| i.name == w[1]) {
                    i.addresses.push(w[3].to_string());
                }
            }
            "route" if !w.is_empty() => n.routes.push(Route {
                to: w[0].to_string(),
                via: after(&w, "via").unwrap_or_default().to_string(),
                interface: after(&w, "dev").unwrap_or_default().to_string(),
            }),
            "dns" => {
                if let Some(a) = w.first().filter(|a| a.contains('.') || a.contains(':')) {
                    let a = a.to_string();
                    if !n.dns.contains(&a) {
                        n.dns.push(a);
                    }
                }
            }
            _ => {}
        }
    }
    n
}

impl SshSession {
    pub async fn net_info(&self) -> Result<NetInfo> {
        let o = self.exec(SCRIPT).await?;
        Ok(parse(&o.stdout))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_interfaces_routes_and_dns() {
        let out = "@@link\n1: lo: <LOOPBACK,UP,LOWER_UP> mtu 65536 qdisc noqueue\\    link/loopback 00:00:00:00:00:00\n2: eth0@if5: <BROADCAST,MULTICAST,UP,LOWER_UP> mtu 1500 qdisc fq\\    link/ether aa:bb:cc:00:11:22 brd ff:ff\n@@addr\n1: lo    inet 127.0.0.1/8 scope host lo\n2: eth0    inet 203.0.113.10/24 brd 203.0.113.255 scope global eth0\n@@route\ndefault via 203.0.113.1 dev eth0 proto dhcp\n203.0.113.0/24 dev eth0 proto kernel\n@@dns\n\n1.1.1.1\n1.1.1.1\n127.0.0.53\n";
        let n = parse(out);
        assert_eq!(n.interfaces[1].name, "eth0");
        assert!(n.interfaces[1].up && n.interfaces[1].mtu == 1500 && n.interfaces[1].mac == "aa:bb:cc:00:11:22");
        assert_eq!(n.interfaces[1].addresses, ["203.0.113.10/24"]);
        assert_eq!((n.routes[0].to.as_str(), n.routes[0].via.as_str()), ("default", "203.0.113.1"));
        assert_eq!(n.dns, ["1.1.1.1", "127.0.0.53"]);
        assert_eq!(parse(""), NetInfo::default());
    }
}
