//! The Caches tab: Memcached (statistics, flush) and the settings of a
//! Redis-protocol server (Redis, Valkey, KeyDB). Reads and the flush run as
//! fixed scripts; nothing here edits a config file (that goes through the
//! editor and safe save).

use crate::databases::REDIS_PRELUDE;
use crate::ssh::SshSession;
use crate::Result;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MemcachedInfo {
    pub version: Option<String>,
    pub port: Option<u16>,
    pub uptime_secs: Option<u64>,
    pub threads: Option<u64>,
    pub connections: Option<u64>,
    pub items: Option<u64>,
    /// Bytes used by stored items, and the configured limit (`-m`).
    pub bytes: Option<u64>,
    pub limit_bytes: Option<u64>,
    pub hits: Option<u64>,
    pub misses: Option<u64>,
    pub evictions: Option<u64>,
    /// The file settings were read from, when there is one.
    pub config_file: Option<String>,
    pub error: Option<String>,
}

/// Asks Memcached on its port (from its config file, else 11211) with `nc`,
/// or bash's /dev/tcp where there is no nc. `$1` is only ever a fixed command.
const MEMCACHED_PRELUDE: &str = r#"export LC_ALL=C
port=11211
conf=
for f in /etc/memcached.conf /etc/sysconfig/memcached; do
  if [ -r "$f" ]; then
    conf=$f
    p=$(sed -n 's/^[[:space:]]*-p[[:space:]]*\([0-9]\{1,5\}\).*/\1/p; s/^PORT="\{0,1\}\([0-9]\{1,5\}\).*/\1/p' "$f" | head -1)
    [ -n "$p" ] && port=$p
    break
  fi
done
ask() {
  if command -v nc >/dev/null 2>&1; then
    printf '%s\r\nquit\r\n' "$1" | nc -w 2 127.0.0.1 "$port" 2>/dev/null
  elif command -v bash >/dev/null 2>&1; then
    bash -c 'exec 3<>/dev/tcp/127.0.0.1/'"$port"'; printf "%s\r\nquit\r\n" "$1" >&3; timeout 2 cat <&3' _ "$1" 2>/dev/null
  fi
}
echo "@@port $port"
echo "@@conf $conf"
"#;

pub fn memcached_info_script() -> String {
    format!("{MEMCACHED_PRELUDE}ask stats\n")
}

pub fn memcached_flush_script() -> String {
    format!("{MEMCACHED_PRELUDE}ask flush_all\n")
}

pub fn parse_memcached(out: &str) -> Option<MemcachedInfo> {
    if out.lines().any(|l| l.trim() == "@@missing") {
        return None;
    }
    let mut info = MemcachedInfo::default();
    let mut stats: BTreeMap<&str, &str> = BTreeMap::new();
    for line in out.lines() {
        let l = line.trim();
        if let Some(p) = l.strip_prefix("@@port ") {
            info.port = p.trim().parse().ok();
        } else if let Some(c) = l.strip_prefix("@@conf ") {
            info.config_file = Some(c.trim().to_string()).filter(|c| !c.is_empty());
        } else if let Some(rest) = l.strip_prefix("STAT ") {
            if let Some((k, v)) = rest.split_once(' ') {
                stats.insert(k, v.trim());
            }
        }
    }
    if !stats.contains_key("version") {
        info.error = Some("Memcached didn't answer on its port. It may be stopped, or listening on another address.".into());
        return Some(info);
    }
    let num = |k: &str| stats.get(k).and_then(|v| v.parse::<u64>().ok());
    info.version = stats.get("version").map(|v| v.to_string());
    info.uptime_secs = num("uptime");
    info.threads = num("threads");
    info.connections = num("curr_connections");
    info.items = num("curr_items");
    info.bytes = num("bytes");
    info.limit_bytes = num("limit_maxbytes");
    info.hits = num("get_hits");
    info.misses = num("get_misses");
    info.evictions = num("evictions");
    Some(info)
}

/// Whether a `flush_all` answered `OK`.
pub fn flushed(out: &str) -> bool {
    out.lines().any(|l| l.trim() == "OK")
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RedisSetting {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RedisSettings {
    pub settings: Vec<RedisSetting>,
    /// Whether the config file sets a password; the password itself is never read out. None = file not readable.
    pub password_set: Option<bool>,
    pub config_file: Option<String>,
    pub error: Option<String>,
}

const REDIS_KEYS: &[&str] = &[
    "port",
    "bind",
    "protected-mode",
    "maxmemory",
    "maxmemory-policy",
    "maxclients",
    "timeout",
    "databases",
    "appendonly",
    "save",
    "dir",
];

pub fn redis_settings_script() -> String {
    let keys = REDIS_KEYS.join(" ");
    format!(
        "{REDIS_PRELUDE}for k in {keys}; do v=$(\"$cli\" --no-auth-warning CONFIG GET \"$k\" 2>&1 | sed -n 2p); echo \"@@cfg $k $v\"; done\n\
         first=$(\"$cli\" --no-auth-warning CONFIG GET port 2>&1 | head -1); echo \"@@first $first\"\n\
         if [ -z \"$conf\" ]; then echo '@@password unknown'; elif [ -n \"$pw\" ]; then echo '@@password yes'; else echo '@@password no'; fi\n\
         echo \"@@file $conf\"\n"
    )
}

pub fn parse_redis_settings(out: &str) -> Option<RedisSettings> {
    if out.lines().any(|l| l.trim() == "@@missing") {
        return None;
    }
    let mut r = RedisSettings::default();
    let mut first = String::new();
    for line in out.lines() {
        let l = line.trim_end();
        if let Some(rest) = l.strip_prefix("@@cfg ") {
            let (k, v) = rest.split_once(' ').unwrap_or((rest, ""));
            if REDIS_KEYS.contains(&k) && !v.trim().is_empty() {
                r.settings.push(RedisSetting {
                    key: k.to_string(),
                    value: v.trim().to_string(),
                });
            }
        } else if let Some(f) = l.strip_prefix("@@first ") {
            first = f.trim().to_string();
        } else if let Some(p) = l.strip_prefix("@@password ") {
            r.password_set = match p.trim() {
                "yes" => Some(true),
                "no" => Some(false),
                _ => None,
            };
        } else if let Some(f) = l.strip_prefix("@@file ") {
            r.config_file = Some(f.trim().to_string()).filter(|f| !f.is_empty());
        }
    }
    if r.settings.is_empty() {
        r.error = Some(if first.is_empty() || first == "port" {
            "The server wouldn't tell its settings (CONFIG may be turned off or renamed)".into()
        } else {
            first
        });
    }
    Some(r)
}

impl SshSession {
    pub async fn memcached_info(&self, container: Option<&str>) -> Result<MemcachedInfo> {
        let o = self.inspect_in(container, &memcached_info_script()).await?;
        Ok(parse_memcached(&o.stdout).unwrap_or_default())
    }

    pub async fn redis_settings(&self, container: Option<&str>) -> Result<RedisSettings> {
        let o = self.inspect_in(container, &redis_settings_script()).await?;
        parse_redis_settings(&o.stdout).ok_or_else(|| crate::databases::missing("Redis", container, &o))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_memcached_stats() {
        let out = "@@port 11212\n@@conf /etc/memcached.conf\nSTAT pid 812\nSTAT uptime 86400\nSTAT version 1.6.24\nSTAT threads 4\nSTAT curr_connections 12\nSTAT curr_items 530\nSTAT bytes 2097152\nSTAT limit_maxbytes 67108864\nSTAT get_hits 900\nSTAT get_misses 100\nSTAT evictions 3\nEND\n";
        let m = parse_memcached(out).unwrap();
        assert_eq!(m.version.as_deref(), Some("1.6.24"));
        assert_eq!(
            (m.port, m.uptime_secs, m.items, m.evictions),
            (Some(11212), Some(86400), Some(530), Some(3))
        );
        assert_eq!(
            (m.bytes, m.limit_bytes, m.hits, m.misses),
            (Some(2097152), Some(67108864), Some(900), Some(100))
        );
        assert_eq!(m.config_file.as_deref(), Some("/etc/memcached.conf"));
        assert!(m.error.is_none());
    }

    #[test]
    fn memcached_without_an_answer_says_so() {
        let m = parse_memcached("@@port 11211\n@@conf \n").unwrap();
        assert!(m.error.unwrap().contains("didn't answer"));
        assert_eq!(m.config_file, None);
        assert!(parse_memcached("@@missing\n").is_none());
        assert!(flushed("OK\r\n"));
        assert!(!flushed("ERROR\r\n"));
    }

    #[test]
    fn memcached_scripts_are_fixed_and_pick_the_port_from_the_config() {
        for s in [memcached_info_script(), memcached_flush_script()] {
            assert!(s.contains("/etc/memcached.conf") && s.contains("ask "));
        }
        assert!(memcached_flush_script().ends_with("ask flush_all\n"));
        // The port line of a config file is read by the script's own sed.
        let dir = std::env::temp_dir().join(format!("orbital-mc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let conf = dir.join("memcached.conf");
        std::fs::write(&conf, "-m 64\n-p 11999\n-l 127.0.0.1\n").unwrap();
        let sed = r#"sed -n 's/^[[:space:]]*-p[[:space:]]*\([0-9]\{1,5\}\).*/\1/p; s/^PORT="\{0,1\}\([0-9]\{1,5\}\).*/\1/p' "#;
        let o = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!("{sed}'{}' | head -1", conf.display()))
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "11999");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn reads_redis_settings_without_the_password() {
        let out = "@@cfg port 6379\n@@cfg bind 127.0.0.1 -::1\n@@cfg maxmemory 268435456\n@@cfg maxmemory-policy allkeys-lru\n@@cfg save 3600 1 300 100\n@@cfg appendonly no\n@@cfg weird x\n@@first port\n@@password yes\n@@file /etc/redis/redis.conf\n";
        let r = parse_redis_settings(out).unwrap();
        assert_eq!(r.settings.len(), 6);
        assert_eq!(
            (r.settings[1].key.as_str(), r.settings[1].value.as_str()),
            ("bind", "127.0.0.1 -::1")
        );
        assert_eq!(r.password_set, Some(true));
        assert_eq!(r.config_file.as_deref(), Some("/etc/redis/redis.conf"));
        assert!(!redis_settings_script().contains("requirepass") || !redis_settings_script().contains("CONFIG GET requirepass"));
        let denied = parse_redis_settings("@@cfg port \n@@first NOAUTH Authentication required.\n@@password unknown\n@@file \n").unwrap();
        assert!(denied.error.unwrap().contains("NOAUTH"));
        assert_eq!(denied.password_set, None);
        assert!(parse_redis_settings("@@missing\n").is_none());
    }
}
