//! Monitor → Connections: who is signed in over SSH (with or without a
//! terminal) and how many network connections each listening port has.
//! One fixed, read-only script.

use crate::error::Result;
use crate::ssh::SshSession;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SshLogin {
    /// The sshd process of this session, to end it.
    pub pid: u32,
    pub user: String,
    /// "pts/0" for a terminal, "notty" for commands and file transfers.
    pub tty: String,
    /// Seconds it has been open, when `ps` says.
    pub secs: Option<u64>,
    /// The address of the computer that connected, when `ss` shows which socket this session holds.
    pub from: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PortUse {
    pub port: u16,
    pub connections: u32,
    /// Distinct addresses connected, busiest first (up to 5).
    pub peers: Vec<String>,
    /// The listening program, when it's visible.
    pub process: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Connections {
    pub ssh: Vec<SshLogin>,
    pub ports: Vec<PortUse>,
    /// Connections this server opened to others.
    pub outgoing: u32,
}

/// The process of a command we run and every parent of it, up to init.
pub const OWN_CHAIN: &str = "p=$$; while [ \"${p:-0}\" -gt 1 ]; do echo \"$p\"; p=$(ps -o ppid= -p \"$p\" | tr -d ' '); done";

pub const SCRIPT: &str = r#"export LC_ALL=C
echo @@sshd
ps -eo pid=,ppid=,etimes=,args= 2>/dev/null | grep -E '[s]shd(-session)?: [^ ]+@(pts/[0-9]+|notty)'
if command -v ss >/dev/null 2>&1; then
  echo @@listen; ss -H -tlnp 2>/dev/null
  echo @@tcp; ss -H -tnp state established 2>/dev/null | head -2000
fi
true"#;

/// "[::1]:22", "203.0.113.5:443", "*:80" → (address, port).
fn address(s: &str) -> Option<(String, u16)> {
    let (host, port) = s.rsplit_once(':')?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let host = host.split('%').next().unwrap_or(host);
    Some((host.trim_start_matches("::ffff:").to_string(), port.parse().ok()?))
}

fn program(line: &str) -> Option<String> {
    let rest = &line[line.find("users:((\"")? + 9..];
    Some(rest[..rest.find('"')?].to_string())
}

pub fn parse(out: &str) -> Connections {
    let mut c = Connections::default();
    let mut section = "";
    let mut listening: BTreeMap<u16, Option<String>> = BTreeMap::new();
    let mut established: Vec<(u16, String)> = Vec::new();
    // Process id → the peer of a socket it holds (sshd's own connections), and each ssh login's parent.
    let mut peer_of: BTreeMap<u32, String> = BTreeMap::new();
    let mut parent: BTreeMap<u32, u32> = BTreeMap::new();
    for line in out.lines() {
        if let Some(s) = line.strip_prefix("@@") {
            section = match s.trim() {
                "sshd" => "sshd",
                "listen" => "listen",
                "tcp" => "tcp",
                _ => "",
            };
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        match section {
            "sshd" => {
                if let Some((user, tty)) = words.iter().skip(4).find_map(|w| w.split_once('@')) {
                    let pid = words[0].parse().unwrap_or(0);
                    parent.insert(pid, words.get(1).and_then(|w| w.parse().ok()).unwrap_or(0));
                    c.ssh.push(SshLogin {
                        pid,
                        user: user.to_string(),
                        tty: tty.to_string(),
                        secs: words.get(2).and_then(|w| w.parse().ok()),
                        from: None,
                    });
                }
            }
            "listen" if words.len() >= 4 => {
                if let Some((_, port)) = address(words[3]) {
                    let name = program(line);
                    let e = listening.entry(port).or_default();
                    if e.is_none() {
                        *e = name;
                    }
                }
            }
            "tcp" if words.len() >= 4 => {
                if let (Some((_, port)), Some((peer, _))) = (address(words[2]), address(words[3])) {
                    for pid in line
                        .split("pid=")
                        .skip(1)
                        .filter_map(|r| r.split(|ch: char| !ch.is_ascii_digit()).next()?.parse::<u32>().ok())
                    {
                        peer_of.entry(pid).or_insert_with(|| peer.clone());
                    }
                    established.push((port, peer));
                }
            }
            _ => {}
        }
    }
    let mut ports: BTreeMap<u16, (u32, BTreeMap<String, u32>)> = BTreeMap::new();
    for (port, peer) in established {
        if listening.contains_key(&port) {
            let e = ports.entry(port).or_default();
            e.0 += 1;
            *e.1.entry(peer).or_default() += 1;
        } else {
            c.outgoing += 1;
        }
    }
    c.ports = ports
        .into_iter()
        .map(|(port, (connections, peers))| {
            let mut peers: Vec<(String, u32)> = peers.into_iter().collect();
            peers.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            let peers: BTreeSet<String> = peers.into_iter().take(5).map(|p| p.0).collect();
            PortUse {
                port,
                connections,
                peers: peers.into_iter().collect(),
                process: listening.get(&port).cloned().flatten(),
            }
        })
        .collect();
    c.ports.sort_by(|a, b| b.connections.cmp(&a.connections).then(a.port.cmp(&b.port)));
    for l in &mut c.ssh {
        // The session process, or the privileged sshd process that spawned it, holds the socket.
        l.from = peer_of
            .get(&l.pid)
            .or_else(|| parent.get(&l.pid).and_then(|p| peer_of.get(p)))
            .cloned();
    }
    c.ssh
        .sort_by(|a, b| (a.tty == "notty").cmp(&(b.tty == "notty")).then(a.user.cmp(&b.user)));
    c
}

impl SshSession {
    /// Root's view when sudo works, so program names are known.
    pub async fn connections(&self) -> Result<Connections> {
        let (o, _) = self.exec_inspect(SCRIPT).await?;
        Ok(parse(&o.stdout))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_ssh_sessions_and_connections_per_port() {
        let out = "@@sshd
  812  800  120 sshd: deploy@pts/0
  990  985   30 sshd-session: deploy@notty
@@listen
LISTEN 0 128 0.0.0.0:22 0.0.0.0:* users:((\"sshd\",pid=1,fd=3))
LISTEN 0 511 [::]:443 [::]:*
@@tcp
0 0 10.0.0.1:22 203.0.113.5:50000 users:((\"sshd\",pid=800,fd=4),(\"sshd\",pid=812,fd=4))
0 0 10.0.0.1:22 198.51.100.20:50001 users:((\"sshd-session\",pid=985,fd=4))
0 0 [::ffff:10.0.0.1]:443 [::ffff:198.51.100.7]:1000
0 0 10.0.0.1:443 198.51.100.7:1001
0 0 10.0.0.1:55000 192.0.2.10:5432
";
        let c = parse(out);
        assert_eq!(
            c.ssh.iter().map(|s| (s.tty.as_str(), s.secs)).collect::<Vec<_>>(),
            [("pts/0", Some(120)), ("notty", Some(30))]
        );
        assert_eq!(c.ssh.iter().map(|s| s.pid).collect::<Vec<_>>(), [812, 990]);
        // The first login holds the socket itself; the second only through its parent process.
        assert_eq!(
            c.ssh.iter().map(|s| s.from.as_deref()).collect::<Vec<_>>(),
            [Some("203.0.113.5"), Some("198.51.100.20")]
        );
        // Port 22 now has two connections too; equal counts sort by port.
        assert_eq!(c.ports[0].port, 22);
        assert_eq!(c.ports[0].process.as_deref(), Some("sshd"));
        assert_eq!(c.ports[1].port, 443);
        assert_eq!(
            (c.ports[1].connections, c.ports[1].peers.clone()),
            (2, vec!["198.51.100.7".to_string()])
        );
        assert_eq!(c.outgoing, 1);
        assert_eq!(parse(""), Connections::default());
    }
}
