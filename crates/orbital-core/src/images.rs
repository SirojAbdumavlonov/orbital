//! Docker images and volumes: what is stored on the server, how big it is,
//! which containers use it, and the clean-ups that are safe to offer.
//!
//! One fixed read script lists everything (sizes of volumes via `du`, which
//! needs root). Images can be pulled, removed one by one (Docker itself
//! refuses one a container uses) or pruned; volumes hold data, so they are
//! only ever removed one at a time, never pruned, and only when no container
//! uses them.

use crate::error::{Error, Result};
use crate::shell::quote;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Image {
    /// `sha256:…`
    pub id: String,
    /// `nginx:1.27`, or None for an untagged (dangling) image.
    pub reference: Option<String>,
    pub size: u64,
    pub created: String,
    /// Names of the containers made from it, running or not.
    pub used_by: Vec<String>,
    pub running: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Volume {
    pub name: String,
    pub driver: String,
    pub mountpoint: String,
    pub created: String,
    /// None when it couldn't be measured (needs root).
    pub size: Option<u64>,
    pub used_by: Vec<String>,
    /// Compose project it belongs to (label `com.docker.compose.project`).
    pub project: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Network {
    pub id: String,
    pub name: String,
    pub driver: String,
    pub scope: String,
    pub project: Option<String>,
    pub used_by: Vec<String>,
    /// `bridge`, `host` and `none` come with Docker and can't be removed.
    pub builtin: bool,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Storage {
    pub installed: bool,
    pub images: Vec<Image>,
    pub volumes: Vec<Volume>,
    /// Bytes the build cache holds (`docker system df`).
    pub build_cache: Option<u64>,
    pub networks: Vec<Network>,
    /// What Docker couldn't list, in its own words.
    pub error: Option<String>,
}

impl Storage {
    /// Untagged images no container uses: what `image prune` removes.
    pub fn dangling_bytes(&self) -> u64 {
        self.images
            .iter()
            .filter(|i| i.reference.is_none() && i.used_by.is_empty())
            .map(|i| i.size)
            .sum()
    }
    /// Every image no container uses: what `image prune -a` removes.
    pub fn unused_bytes(&self) -> u64 {
        self.images.iter().filter(|i| i.used_by.is_empty()).map(|i| i.size).sum()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum ImageAction {
    /// Download an image (or a newer version of its tag).
    Pull { reference: String },
    /// Remove one image; Docker refuses one a container uses.
    Remove { id: String },
    /// Remove untagged images no container uses.
    PruneDangling,
    /// Remove every image no container uses.
    PruneUnused,
    /// Empty the build cache.
    PruneBuildCache,
    /// Remove one network no container is attached to.
    RemoveNetwork { name: String },
    /// Remove every custom network no container uses.
    PruneNetworks,
}

pub const SCRIPT: &str = r#"export LC_ALL=C
command -v docker >/dev/null 2>&1 || { echo @@nodocker; exit 0; }
# Podman's {{json .}} isn't Docker's, and its networks have no scope.
img='{{json .}}'; net='{{.ID}}|{{.Name}}|{{.Driver}}|{{.Scope}}|{{.Label "com.docker.compose.project"}}'
case "$(docker --version 2>/dev/null)" in podman*)
  img='{"ID":{{json .ID}},"Repository":{{json .Repository}},"Tag":{{json .Tag}},"Size":{{json .Size}},"CreatedSince":{{json .CreatedSince}}}'
  net='{{.ID}}|{{.Name}}|{{.Driver}}|local|';;
esac
echo @@images
docker image ls -a --no-trunc --format "$img" 2>&1
echo @@uses
ids=$(docker ps -aq --no-trunc 2>/dev/null)
[ -n "$ids" ] && docker inspect --format '{{.Image}}|{{.Name}}|{{.State.Running}}|{{range .Mounts}}{{if eq .Type "volume"}}{{.Name}},{{end}}{{end}}|{{range $k, $v := .NetworkSettings.Networks}}{{$k}},{{end}}' $ids 2>/dev/null
echo @@volumes
docker volume ls -q 2>/dev/null | while read -r v; do
  line=$(docker volume inspect --format '{{.Name}}|{{.Driver}}|{{.Mountpoint}}|{{.CreatedAt}}|{{index .Labels "com.docker.compose.project"}}' -- "$v" 2>/dev/null) || continue
  mp=${line#*|}; mp=${mp#*|}; mp=${mp%%|*}
  kb=$(timeout 15 du -sk -- "$mp" 2>/dev/null | cut -f1)
  echo "$line|$kb"
done
echo @@networks
docker network ls --no-trunc --format "$net" 2>/dev/null
echo
echo @@df
docker system df --format '{{.Type}}|{{.Size}}' 2>/dev/null
echo @@end
"#;

/// Docker's own sizes (`187MB`, `1.2GB`, `0B`): decimal units.
pub fn human_bytes(s: &str) -> u64 {
    let s = s.trim();
    let cut = s.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(s.len());
    let n: f64 = s[..cut].trim().parse().unwrap_or(0.0);
    let mult = match s[cut..].trim().to_ascii_lowercase().as_str() {
        "kb" => 1e3,
        "mb" => 1e6,
        "gb" => 1e9,
        "tb" => 1e12,
        "kib" => 1024.0,
        "mib" => 1024.0 * 1024.0,
        "gib" => 1024.0 * 1024.0 * 1024.0,
        _ => 1.0,
    };
    (n * mult).round() as u64
}

fn section<'a>(out: &'a str, name: &str) -> Vec<&'a str> {
    let head = format!("@@{name}");
    out.lines()
        .skip_while(|l| *l != head)
        .skip(1)
        .take_while(|l| !l.starts_with("@@"))
        .filter(|l| !l.trim().is_empty())
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ImageLine {
    #[serde(rename = "ID")]
    id: String,
    repository: String,
    tag: String,
    size: String,
    #[serde(default)]
    created_since: String,
}

pub fn parse(out: &str) -> Storage {
    if out.lines().any(|l| l.trim() == "@@nodocker") {
        return Storage::default();
    }
    let mut st = Storage {
        installed: true,
        ..Default::default()
    };
    // Which containers use each image and each volume.
    let mut img_users: HashMap<String, (Vec<String>, bool)> = HashMap::new();
    let mut vol_users: HashMap<String, Vec<String>> = HashMap::new();
    let mut net_users: HashMap<String, Vec<String>> = HashMap::new();
    for l in section(out, "uses") {
        let f: Vec<&str> = l.splitn(5, '|').collect();
        if f.len() < 4 {
            continue;
        }
        let name = f[1].trim_start_matches('/').to_string();
        // Podman writes this id without the prefix it uses in the list of images.
        let e = img_users.entry(f[0].trim_start_matches("sha256:").to_string()).or_default();
        e.0.push(name.clone());
        e.1 |= f[2] == "true";
        for v in f[3].split(',').filter(|v| !v.is_empty()) {
            vol_users.entry(v.to_string()).or_default().push(name.clone());
        }
        for n in f.get(4).unwrap_or(&"").split(',').filter(|v| !v.is_empty()) {
            net_users.entry(n.to_string()).or_default().push(name.clone());
        }
    }
    let mut errors = Vec::new();
    for l in section(out, "images") {
        let Ok(i) = serde_json::from_str::<ImageLine>(l) else {
            errors.push(l.trim().to_string());
            continue;
        };
        let reference = (i.repository != "<none>" && i.tag != "<none>").then(|| format!("{}:{}", i.repository, i.tag));
        let (used_by, running) = img_users.get(i.id.trim_start_matches("sha256:")).cloned().unwrap_or_default();
        // The same image under two tags is listed twice; keep both, they share bytes.
        st.images.push(Image {
            id: i.id,
            reference,
            size: human_bytes(&i.size),
            created: i.created_since,
            used_by,
            running,
        });
    }
    st.images.sort_by(|a, b| b.size.cmp(&a.size).then(a.reference.cmp(&b.reference)));
    for l in section(out, "volumes") {
        let f: Vec<&str> = l.split('|').collect();
        if f.len() < 6 {
            continue;
        }
        st.volumes.push(Volume {
            name: f[0].into(),
            driver: f[1].into(),
            mountpoint: f[2].into(),
            created: f[3].into(),
            project: (!f[4].is_empty() && f[4] != "<no value>").then(|| f[4].to_string()),
            size: f[5].trim().parse::<u64>().ok().map(|kb| kb * 1024),
            used_by: vol_users.get(f[0]).cloned().unwrap_or_default(),
        });
    }
    st.volumes.sort_by(|a, b| b.size.cmp(&a.size).then(a.name.cmp(&b.name)));
    for l in section(out, "networks") {
        let f: Vec<&str> = l.split('|').collect();
        if f.len() < 4 {
            continue;
        }
        st.networks.push(Network {
            id: f[0].into(),
            name: f[1].into(),
            driver: f[2].into(),
            scope: f[3].into(),
            project: f.get(4).filter(|p| !p.is_empty() && **p != "<no value>").map(|p| p.to_string()),
            used_by: net_users.get(f[1]).cloned().unwrap_or_default(),
            builtin: ["bridge", "host", "none"].contains(&f[1]),
        });
    }
    st.networks
        .sort_by(|a, b| a.builtin.cmp(&b.builtin).reverse().then(a.name.cmp(&b.name)));
    for l in section(out, "df") {
        if let Some(("Build Cache", size)) = l.split_once('|') {
            st.build_cache = Some(human_bytes(size));
        }
    }
    if !errors.is_empty() {
        st.error = Some(errors.join("\n"));
    }
    st
}

static IMAGE_ID: Lazy<Regex> = Lazy::new(|| Regex::new(r"^sha256:[0-9a-f]{64}$").unwrap());
static REFERENCE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-z0-9][a-z0-9._\-/:]{0,200}(@sha256:[0-9a-f]{64})?$").unwrap());
static VOLUME: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9_.\-]{0,254}$").unwrap());

/// An image name to pull: `nginx`, `nginx:1.27`, `ghcr.io/org/app:v2`, or pinned by digest.
pub fn validate_reference(r: &str) -> Result<&str> {
    let r = r.trim();
    if REFERENCE.is_match(r) && !r.contains("..") && !r.ends_with(':') && !r.ends_with('/') {
        Ok(r)
    } else {
        Err(Error::InvalidInput(format!(
            "{r:?} isn't an image name: write it like nginx, nginx:1.27 or ghcr.io/owner/app:v2"
        )))
    }
}

pub fn validate_volume(name: &str) -> Result<&str> {
    if VOLUME.is_match(name) {
        Ok(name)
    } else {
        Err(Error::InvalidInput(format!("{name:?} isn't a volume name")))
    }
}

/// The arguments for `docker …` (the caller adds `docker`).
pub fn action_args(a: &ImageAction) -> Result<String> {
    Ok(match a {
        ImageAction::Pull { reference } => format!("pull -- {} 2>&1", quote(validate_reference(reference)?)),
        ImageAction::Remove { id } => {
            if !IMAGE_ID.is_match(id) {
                return Err(Error::InvalidInput(format!("{id:?} isn't an image id")));
            }
            format!("image rm -- {} 2>&1", quote(id))
        }
        ImageAction::PruneDangling => "image prune -f 2>&1".into(),
        ImageAction::PruneUnused => "image prune -a -f 2>&1".into(),
        // -a: without it Docker keeps every layer an image still refers to, most of the cache.
        ImageAction::PruneBuildCache => "builder prune -a -f 2>&1".into(),
        ImageAction::RemoveNetwork { name } => {
            if ["bridge", "host", "none"].contains(&name.as_str()) {
                return Err(Error::InvalidInput(format!("{name} comes with Docker and can't be removed")));
            }
            format!("network rm -- {} 2>&1", quote(validate_volume(name)?))
        }
        ImageAction::PruneNetworks => "network prune -f 2>&1".into(),
    })
}

/// What an action is called in the audit log and what it is about.
pub fn describe(a: &ImageAction) -> (&'static str, String) {
    match a {
        ImageAction::Pull { reference } => ("docker.image.pull", reference.clone()),
        ImageAction::Remove { id } => ("docker.image.rm", id.clone()),
        ImageAction::PruneDangling => ("docker.image.prune", "untagged images".into()),
        ImageAction::PruneUnused => ("docker.image.prune", "unused images".into()),
        ImageAction::PruneBuildCache => ("docker.builder.prune", "build cache".into()),
        ImageAction::RemoveNetwork { name } => ("docker.network.rm", name.clone()),
        ImageAction::PruneNetworks => ("docker.network.prune", "unused networks".into()),
    }
}

/// What one "Prune" removes. Volumes are not on the list on purpose: they hold data.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct PruneChoice {
    /// Stopped containers (exited, created, dead).
    pub containers: bool,
    pub images: PruneImages,
    /// Custom networks no container is attached to.
    pub networks: bool,
    pub build_cache: bool,
    /// Only what is at least this old; None for everything.
    pub older_hours: Option<u32>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PruneImages {
    #[default]
    None,
    /// Without a name, left over from rebuilds.
    Untagged,
    /// Every image no container uses.
    Unused,
}

/// One command of a prune: what to call it, its audit action, and the arguments for `docker …`.
#[derive(Debug, PartialEq, Eq)]
pub struct PruneStep {
    pub what: &'static str,
    pub action: &'static str,
    pub args: String,
}

/// The commands for a choice, containers first: what only they used can then go too.
pub fn prune_steps(c: &PruneChoice) -> Result<Vec<PruneStep>> {
    let age = match c.older_hours {
        None => String::new(),
        // A year is plenty; the number is ours, never text from the user.
        Some(h @ 1..=8760) => format!(" --filter until={h}h"),
        Some(_) => return Err(Error::InvalidInput("choose an age between an hour and a year".into())),
    };
    let mut steps = Vec::new();
    let mut add = |what, action, cmd: &str| {
        steps.push(PruneStep {
            what,
            action,
            args: format!("{cmd} -f{age} 2>&1"),
        })
    };
    if c.containers {
        add("stopped containers", "docker.container.prune", "container prune");
    }
    match c.images {
        PruneImages::None => {}
        PruneImages::Untagged => add("untagged images", "docker.image.prune", "image prune"),
        PruneImages::Unused => add("unused images", "docker.image.prune", "image prune -a"),
    }
    if c.networks {
        add("unused networks", "docker.network.prune", "network prune");
    }
    if c.build_cache {
        add("build cache", "docker.builder.prune", "builder prune -a");
    }
    if steps.is_empty() {
        return Err(Error::InvalidInput("choose something to remove".into()));
    }
    Ok(steps)
}

/// `docker volume rm`; the caller checks first that nothing uses it.
pub fn volume_rm_args(name: &str) -> Result<String> {
    Ok(format!("volume rm -- {} 2>&1", quote(validate_volume(name)?)))
}

/// "Total reclaimed space: 1.2GB" from a prune ("Total: 1.2GB" from newer `builder prune`), in bytes.
pub fn reclaimed(out: &str) -> Option<u64> {
    out.lines()
        .rev()
        .find_map(|l| {
            let l = l.trim();
            l.strip_prefix("Total reclaimed space:").or_else(|| l.strip_prefix("Total:"))
        })
        .map(human_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID_A: &str = "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const ID_B: &str = "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const ID_C: &str = "sha256:cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

    fn out() -> String {
        format!(
            r#"@@images
{{"Containers":"N/A","CreatedAt":"2026-11-01 10:00:00 +0000 UTC","CreatedSince":"4 weeks ago","Digest":"<none>","ID":"{ID_A}","Repository":"nginx","SharedSize":"N/A","Size":"187MB","Tag":"1.27","UniqueSize":"N/A","VirtualSize":"187.1MB"}}
{{"CreatedSince":"2 months ago","ID":"{ID_B}","Repository":"<none>","Size":"1.2GB","Tag":"<none>"}}
{{"CreatedSince":"3 days ago","ID":"{ID_C}","Repository":"postgres","Size":"432MB","Tag":"16"}}
@@uses
{ID_A}|/web|true||shop_default,
{ID_C}|/db|false|pgdata,|shop_default,bridge,
{ID_C}|/db-old|false||
@@volumes
pgdata|local|/var/lib/docker/volumes/pgdata/_data|2026-11-01T10:00:00Z|shop|204800
cache|local|/var/lib/docker/volumes/cache/_data|2026-11-02T10:00:00Z|<no value>|
@@networks
aaa|bridge|bridge|local|
bbb|shop_default|bridge|local|shop
ccc|old_net|bridge|local|<no value>
ddd|host|host|local|
@@df
Images|1.8GB
Build Cache|512.5MB
@@end
"#
        )
    }

    #[test]
    fn podman_images_in_use_are_not_offered_as_unused() {
        let st = parse("@@images\n{\"ID\":\"sha256:aa\",\"Repository\":\"docker.io/library/nginx\",\"Tag\":\"alpine\",\"Size\":\"69.8 MB\",\"CreatedSince\":\"3 weeks ago\"}\n@@uses\naa|web|true||podman,\n@@networks\nbb|podman|\n@@df\n@@end\n");
        assert_eq!(
            (st.images[0].used_by.as_slice(), st.images[0].running, st.unused_bytes()),
            (&["web".to_string()][..], true, 0)
        );
        assert_eq!(st.images[0].size, 69_800_000);
    }

    #[test]
    fn reads_images_volumes_and_who_uses_them() {
        let st = parse(&out());
        assert!(st.installed && st.error.is_none());
        assert_eq!(st.images.len(), 3);
        let big = &st.images[0];
        assert_eq!((big.reference.as_deref(), big.size, big.used_by.len()), (None, 1_200_000_000, 0));
        let pg = st.images.iter().find(|i| i.id == ID_C).unwrap();
        assert_eq!(
            (pg.used_by.clone(), pg.running),
            (vec!["db".to_string(), "db-old".to_string()], false)
        );
        let web = st.images.iter().find(|i| i.id == ID_A).unwrap();
        assert!(web.running);
        assert_eq!(web.reference.as_deref(), Some("nginx:1.27"));
        assert_eq!(st.dangling_bytes(), 1_200_000_000);
        assert_eq!(st.unused_bytes(), 1_200_000_000);
        assert_eq!(st.volumes[0].name, "pgdata");
        assert_eq!(
            (st.volumes[0].size, st.volumes[0].used_by.clone()),
            (Some(204800 * 1024), vec!["db".to_string()])
        );
        assert_eq!(st.volumes[0].project.as_deref(), Some("shop"));
        assert_eq!((st.volumes[1].size, st.volumes[1].project.clone()), (None, None));
        assert!(st.volumes[1].used_by.is_empty());
        assert_eq!(st.build_cache, Some(512_500_000));
        let nets: Vec<(&str, usize, bool)> = st.networks.iter().map(|n| (n.name.as_str(), n.used_by.len(), n.builtin)).collect();
        assert_eq!(
            nets,
            [
                ("bridge", 1, true),
                ("host", 0, true),
                ("old_net", 0, false),
                ("shop_default", 2, false)
            ]
        );
        assert_eq!(st.networks[3].project.as_deref(), Some("shop"));
        assert!(st.networks[2].project.is_none());
        assert!(!parse("@@nodocker\n").installed);
    }

    #[test]
    fn docker_sizes() {
        assert_eq!(human_bytes("187MB"), 187_000_000);
        assert_eq!(human_bytes("1.5GB"), 1_500_000_000);
        assert_eq!(human_bytes("0B"), 0);
        assert_eq!(human_bytes("12.3kB"), 12_300);
        assert_eq!(
            reclaimed("Deleted Images:\nuntagged: x\n\nTotal reclaimed space: 1.2GB\n"),
            Some(1_200_000_000)
        );
        assert_eq!(
            reclaimed("ID  RECLAIMABLE  SIZE\nab1 true 3MB\nTotal:\t512.5MB\n"),
            Some(512_500_000)
        );
    }

    #[test]
    fn actions_are_checked_and_quoted() {
        assert_eq!(
            action_args(&ImageAction::Pull {
                reference: "ghcr.io/owner/app:v2".into()
            })
            .unwrap(),
            "pull -- ghcr.io/owner/app:v2 2>&1"
        );
        assert!(action_args(&ImageAction::Remove { id: ID_A.into() }).unwrap().contains(ID_A));
        for bad in ["", "nginx;id", "$(id)", "-x", "Nginx", "a b", "nginx:", "../x"] {
            assert!(action_args(&ImageAction::Pull { reference: bad.into() }).is_err(), "{bad}");
        }
        assert!(action_args(&ImageAction::Remove { id: "nginx".into() }).is_err());
        assert_eq!(volume_rm_args("pgdata").unwrap(), "volume rm -- pgdata 2>&1");
        assert!(volume_rm_args("-f").is_err() && volume_rm_args("a/b").is_err());
        assert_eq!(describe(&ImageAction::PruneUnused).0, "docker.image.prune");
        assert_eq!(
            action_args(&ImageAction::RemoveNetwork { name: "old_net".into() }).unwrap(),
            "network rm -- old_net 2>&1"
        );
        assert!(action_args(&ImageAction::RemoveNetwork { name: "bridge".into() }).is_err());
        assert!(action_args(&ImageAction::RemoveNetwork { name: "x;id".into() }).is_err());
    }

    #[test]
    fn prune_runs_only_what_was_chosen_and_never_volumes() {
        let all = PruneChoice {
            containers: true,
            images: PruneImages::Unused,
            networks: true,
            build_cache: true,
            older_hours: Some(168),
        };
        let args: Vec<String> = prune_steps(&all).unwrap().into_iter().map(|s| s.args).collect();
        assert_eq!(
            args,
            [
                "container prune -f --filter until=168h 2>&1",
                "image prune -a -f --filter until=168h 2>&1",
                "network prune -f --filter until=168h 2>&1",
                "builder prune -a -f --filter until=168h 2>&1",
            ]
        );
        assert!(args.iter().all(|a| !a.contains("volume")));
        let one = PruneChoice {
            images: PruneImages::Untagged,
            ..Default::default()
        };
        assert_eq!(prune_steps(&one).unwrap()[0].args, "image prune -f 2>&1");
        assert!(prune_steps(&PruneChoice::default()).is_err());
        assert!(prune_steps(&PruneChoice {
            older_hours: Some(0),
            ..all
        })
        .is_err());
    }

    #[cfg(unix)]
    #[test]
    fn script_is_valid_sh() {
        let o = std::process::Command::new("sh").arg("-n").arg("-c").arg(SCRIPT).output().unwrap();
        assert!(o.status.success());
    }
}
