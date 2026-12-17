//! What differs between two servers: one fixed read-only script on each, compared here.

use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// Prints `@@section` lines followed by `name<TAB>value` lines. Nothing is interpolated.
pub const SCRIPT: &str = r#"
t=$(printf '\t')
echo '@@system'
( . /etc/os-release 2>/dev/null && printf 'Operating system\t%s\n' "$PRETTY_NAME" )
printf 'Kernel\t%s\n' "$(uname -r)"
printf 'Architecture\t%s\n' "$(uname -m)"
printf 'CPU cores\t%s\n' "$(nproc 2>/dev/null || getconf _NPROCESSORS_ONLN 2>/dev/null)"
[ -r /proc/meminfo ] && awk '/^MemTotal/ {printf "Memory\t%.1f GB\n", $2/1048576}' /proc/meminfo
[ -r /proc/meminfo ] && awk '/^SwapTotal/ {printf "Swap\t%.1f GB\n", $2/1048576}' /proc/meminfo
printf 'Time zone\t%s\n' "$(timedatectl show -p Timezone --value 2>/dev/null || cat /etc/timezone 2>/dev/null)"
echo '@@runtimes'
v() { n=$1; shift; command -v "$1" >/dev/null 2>&1 || return 0; printf '%s\t%s\n' "$n" "$("$@" 2>&1 | head -n 1)"; }
v Node.js node --version
v Python python3 --version
v PHP php --version
v Java java -version
v Go go version
v Ruby ruby --version
v Docker docker --version
v nginx nginx -v
v Git git --version
echo '@@ports'
ss -tlnH 2>/dev/null | awk '{a=$4; p=a; sub(/.*:/, "", p); sub(/:[^:]*$/, "", a); w=(a ~ /^127\./ || a=="[::1]") ? "this server only" : "open to the network"; if (!(p in s) || w=="open to the network") s[p]=w} END {for (p in s) printf "%s\t%s\n", p, s[p]}'
echo '@@services'
systemctl list-units --type=service --state=running,failed --no-legend --plain 2>/dev/null | awk '{u=$1; sub(/\.service$/, "", u); if (u !~ /^(user@|session-|getty@|serial-getty@)/) printf "%s\t%s\n", u, $3=="failed" ? "failed" : "running"}'
echo '@@containers'
command -v docker >/dev/null 2>&1 && docker ps --format "{{.Names}}${t}{{.Image}}" 2>/dev/null
echo '@@websites'
command -v nginx >/dev/null 2>&1 && nginx -T 2>/dev/null | awk '$1=="server_name" {for (i=2;i<=NF;i++) {n=$i; sub(/;$/, "", n); if (n!="" && n!="_") printf "%s\tserved\n", n}}'
echo '@@packages'
if command -v dpkg-query >/dev/null 2>&1; then dpkg-query -W -f '${db:Status-Abbrev}\t${Package}\t${Version}\n' 2>/dev/null | awk -F'\t' '$1 ~ /^ii/ {printf "%s\t%s\n", $2, $3}'
elif command -v rpm >/dev/null 2>&1; then rpm -qa --qf '%{NAME}\t%{VERSION}-%{RELEASE}\n' 2>/dev/null; fi
exit 0
"#;

const SECTIONS: &[(&str, &str)] = &[
    ("system", "System"),
    ("runtimes", "Languages and tools"),
    ("websites", "Websites"),
    ("ports", "Open ports"),
    ("services", "Services"),
    ("containers", "Containers"),
    ("packages", "Packages"),
];

type Snapshot = BTreeMap<String, BTreeMap<String, String>>;

pub fn parse(out: &str) -> Snapshot {
    let mut all = Snapshot::new();
    let mut at: Option<String> = None;
    for line in out.lines() {
        if let Some(s) = line.strip_prefix("@@") {
            at = Some(s.trim().to_string());
        } else if let (Some(s), Some((name, value))) = (&at, line.split_once('\t')) {
            let (name, value) = (name.trim(), value.trim());
            if !name.is_empty() && !value.is_empty() {
                all.entry(s.clone()).or_default().insert(name.to_string(), value.to_string());
            }
        }
    }
    all
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub name: String,
    /// `None`: this server doesn't have it.
    pub left: Option<String>,
    pub right: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub id: String,
    pub title: String,
    pub same: usize,
    pub rows: Vec<Row>,
}

pub fn diff(left: &Snapshot, right: &Snapshot) -> Vec<Section> {
    let none = BTreeMap::new();
    SECTIONS
        .iter()
        .filter_map(|(id, title)| {
            let (l, r) = (left.get(*id).unwrap_or(&none), right.get(*id).unwrap_or(&none));
            let names: BTreeSet<&String> = l.keys().chain(r.keys()).collect();
            if names.is_empty() {
                return None;
            }
            let mut same = 0;
            let mut rows = Vec::new();
            for n in names {
                let (a, b) = (l.get(n), r.get(n));
                if a == b {
                    same += 1;
                } else {
                    rows.push(Row {
                        name: n.clone(),
                        left: a.cloned(),
                        right: b.cloned(),
                    });
                }
            }
            // A different version of the same thing is more telling than a missing one.
            rows.sort_by_key(|x| (x.left.is_none() || x.right.is_none(), x.name.to_lowercase()));
            Some(Section {
                id: id.to_string(),
                title: title.to_string(),
                same,
                rows,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn differences_are_found_per_section() {
        let a = parse("@@system\nKernel\t6.8\nCPU cores\t2\n@@runtimes\nNode.js\tv20.1\n@@ports\n80\topen to the network\n@@packages\ncurl\t8.5\nnginx\t1.24\n");
        let b = parse("@@system\nKernel\t6.8\nCPU cores\t4\n@@runtimes\nNode.js\tv18.0\n@@packages\ncurl\t8.5\nredis\t7.0\nnginx\t1.26\n");
        let d = diff(&a, &b);
        let ids: Vec<&str> = d.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["system", "runtimes", "ports", "packages"]);
        assert_eq!(d[0].same, 1);
        assert_eq!(d[0].rows[0].name, "CPU cores");
        assert_eq!(d[2].rows[0].right, None);
        let p: Vec<&str> = d[3].rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(p, ["nginx", "redis"], "other versions before missing ones");
    }

    #[test]
    fn junk_is_ignored() {
        assert!(parse("no sections\there\n@@system\nno tab\n\t\n").is_empty());
    }

    #[test]
    fn the_script_is_valid_sh() {
        let s = std::process::Command::new("sh").arg("-n").arg("-c").arg(SCRIPT).status().unwrap();
        assert!(s.success());
    }
}
