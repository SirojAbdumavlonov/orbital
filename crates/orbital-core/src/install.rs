//! "You may try": software Orbital has a tab for, installed from the server's
//! own package repositories (apt, dnf or yum) and started. A fixed list with
//! fixed package names; nothing from the user goes into the script.

use crate::error::{Error, Result};
use serde::Serialize;

pub struct Installable {
    /// The tool id in `tools::CATALOG` (the tab it unlocks).
    pub id: &'static str,
    pub hint: &'static str,
    apt: &'static [&'static str],
    dnf: &'static [&'static str],
    /// Run after the packages are in (first-time setup).
    after: &'static str,
    /// Services to enable and start; the first one that exists.
    services: &'static [&'static str],
    /// Needs port 80 (a second web server would fail to start).
    web: bool,
}

pub const INSTALLABLE: &[Installable] = &[
    Installable {
        id: "docker",
        hint: "Run apps in containers; manage them, their logs and Compose files here",
        apt: &["docker.io"],
        dnf: &["moby-engine"],
        // Compose (the Stacks tab and Apps) is a separate package; try the usual names.
        after: COMPOSE_AFTER,
        services: &["docker"],
        web: false,
    },
    Installable {
        id: "podman",
        hint: "Containers without a background service, with the docker command; no Stacks or Apps",
        apt: &["podman", "podman-docker"],
        dnf: &["podman", "podman-docker"],
        // Otherwise every docker command says that it is really Podman.
        after: "mkdir -p /etc/containers && touch /etc/containers/nodocker",
        services: &[],
        web: false,
    },
    Installable {
        id: "nginx",
        hint: "Web server and reverse proxy; then New website and HTTPS in two clicks",
        apt: &["nginx"],
        dnf: &["nginx"],
        after: "",
        services: &["nginx"],
        web: true,
    },
    Installable {
        id: "postgresql",
        hint: "Database; see databases, sizes and connections, back them up",
        apt: &["postgresql"],
        dnf: &["postgresql-server"],
        after: "if command -v postgresql-setup >/dev/null 2>&1 && [ ! -d /var/lib/pgsql/data/base ]; then postgresql-setup --initdb; fi",
        services: &["postgresql"],
        web: false,
    },
    Installable {
        id: "mysql",
        hint: "MariaDB (MySQL-compatible) database, with one-click backups",
        apt: &["mariadb-server"],
        dnf: &["mariadb-server"],
        after: "",
        services: &["mariadb", "mysql"],
        web: false,
    },
    Installable {
        id: "redis",
        hint: "In-memory cache and queue; memory, keys and hit rate at a glance",
        apt: &["redis-server"],
        dnf: &["redis"],
        after: "",
        services: &["redis-server", "redis"],
        web: false,
    },
    Installable {
        id: "certbot",
        hint: "Free HTTPS certificates from Let's Encrypt, renewed automatically",
        apt: &["certbot", "python3-certbot-nginx"],
        dnf: &["certbot", "python3-certbot-nginx"],
        after: "",
        services: &[],
        web: false,
    },
    Installable {
        id: "fail2ban",
        hint: "Bans addresses that keep failing to sign in over SSH",
        apt: &["fail2ban"],
        dnf: &["fail2ban"],
        after: "",
        services: &["fail2ban"],
        web: false,
    },
    Installable {
        id: "ufw",
        hint: "A simple firewall; installed off, turn it on from its tab with a lock-out check",
        apt: &["ufw"],
        dnf: &["ufw"],
        after: "",
        services: &[],
        web: false,
    },
    Installable {
        id: "firewalld",
        hint: "The firewall of RHEL, Rocky, Alma and Fedora; turn it on from its tab with a lock-out check",
        apt: &["firewalld"],
        dnf: &["firewalld"],
        // Debian's package starts it at once, before anyone checked that SSH stays open.
        after: "systemctl disable --now firewalld >/dev/null 2>&1 || true",
        services: &[],
        web: false,
    },
    Installable {
        id: "haproxy",
        hint: "Load balancer; backends, servers and their state",
        apt: &["haproxy"],
        dnf: &["haproxy"],
        after: "",
        services: &["haproxy"],
        web: false,
    },
    Installable {
        id: "apache",
        hint: "Apache web server; sites, virtual hosts and modules",
        apt: &["apache2"],
        dnf: &["httpd"],
        after: "",
        services: &["apache2", "httpd"],
        web: true,
    },
    Installable {
        id: "caddy",
        hint: "Web server with automatic HTTPS; one Caddyfile for every site",
        apt: &["caddy"],
        dnf: &["caddy"],
        after: "",
        services: &["caddy"],
        web: true,
    },
    Installable {
        id: "php-fpm",
        hint: "Runs PHP apps (WordPress, Laravel) behind nginx or Apache",
        apt: &["php-fpm", "php-mysql", "php-curl", "php-xml", "php-mbstring", "php-zip", "php-gd"],
        dnf: &["php-fpm", "php-mysqlnd", "php-xml", "php-mbstring", "php-gd"],
        // Debian names the unit after the version (php8.2-fpm); start whichever came.
        after: "for u in $(systemctl list-unit-files 'php*-fpm.service' --no-legend 2>/dev/null | awk '{print $1}'); do systemctl enable --now \"$u\" && break; done",
        services: &[],
        web: false,
    },
    Installable {
        id: "nodejs",
        hint: "JavaScript runtime and npm, for Node apps and Deploy builds",
        apt: &["nodejs", "npm"],
        dnf: &["nodejs", "npm"],
        after: "",
        services: &[],
        web: false,
    },
    Installable {
        id: "memcached",
        hint: "Simple in-memory cache for PHP and Python apps; listens on 127.0.0.1",
        apt: &["memcached"],
        dnf: &["memcached"],
        after: "",
        services: &["memcached"],
        web: false,
    },
    Installable {
        id: "supervisor",
        hint: "Keeps workers and queue consumers running; programs in /etc/supervisor/conf.d",
        apt: &["supervisor"],
        dnf: &["supervisor"],
        after: "",
        services: &["supervisor", "supervisord"],
        web: false,
    },
    Installable {
        id: "chrony",
        hint: "Keeps the clock right (certificates, logs and 2FA codes depend on it)",
        apt: &["chrony"],
        dnf: &["chrony"],
        after: "",
        services: &["chrony", "chronyd"],
        web: false,
    },
    Installable {
        id: "auto-updates",
        hint: "Installs security updates every day on its own (unattended-upgrades or dnf-automatic)",
        apt: &["unattended-upgrades"],
        dnf: &["dnf-automatic"],
        after: AUTO_UPDATES_AFTER,
        services: &["unattended-upgrades"],
        web: false,
    },
    Installable {
        id: "wireguard",
        hint: "Fast VPN; tools installed, write /etc/wireguard/wg0.conf, then start wg-quick@wg0",
        apt: &["wireguard-tools"],
        dnf: &["wireguard-tools"],
        after: "",
        services: &[],
        web: false,
    },
    Installable {
        id: "node-exporter",
        hint: "Server metrics for Prometheus on port 9100; keep that port closed except to Prometheus",
        apt: &["prometheus-node-exporter"],
        dnf: &["golang-github-prometheus-node-exporter"],
        after: "",
        services: &["prometheus-node-exporter", "node_exporter"],
        web: false,
    },
    Installable {
        id: "git",
        hint: "Version control; the Deploy tab pulls your apps with it",
        apt: &["git"],
        dnf: &["git"],
        after: "",
        services: &[],
        web: false,
    },
    Installable {
        id: "tmux",
        hint: "Terminals that keep running when you disconnect (the tmux button in Terminal)",
        apt: &["tmux"],
        dnf: &["tmux"],
        after: "",
        services: &[],
        web: false,
    },
    Installable {
        id: "mosh",
        hint: "Terminals that go on when your network drops or changes (needs UDP ports 60000 to 61000 open; on RHEL also the EPEL repository)",
        apt: &["mosh"],
        dnf: &["mosh"],
        after: "",
        services: &[],
        web: false,
    },
    Installable {
        id: "htop",
        hint: "A live process viewer for the terminal",
        apt: &["htop"],
        dnf: &["htop"],
        after: "",
        services: &[],
        web: false,
    },
    Installable {
        id: "rclone",
        hint: "Copy backups to S3, Google Drive and other storage",
        apt: &["rclone"],
        dnf: &["rclone"],
        after: "",
        services: &[],
        web: false,
    },
    Installable {
        id: "restic",
        hint: "Encrypted, deduplicated backups (on RHEL it needs the EPEL repository)",
        apt: &["restic"],
        dnf: &["restic"],
        after: "",
        services: &[],
        web: false,
    },
    Installable {
        id: "rabbitmq",
        hint: "Message queue for apps and workers",
        apt: &["rabbitmq-server"],
        dnf: &["rabbitmq-server"],
        after: "",
        services: &["rabbitmq-server"],
        web: false,
    },
    Installable {
        id: "mosquitto",
        hint: "Lightweight MQTT broker for devices and sensors",
        apt: &["mosquitto"],
        dnf: &["mosquitto"],
        after: "",
        services: &["mosquitto"],
        web: false,
    },
    Installable {
        id: "varnish",
        hint: "HTTP cache in front of a web app (port 6081)",
        apt: &["varnish"],
        dnf: &["varnish"],
        after: "",
        services: &["varnish"],
        web: false,
    },
    Installable {
        id: "squid",
        hint: "Forward proxy; keep port 3128 closed to the internet",
        apt: &["squid"],
        dnf: &["squid"],
        after: "",
        services: &["squid"],
        web: false,
    },
    Installable {
        id: "netdata",
        hint: "Live charts of everything on the server; keep port 19999 closed to the internet",
        apt: &["netdata"],
        dnf: &["netdata"],
        after: "",
        services: &["netdata"],
        web: false,
    },
];

/// After Docker: the Compose plugin, under whichever name this system packages it.
/// After Docker: its plugins (Compose, Buildx), as below.
const COMPOSE_AFTER: &str = PLUGINS_CORE;

/// podman-docker conflicts with Docker's packages, and apt would remove Docker to install it.
const PODMAN_GUARD: &str = r#"if p=$(command -v docker 2>/dev/null) && ! head -c 1000 "$p" | grep -aqi podman; then echo "Docker is installed here. Podman's docker command would replace it, so Orbital leaves it alone." >&2; exit 2; fi
"#;

/// Installs Docker's missing CLI plugins with the packages that match how
/// Docker came: Docker's own repository (docker-ce) ships
/// docker-compose-plugin and docker-buildx-plugin; Debian and Ubuntu's
/// docker.io has docker-compose-v2 and docker-buildx; Fedora's moby-engine has
/// docker-compose and docker-buildx. Only names the repositories know are
/// asked for. Fixed text: nothing from the user goes in.
const PLUGINS_CORE: &str = r#"ce=0
{ dpkg -s docker-ce >/dev/null 2>&1 || rpm -q docker-ce >/dev/null 2>&1; } && ce=1
need=""
docker compose version >/dev/null 2>&1 || need="compose"
docker buildx version >/dev/null 2>&1 || need="$need buildx"
if [ -n "$need" ]; then
  if command -v apt-get >/dev/null 2>&1; then
    if [ $ce = 1 ]; then c=docker-compose-plugin; b=docker-buildx-plugin; else c=docker-compose-v2; b=docker-buildx; fi
    want=""
    case "$need" in *compose*) apt-cache show "$c" >/dev/null 2>&1 && want="$c" || { apt-cache show docker-compose-plugin >/dev/null 2>&1 && want=docker-compose-plugin; };; esac
    case "$need" in *buildx*) apt-cache show "$b" >/dev/null 2>&1 && want="$want $b" || { apt-cache show docker-buildx-plugin >/dev/null 2>&1 && want="$want docker-buildx-plugin"; };; esac
    [ -n "$want" ] && DEBIAN_FRONTEND=noninteractive apt-get install -y -q -o APT::Status-Fd=1 $want || true
  elif command -v dnf >/dev/null 2>&1 || command -v yum >/dev/null 2>&1; then
    pm=$(command -v dnf || command -v yum)
    if [ $ce = 1 ]; then c=docker-compose-plugin; b=docker-buildx-plugin; else c=docker-compose; b=docker-buildx; fi
    case "$need" in *compose*) "$pm" install -y "$c" || "$pm" install -y docker-compose-plugin || true;; esac
    case "$need" in *buildx*) "$pm" install -y "$b" || "$pm" install -y docker-buildx-plugin || true;; esac
  fi
fi"#;

/// Just the plugins, for a server whose Docker is there without them
/// (Docker CE installed with only docker-ce and docker-ce-cli, say). Fails
/// when Compose still doesn't work, saying which repository was used.
pub fn plugins_script() -> String {
    let head = r#"set -e
export LC_ALL=C
command -v docker >/dev/null 2>&1 || { echo "Docker isn't installed on this server." >&2; exit 2; }
if docker --version 2>/dev/null | grep -qi '^podman'; then echo "This server runs Podman. Stacks and Apps need Docker Compose, which needs Docker." >&2; exit 2; fi
echo '@@progress 2'
if command -v apt-get >/dev/null 2>&1; then DEBIAN_FRONTEND=noninteractive apt-get update -q; fi
echo '@@progress 10'
"#;
    let tail = r#"
echo '@@progress 96'
if ! docker compose version; then echo "Docker Compose still isn't available: this server's repositories have no package for it." >&2; exit 3; fi
docker buildx version 2>/dev/null || echo "Buildx: not available from these repositories (only needed to build images)."
"#;
    format!("{head}{PLUGINS_CORE}{tail}")
}

/// What's there: Docker, its Compose and Buildx plugins, and where Docker came from.
pub const PLUGINS_CHECK: &str = r#"command -v docker >/dev/null 2>&1 || { echo @@nodocker; exit 0; }
# podman-compose isn't Docker Compose: Stacks and Apps can't use it.
if docker --version 2>/dev/null | grep -qi '^podman'; then echo "@@source podman"; echo "@@version $(podman version --format '{{.Client.Version}}' 2>/dev/null)"; exit 0; fi
docker compose version >/dev/null 2>&1 && echo @@compose
docker buildx version >/dev/null 2>&1 && echo @@buildx
if dpkg -s docker-ce >/dev/null 2>&1 || rpm -q docker-ce >/dev/null 2>&1; then echo "@@source docker-ce"
elif dpkg -s docker.io >/dev/null 2>&1; then echo "@@source docker.io"
elif rpm -q moby-engine >/dev/null 2>&1; then echo "@@source moby-engine"; fi
echo "@@version $(docker version --format '{{.Client.Version}}' 2>/dev/null)"
true"#;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerPlugins {
    pub docker: bool,
    pub compose: bool,
    pub buildx: bool,
    /// "docker-ce" (Docker's own repository), "docker.io" (Debian/Ubuntu), "moby-engine" (Fedora), or "".
    pub source: String,
    pub version: String,
}

pub fn parse_plugins(out: &str) -> DockerPlugins {
    let mut p = DockerPlugins {
        docker: !out.contains("@@nodocker"),
        ..Default::default()
    };
    for l in out.lines().map(str::trim) {
        match l {
            "@@compose" => p.compose = true,
            "@@buildx" => p.buildx = true,
            _ => {
                if let Some(v) = l.strip_prefix("@@source ") {
                    p.source = v.trim().to_string();
                } else if let Some(v) = l.strip_prefix("@@version") {
                    p.version = v.trim().to_string();
                }
            }
        }
    }
    p
}

/// Daily security updates on: apt's periodic settings, or dnf-automatic's timer.
const AUTO_UPDATES_AFTER: &str = "if [ -d /etc/apt/apt.conf.d ] && command -v unattended-upgrade >/dev/null 2>&1; then\n  printf 'APT::Periodic::Update-Package-Lists \"1\";\\nAPT::Periodic::Unattended-Upgrade \"1\";\\n' > /etc/apt/apt.conf.d/20auto-upgrades\nfi\nif systemctl list-unit-files dnf-automatic-install.timer >/dev/null 2>&1; then systemctl enable --now dnf-automatic-install.timer || true; fi";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallOption {
    pub id: String,
    pub name: String,
    pub category: String,
    pub hint: String,
    /// Package names for apt / dnf, to show before installing.
    pub apt: Vec<String>,
    pub dnf: Vec<String>,
}

/// The list for the "+" menu, names from the tool catalogue.
pub fn options() -> Vec<InstallOption> {
    INSTALLABLE
        .iter()
        .filter_map(|i| {
            let t = crate::tools::CATALOG.iter().find(|t| t.id == i.id)?;
            Some(InstallOption {
                id: i.id.into(),
                name: t.name.into(),
                category: t.category.into(),
                hint: i.hint.into(),
                apt: i.apt.iter().map(|s| s.to_string()).collect(),
                dnf: i.dnf.iter().map(|s| s.to_string()).collect(),
            })
        })
        .collect()
}

pub fn find(id: &str) -> Result<&'static Installable> {
    INSTALLABLE
        .iter()
        .find(|i| i.id == id)
        .ok_or_else(|| Error::InvalidInput(format!("Orbital doesn't install {id:?}")))
}

/// The install script (run as root): packages, first-time setup, start the service.
/// It reports how far it got for the progress ring in the "+" window:
/// `@@progress N` lines between phases, apt's own percentages
/// (`APT::Status-Fd=1`: `dlstatus:` downloading, `pmstatus:` installing), and
/// dnf/yum's package counts; the UI reads them (src/lib/installProgress.ts).
pub fn script(i: &Installable) -> String {
    let guard = if i.id == "podman" { PODMAN_GUARD } else { "" };
    let mut s = format!(
        "set -e\n{guard}echo '@@progress 2'\nif command -v apt-get >/dev/null 2>&1; then\n  export DEBIAN_FRONTEND=noninteractive\n  apt-get update -q\n  echo '@@progress 10'\n  apt-get install -y -q -o APT::Status-Fd=1 {apt}\nelif command -v dnf >/dev/null 2>&1; then\n  echo '@@progress 10'\n  dnf install -y {dnf}\nelif command -v yum >/dev/null 2>&1; then\n  echo '@@progress 10'\n  yum install -y {dnf}\nelse\n  echo 'This server has neither apt nor dnf; install it with its own package manager.' >&2; exit 2\nfi\necho '@@progress 92'\n",
        apt = i.apt.join(" "),
        dnf = i.dnf.join(" ")
    );
    if !i.after.is_empty() {
        s.push_str(i.after);
        s.push('\n');
    }
    if !i.services.is_empty() {
        s.push_str("echo '@@progress 96'\n");
        s.push_str(&format!(
            "for u in {}; do if systemctl list-unit-files \"$u.service\" >/dev/null 2>&1 && systemctl cat \"$u.service\" >/dev/null 2>&1; then systemctl enable --now \"$u\"; break; fi; done\n",
            i.services.join(" ")
        ));
    }
    s
}

/// Lock-out style check before a second web server: is port 80 taken? Prints the listener.
pub const PORT80_CHECK: &str = "ss -Hltnp 2>/dev/null | awk '$4 ~ /[:.]80$/' | head -3";

pub fn needs_port80(i: &Installable) -> bool {
    i.web
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_installable_has_a_tab_and_a_fixed_script() {
        assert_eq!(options().len(), INSTALLABLE.len(), "each id is in tools::CATALOG");
        for i in INSTALLABLE {
            let s = script(i);
            assert!(s.contains("apt-get install -y -q") && s.contains("dnf install -y"), "{s}");
            assert!(
                s.contains("APT::Status-Fd=1") && s.contains("@@progress 10") && s.contains("@@progress 92"),
                "progress for the ring: {s}"
            );
            for p in i.apt.iter().chain(i.dnf) {
                assert!(p.chars().all(|c| c.is_ascii_alphanumeric() || "-.".contains(c)), "{p}");
            }
        }
        let pg = script(find("postgresql").unwrap());
        assert!(
            pg.contains("postgresql-setup --initdb") && pg.contains("for u in postgresql;"),
            "{pg}"
        );
        assert!(
            script(find("ufw").unwrap()).lines().all(|l| !l.contains("enable --now")),
            "ufw is installed off"
        );
        assert!(find("mongodb").is_err() && find("x; reboot").is_err());
        let d = script(find("docker").unwrap());
        assert!(d.contains("docker-compose-v2") && d.contains("docker compose version"), "{d}");
        let a = script(find("auto-updates").unwrap());
        assert!(a.contains("20auto-upgrades") && a.contains("dnf-automatic-install.timer"), "{a}");
        assert!(script(find("php-fpm").unwrap()).contains("php*-fpm.service"));
        assert!(
            script(find("wireguard").unwrap()).lines().all(|l| !l.contains("enable --now")),
            "WireGuard waits for its config"
        );
        assert!(needs_port80(find("apache").unwrap()) && !needs_port80(find("redis").unwrap()));
    }

    #[test]
    fn script_is_valid_sh() {
        for i in INSTALLABLE {
            let out = std::process::Command::new("sh")
                .arg("-n")
                .arg("-c")
                .arg(script(i))
                .output()
                .unwrap();
            assert!(out.status.success(), "{}: {}", i.id, String::from_utf8_lossy(&out.stderr));
        }
    }

    #[test]
    fn docker_plugins_by_where_docker_came_from() {
        let p = plugins_script();
        assert!(
            p.contains("docker-compose-plugin") && p.contains("docker-buildx-plugin"),
            "Docker CE names"
        );
        assert!(
            p.contains("docker-compose-v2") && p.contains("docker-buildx"),
            "Debian/Ubuntu names"
        );
        assert!(p.contains("@@progress 10") && p.contains("docker compose version"));
        for sc in [p.clone(), PLUGINS_CHECK.to_string(), script(find("docker").unwrap())] {
            let o = std::process::Command::new("sh").arg("-n").arg("-c").arg(&sc).output().unwrap();
            assert!(o.status.success(), "{sc}: {}", String::from_utf8_lossy(&o.stderr));
        }
        assert!(
            script(find("docker").unwrap()).contains("docker-buildx"),
            "a fresh Docker gets Buildx too"
        );
        assert_eq!(
            parse_plugins("@@buildx\n@@source docker-ce\n@@version 29.0.1\n"),
            DockerPlugins {
                docker: true,
                compose: false,
                buildx: true,
                source: "docker-ce".into(),
                version: "29.0.1".into()
            }
        );
        assert!(!parse_plugins("@@nodocker\n").docker);
    }
}
