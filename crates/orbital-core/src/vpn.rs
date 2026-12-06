//! Monitor → Tunnels: the VPN tunnels a server carries and who is connected
//! through them: WireGuard peers, OpenVPN clients and strongSwan IPsec
//! tunnels (address, how long, how much traffic), plus every tunnel-type
//! network interface. One fixed,
//! read-only script; keys never leave the server (`wg show … dump` is cut down
//! to the peer's public key and counters before anything is printed).

use crate::error::Result;
use crate::ssh::SshSession;
use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TunnelInterface {
    pub name: String,
    /// wireguard, tun, tap, gre, ipip, sit, vxlan, …
    pub kind: String,
    pub up: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TunnelPeer {
    /// "wireguard", "openvpn" or "ipsec".
    pub kind: String,
    /// The interface (WireGuard) or the client's name (OpenVPN).
    pub name: String,
    /// WireGuard: the peer's public key (not secret).
    pub key: Option<String>,
    /// Where it connects from, without the port.
    pub remote: Option<String>,
    pub allowed_ips: Option<String>,
    /// OpenVPN and IPsec: seconds since it connected. WireGuard: seconds since the last handshake (None = never).
    pub since_secs: Option<u64>,
    /// WireGuard: handshake within 3 minutes. OpenVPN: listed means connected.
    pub up: bool,
    pub rx: Option<u64>,
    pub tx: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Tunnels {
    pub interfaces: Vec<TunnelInterface>,
    pub peers: Vec<TunnelPeer>,
}

pub const SCRIPT: &str = r#"export LC_ALL=C
echo "@@now $(date +%s)"
echo @@links
ip -d -o link show 2>/dev/null | grep -E 'wireguard|[[:space:]]tun[[:space:]]|[[:space:]]tap[[:space:]]|gre|ipip|sit |vxlan|ip6tnl|geneve'
echo @@wg
if command -v wg >/dev/null 2>&1; then
  wg show all dump 2>/dev/null | awk -F'\t' 'NF==9 {print $1 "\t" $2 "\t" $4 "\t" $5 "\t" $6 "\t" $7 "\t" $8}'
fi
echo @@ovpn
for f in /var/log/openvpn/*status*.log /var/log/openvpn/status* /run/openvpn-server/status-*.log /run/openvpn/*.status /etc/openvpn/*status*.log /etc/openvpn/server/*status*.log; do
  [ -r "$f" ] || continue
  awk -F'[,\t]' '
    $1=="CLIENT_LIST" { print $2 "\t" $3 "\t" $6 "\t" $7 "\t" $9; next }
    /^Common Name,Real Address,Bytes Received/ { v1=1; next }
    /^ROUTING TABLE|^ROUTING_TABLE|^GLOBAL STATS/ { v1=0 }
    v1 && NF>=5 { cmd = "date -d \"" $5 "\" +%s 2>/dev/null"; cmd | getline t; close(cmd); print $1 "\t" $2 "\t" $3 "\t" $4 "\t" t }
  ' "$f" 2>/dev/null
done
command -v swanctl >/dev/null 2>&1 && { echo @@swanctl; swanctl --list-sas 2>/dev/null; }
command -v ipsec >/dev/null 2>&1 && { echo @@ipsec; ipsec statusall 2>/dev/null; }
true"#;

/// "30s", "3 hours", "an hour" → seconds.
fn seconds_of(n: &str, unit: &str) -> Option<u64> {
    let n: u64 = n.parse().ok()?;
    let per = match unit.trim_end_matches('s') {
        "second" => 1,
        "minute" => 60,
        "hour" => 3600,
        "day" => 86400,
        "week" => 7 * 86400,
        _ => return None,
    };
    Some(n * per)
}

fn number_before(line: &str, word: &str) -> Option<u64> {
    let i = line.find(word)?;
    line[..i]
        .split(|c: char| !c.is_ascii_digit())
        .rfind(|w| !w.is_empty())?
        .parse()
        .ok()
}

/// strongSwan's `swanctl --list-sas`: one block per IKE_SA, its children indented under it.
fn parse_swanctl(text: &str) -> Vec<TunnelPeer> {
    let mut peers: Vec<TunnelPeer> = Vec::new();
    for line in text.lines() {
        let l = line.trim_end();
        let t = l.trim_start();
        if !l.starts_with(' ') && l.contains(": #") && l.contains("ESTABLISHED") {
            let name = l.split(':').next().unwrap_or("").to_string();
            peers.push(TunnelPeer {
                kind: "ipsec".into(),
                name,
                key: None,
                remote: None,
                allowed_ips: None,
                since_secs: None,
                up: true,
                rx: None,
                tx: None,
            });
            continue;
        }
        let Some(p) = peers.last_mut() else { continue };
        if let Some(rest) = t.strip_prefix("remote ") {
            if let Some((_, addr)) = rest.split_once(" @ ") {
                p.remote = host_of(addr.trim().split('[').next().unwrap_or(""));
            } else if rest.contains('/') && !rest.contains(' ') {
                // A child's traffic selector: "remote 10.1.0.0/24".
                p.allowed_ips = Some(match p.allowed_ips.take() {
                    Some(a) => format!("{a}, {}", rest.trim()),
                    None => rest.trim().to_string(),
                });
            }
        } else if let Some(rest) = t.strip_prefix("established ") {
            p.since_secs = rest.split('s').next().and_then(|n| n.trim().parse().ok());
        } else if t.starts_with("in ") && t.contains(" bytes") {
            p.rx = Some(p.rx.unwrap_or(0) + number_before(t, " bytes").unwrap_or(0));
        } else if t.starts_with("out ") && t.contains(" bytes") {
            p.tx = Some(p.tx.unwrap_or(0) + number_before(t, " bytes").unwrap_or(0));
        }
    }
    peers
}

/// The older `ipsec statusall`: "name[1]: ESTABLISHED 3 hours ago, 192.0.2.1[x]...198.51.100.5[y]".
fn parse_ipsec(text: &str) -> Vec<TunnelPeer> {
    let mut peers: Vec<TunnelPeer> = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if let Some((head, rest)) = t.split_once("]: ESTABLISHED ") {
            let name = head.rsplit_once('[').map(|x| x.0).unwrap_or(head).to_string();
            let mut w = rest.split_whitespace();
            let since = match (w.next(), w.next()) {
                (Some("an"), Some(u)) | (Some("a"), Some(u)) => seconds_of("1", u),
                (Some(n), Some(u)) => seconds_of(n, u),
                _ => None,
            };
            let remote = rest.split("...").nth(1).and_then(|r| r.split('[').next()).and_then(host_of);
            peers.push(TunnelPeer {
                kind: "ipsec".into(),
                name,
                key: None,
                remote,
                allowed_ips: None,
                since_secs: since,
                up: true,
                rx: None,
                tx: None,
            });
        } else if let Some(p) = peers.last_mut() {
            if let Some((_, to)) = t.split_once(" === ") {
                p.allowed_ips = Some(match p.allowed_ips.take() {
                    Some(a) => format!("{a}, {}", to.trim()),
                    None => to.trim().to_string(),
                });
            } else if t.contains("bytes_i") && t.contains("bytes_o") {
                p.rx = Some(p.rx.unwrap_or(0) + number_before(t, " bytes_i").unwrap_or(0));
                p.tx = Some(p.tx.unwrap_or(0) + number_before(t, " bytes_o").unwrap_or(0));
            }
        }
    }
    peers
}

/// "203.0.113.5:51820", "[2001:db8::1]:51820", "(none)" → the address alone.
fn host_of(s: &str) -> Option<String> {
    let s = s.trim();
    if s.is_empty() || s == "(none)" {
        return None;
    }
    if let Some(rest) = s.strip_prefix('[') {
        return rest.split(']').next().map(String::from);
    }
    match s.rsplit_once(':') {
        Some((h, p)) if !h.contains(':') && p.chars().all(|c| c.is_ascii_digit()) => Some(h.to_string()),
        _ => Some(s.to_string()),
    }
}

pub fn parse(out: &str) -> Tunnels {
    let mut t = Tunnels::default();
    let mut section = "";
    let mut now: u64 = 0;
    let (mut swanctl, mut ipsec) = (String::new(), String::new());
    for line in out.lines() {
        if let Some(s) = line.strip_prefix("@@") {
            let s = s.trim();
            if let Some(n) = s.strip_prefix("now ") {
                now = n.trim().parse().unwrap_or(0);
                continue;
            }
            section = match s {
                "links" => "links",
                "wg" => "wg",
                "ovpn" => "ovpn",
                "swanctl" => "swanctl",
                "ipsec" => "ipsec",
                _ => "",
            };
            continue;
        }
        match section {
            "links" => {
                // "5: wg0: <POINTOPOINT,NOARP,UP,LOWER_UP> mtu 1420 … \    wireguard addrgenmode none …"
                let mut words = line.split_whitespace();
                let name = words
                    .nth(1)
                    .map(|n| n.trim_end_matches(':').split('@').next().unwrap_or("").to_string())
                    .unwrap_or_default();
                let flags = line.split('<').nth(1).and_then(|f| f.split('>').next()).unwrap_or("");
                let kind = ["wireguard", "geneve", "vxlan", "ip6tnl", "ipip", "gre", "sit", "tun", "tap"]
                    .iter()
                    .find(|k| line.split_whitespace().any(|w| w == **k))
                    .copied();
                if let (false, Some(kind)) = (name.is_empty(), kind) {
                    t.interfaces.push(TunnelInterface {
                        name,
                        kind: kind.to_string(),
                        up: flags.split(',').any(|f| f == "UP"),
                    });
                }
            }
            "wg" => {
                let f: Vec<&str> = line.split('\t').collect();
                if f.len() >= 7 {
                    let handshake: u64 = f[4].parse().unwrap_or(0);
                    let since = (handshake > 0 && now >= handshake).then(|| now - handshake);
                    t.peers.push(TunnelPeer {
                        kind: "wireguard".into(),
                        name: f[0].to_string(),
                        key: Some(f[1].to_string()),
                        remote: host_of(f[2]),
                        allowed_ips: Some(f[3].to_string()).filter(|a| a != "(none)" && !a.is_empty()),
                        since_secs: since,
                        up: since.is_some_and(|s| s <= 180),
                        rx: f[5].parse().ok(),
                        tx: f[6].parse().ok(),
                    });
                }
            }
            "ovpn" => {
                let f: Vec<&str> = line.split('\t').collect();
                if f.len() >= 5 && !f[0].is_empty() {
                    let at: u64 = f[4].trim().parse().unwrap_or(0);
                    t.peers.push(TunnelPeer {
                        kind: "openvpn".into(),
                        name: f[0].to_string(),
                        key: None,
                        remote: host_of(f[1]),
                        allowed_ips: None,
                        since_secs: (at > 0 && now >= at).then(|| now - at),
                        up: true,
                        rx: f[2].trim().parse().ok(),
                        tx: f[3].trim().parse().ok(),
                    });
                }
            }
            "swanctl" => {
                swanctl.push_str(line);
                swanctl.push('\n');
            }
            "ipsec" => {
                ipsec.push_str(line);
                ipsec.push('\n');
            }
            _ => {}
        }
    }
    // swanctl is the current interface; the older `ipsec statusall` fills in where it says nothing.
    let mut sas = parse_swanctl(&swanctl);
    if sas.is_empty() {
        sas = parse_ipsec(&ipsec);
    }
    t.peers.extend(sas);
    t.peers.sort_by(|a, b| b.up.cmp(&a.up).then(a.name.cmp(&b.name)));
    t
}

impl SshSession {
    /// Root's view when sudo works (`wg` needs it); otherwise only the interfaces and OpenVPN status files the login can read.
    pub async fn tunnels(&self) -> Result<Tunnels> {
        let (o, _) = self.exec_inspect(SCRIPT).await?;
        Ok(parse(&o.stdout))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUT: &str = "@@now 1800000000
@@links
5: wg0: <POINTOPOINT,NOARP,UP,LOWER_UP> mtu 1420 qdisc noqueue state UNKNOWN mode DEFAULT group default qlen 1000\\    link/none  promiscuity 0 minmtu 0 maxmtu 2147483552 \\    wireguard addrgenmode none numtxqueues 1
6: tun0: <POINTOPOINT,MULTICAST,NOARP,UP,LOWER_UP> mtu 1500 qdisc fq_codel state UNKNOWN mode DEFAULT group default qlen 500\\    link/none  promiscuity 0 \\    tun type tun pi off vnet_hdr off persist off addrgenmode random
7: gre1@NONE: <POINTOPOINT,NOARP> mtu 1476 qdisc noop state DOWN mode DEFAULT group default qlen 1000\\    link/gre 0.0.0.0 brd 0.0.0.0 promiscuity 0 \\    gre remote any local any ttl inherit
@@wg
wg0\tPEERKEY1=\t203.0.113.5:51820\t10.8.0.2/32\t1799999940\t1048576\t2097152
wg0\tPEERKEY2=\t(none)\t10.8.0.3/32\t0\t0\t0
wg0\tPEERKEY3=\t[2001:db8::7]:4000\t10.8.0.4/32\t1799990000\t5\t6
@@ovpn
alex\t198.51.100.7:51000\t3000\t4000\t1799996400
";

    #[test]
    fn reads_interfaces_wireguard_peers_and_openvpn_clients() {
        let t = parse(&OUT.replace("\\t", "\t"));
        let names: Vec<_> = t.interfaces.iter().map(|i| (i.name.as_str(), i.kind.as_str(), i.up)).collect();
        assert_eq!(names, [("wg0", "wireguard", true), ("tun0", "tun", true), ("gre1", "gre", false)]);
        assert_eq!(t.peers.len(), 4);
        let p1 = t.peers.iter().find(|p| p.key.as_deref() == Some("PEERKEY1=")).unwrap();
        assert_eq!((p1.remote.as_deref(), p1.since_secs, p1.up), (Some("203.0.113.5"), Some(60), true));
        assert_eq!(
            (p1.rx, p1.tx, p1.allowed_ips.as_deref()),
            (Some(1048576), Some(2097152), Some("10.8.0.2/32"))
        );
        let never = t.peers.iter().find(|p| p.key.as_deref() == Some("PEERKEY2=")).unwrap();
        assert_eq!((never.remote.clone(), never.since_secs, never.up), (None, None, false));
        let old = t.peers.iter().find(|p| p.key.as_deref() == Some("PEERKEY3=")).unwrap();
        assert_eq!((old.remote.as_deref(), old.up), (Some("2001:db8::7"), false));
        let vpn = t.peers.iter().find(|p| p.kind == "openvpn").unwrap();
        assert_eq!(
            (vpn.name.as_str(), vpn.remote.as_deref(), vpn.since_secs, vpn.up),
            ("alex", Some("198.51.100.7"), Some(3600), true)
        );
        // Connected ones first.
        assert!(t.peers[0].up && t.peers[1].up && !t.peers[2].up);
    }

    #[test]
    fn reads_ipsec_from_swanctl_and_from_the_older_command() {
        let swan = "@@now 1800000000\n@@swanctl
site-to-site: #1, ESTABLISHED, IKEv2, 1a2b3c4d5e6f7a8b_i* 8b7a6f5e4d3c2b1a_r
  local  'gw1.example.com' @ 192.0.2.1[4500]
  remote 'gw2.example.com' @ 198.51.100.5[4500]
  AES_CBC-256/HMAC_SHA2_256_128/PRF_HMAC_SHA2_256/MODP_2048
  established 3600s ago, rekeying in 10000s
  site-to-site: #1, reqid 1, INSTALLED, TUNNEL, ESP:AES_CBC-256/HMAC_SHA2_256_128
    installed 3600s ago, rekeying in 3000s, expires in 4000s
    in  c1234567,  12345 bytes,    100 packets,     5s ago
    out c7654321,  54321 bytes,    120 packets,     3s ago
    local  10.0.0.0/24
    remote 10.1.0.0/24
";
        let t = parse(swan);
        assert_eq!(t.peers.len(), 1);
        let p = &t.peers[0];
        assert_eq!(
            (p.kind.as_str(), p.name.as_str(), p.remote.as_deref(), p.since_secs),
            ("ipsec", "site-to-site", Some("198.51.100.5"), Some(3600))
        );
        assert_eq!(
            (p.rx, p.tx, p.allowed_ips.as_deref(), p.up),
            (Some(12345), Some(54321), Some("10.1.0.0/24"), true)
        );

        let old = "@@now 1800000000\n@@ipsec
Security Associations (1 up, 0 connecting):
 site-to-site[1]: ESTABLISHED 3 hours ago, 192.0.2.1[192.0.2.1]...198.51.100.5[198.51.100.5]
 site-to-site{1}:  INSTALLED, TUNNEL, reqid 1, ESP SPIs: c1234567_i c7654321_o
 site-to-site{1}:  AES_CBC_256/HMAC_SHA2_256_128, 12345 bytes_i (100 pkts, 5s ago), 54321 bytes_o (120 pkts, 3s ago), rekeying in 40 minutes
 site-to-site{1}:   10.0.0.0/24 === 10.1.0.0/24
";
        let t = parse(old);
        let p = &t.peers[0];
        assert_eq!(
            (p.name.as_str(), p.remote.as_deref(), p.since_secs, p.rx, p.tx),
            ("site-to-site", Some("198.51.100.5"), Some(3 * 3600), Some(12345), Some(54321))
        );
        assert_eq!(p.allowed_ips.as_deref(), Some("10.1.0.0/24"));
        // swanctl wins when both answer; nothing printed gives nothing.
        assert_eq!(parse(&format!("{swan}{old}")).peers.len(), 1);
        assert!(parse("@@ipsec\nSecurity Associations (0 up, 0 connecting):\n  none\n")
            .peers
            .is_empty());
    }

    #[test]
    fn nothing_printed_gives_nothing() {
        assert_eq!(parse(""), Tunnels::default());
        assert_eq!(parse("@@now x\n@@links\n@@wg\n@@ovpn\n"), Tunnels::default());
    }

    #[test]
    fn the_script_never_prints_keys_and_runs_under_sh() {
        // Only the peer public key ($2), endpoint, allowed ips, handshake and counters are printed: not $3 (preshared) and no interface lines.
        let wg = SCRIPT.lines().find(|l| l.contains("NF==9")).expect("the WireGuard line");
        assert!(!wg.contains("$3"));
        assert!(!SCRIPT.to_lowercase().contains("private") && !SCRIPT.contains("wg showconf"));
        let o = std::process::Command::new("sh").arg("-n").arg("-c").arg(SCRIPT).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let o = std::process::Command::new("sh").arg("-c").arg(SCRIPT).output().unwrap();
        assert!(String::from_utf8_lossy(&o.stdout).contains("@@now "));
    }
}
