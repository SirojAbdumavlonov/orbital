//! Updating a Compose app so that a bad new version undoes itself.
//!
//! The new image is downloaded beside the old one while the app runs. Then a script on the
//! server (it goes on without Orbital) stops the project, copies its data, starts the new
//! version and watches it; when that fails, the old image and the copied data are put back.
//! Copies stay for a week, for going back by hand.
//!
//! Everything lives in [`BASE`]/<id>, readable by root only: the copies hold the app's data.

use crate::error::{Error, Result};
use crate::shell::{quote, validate_container, validate_path};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const BASE: &str = "/var/lib/orbital-updates";
pub const KEEP_DAYS: u32 = 7;
/// Left free after the copies, so that the server itself never runs full.
pub const SPARE: u64 = 512 * 1024 * 1024;
const BODY: &str = include_str!("safeupdate.sh");

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageFacts {
    pub id: String,
    pub version: Option<String>,
    /// When the image was built (RFC 3339).
    pub created: Option<String>,
    /// Where the image says its code is.
    pub source: Option<String>,
    /// A database's name and major version: their files don't fit another one.
    #[serde(skip)]
    pub database: Option<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataDir {
    /// The folder or file on the server.
    pub path: String,
    /// The volume's name, or the path.
    pub label: String,
    pub bytes: Option<u64>,
    /// Why it can't be copied.
    pub problem: Option<String>,
    /// Running containers of other apps that use it too.
    pub shared_with: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Look {
    pub project: String,
    pub service: String,
    /// Updated together, because they use the same image or its network.
    pub services: Vec<String>,
    pub image: String,
    pub now: ImageFacts,
    /// The downloaded new version, once there is one.
    pub next: Option<ImageFacts>,
    pub data: Vec<DataDir>,
    pub free: u64,
    /// Why this app can't be updated this way.
    pub blocked: Option<String>,
    /// A database's new major version can't read its files: no way of updating in place works.
    pub needs_export: bool,
    pub warnings: Vec<String>,
}

/// What the script needs, read from the running containers' own labels.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub project: String,
    pub files: Vec<String>,
    pub env_files: Vec<String>,
    pub working_dir: Option<String>,
    pub image: String,
    /// The image the app runs now.
    pub old: String,
    /// Recreated services with how many containers each has.
    pub services: Vec<(String, usize)>,
    pub running: Vec<String>,
    /// Services whose health check already failed before.
    pub sick: Vec<String>,
    pub ports: Vec<String>,
}

pub fn slug(project: &str, service: &str) -> String {
    format!("{project}_{service}").chars().take(120).collect()
}

/// Containers, volumes, other apps' mounts and what the server offers. Read-only.
pub fn look_script(project: &str) -> Result<String> {
    let p = quote(validate_container(project)?);
    Ok(format!(
        r#"echo "@@uid $(id -u)"
docker compose version >/dev/null 2>&1 && docker compose up --help 2>/dev/null | grep -q -- '--pull ' && echo "@@compose"
mkdir -p {BASE} 2>/dev/null && chmod 700 {BASE}
echo "@@free $(df -Pk {BASE} 2>/dev/null | awk 'NR==2 {{print $4}}')"
echo "@@volumes"
v=$(docker volume ls -q); [ -n "$v" ] && docker volume inspect -f '{{{{.Name}}}}|{{{{.Driver}}}}|{{{{len .Options}}}}' $v 2>/dev/null
echo "@@others"
a=$(docker ps -q); [ -n "$a" ] && docker inspect --type container -f '{{{{.Name}}}}|{{{{index .Config.Labels "com.docker.compose.project"}}}}|{{{{.Config.Image}}}}|{{{{range .Mounts}}}}{{{{.Source}}}};{{{{end}}}}' $a 2>/dev/null
echo "@@self"
i=$(docker ps -aq --filter label=com.docker.compose.project={p} --filter label=com.docker.compose.oneoff=False); [ -n "$i" ] && docker inspect --type container $i
true"#
    ))
}

fn section<'a>(out: &'a str, name: &str) -> &'a str {
    let Some(i) = out.find(&format!("@@{name}\n")) else { return "" };
    let rest = &out[i + name.len() + 3..];
    rest.find("\n@@").map_or(rest, |e| &rest[..e + 1])
}

fn value<'a>(out: &'a str, name: &str) -> Option<&'a str> {
    let key = format!("@@{name} ");
    out.lines().find_map(|l| l.strip_prefix(&key)).map(str::trim)
}

fn label<'a>(c: &'a Value, k: &str) -> &'a str {
    c["Config"]["Labels"][format!("com.docker.compose.{k}")].as_str().unwrap_or("")
}

fn list(v: &str) -> Vec<String> {
    v.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect()
}

/// Folders that belong to the whole server, not to one app.
fn system_folder(p: &str) -> bool {
    const WHOLE: &[&str] = &[
        "/", "/bin", "/boot", "/etc", "/home", "/lib", "/media", "/mnt", "/opt", "/root", "/sbin", "/srv", "/tmp", "/usr", "/var",
        "/var/lib", "/var/log",
    ];
    const UNDER: &[&str] = &[
        "/proc",
        "/sys",
        "/dev",
        "/run",
        "/var/run",
        "/var/lib/docker",
        "/var/lib/containerd",
        "/etc/localtime",
    ];
    let p = if p.len() > 1 { p.trim_end_matches('/') } else { p };
    WHOLE.contains(&p)
        || UNDER
            .iter()
            .any(|u| p == *u || p.strip_prefix(u).is_some_and(|r| r.starts_with('/')))
}

/// The plan and the data folders (their sizes come from [`sizes_script`]).
pub fn parse_look(out: &str, project: &str, service: &str) -> Result<(Plan, Look)> {
    if value(out, "uid") != Some("0") {
        return Err(Error::PermissionDenied(
            "copying an app's data needs root: turn on sudo for this server in its settings".into(),
        ));
    }
    let all: Vec<Value> = serde_json::from_str(section(out, "self").trim()).unwrap_or_default();
    let of = |s: &str| all.iter().filter(|c| label(c, "service") == s).collect::<Vec<_>>();
    let mine = of(service);
    let Some(first) = mine.first() else {
        return Err(Error::NotFound(format!("{project} has no container for {service} any more")));
    };
    let mut look = Look {
        project: project.into(),
        service: service.into(),
        image: first["Config"]["Image"].as_str().unwrap_or("").into(),
        free: value(out, "free")
            .and_then(|k| k.parse::<u64>().ok())
            .unwrap_or(0)
            .saturating_mul(1024),
        ..Default::default()
    };
    let mut plan = Plan {
        project: project.into(),
        files: list(label(first, "project.config_files")),
        env_files: list(label(first, "project.environment_file")),
        working_dir: Some(label(first, "project.working_dir").to_string()).filter(|d| !d.is_empty()),
        image: look.image.clone(),
        old: first["Image"].as_str().unwrap_or("").into(),
        ..Default::default()
    };
    if !out.lines().any(|l| l == "@@compose") {
        look.blocked = Some("the docker compose on this server is too old: this needs version 2.13 or newer".into());
    } else if plan.files.is_empty() {
        look.blocked = Some("Docker didn't record which Compose file this app came from".into());
    } else if look.image.contains('@') || look.image.starts_with("sha256:") {
        look.blocked = Some("this app is fixed to one exact image, so there is nothing newer for it".into());
    }

    let mut names: Vec<String> = Vec::new();
    for c in &all {
        let s = label(c, "service");
        if c["Config"]["Image"].as_str() == Some(&look.image) && !names.iter().any(|n| n == s) {
            names.push(s.into());
        }
    }
    // A container that uses another one's network has to be made again with it.
    let ids: Vec<&str> = all
        .iter()
        .filter(|c| names.iter().any(|n| n == label(c, "service")))
        .filter_map(|c| c["Id"].as_str())
        .collect();
    for c in &all {
        let joined = ["NetworkMode", "IpcMode", "PidMode"].iter().any(|k| {
            c["HostConfig"][k]
                .as_str()
                .and_then(|m| m.strip_prefix("container:"))
                .is_some_and(|id| ids.contains(&id))
        });
        let s = label(c, "service");
        if joined && !names.iter().any(|n| n == s) {
            names.push(s.into());
        }
    }
    names.sort_by_key(|n| n != service);
    for c in &all {
        let s = label(c, "service");
        let st = &c["State"];
        if st["Running"].as_bool() == Some(true) && !plan.running.iter().any(|r| r == s) {
            plan.running.push(s.into());
        }
        if st["Health"]["Status"].as_str() == Some("unhealthy") && !plan.sick.iter().any(|r| r == s) {
            plan.sick.push(s.into());
        }
    }
    if !plan.running.iter().any(|r| r == service) {
        look.blocked
            .get_or_insert("start the app first: an update is checked against how it runs now".into());
    }
    plan.services = names.iter().map(|n| (n.clone(), of(n).len())).collect();
    look.services = names;
    for c in &mine {
        for (inside, at) in c["NetworkSettings"]["Ports"].as_object().into_iter().flatten() {
            for a in at.as_array().into_iter().flatten().filter(|_| inside.ends_with("/tcp")) {
                let host = match a["HostIp"].as_str().unwrap_or("") {
                    "" | "0.0.0.0" | "::" => "127.0.0.1",
                    h => h,
                };
                let (Ok(ip), Some(Ok(port))) = (host.parse::<std::net::IpAddr>(), a["HostPort"].as_str().map(|p| p.parse::<u16>())) else {
                    continue;
                };
                let at = std::net::SocketAddr::new(ip, port).to_string();
                if !plan.ports.contains(&at) {
                    plan.ports.push(at);
                }
            }
        }
    }

    let volumes: Vec<Vec<&str>> = section(out, "volumes").lines().map(|l| l.split('|').collect()).collect();
    let others: Vec<Vec<&str>> = section(out, "others")
        .lines()
        .map(|l| l.splitn(4, '|').collect::<Vec<_>>())
        .filter(|f| f.len() == 4)
        .collect();
    if let Some(w) = others.iter().find(|f| f[2].contains("watchtower")) {
        look.warnings.push(format!(
            "{} updates containers here by itself: it can install the new version again after you go back",
            w[0].trim_start_matches('/')
        ));
    }
    for m in all.iter().flat_map(|c| c["Mounts"].as_array().into_iter().flatten()) {
        let kind = m["Type"].as_str().unwrap_or("");
        let path = m["Source"].as_str().unwrap_or("").to_string();
        if !matches!(kind, "volume" | "bind") || m["RW"].as_bool() != Some(true) || look.data.iter().any(|d| d.path == path) {
            continue;
        }
        let name = m["Name"].as_str().unwrap_or("");
        let elsewhere = kind == "volume"
            && !volumes
                .iter()
                .any(|v| v.first() == Some(&name) && v.get(1) == Some(&"local") && v.get(2) == Some(&"0"));
        if kind == "bind" && system_folder(&path) {
            continue;
        }
        look.data.push(DataDir {
            label: if kind == "volume" { name.into() } else { path.clone() },
            bytes: None,
            problem: elsewhere.then(|| "it isn't kept on this server's own disk".to_string()),
            shared_with: others
                .iter()
                .filter(|f| f[1] != project && f[3].split(';').any(|s| s == path))
                .map(|f| f[0].trim_start_matches('/').to_string())
                .collect(),
            path,
        });
    }
    // A folder inside another one is copied with it.
    let paths: Vec<String> = look.data.iter().map(|d| format!("{}/", d.path.trim_end_matches('/'))).collect();
    look.data
        .retain(|d| !paths.iter().any(|p| d.path.starts_with(p.as_str()) && d.path.len() + 1 > p.len()));
    Ok((plan, look))
}

/// Sizes of the data folders, the two images, and Compose's opinion of the files. Read-only.
pub fn sizes_script(plan: &Plan, look: &Look) -> Result<String> {
    let mut s = String::from("T=; command -v timeout >/dev/null 2>&1 && T='timeout 60'\n");
    for (i, d) in look.data.iter().enumerate().filter(|(_, d)| d.problem.is_none()) {
        let p = quote(validate_path(&d.path)?);
        s += &format!("if [ -S {p} ]; then echo '@@size {i} socket'; elif [ -e {p} ]; then echo \"@@size {i} $($T du -skx -- {p} 2>/dev/null | tail -n 1 | cut -f 1)\"; fi &\n");
        if i % 4 == 3 {
            s += "wait\n";
        }
    }
    s += &format!(
        "wait\necho '@@old'\ndocker image inspect -- {} 2>/dev/null\necho '@@new'\ndocker image inspect -- {} 2>/dev/null\necho '@@config'\n",
        quote(&plan.old),
        quote(&format!("orbital-new:{}", slug(&look.project, &look.service)))
    );
    if !plan.files.is_empty() {
        s += &format!("docker {} config -q 2>&1 && echo '@@fine'\n", compose_base(plan)?);
    }
    Ok(s + "true")
}

pub fn apply_sizes(look: &mut Look, out: &str) {
    for l in out.lines().filter_map(|l| l.strip_prefix("@@size ")) {
        let mut f = l.split_whitespace();
        let Some(d) = f.next().and_then(|i| i.parse::<usize>().ok()).and_then(|i| look.data.get_mut(i)) else {
            continue;
        };
        match f.next() {
            Some("socket") => d.label.clear(),
            Some(k) => d.bytes = k.parse::<u64>().ok().map(|k| k.saturating_mul(1024)),
            None => {}
        }
    }
    look.data.retain(|d| !d.label.is_empty());
    for d in look.data.iter_mut().filter(|d| d.bytes.is_none() && d.problem.is_none()) {
        d.problem = Some("its size couldn't be measured within a minute".into());
    }
    look.now = facts(section(out, "old"), &look.image).unwrap_or_default();
    look.next = facts(section(out, "new"), &look.image).filter(|n| n.id != look.now.id);
    if look.now.id.is_empty() {
        look.blocked
            .get_or_insert("the image it runs on is no longer on this server, so there would be nothing to go back to".into());
    }
    let config = section(out, "config");
    if !out.lines().any(|l| l == "@@fine") && !config.trim().is_empty() {
        look.blocked.get_or_insert(format!(
            "Compose doesn't accept this app's file: {}",
            config.trim().chars().take(300).collect::<String>()
        ));
    } else if config.contains("variable is not set") {
        look.warnings
            .push("The Compose file uses variables that aren't set on the server now, so they will be empty. Put them in a .env file beside it first.".into());
    }
    if let (Some(a), Some(b)) = (&look.now.database, look.next.as_ref().and_then(|n| n.database.as_ref())) {
        if a != b {
            look.needs_export = true;
            look.blocked.get_or_insert(format!(
                "this goes from {} {} to {}, and the new version can't read the old one's files. Export the databases, then import them into the new version",
                a.0, a.1, b.1
            ));
        }
    }
}

/// `docker image inspect` of one image.
pub fn facts(json: &str, reference: &str) -> Option<ImageFacts> {
    let v: Value = serde_json::from_str(json.trim()).ok()?;
    let i = v.get(0)?;
    let env: Vec<(&str, &str)> = i["Config"]["Env"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| e.as_str()?.split_once('='))
        .collect();
    let get = |k: &str| env.iter().find(|e| e.0 == k).map(|e| e.1).filter(|v| !v.is_empty());
    let tag = |k: &str| {
        i["Config"]["Labels"][format!("org.opencontainers.image.{k}")]
            .as_str()
            .filter(|s| !s.trim().is_empty())
    };
    // An image without labels of its own shows the ones of the system it was built on.
    let inherited = matches!(tag("ref.name"), Some("ubuntu" | "debian" | "alpine"));
    let name = reference.rsplit('/').next().unwrap_or("").split(':').next().unwrap_or("");
    let own = format!("{}_VERSION", name.to_uppercase().replace(['-', '.'], "_"));
    let bitnami = get("BITNAMI_APP_NAME").and(get("APP_VERSION"));
    let version = tag("version")
        .filter(|_| !inherited)
        .or_else(|| get(&own))
        .or(bitnami)
        .or_else(|| ["PG_VERSION", "MONGO_VERSION"].iter().find_map(|k| get(k)))
        .filter(|v| v.chars().any(|c| c.is_ascii_digit()) && v.len() < 80);
    let major = |v: &str| v.split(['.', '-', '~']).next().unwrap_or("").trim_start_matches('v').to_string();
    let two = |v: &str| v.splitn(3, ['.', '-']).take(2).collect::<Vec<_>>().join(".");
    let bitnami_db = |n: &str| bitnami.filter(|_| get("BITNAMI_APP_NAME") == Some(n));
    let database = if let Some(v) = get("PG_MAJOR").or(get("PG_VERSION")).or(bitnami_db("postgresql")) {
        Some(("PostgreSQL".to_string(), major(v)))
    } else if let Some(v) = get("MARIADB_VERSION").or(bitnami_db("mariadb")) {
        // "1:11.4.2+maria~ubu2404"
        Some(("MariaDB".to_string(), major(v.rsplit(':').next().unwrap_or(v))))
    } else if let Some(v) = get("MYSQL_VERSION").or(bitnami_db("mysql")) {
        Some(("MySQL".to_string(), two(v)))
    } else {
        get("MONGO_VERSION")
            .or(bitnami_db("mongodb"))
            .map(|v| ("MongoDB".to_string(), major(v)))
    };
    Some(ImageFacts {
        id: i["Id"].as_str()?.into(),
        version: version.map(|v| v.trim_start_matches("1:").split('+').next().unwrap_or(v).to_string()),
        created: i["Created"]
            .as_str()
            .filter(|c| !c.starts_with("0001") && !c.starts_with("1970"))
            .map(String::from),
        source: tag("source").filter(|_| !inherited).map(String::from),
        database,
    })
}

/// Downloads the tag's newest image as `orbital-new:<slug>` and leaves the tag itself where it was,
/// so nothing starts the new version by accident.
pub fn download_script(plan: &Plan, slug: &str) -> Result<String> {
    if plan.image.is_empty() || plan.image.starts_with('-') {
        return Err(Error::InvalidInput("that isn't an image name".into()));
    }
    Ok(format!(
        r#"r={r}; s={s}
b=$(docker image inspect -f '{{{{.Id}}}}' -- "$r" 2>/dev/null)
[ -n "$b" ] && docker tag "$b" "orbital-hold:$s"
back() {{ [ -n "$b" ] && docker tag "$b" "$r" && docker rmi "orbital-hold:$s" >/dev/null; }}
trap back EXIT
docker pull "$r" || exit 1
n=$(docker image inspect -f '{{{{.Id}}}}' -- "$r") || exit 1
docker tag "$n" "orbital-new:$s""#,
        r = quote(&plan.image),
        s = quote(slug)
    ))
}

fn compose_base(p: &Plan) -> Result<String> {
    if p.files.is_empty() || p.files.len() > 8 {
        return Err(Error::InvalidInput(
            "Docker didn't record which Compose file this app came from".into(),
        ));
    }
    let mut s = format!("compose -p {}", quote(validate_container(&p.project)?));
    for f in &p.files {
        s += &format!(" -f {}", quote(validate_path(f)?));
    }
    for f in &p.env_files {
        s += &format!(" --env-file {}", quote(validate_path(f)?));
    }
    if let Some(d) = &p.working_dir {
        s += &format!(" --project-directory {}", quote(validate_path(d)?));
    }
    Ok(s)
}

/// How long the new version must run without stopping, and how long it may take to get there.
#[derive(Debug, Clone, Copy)]
pub struct Patience {
    pub settle: u32,
    pub limit: u32,
}

impl Default for Patience {
    fn default() -> Self {
        Patience { settle: 45, limit: 300 }
    }
}

/// The script that updates, and with `back` as its argument undoes it.
pub fn run_script(plan: &Plan, look: &Look, id: &str, copy: &[&DataDir], patience: Patience) -> Result<String> {
    let names = |l: &[String]| -> Result<String> {
        l.iter()
            .map(|n| validate_container(n).map(String::from))
            .collect::<Result<Vec<_>>>()
            .map(|v| v.join(" "))
    };
    let next = look
        .next
        .as_ref()
        .ok_or_else(|| Error::InvalidInput("download the new version first".into()))?;
    let services: Vec<String> = plan.services.iter().map(|s| s.0.clone()).collect();
    let mut each = String::new();
    for (i, d) in copy.iter().enumerate() {
        each += &format!("  \"$1\" {} {} || return 1\n", i + 1, quote(validate_path(&d.path)?));
    }
    Ok(format!(
        "#!/bin/sh\n# Written by Orbital (Docker, Update safely).\nbase={BASE}\nid={id}\nd=\"$base/$id\"\nproject={project}\nref={image}\nold={old}\nnew={new}\nslug={slug}\nsvcs='{svcs}'\nscales='{scales}'\nrun='{run}'\nsick='{sick}'\nports='{ports}'\nsettle={settle}\nlimit={limit}\ndc() {{ docker {compose} \"$@\" </dev/null; }}\neach_data() {{\n{each}  return 0\n}}\n{BODY}",
        id = check_id(id)?,
        project = quote(&plan.project),
        image = quote(&plan.image),
        old = quote(&plan.old),
        new = quote(&next.id),
        slug = quote(&slug(&look.project, &look.service)),
        svcs = names(&services)?,
        scales = plan
            .services
            .iter()
            .filter(|s| s.1 > 1)
            .map(|s| format!("--scale {}={}", s.0, s.1))
            .collect::<Vec<_>>()
            .join(" "),
        run = names(&plan.running)?,
        sick = names(&plan.sick)?,
        ports = plan.ports.join(" "),
        settle = patience.settle,
        limit = patience.limit,
        compose = compose_base(plan)?,
    ))
}

fn check_id(id: &str) -> Result<&str> {
    if !id.is_empty() && id.len() <= 40 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
        Ok(id)
    } else {
        Err(Error::InvalidInput(format!("{id:?} isn't an update's id")))
    }
}

/// Once a day: copies older than a week go, except of updates that ended badly.
fn clean_script() -> String {
    format!(
        r#"#!/bin/sh
# Written by Orbital: deletes the copies from safe updates after {KEEP_DAYS} days.
base={BASE}
now=$(date +%s)
for o in $(ls -1 "$base"); do
  [ -f "$base/$o/events" ] || continue
  l=$(tail -n 1 "$base/$o/events")
  case "$l" in *'|ok|'*|*'|undone|'*|*'|same|'*) ;; *) continue;; esac
  [ $((now-${{l%%|*}})) -gt {secs} ] || continue
  docker rmi "orbital-keep:$o" >/dev/null 2>&1
  rm -rf -- "${{base:?}}/$o"
done
[ -n "$(ls -1 "$base" | grep -v '^clean.sh$')" ] || rm -f /etc/cron.d/orbital-updates "$base/clean.sh"
"#,
        secs = KEEP_DAYS * 86_400
    )
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub id: String,
    pub project: String,
    pub service: String,
    pub image: String,
    pub from: Option<String>,
    pub to: Option<String>,
    /// Unix seconds.
    pub at: i64,
    /// Data that wasn't copied, so going back leaves it as it is.
    pub skipped: Vec<String>,
}

const START: &str = r#"if [ -d /run/systemd/system ] && command -v systemd-run >/dev/null 2>&1; then
  systemd-run --quiet --unit="orbital-update-$id-$$" /bin/sh "$d/run.sh" $arg
else
  s=; command -v setsid >/dev/null 2>&1 && s=setsid
  nohup $s /bin/sh "$d/run.sh" $arg >/dev/null 2>&1 </dev/null &
fi"#;

/// Writes the files and starts the script, apart from this connection.
pub fn install_script(meta: &Meta, run: &str) -> Result<String> {
    let id = check_id(&meta.id)?;
    let json = serde_json::to_string(meta)?;
    let end = format!("ORBITAL_FILE_{}", uuid::Uuid::new_v4().simple());
    Ok(format!(
        "set -e\numask 077\nid={id}; arg=\nd={BASE}/$id\nmkdir -p {BASE}\nchmod 700 {BASE}\nmkdir \"$d\"\ncat > \"$d/run.sh\" <<'{end}'\n{run}{end}\ncat > \"$d/meta.json\" <<'{end}'\n{json}\n{end}\nprintf '%s' {project} > \"$d/project\"\ncat > {BASE}/clean.sh <<'{end}'\n{clean}{end}\n[ -d /etc/cron.d ] && printf 'PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin\\n23 4 * * * root /bin/sh {BASE}/clean.sh\\n' > /etc/cron.d/orbital-updates && chmod 644 /etc/cron.d/orbital-updates\n{START}\n",
        project = quote(&meta.project),
        clean = clean_script(),
    ))
}

pub fn back_script(id: &str) -> Result<String> {
    Ok(format!(
        "set -e\nid={}; arg=back\nd={BASE}/$id\n[ -f \"$d/run.sh\" ] || {{ echo \"that update's copy is no longer on the server\" >&2; exit 3; }}\nold=$(sed -n \"s/^old='*\\([^']*\\)'*$/\\1/p\" \"$d/run.sh\")\ndocker image inspect \"$old\" >/dev/null 2>&1 || {{ echo \"the old image was deleted from this server (a prune does that), so it can't be put back; nothing was changed\" >&2; exit 3; }}\n{START}\n",
        check_id(id)?
    ))
}

/// Asks a running update to stop and go back.
pub fn stop_script(id: &str) -> Result<String> {
    Ok(format!(": > {BASE}/{}/stop", check_id(id)?))
}

pub fn forget_script(id: &str) -> Result<String> {
    let id = check_id(id)?;
    Ok(format!("docker rmi orbital-keep:{id} >/dev/null 2>&1; rm -rf -- {BASE}/{id}"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateStage {
    Running,
    /// The new version works; the old one can still be put back.
    Done,
    /// The old version is back.
    Undone,
    /// It ended before anything was changed.
    Unchanged,
    /// The old version didn't come back up either.
    Stuck,
    /// The server restarted, or the script was killed, halfway.
    Interrupted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateEvent {
    pub at: i64,
    pub phase: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SafeUpdate {
    #[serde(flatten)]
    pub meta: Meta,
    pub stage: UpdateStage,
    pub events: Vec<UpdateEvent>,
    /// The last lines the new version wrote before it failed.
    pub log: String,
    /// What the copies take on the disk.
    pub bytes: u64,
}

/// Every update kept on the server. Nothing is interpolated.
pub const LIST_SCRIPT: &str = r#"for d in /var/lib/orbital-updates/*/; do
  [ -f "$d/meta.json" ] || continue
  echo "@@update"; cat "$d/meta.json"
  p=$(cat "$d/pid" 2>/dev/null)
  [ -n "$p" ] && tr '\0' ' ' < "/proc/$p/cmdline" 2>/dev/null | grep -q "$(basename "$d")" && echo "@@alive"
  echo "@@bytes $(du -sk "$d" 2>/dev/null | cut -f 1)"
  sed 's/^/@@e /' "$d/events" 2>/dev/null
  tail -n 60 "$d/fail.log" 2>/dev/null | cut -c 1-500 | sed 's/^/@@l /'
done
date '+@@now %s'"#;

/// Newest first.
pub fn parse_list(out: &str) -> Vec<SafeUpdate> {
    let now = value(out, "now").and_then(|n| n.parse::<i64>().ok()).unwrap_or(0);
    let mut all: Vec<SafeUpdate> = out
        .split("@@update\n")
        .skip(1)
        .filter_map(|part| {
            let meta: Meta = serde_json::from_str(part.lines().next()?).ok()?;
            let events: Vec<UpdateEvent> = part
                .lines()
                .filter_map(|l| {
                    let mut f = l.strip_prefix("@@e ")?.splitn(3, '|');
                    Some(UpdateEvent {
                        at: f.next()?.parse().ok()?,
                        phase: f.next()?.into(),
                        detail: f.next().unwrap_or("").trim().into(),
                    })
                })
                .collect();
            let alive = part.lines().any(|l| l == "@@alive");
            let stage = match events.last().map(|e| e.phase.as_str()) {
                Some("ok") => UpdateStage::Done,
                Some("undone") => UpdateStage::Undone,
                Some("same") => UpdateStage::Unchanged,
                Some("stuck") => UpdateStage::Stuck,
                _ if alive => UpdateStage::Running,
                // Just started: its first line isn't written yet.
                None if now.saturating_sub(meta.at) < 20 => UpdateStage::Running,
                _ => UpdateStage::Interrupted,
            };
            Some(SafeUpdate {
                stage,
                bytes: value(part, "bytes")
                    .and_then(|k| k.parse::<u64>().ok())
                    .unwrap_or(0)
                    .saturating_mul(1024),
                log: part.lines().filter_map(|l| l.strip_prefix("@@l ")).collect::<Vec<_>>().join("\n"),
                events,
                meta,
            })
        })
        .collect();
    all.sort_by_key(|u| std::cmp::Reverse(u.meta.at));
    all
}

/// Which of the wanted folders are copied. Refused when they don't fit on the disk.
pub fn choose<'a>(look: &'a Look, skip: &[String]) -> Result<Vec<&'a DataDir>> {
    let copy: Vec<&DataDir> = look
        .data
        .iter()
        .filter(|d| d.problem.is_none() && !skip.contains(&d.path))
        .collect();
    let need = copy.iter().filter_map(|d| d.bytes).fold(SPARE, u64::saturating_add);
    if need > look.free {
        return Err(Error::InvalidInput(format!(
            "the copies need {} MB and {} MB is free on the server: free some space, or leave a folder out",
            (need - SPARE) / 1_048_576,
            look.free / 1_048_576
        )));
    }
    Ok(copy)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn container(service: &str, image: &str, id: &str, extra: &str) -> String {
        format!(
            r#"{{"Id":"{id}","Image":"sha256:{image}","Name":"/shop-{service}-1","Config":{{"Image":"{image}","Labels":{{"com.docker.compose.project":"shop","com.docker.compose.service":"{service}","com.docker.compose.project.config_files":"/srv/shop/compose.yml","com.docker.compose.project.working_dir":"/srv/shop"}}}}{extra}}}"#
        )
    }

    fn sample() -> String {
        let run = r#","State":{"Running":true}"#;
        let web = container(
            "web",
            "shop:1",
            "c1",
            &format!(
                r#"{run},"NetworkSettings":{{"Ports":{{"80/tcp":[{{"HostIp":"0.0.0.0","HostPort":"8080"}},{{"HostIp":"::","HostPort":"8080"}}],"53/udp":[{{"HostIp":"","HostPort":"53"}}]}}}},"Mounts":[{{"Type":"volume","Name":"shop_data","Source":"/var/lib/docker/volumes/shop_data/_data","RW":true}},{{"Type":"bind","Source":"/srv/shop/up","RW":true}},{{"Type":"bind","Source":"/srv/shop/up/thumbs","RW":true}},{{"Type":"bind","Source":"/etc/localtime","RW":true}},{{"Type":"bind","Source":"/srv/ro","RW":false}}]"#
            ),
        );
        let worker = container("worker", "shop:1", "c2", run);
        let vpn = container(
            "side",
            "side:2",
            "c3",
            &format!(r#"{run},"HostConfig":{{"NetworkMode":"container:c1"}}"#),
        );
        let db = container(
            "db",
            "postgres:17",
            "c4",
            r#","State":{"Running":true,"Health":{"Status":"unhealthy"}},"Mounts":[{"Type":"volume","Name":"nfs","Source":"/var/lib/docker/volumes/nfs/_data","RW":true}]"#,
        );
        format!("@@uid 0\n@@compose\n@@free 2097152\n@@volumes\nshop_data|local|0\nnfs|local|3\n@@others\n/shop-web-1|shop|shop:1|/srv/shop/up;\n/blog|blog|blog|/srv/shop/up;\n/wt||containrrr/watchtower|/var/run/docker.sock;\n@@self\n[{web},{worker},{vpn},{db}]\n")
    }

    #[test]
    fn finds_what_belongs_to_the_app() {
        let (p, l) = parse_look(&sample(), "shop", "web").unwrap();
        assert_eq!(
            l.services,
            ["web", "worker", "side"],
            "the same image, and one that uses its network"
        );
        assert_eq!(p.running, ["web", "worker", "side", "db"]);
        assert_eq!(p.sick, ["db"]);
        assert_eq!(p.ports, ["127.0.0.1:8080"]);
        assert_eq!(p.old, "sha256:shop:1");
        assert_eq!(
            l.data.iter().map(|d| d.label.as_str()).collect::<Vec<_>>(),
            ["shop_data", "/srv/shop/up", "nfs"]
        );
        assert_eq!(l.data[1].shared_with, ["blog"]);
        assert!(l.data[2].problem.is_some(), "a network volume isn't on this disk");
        assert!(l.warnings[0].contains("wt updates containers"));
        assert!(l.blocked.is_none(), "{:?}", l.blocked);
        assert_eq!(l.free, 2 << 30);
        assert!(matches!(
            parse_look(&sample().replace("@@uid 0", "@@uid 1000"), "shop", "web"),
            Err(Error::PermissionDenied(_))
        ));
        assert!(parse_look(&sample(), "shop", "gone").is_err());
        assert!(parse_look(&sample().replace("@@compose\n", ""), "shop", "web")
            .unwrap()
            .1
            .blocked
            .is_some());
        assert!(parse_look("", "shop", "web").is_err());
    }

    #[test]
    fn sizes_images_and_databases() {
        let (_, mut l) = parse_look(&sample(), "shop", "web").unwrap();
        let img =
            |id: &str, env: &str| format!(r#"[{{"Id":"{id}","Created":"2026-01-02T00:00:00Z","Config":{{"Env":[{env}],"Labels":null}}}}]"#);
        let out = format!(
            "@@size 0 1024\n@@size 1 \n@@size 9 5\n@@old\n{}\n@@new\n{}\n@@config\n@@fine\n",
            img("a", r#""PG_MAJOR=17","PG_VERSION=17.2-1.pgdg""#),
            img("b", r#""PG_MAJOR=18","PG_VERSION=18.1-1.pgdg""#)
        );
        apply_sizes(&mut l, &out);
        assert_eq!(l.data[0].bytes, Some(1 << 20));
        assert!(l.data[1].problem.is_some(), "not measured in time");
        assert!(l.blocked.as_deref().unwrap().contains("PostgreSQL 17 to 18"), "{:?}", l.blocked);
        assert_eq!(l.now.version.as_deref(), Some("17.2-1.pgdg"));
        let (_, mut l) = parse_look(&sample(), "shop", "web").unwrap();
        apply_sizes(
            &mut l,
            &out.replace("PG_MAJOR=18", "PG_MAJOR=17").replace("@@fine\n", "no such file\n"),
        );
        assert!(l.blocked.as_deref().unwrap().contains("no such file"));
    }

    #[test]
    fn versions_come_from_labels_or_the_environment() {
        let f = |r: &str, env: &str, labels: &str| {
            facts(&format!(r#"[{{"Id":"x","Config":{{"Env":[{env}],"Labels":{{{labels}}}}}}}]"#), r).unwrap()
        };
        assert_eq!(f("nginx:1", r#""NGINX_VERSION=1.27.5""#, "").version.as_deref(), Some("1.27.5"));
        assert_eq!(
            f("n8nio/n8n", "", r#""org.opencontainers.image.version":"3.7.6""#)
                .version
                .as_deref(),
            Some("3.7.6")
        );
        let ubuntu = f(
            "acme/app",
            "",
            r#""org.opencontainers.image.version":"24.04","org.opencontainers.image.ref.name":"ubuntu""#,
        );
        assert_eq!(ubuntu.version, None, "that is Ubuntu's version");
        let maria = f("mariadb:11", r#""MARIADB_VERSION=1:11.4.2+maria~ubu2404""#, "");
        assert_eq!(maria.version.as_deref(), Some("11.4.2"));
        assert_eq!(maria.database, Some(("MariaDB".into(), "11".into())));
        assert_eq!(f("mysql:8", r#""MYSQL_VERSION=8.4.3-1.el9""#, "").database.unwrap().1, "8.4");
        assert!(facts("", "x").is_none() && facts("[]", "x").is_none());
    }

    #[test]
    fn the_scripts_are_valid_and_quote_everything() {
        let (mut p, mut l) = parse_look(&sample(), "shop", "web").unwrap();
        p.files = vec!["/srv/my shop/it's.yml".into()];
        p.env_files = vec!["/srv/my shop/.env".into()];
        l.data[1].path = "/srv/$(reboot)".into();
        l.next = Some(ImageFacts {
            id: "sha256:new".into(),
            ..Default::default()
        });
        assert!(!BODY.contains('\r'), "a shell on the server can't read Windows line endings");
        let copy: Vec<&DataDir> = l.data.iter().take(2).collect();
        let run = run_script(&p, &l, "u-1", &copy, Patience::default()).unwrap();
        assert!(
            run.contains(r"-f '/srv/my shop/it'\''s.yml' --env-file '/srv/my shop/.env'"),
            "{run}"
        );
        assert!(run.contains("\"$1\" 2 '/srv/$(reboot)'"));
        let meta = Meta {
            id: "u-1".into(),
            project: "shop".into(),
            ..Default::default()
        };
        for s in [
            run.clone(),
            install_script(&meta, &run).unwrap(),
            back_script("u-1").unwrap(),
            clean_script(),
            LIST_SCRIPT.into(),
            look_script("shop").unwrap(),
            sizes_script(&p, &l).unwrap(),
            download_script(&p, "shop_web").unwrap(),
        ] {
            #[cfg(unix)]
            {
                let o = std::process::Command::new("sh").args(["-n", "-c", &s]).output().unwrap();
                assert!(o.status.success(), "{}\n{s}", String::from_utf8_lossy(&o.stderr));
            }
            let _ = s;
        }
        p.services[0].0 = "web; reboot".into();
        assert!(run_script(&p, &l, "u-1", &copy, Patience::default()).is_err());
        assert!(back_script("../etc").is_err() && look_script("a b").is_err());
    }

    #[test]
    fn reads_updates_back() {
        let m = |id: &str, at: i64| {
            format!(r#"{{"id":"{id}","project":"shop","service":"web","image":"shop:1","from":"1","to":"2","at":{at},"skipped":[]}}"#)
        };
        let out = format!(
            "@@update\n{}\n@@bytes 2048\n@@e 100|stop|\n@@e 130|ok|\n@@update\n{}\n@@alive\n@@bytes 1\n@@e 200|copy|/srv/a\n@@update\n{}\n@@e 90|back|why\n@@e 95|stuck|x stopped (exit 1)\n@@l boom\n@@l bang\n@@update\n{}\n@@e 50|copy|/srv\n@@update\n{}\n@@update\nnot json\n@@now 1010\n",
            m("a", 100),
            m("b", 200),
            m("c", 90),
            m("d", 50),
            m("e", 1000),
        );
        let r = parse_list(&out);
        use UpdateStage::*;
        assert_eq!(
            r.iter().map(|u| (u.meta.id.as_str(), u.stage)).collect::<Vec<_>>(),
            [("e", Running), ("b", Running), ("a", Done), ("c", Stuck), ("d", Interrupted)]
        );
        assert_eq!(r[2].bytes, 2 << 20);
        assert_eq!(r[3].log, "boom\nbang");
        assert_eq!(r[3].events[1].detail, "x stopped (exit 1)");
        assert!(parse_list("").is_empty());
    }

    #[test]
    fn copies_must_fit() {
        let (_, mut l) = parse_look(&sample(), "shop", "web").unwrap();
        l.data[0].bytes = Some(3 << 30);
        l.data[1].bytes = Some(1 << 20);
        assert!(choose(&l, &[]).is_err());
        let left = l.data[0].path.clone();
        assert_eq!(choose(&l, &[left]).unwrap().len(), 1, "the network volume is never copied");
    }
}
