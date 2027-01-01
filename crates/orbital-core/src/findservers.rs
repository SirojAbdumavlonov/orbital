//! Finding servers to add: devices in the user's Tailscale network, asked
//! through the Tailscale program on this computer, and the virtual machines and
//! containers of a Proxmox server that is connected. Neither needs a key or a
//! token. Nothing is saved here: a found server fills in the "Add server" window.

use crate::error::{Error, Result};
use crate::shell::quote;
use crate::ssh::SshSession;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FoundServer {
    pub name: String,
    /// The address to connect to; None when it isn't known (a stopped machine, no guest agent).
    pub host: Option<String>,
    /// Other names and addresses it answers to, to see whether it is saved already.
    pub also: Vec<String>,
    pub online: bool,
    /// "linux", or "vm 101 on pve1".
    pub detail: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Tailnet {
    pub installed: bool,
    /// Signed in and on.
    pub running: bool,
    pub servers: Vec<FoundServer>,
}

fn tailscale_program() -> Option<PathBuf> {
    let name = if cfg!(windows) { "tailscale.exe" } else { "tailscale" };
    let known = [
        "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
        "C:\\Program Files\\Tailscale\\tailscale.exe",
    ];
    let usual = ["/usr/bin", "/usr/sbin", "/usr/local/bin", "/opt/homebrew/bin", "/snap/bin"];
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .filter(|d| d.is_absolute())
        .chain(usual.map(PathBuf::from))
        .map(|d| d.join(name))
        .chain(known.map(PathBuf::from))
        .find(|p| p.is_file())
}

/// Asks the local Tailscale program; it changes nothing.
pub async fn tailnet() -> Result<Tailnet> {
    let Some(program) = tailscale_program() else {
        return Ok(Tailnet::default());
    };
    let mut c = tokio::process::Command::new(program);
    // The Mac app's own program behaves as the command-line one only when told to.
    c.args(["status", "--json"])
        .env("TAILSCALE_BE_CLI", "1")
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000); // no console window
    let out = tokio::time::timeout(Duration::from_secs(8), c.output())
        .await
        .map_err(|_| Error::Other("Tailscale didn't answer".into()))??;
    Ok(parse_tailscale(&String::from_utf8_lossy(&out.stdout)))
}

pub fn parse_tailscale(json: &str) -> Tailnet {
    let v: Value = serde_json::from_str(json).unwrap_or(Value::Null);
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let mut servers: Vec<FoundServer> = v
        .get("Peer")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|m| m.values())
        .filter_map(|p| {
            let os = text(p, "OS");
            if !["linux", "freebsd", "openbsd", "macos"].contains(&os.to_lowercase().as_str()) {
                return None; // phones, TVs and Windows have no SSH server to manage
            }
            let dns = text(p, "DNSName").trim_end_matches('.').to_lowercase();
            // Exit nodes rented from Mullvad appear as devices too.
            if dns.ends_with(".mullvad.ts.net") {
                return None;
            }
            let ips: Vec<String> = p
                .get("TailscaleIPs")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|i| i.as_str().and_then(address))
                .collect();
            // The address works even where Tailscale doesn't answer for names.
            let host = ips.iter().find(|i| !i.contains(':')).or(ips.first())?.clone();
            let short = dns.split('.').next().unwrap_or("").to_string();
            let name = if short.is_empty() { text(p, "HostName") } else { short.clone() };
            Some(FoundServer {
                name: if name.is_empty() { host.clone() } else { name },
                also: ips
                    .into_iter()
                    .chain([dns, short])
                    .filter(|a| !a.is_empty() && *a != host)
                    .collect(),
                host: Some(host),
                online: p.get("Online").and_then(Value::as_bool).unwrap_or(false),
                detail: os,
            })
        })
        .collect();
    sort(&mut servers);
    Tailnet {
        installed: true,
        running: text(&v, "BackendState") == "Running",
        servers,
    }
}

fn sort(s: &mut [FoundServer]) {
    s.sort_by(|a, b| {
        b.online
            .cmp(&a.online)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

/// An IP address another machine can reach.
fn address(s: &str) -> Option<String> {
    let ip: std::net::IpAddr = s.trim().split('/').next()?.parse().ok()?;
    let local = match ip {
        std::net::IpAddr::V4(v) => v.is_link_local() || v.is_loopback() || v.is_unspecified(),
        std::net::IpAddr::V6(v) => v.is_loopback() || v.is_unspecified() || (v.segments()[0] & 0xffc0) == 0xfe80,
    };
    (!local).then(|| ip.to_string())
}

/// Lists a Proxmox cluster's guests, and asks those running on this node for their addresses.
/// Prints nothing where there is no Proxmox.
pub(crate) fn proxmox_script() -> String {
    format!(
        "sh -c {}",
        quote(
            r#"command -v pvesh >/dev/null 2>&1 || exit 0
echo @@proxmox
echo "@@list $(pvesh get /cluster/resources --type vm --output-format json 2>/dev/null | tr -d '\n')"
for id in $(qm list 2>/dev/null | awk 'NR>1 && / running / {print $1}'); do
  echo "@@vm $id $(timeout 4 qm guest cmd "$id" network-get-interfaces 2>/dev/null | tr -d '\n')"
done
for id in $(pct list 2>/dev/null | awk 'NR>1 && $2=="running" {print $1}'); do
  echo "@@ct $id $(timeout 4 lxc-info -n "$id" -iH 2>/dev/null | tr '\n' ' ')"
done
true"#
        )
    )
}

/// None where there is no Proxmox.
pub fn parse_proxmox(out: &str) -> Option<Vec<FoundServer>> {
    out.lines().find(|l| l.trim() == "@@proxmox")?;
    let mut ips: HashMap<u64, Vec<String>> = HashMap::new();
    for l in out.lines() {
        let vm = l.strip_prefix("@@vm ");
        let Some((id, rest)) = vm.or(l.strip_prefix("@@ct ")).and_then(|r| r.split_once(' ')) else {
            continue;
        };
        let Ok(id) = id.parse() else { continue };
        let found = if vm.is_some() {
            guest_addresses(rest)
        } else {
            rest.split_whitespace().filter_map(address).collect()
        };
        ips.insert(id, found);
    }
    let list: Value = out
        .lines()
        .find_map(|l| serde_json::from_str(l.strip_prefix("@@list ")?).ok())
        .unwrap_or(Value::Null);
    let mut servers: Vec<FoundServer> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|g| {
            let id = g.get("vmid")?.as_u64()?;
            // A template can't be started.
            if g.get("template").and_then(Value::as_u64) == Some(1) {
                return None;
            }
            let text = |k: &str| g.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            let mut all = ips.remove(&id).unwrap_or_default();
            all.sort_by_key(|a| a.contains(':'));
            let kind = if text("type") == "lxc" { "container" } else { "vm" };
            let name = text("name");
            Some(FoundServer {
                name: if name.is_empty() { format!("{kind} {id}") } else { name },
                host: all.first().cloned(),
                also: all.into_iter().skip(1).collect(),
                online: text("status") == "running",
                detail: format!("{kind} {id} on {}", text("node")),
            })
        })
        .collect();
    sort(&mut servers);
    Some(servers)
}

/// The guest agent's answer: an array of interfaces (or `{"result": […]}`), without
/// loopback and the bridges Docker and the like make inside the machine.
fn guest_addresses(json: &str) -> Vec<String> {
    let v: Value = serde_json::from_str(json.trim()).unwrap_or(Value::Null);
    let list = v.get("result").unwrap_or(&v);
    list.as_array()
        .into_iter()
        .flatten()
        .filter(|i| {
            let n = i.get("name").and_then(Value::as_str).unwrap_or("");
            n != "lo"
                && !["docker", "br-", "veth", "cni", "flannel", "virbr"]
                    .iter()
                    .any(|p| n.starts_with(p))
        })
        .filter_map(|i| i.get("ip-addresses")?.as_array())
        .flatten()
        .filter_map(|a| address(a.get("ip-address")?.as_str()?))
        .collect()
}

impl SshSession {
    pub async fn proxmox_guests(&self) -> Result<Option<Vec<FoundServer>>> {
        let (o, _) = self.exec_inspect(&proxmox_script()).await?;
        Ok(parse_proxmox(&o.stdout))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tailscale_devices_that_can_be_servers() {
        let t = parse_tailscale(
            r#"{"BackendState":"Running","Self":{"HostName":"laptop","OS":"macOS"},"Peer":{
            "a":{"HostName":"Web","DNSName":"web-1.tail1234.ts.net.","OS":"linux","TailscaleIPs":["fd7a:115c::1","100.64.0.7"],"Online":false},
            "b":{"HostName":"phone","DNSName":"phone.tail1234.ts.net.","OS":"iOS","TailscaleIPs":["100.64.0.8"],"Online":true},
            "c":{"HostName":"nas","DNSName":"","OS":"linux","TailscaleIPs":["100.64.0.9"],"Online":true},
            "d":{"HostName":"se-vpn","DNSName":"se-1.mullvad.ts.net.","OS":"linux","TailscaleIPs":["100.64.0.10"],"Online":true},
            "e":{"HostName":"new","OS":"linux","TailscaleIPs":null}}}"#,
        );
        assert!(t.installed && t.running);
        assert_eq!(t.servers.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["nas", "web-1"]);
        assert_eq!(t.servers[1].host.as_deref(), Some("100.64.0.7"));
        assert_eq!(t.servers[1].also, ["fd7a:115c::1", "web-1.tail1234.ts.net", "web-1"]);
        assert!(!parse_tailscale(r#"{"BackendState":"NeedsLogin","Peer":null}"#).running);
        assert!(parse_tailscale("not json").servers.is_empty());
    }

    #[test]
    fn proxmox_guests_with_their_addresses() {
        let out = r#"@@proxmox
@@list [{"vmid":101,"name":"web","type":"qemu","status":"running","node":"pve1","template":0},{"vmid":200,"name":"dns","type":"lxc","status":"running","node":"pve1"},{"vmid":102,"name":"old","type":"qemu","status":"stopped","node":"pve2"},{"vmid":9000,"name":"tpl","type":"qemu","status":"stopped","node":"pve1","template":1}]
@@vm 101 [{"name":"lo","ip-addresses":[{"ip-address":"127.0.0.1"}]},{"name":"docker0","ip-addresses":[{"ip-address":"172.17.0.1"}]},{"name":"eth0","ip-addresses":[{"ip-address":"fe80::1"},{"ip-address":"2001:db8::5"},{"ip-address":"192.0.2.10"}]}]
@@ct 200 192.0.2.11 fe80::2 "#;
        let g = parse_proxmox(out).unwrap();
        assert_eq!(g.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["dns", "web", "old"]);
        assert_eq!(g[0].host.as_deref(), Some("192.0.2.11"));
        assert_eq!(
            (g[1].host.as_deref(), &g[1].also),
            (Some("192.0.2.10"), &vec!["2001:db8::5".to_string()])
        );
        assert_eq!(
            (g[2].host.as_deref(), g[2].online, g[2].detail.as_str()),
            (None, false, "vm 102 on pve2")
        );
        assert!(parse_proxmox("").is_none());
        assert_eq!(parse_proxmox("@@proxmox\n@@list \n"), Some(vec![]));
        let o = std::process::Command::new("sh")
            .args(["-n", "-c", &proxmox_script()])
            .output()
            .unwrap();
        assert!(o.status.success());
    }
}
