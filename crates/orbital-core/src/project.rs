//! "Put my project online": from a git address or a folder on this computer
//! to an app that runs on the server.
//!
//! The code goes to `/srv/<name>`, owned by the login user. One read-only
//! script says what is in it and what the server has; [`plan`] (pure) turns
//! that into one or more ways to run it, which the user sees and may change
//! before anything is built. Node.js and Python apps become a systemd service
//! (units.rs), projects with a Dockerfile or Compose file run with Docker, and
//! built or plain pages are left for nginx (website.rs).
//!
//! Everything read from the project is untrusted: names that end up in a
//! suggested command must match [`WORD`], and the user sees the command first.
//! Values of settings go to the server on stdin, into the project's own `.env`
//! (0600), never into a script or the activity log.

use crate::error::{Error, Result};
use crate::shell::quote;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const BASE: &str = "/srv";
/// A file per project that was fetched but never started: only such a folder
/// may be replaced by another try.
pub const MARKS: &str = "/etc/orbital/projects";
pub const COMPOSE_FILE: &str = "compose.orbital.yaml";
/// What a Node.js project gets when it doesn't say (a long-term version).
pub const NODE_DEFAULT: u32 = 24;
const NODE_RANGE: std::ops::RangeInclusive<u32> = 16..=40;
/// Below this much free memory and swap together, a JavaScript build is likely to be killed.
const BUILD_MB: u32 = 1800;

static NAME: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-z0-9][a-z0-9-]{0,39}$").unwrap());
static WORD: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9_][A-Za-z0-9_./-]{0,120}$").unwrap());
static KEY: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_]{0,127}$").unwrap());
static HTTPS: Lazy<Regex> = Lazy::new(|| Regex::new(r"^https://([A-Za-z0-9.-]+(?::\d{1,5})?)/([A-Za-z0-9._~/-]+)$").unwrap());
static SSH: Lazy<Regex> = Lazy::new(|| Regex::new(r"^([A-Za-z0-9._-]+)@([A-Za-z0-9.-]+):([A-Za-z0-9._~/-]+)$").unwrap());

// ---------- what the user gives ----------

pub fn validate_name(n: &str) -> Result<&str> {
    if NAME.is_match(n) {
        Ok(n)
    } else {
        Err(Error::InvalidInput(
            "the name has lowercase letters, digits and -, up to 40 (e.g. my-shop)".into(),
        ))
    }
}

pub fn project_dir(name: &str) -> Result<String> {
    Ok(format!("{BASE}/{}", validate_name(name)?))
}

/// A folder of the project: itself, or one inside it (`web`, `apps/api`).
pub fn inside(name: &str, sub: &str) -> Result<String> {
    let dir = project_dir(name)?;
    let sub = sub.trim().trim_matches('/');
    if sub.is_empty() {
        return Ok(dir);
    }
    if !WORD.is_match(sub) || sub.split('/').any(|p| p.is_empty() || p == "." || p == "..") {
        return Err(Error::InvalidInput(format!("{sub:?} isn't a folder inside the project")));
    }
    Ok(format!("{dir}/{sub}"))
}

/// A git address as people paste it (also a page of the repository in the
/// browser), made into one that can be cloned.
pub fn clean_url(u: &str) -> Result<String> {
    let t = u.trim();
    if SSH.is_match(t) {
        return Ok(t.to_string());
    }
    let t = t.strip_prefix("http://").or_else(|| t.strip_prefix("https://")).unwrap_or(t);
    let t = t.split(['?', '#']).next().unwrap_or("").trim_end_matches('/');
    if t.contains('@') {
        return Err(Error::InvalidInput(
            "leave the user name and password or token out of the address; Orbital sets up access to a private repository in the next step"
                .into(),
        ));
    }
    let full = format!("https://{t}");
    if let Some(c) = HTTPS.captures(&full) {
        let host = c[1].trim_start_matches("www.");
        let mut parts: Vec<&str> = c[2].split('/').collect();
        if matches!(host, "github.com" | "bitbucket.org" | "codeberg.org") {
            parts.truncate(2);
        } else if let Some(i) = parts.iter().position(|p| *p == "-") {
            parts.truncate(i);
        }
        if parts.len() >= 2 && !parts.iter().any(|p| p.is_empty() || p.starts_with('-') || *p == "..") {
            return Ok(format!("https://{host}/{}", parts.join("/")));
        }
    }
    Err(Error::InvalidInput(
        "that isn't a repository's address; copy it from the repository's page, e.g. https://github.com/you/my-shop".into(),
    ))
}

/// The SSH form of a repository's address, and the page where a key is added to it.
pub fn ssh_form(url: &str) -> Option<(String, Option<String>)> {
    let (host, path, ssh) = if let Some(c) = HTTPS.captures(url) {
        let host = c[1].split(':').next().unwrap_or("").to_string();
        let path = c[2].trim_end_matches(".git").to_string();
        let ssh = format!("git@{host}:{path}.git");
        (host, path, ssh)
    } else {
        let c = SSH.captures(url)?;
        (c[2].to_string(), c[3].trim_end_matches(".git").to_string(), url.to_string())
    };
    let page = match host.as_str() {
        "github.com" => Some(format!("https://github.com/{path}/settings/keys/new")),
        "gitlab.com" => Some(format!("https://gitlab.com/{path}/-/settings/repository#js-deploy-keys-settings")),
        "bitbucket.org" => Some(format!("https://bitbucket.org/{path}/admin/access-keys/")),
        "codeberg.org" => Some(format!("https://codeberg.org/{path}/settings/keys")),
        _ => None,
    };
    Some((ssh, page))
}

/// git's words for "you may not see this repository" (also said when it doesn't exist).
pub fn is_private(out: &str) -> bool {
    let t = out.to_lowercase();
    [
        "could not read username",
        "authentication failed",
        "permission denied (publickey",
        "repository not found",
        "terminal prompts disabled",
        "could not read from remote repository",
        "the project you were looking for could not be found",
    ]
    .iter()
    .any(|w| t.contains(w))
}

// ---------- fetching ----------

/// Root: an empty `/srv/<name>` for the login user. A folder from an earlier
/// try that never ran is replaced; any other is refused (exit 3).
pub fn prepare_script(name: &str, user: &str) -> Result<String> {
    let d = quote(&project_dir(name)?);
    let m = quote(&format!("{MARKS}/{name}"));
    let u = quote(crate::users::validate_user(user)?);
    Ok(format!(
        "set -e\nif [ -L {d} ]; then echo taken >&2; exit 3; fi\nif [ -e {d} ]; then if [ -f {m} ]; then rm -rf -- {d}; else rmdir -- {d} 2>/dev/null || {{ echo taken >&2; exit 3; }}; fi; fi\nmkdir -p -- {MARKS}\n: > {m}\ninstall -d -m 755 -o {u} -g \"$(id -gn {u})\" -- {d}"
    ))
}

/// Root: the project runs now, so its folder is never replaced again.
pub fn settled_script(name: &str) -> Result<String> {
    Ok(format!("rm -f -- {}", quote(&format!("{MARKS}/{}", validate_name(name)?))))
}

fn key_file(name: &str) -> String {
    format!("$HOME/.ssh/orbital_{name}")
}

fn ssh_command(name: &str) -> String {
    format!(
        "ssh -i {} -o IdentitiesOnly=yes -o BatchMode=yes -o StrictHostKeyChecking=accept-new",
        key_file(name)
    )
}

pub fn clone_script(name: &str, url: &str, branch: Option<&str>, with_key: bool) -> Result<String> {
    let d = quote(&project_dir(name)?);
    let b = match branch {
        Some(b) => format!("--branch {} ", quote(crate::deploy::validate_branch(b)?)),
        None => String::new(),
    };
    // `validate_name` leaves nothing in the key's path to escape.
    let (ssh, keep) = if with_key {
        let c = ssh_command(name);
        (c.clone(), format!(" && git -C {d} config core.sshCommand \"{c}\""))
    } else {
        (
            "ssh -o BatchMode=yes -o StrictHostKeyChecking=accept-new".to_string(),
            String::new(),
        )
    };
    Ok(format!(
        "export LC_ALL=C GIT_TERMINAL_PROMPT=0 GIT_ASKPASS=true GIT_SSH_COMMAND=\"{ssh}\"; umask 022; git clone {b}-- {} {d} 2>&1{keep}",
        quote(url)
    ))
}

/// A key of this project alone, made on the server as the login user; prints its public half.
/// The modes are set as well: a default ACL on the home folder overrules umask, and ssh
/// ignores a key that others can read.
pub fn key_script(name: &str) -> Result<String> {
    validate_name(name)?;
    let f = key_file(name);
    Ok(format!(
        "set -e; umask 077; mkdir -p \"$HOME/.ssh\"; chmod 700 \"$HOME/.ssh\"; [ -f \"{f}\" ] || ssh-keygen -q -t ed25519 -N '' -C 'orbital-{name}' -f \"{f}\"; chmod 600 \"{f}\"; cat \"{f}.pub\""
    ))
}

/// What isn't copied from a folder on this computer: things the server makes
/// again, git's own folder, and the `.env` files, whose values are asked for.
pub fn skip_local(name: &str) -> bool {
    matches!(
        name,
        "node_modules"
            | ".git"
            | ".venv"
            | "venv"
            | "__pycache__"
            | ".DS_Store"
            | ".next"
            | ".nuxt"
            | ".output"
            | ".svelte-kit"
            | ".turbo"
            | ".cache"
            | ".pytest_cache"
            | ".mypy_cache"
            | ".idea"
            | ".vscode"
            | "target"
    ) || is_secret_env(name)
}

/// Where an app's local folder is copied to: the whole project, also when the
/// app runs in a folder inside it.
pub fn upload_root(path: &str) -> &str {
    match path.strip_prefix("/srv/").and_then(|r| r.find('/')) {
        Some(i) => &path[.."/srv/".len() + i],
        None => path,
    }
}

/// `.env`, `.env.local`, `.env.production` …, but not the examples.
fn is_secret_env(name: &str) -> bool {
    (name == ".env" || name.starts_with(".env.")) && !["example", "sample", "template", "dist"].iter().any(|e| name.ends_with(e))
}

/// `KEY=value` lines of an env file. Comments, `export` and quotes are dropped.
pub fn parse_env(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for l in text.lines() {
        let l = l.trim();
        let l = l.strip_prefix("export ").unwrap_or(l);
        let Some((k, v)) = l.split_once('=') else { continue };
        let k = k.trim();
        if l.starts_with('#') || !KEY.is_match(k) {
            continue;
        }
        let v = v.trim();
        let quoted = ['"', '\'']
            .iter()
            .find_map(|q| v.strip_prefix(*q).and_then(|r| r.find(*q).map(|i| r[..i].to_string())));
        let v = quoted.unwrap_or_else(|| v.split(" #").next().unwrap_or("").trim().to_string());
        out.retain(|(x, _)| x != k);
        out.push((k.to_string(), v));
    }
    out
}

/// The `.env` file, in a form that systemd, Docker, a shell and the usual
/// dotenv libraries all read the same way.
pub fn render_env(env: &[(String, String)]) -> Result<String> {
    let mut out = String::from("# Settings of this project. Keep this file private.\n");
    let mut seen = BTreeSet::new();
    for (k, v) in env {
        let k = k.trim();
        if k.is_empty() && v.is_empty() {
            continue;
        }
        if !KEY.is_match(k) {
            return Err(Error::InvalidInput(format!("{k:?} isn't a variable name (letters, digits and _)")));
        }
        if !seen.insert(k.to_string()) {
            return Err(Error::InvalidInput(format!("{k} is set twice")));
        }
        if v.contains(['\n', '\r', '\0']) {
            return Err(Error::InvalidInput(format!("the value of {k} must be one line")));
        }
        let plain = v.chars().all(|c| c.is_ascii_alphanumeric() || "_./:@%+,-=".contains(c));
        if plain {
            out.push_str(&format!("{k}={v}\n"));
        } else if !v.contains('\'') {
            out.push_str(&format!("{k}='{v}'\n"));
        } else if !v.contains(['"', '$', '\\', '`']) {
            out.push_str(&format!("{k}=\"{v}\"\n"));
        } else {
            return Err(Error::InvalidInput(format!(
                "the value of {k} mixes ' with \", $, ` or \\, which programs read differently; choose a value without '"
            )));
        }
    }
    Ok(out)
}

/// As the login user: stdin becomes the project's `.env`. One that is in the
/// repository is kept out of git's sight, or every later deploy would stop.
pub fn write_env_script(dir: &str) -> Result<String> {
    let d = quote(crate::shell::validate_path(dir)?);
    Ok(format!(
        "set -e; cd -- {d}; umask 077; cat > .env.orbital-tmp; chmod 600 .env.orbital-tmp; mv -f .env.orbital-tmp .env; if git ls-files --error-unmatch .env >/dev/null 2>&1; then git update-index --skip-worktree .env; fi"
    ))
}

// ---------- reading ----------

/// What is in the project, and what the server has for it. Read-only. Lines of
/// files start with `|`, so nothing in them can pass for one of ours.
pub fn read_script(dir: &str) -> Result<String> {
    let d = quote(crate::shell::validate_path(dir)?);
    Ok(format!("export LC_ALL=C; cd -- {d} || exit 3\n{READ}"))
}

const READ: &str = r#"show() { if [ -f "$1" ]; then echo "@@file $1"; head -c 60000 "$1" | sed 's/^/|/'; echo; echo "@@end"; fi; }
ls -Ap | head -n 300 | sed 's/^/@@name /'
for f in package.json requirements.txt pyproject.toml Procfile .nvmrc .node-version Dockerfile compose.yaml compose.yml docker-compose.yaml docker-compose.yml .env.example .env.sample .env.template .env.dist env.example next.config.js next.config.mjs next.config.ts svelte.config.js astro.config.mjs astro.config.ts astro.config.js; do show "$f"; done
[ -f pnpm-lock.yaml ] && echo "@@pnpm $(head -n 1 pnpm-lock.yaml)"
for f in */package.json */requirements.txt */pyproject.toml */Dockerfile */index.html */manage.py; do case $f in node_modules/*|public/*|dist/*|build/*|static/*|templates/*|docs/*) ;; *) [ -f "$f" ] && echo "@@sub $f" ;; esac; done
for d in public dist site www html; do [ -f "$d/index.html" ] && echo "@@pages $d"; done
for f in */wsgi.py; do [ -f "$f" ] && echo "@@wsgi $f"; done
grep -rlE '^ *STATIC_ROOT' --include='*.py' . 2>/dev/null | grep -v '/\.venv/' | head -n 1 | sed 's/^/@@staticroot /'
grep -nE '^[A-Za-z_]+ *(: *[A-Za-z]+ *)?= *(FastAPI|Flask|Starlette|Litestar|Quart|Sanic)\(' ./*.py ./*/*.py 2>/dev/null | head -n 5 | sed 's/^/@@app /'
t=; command -v timeout >/dev/null 2>&1 && t='timeout 15'
$t grep -rhoE "(process\.env\.|import\.meta\.env\.)[A-Z][A-Z0-9_]+|(environ(\.get)?|getenv|process\.env|config)[[(] *['\"][A-Z][A-Z0-9_]+" --include='*.js' --include='*.mjs' --include='*.cjs' --include='*.ts' --include='*.tsx' --include='*.jsx' --include='*.vue' --include='*.svelte' --include='*.astro' --include='*.py' --exclude-dir=node_modules --exclude-dir=.venv --exclude-dir=venv --exclude-dir=dist --exclude-dir=.git . 2>/dev/null | grep -oE '[A-Z][A-Z0-9_]+$' | sort -u | head -n 80 | sed 's/^/@@env /'
git ls-files --error-unmatch .env >/dev/null 2>&1 && { echo "@@envtracked"; show .env; }
echo "@@head $(git rev-parse HEAD 2>/dev/null)"
echo "@@branch $(git rev-parse --abbrev-ref HEAD 2>/dev/null)"
echo "@@user $(id -un)"
[ -d /run/systemd/system ] && echo "@@systemd"
command -v node >/dev/null 2>&1 && echo "@@node $(node -v 2>/dev/null)"
command -v npm >/dev/null 2>&1 && echo "@@npm"
for n in /opt/orbital/node-*/bin/node; do [ -x "$n" ] && echo "@@ournode $n"; done
echo "@@python $(python3 -c 'import sys; print("%d.%d" % sys.version_info[:2])' 2>/dev/null)"
python3 -c 'import ensurepip, venv' 2>/dev/null && echo "@@venv"
command -v docker >/dev/null 2>&1 && { echo "@@docker"; docker compose version >/dev/null 2>&1 && echo "@@compose"; }
awk '/^(MemAvailable|MemTotal|SwapFree|SwapTotal):/ { print "@@" $1 " " int($2/1024) }' /proc/meminfo 2>/dev/null
df -Pk . 2>/dev/null | awk 'NR == 2 { print "@@disk " int($4/1024) }'
(ss -Hltn 2>/dev/null || netstat -ltn 2>/dev/null) | awk '{ print $4 }' | sed -n 's/.*[:.]\([0-9][0-9]*\)$/@@port \1/p' | sort -u
true"#;

#[derive(Debug, Clone, Default)]
pub struct Found {
    pub names: BTreeSet<String>,
    pub files: BTreeMap<String, String>,
    pub pnpm_lock: Option<String>,
    pub subs: Vec<String>,
    /// Usual folders for pages that have an index.html.
    pub pages: Vec<String>,
    pub wsgi: Vec<String>,
    pub static_root: bool,
    /// `main.py:12:app = FastAPI(`
    pub apps: Vec<String>,
    pub env_names: Vec<String>,
    pub env_tracked: bool,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub user: String,
    pub systemd: bool,
    pub node: Option<u32>,
    pub npm: bool,
    pub our_nodes: Vec<u32>,
    pub python: Option<(u32, u32)>,
    pub venv: bool,
    pub docker: bool,
    pub compose: bool,
    pub mem_available: Option<u32>,
    pub mem_total: Option<u32>,
    pub swap_free: u32,
    pub swap_total: u32,
    pub disk_mb: Option<u32>,
    pub ports: BTreeSet<u16>,
}

pub fn parse(out: &str) -> Found {
    let mut f = Found::default();
    let mut file: Option<(String, String)> = None;
    for l in out.lines() {
        if let Some((_, text)) = &mut file {
            if let Some(t) = l.strip_prefix('|') {
                text.push_str(t);
                text.push('\n');
                continue;
            }
        }
        if l == "@@end" {
            if let Some((n, t)) = file.take() {
                f.files.insert(n, t);
            }
            continue;
        }
        let Some(l) = l.strip_prefix("@@") else { continue };
        let (k, v) = l.split_once(' ').unwrap_or((l, ""));
        let v = v.trim();
        let some = || Some(v.to_string()).filter(|v| !v.is_empty());
        match k {
            "file" => file = Some((v.to_string(), String::new())),
            "name" => {
                f.names.insert(v.to_string());
            }
            "pnpm" => f.pnpm_lock = some(),
            "sub" => f.subs.push(v.to_string()),
            "pages" => f.pages.push(v.to_string()),
            "wsgi" => f.wsgi.push(v.to_string()),
            "staticroot" => f.static_root = true,
            "app" => f.apps.push(v.to_string()),
            "env" => f.env_names.push(v.to_string()),
            "envtracked" => f.env_tracked = true,
            "head" => f.head = some().filter(|h| crate::deploy::validate_commit(h).is_ok()),
            "branch" => f.branch = some().filter(|b| b != "HEAD" && crate::deploy::validate_branch(b).is_ok()),
            "user" => f.user = v.to_string(),
            "systemd" => f.systemd = true,
            "node" => f.node = first_number(v),
            "npm" => f.npm = true,
            "ournode" => f.our_nodes.extend(v.strip_prefix("/opt/orbital/node-").and_then(first_number)),
            "python" => f.python = v.split_once('.').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))),
            "venv" => f.venv = true,
            "docker" => f.docker = true,
            "compose" => f.compose = true,
            "MemAvailable:" => f.mem_available = v.parse().ok(),
            "MemTotal:" => f.mem_total = v.parse().ok(),
            "SwapFree:" => f.swap_free = v.parse().unwrap_or(0),
            "SwapTotal:" => f.swap_total = v.parse().unwrap_or(0),
            "disk" => f.disk_mb = v.parse().ok(),
            "port" => f.ports.extend(v.parse::<u16>()),
            _ => {}
        }
    }
    f
}

fn first_number(s: &str) -> Option<u32> {
    let d: String = s
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    d.parse().ok()
}

// ---------- the plan ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// A command kept running by systemd.
    Service,
    /// A Dockerfile, run through a small Compose file Orbital writes.
    Docker,
    /// The project's own Compose file.
    Compose,
    /// Pages for a web server.
    Pages,
}

/// Something the server needs first. `id` is `node:<major>`, `python` or `docker`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Need {
    pub id: String,
    pub title: String,
}

/// One way to run the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Way {
    pub kind: Kind,
    /// "Next.js", "Django", "Dockerfile".
    pub title: String,
    /// One command per line, run in the project's folder.
    pub build: String,
    /// The command that keeps running; empty when Orbital couldn't tell.
    pub start: String,
    /// Where it listens on the server; none for a program nobody connects to (a bot).
    pub port: Option<u16>,
    /// Docker: the port inside the container.
    pub inner_port: Option<u16>,
    /// Pages: the folder that holds them, inside the project.
    pub output: String,
    /// Node.js from nodejs.org that Orbital put (or puts) beside the system's.
    pub node: Option<u32>,
    pub needs: Vec<Need>,
    pub warnings: Vec<String>,
    /// Why this can't be started as it is.
    pub blocker: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Setting {
    pub name: String,
    /// The example file's value, as a hint.
    pub example: String,
    /// The value in this computer's own `.env`, when the project came from a folder here.
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub dir: String,
    /// The best guess first.
    pub ways: Vec<Way>,
    pub settings: Vec<Setting>,
    pub env_tracked: bool,
    /// Folders inside that look like projects of their own.
    pub folders: Vec<String>,
    pub branch: Option<String>,
    pub user: String,
    /// The swap file to offer before the build, in MB, when memory is short.
    pub swap_mb: Option<u32>,
    pub memory_mb: Option<u32>,
}

enum NodeWish {
    Any,
    AtLeast(u32),
    Exactly(u32),
}

fn node_wish(f: &Found, pkg: &Value) -> NodeWish {
    let file = f.files.get(".nvmrc").or_else(|| f.files.get(".node-version"));
    if let Some(v) = file.and_then(|t| t.lines().next()).map(str::trim) {
        if v.trim_start_matches('v').starts_with(|c: char| c.is_ascii_digit()) {
            return first_number(v).map_or(NodeWish::Any, NodeWish::Exactly);
        }
    }
    let Some(e) = pkg["engines"]["node"].as_str().map(str::trim) else {
        return NodeWish::Any;
    };
    match first_number(e) {
        None => NodeWish::Any,
        // ">=18", ">=18 <23", "18 || 20 || 22": the newest one named is the safe choice.
        Some(_) if e.contains("||") => e
            .split("||")
            .filter_map(first_number)
            .max()
            .map_or(NodeWish::Any, NodeWish::Exactly),
        Some(n) if e.starts_with('>') && !e.contains('<') => NodeWish::AtLeast(n),
        Some(n) => NodeWish::Exactly(n),
    }
}

/// The Node.js to use: `None` is the system's own, otherwise a version in /opt/orbital.
fn choose_node(f: &Found, pkg: &Value) -> Option<u32> {
    let system = f.node.filter(|_| f.npm);
    let (ok, want) = match node_wish(f, pkg) {
        NodeWish::Any => (system.is_some_and(|n| n >= 22), NODE_DEFAULT),
        NodeWish::AtLeast(m) => (system.is_some_and(|n| n >= m.max(20)), NODE_DEFAULT.max(m)),
        NodeWish::Exactly(m) => (system == Some(m), m),
    };
    (!ok).then(|| {
        let want = want.clamp(*NODE_RANGE.start(), *NODE_RANGE.end());
        // Node.js 21, 23 …: fine to ask for, they exist.
        want
    })
}

pub fn node_bin(major: u32) -> String {
    format!("/opt/orbital/node-{major}/bin")
}

fn has_dep(pkg: &Value, name: &str) -> bool {
    ["dependencies", "devDependencies"].iter().any(|k| pkg[*k].get(name).is_some())
}

/// How packages are installed, by the lock file that is there, and what runs a script.
fn package_manager(f: &Found, pkg: &Value) -> (String, &'static str) {
    let named = pkg["packageManager"]
        .as_str()
        .and_then(|p| p.split('+').next())
        .filter(|p| Regex::new(r"^(pnpm|yarn|npm|bun)@\d+(\.\d+){0,2}$").unwrap().is_match(p));
    let major = named.and_then(|p| p.split_once('@')).and_then(|(_, v)| first_number(v));
    let has = |n: &str| f.names.contains(n);
    if has("pnpm-lock.yaml") {
        let v = match named.filter(|n| n.starts_with("pnpm@")) {
            Some(n) => n.to_string(),
            None => match f.pnpm_lock.as_deref().and_then(first_number) {
                Some(5) => "pnpm@7".into(),
                Some(6) => "pnpm@8".into(),
                _ => "pnpm@10".into(),
            },
        };
        return (format!("npx --yes {v} install --frozen-lockfile"), "npm run");
    }
    if has("yarn.lock") {
        return match (named.filter(|n| n.starts_with("yarn@")), major) {
            (Some(n), Some(m)) if m >= 2 => {
                let v = n.trim_start_matches("yarn@");
                (format!("npx --yes @yarnpkg/cli-dist@{v} install --immutable"), "npm run")
            }
            _ => ("npx --yes yarn@1 install --frozen-lockfile".into(), "npm run"),
        };
    }
    if has("bun.lock") || has("bun.lockb") {
        return ("npx --yes bun install --frozen-lockfile".into(), "npm run");
    }
    if has("package-lock.json") || has("npm-shrinkwrap.json") {
        return ("npm ci".into(), "npm run");
    }
    ("npm install".into(), "npm run")
}

/// Programs that talk to a service and that nobody connects to.
const BOTS: &[&str] = &["telegraf", "grammy", "node-telegram-bot-api", "discord.js", "whatsapp-web.js"];
const PY_BOTS: &[&str] = &[
    "aiogram",
    "python-telegram-bot",
    "pytelegrambotapi",
    "telethon",
    "pyrogram",
    "discord.py",
    "vk-api",
];

fn free_port(f: &Found, from: u16) -> u16 {
    (from..from.saturating_add(500)).find(|p| !f.ports.contains(p)).unwrap_or(from)
}

fn way(kind: Kind, title: &str) -> Way {
    Way {
        kind,
        title: title.into(),
        build: String::new(),
        start: String::new(),
        port: None,
        inner_port: None,
        output: String::new(),
        node: None,
        needs: vec![],
        warnings: vec![],
        blocker: None,
    }
}

const NO_SYSTEMD: &str = "This server doesn't run systemd, which keeps the program going. A Dockerfile in the project would work here.";

fn node_way(f: &Found) -> Option<Way> {
    let text = f.files.get("package.json")?;
    let Ok(pkg) = serde_json::from_str::<Value>(text) else {
        let mut w = way(Kind::Service, "Node.js");
        w.blocker = Some("package.json can't be read: it isn't valid JSON.".into());
        return Some(w);
    };
    let script = |n: &str| pkg["scripts"][n].as_str().unwrap_or("").to_string();
    let start = script("start");
    // `npm start` that runs a development server isn't a way to run it for visitors.
    let dev = Regex::new(r"(^|\s)(vite|react-scripts start|ng serve|webpack serve|webpack-dev-server|parcel|astro dev|next dev|nuxt dev|gatsby develop)(\s|$)")
        .unwrap()
        .is_match(&start)
        && !start.contains("vite preview");
    let real_start = !start.is_empty() && !dev && !start.contains("vite preview") && !start.contains("astro preview");
    let has = |n: &str| has_dep(&pkg, n);
    let config = |prefix: &str| -> String {
        f.files
            .iter()
            .filter(|(n, _)| n.starts_with(prefix))
            .map(|(_, t)| t.as_str())
            .collect()
    };
    let port = free_port(f, 3000);

    let (title, pages, command): (&str, Option<&str>, String) = if has("next") {
        let exported = Regex::new(r#"output\s*:\s*['"]export['"]"#)
            .unwrap()
            .is_match(&config("next.config"));
        if exported {
            ("Next.js", Some("out"), String::new())
        } else if real_start && !start.contains("next start") {
            ("Next.js", None, "npm run start".into())
        } else {
            ("Next.js", None, format!("npx next start -H 127.0.0.1 -p {port}"))
        }
    } else if has("nuxt") {
        ("Nuxt", None, "node .output/server/index.mjs".into())
    } else if has("@sveltejs/kit") {
        if has("@sveltejs/adapter-static") {
            ("SvelteKit", Some("build"), String::new())
        } else {
            ("SvelteKit", None, "node build".into())
        }
    } else if has("astro") {
        if has("@astrojs/node") {
            ("Astro", None, "node ./dist/server/entry.mjs".into())
        } else {
            ("Astro", Some("dist"), String::new())
        }
    } else if has("@nestjs/core") {
        let c = if script("start:prod").is_empty() {
            "node dist/main"
        } else {
            "npm run start:prod"
        };
        ("NestJS", None, c.into())
    } else if real_start {
        let t = if has("express") {
            "Express"
        } else if has("fastify") {
            "Fastify"
        } else {
            "Node.js"
        };
        (t, None, "npm run start".into())
    } else if has("@angular/core") {
        ("Angular", Some("dist"), String::new())
    } else if has("react-scripts") {
        ("React", Some("build"), String::new())
    } else if has("gatsby") {
        ("Gatsby", Some("public"), String::new())
    } else if has("@docusaurus/core") {
        ("Docusaurus", Some("build"), String::new())
    } else if has("@11ty/eleventy") {
        ("Eleventy", Some("_site"), String::new())
    } else if has("vite") && !script("build").is_empty() {
        let t = if has("react") {
            "React"
        } else if has("vue") {
            "Vue"
        } else if has("svelte") {
            "Svelte"
        } else {
            "Vite"
        };
        (t, Some("dist"), String::new())
    } else {
        let main = pkg["main"].as_str().map(|m| m.trim_start_matches("./").to_string());
        let file = main
            .filter(|m| WORD.is_match(m) && (m.contains('/') || f.names.contains(m)))
            .or_else(|| {
                ["server.js", "index.js", "app.js", "main.js", "bot.js", "server.mjs", "index.mjs"]
                    .iter()
                    .find(|n| f.names.contains(**n))
                    .map(|n| n.to_string())
            });
        ("Node.js", None, file.map(|m| format!("node {m}")).unwrap_or_default())
    };

    let bot = pages.is_none() && BOTS.iter().any(|b| has(b)) && !has("express") && !has("fastify") && !has("next");
    let mut w = way(if pages.is_some() { Kind::Pages } else { Kind::Service }, title);
    w.node = choose_node(f, &pkg);
    let pre = w.node.map(|m| format!("PATH={}:$PATH ", node_bin(m))).unwrap_or_default();
    let (install, run) = package_manager(f, &pkg);
    let mut build = vec![format!("{pre}{install}")];
    if has("prisma") || has("@prisma/client") {
        build.push(format!("{pre}npx prisma generate"));
        if f.names.contains("prisma/") {
            build.push(format!("{pre}npx prisma migrate deploy"));
        }
    }
    if !script("build").is_empty() {
        build.push(format!("{pre}{run} build"));
    }
    w.build = build.join("\n");
    w.start = command;
    w.output = pages.unwrap_or("").into();
    if w.kind == Kind::Service {
        w.port = (!bot).then_some(port);
        if !f.systemd {
            w.blocker = Some(NO_SYSTEMD.into());
        }
        if w.start.is_empty() {
            w.warnings
                .push("Orbital couldn't tell which command starts this project. Its README usually says; type it below.".into());
        }
    }
    if title == "SvelteKit" && w.kind == Kind::Service && !has("@sveltejs/adapter-node") {
        w.warnings
            .push("SvelteKit needs @sveltejs/adapter-node in svelte.config.js to run on your own server.".into());
    }
    if let Some(m) = w.node.filter(|m| !f.our_nodes.contains(m)) {
        w.needs.push(Need {
            id: format!("node:{m}"),
            title: format!("Node.js {m} from nodejs.org, in /opt/orbital"),
        });
    }
    Some(w)
}

fn python_way(f: &Found) -> Option<Way> {
    let has = |n: &str| f.names.contains(n);
    let reqs = f.files.get("requirements.txt");
    let proj = f.files.get("pyproject.toml");
    let loose = ["main.py", "app.py", "bot.py", "server.py", "run.py"].iter().find(|n| has(n));
    if reqs.is_none() && proj.is_none() && !has("manage.py") && loose.is_none() {
        return None;
    }
    let deps = format!(
        "{}\n{}",
        reqs.map(String::as_str).unwrap_or(""),
        proj.map(String::as_str).unwrap_or("")
    )
    .to_lowercase();
    let dep = |n: &str| {
        Regex::new(&format!(r#"(?m)(^|["'\s]){}(\[|[<>=!~;,"'\s]|$)"#, regex::escape(n)))
            .unwrap()
            .is_match(&deps)
    };
    let port = free_port(f, 8000);
    let module = |p: &str| {
        let m = p.trim_start_matches("./").trim_end_matches(".py").replace('/', ".");
        WORD.is_match(&m).then_some(m)
    };
    // `./main.py:12:app = FastAPI(` → ("main", "app", "FastAPI")
    let found_app = f.apps.iter().find_map(|l| {
        let mut p = l.splitn(3, ':');
        let (file, _, code) = (p.next()?, p.next()?, p.next()?);
        let var = code.split([' ', ':', '=']).next()?.to_string();
        let class = code.split('(').next()?.rsplit([' ', '=']).next()?.to_string();
        (WORD.is_match(&var)).then_some((module(file)?, var, class))
    });

    let mut extra: Vec<&str> = vec![];
    let mut after: Vec<String> = vec![];
    let mut warnings: Vec<String> = vec![];
    let bin = ".venv/bin";
    let mut listens = true;
    let (title, mut start) = if has("manage.py") {
        // Settings are in .env; a plain command doesn't read it, systemd does.
        let env = "if [ -f .env ]; then set -a; . ./.env; set +a; fi; ";
        after.push(format!("{env}{bin}/python manage.py migrate --noinput"));
        if f.static_root {
            after.push(format!("{env}{bin}/python manage.py collectstatic --noinput"));
        }
        if !dep("whitenoise") {
            warnings.push(
                "Django doesn't serve its own CSS and images outside development. The whitenoise package is the easy way to add that."
                    .into(),
            );
        }
        warnings.push("Add your domain to ALLOWED_HOSTS, or Django answers with Bad Request.".into());
        let m = f.wsgi.iter().find_map(|w| module(w));
        if !dep("gunicorn") {
            extra.push("gunicorn");
        }
        (
            "Django",
            m.map(|m| format!("{bin}/gunicorn {m}:application -b 127.0.0.1:{port}"))
                .unwrap_or_default(),
        )
    } else if dep("streamlit") {
        let file = ["app.py", "main.py", "streamlit_app.py"].iter().find(|n| has(n));
        (
            "Streamlit",
            file.map(|n| format!("{bin}/streamlit run {n} --server.port {port} --server.address 127.0.0.1 --server.headless true"))
                .unwrap_or_default(),
        )
    } else if let Some((m, var, class)) = found_app {
        if matches!(class.as_str(), "Flask") {
            if !dep("gunicorn") {
                extra.push("gunicorn");
            }
            ("Flask", format!("{bin}/gunicorn {m}:{var} -b 127.0.0.1:{port}"))
        } else {
            if !dep("uvicorn") && !dep("fastapi[standard]") {
                extra.push("uvicorn");
            }
            let t = if class == "FastAPI" { "FastAPI" } else { "Python" };
            (t, format!("{bin}/uvicorn {m}:{var} --host 127.0.0.1 --port {port}"))
        }
    } else {
        listens = !PY_BOTS.iter().any(|b| dep(b));
        (
            if listens { "Python" } else { "Python bot" },
            loose.map(|n| format!("{bin}/python {n}")).unwrap_or_default(),
        )
    };
    // A Procfile is the author's own word.
    if let Some(c) = f
        .files
        .get("Procfile")
        .and_then(|p| p.lines().find_map(|l| l.strip_prefix("web:")))
        .map(str::trim)
        .filter(|c| !c.is_empty())
    {
        start = c.to_string();
        listens = true;
    }

    let mut build = vec!["python3 -m venv .venv".to_string()];
    if has("uv.lock") {
        build.push(format!("{bin}/pip install uv"));
        build.push(format!("{bin}/uv sync --frozen --inexact"));
    } else if has("poetry.lock") {
        build.push(format!("{bin}/pip install poetry"));
        build.push(format!("{bin}/poetry install --no-root"));
    } else if reqs.is_some() {
        build.push(format!("{bin}/pip install -r requirements.txt"));
    } else if proj.is_some() {
        build.push(format!("{bin}/pip install ."));
    } else {
        warnings
            .push("There is no requirements.txt, so no packages are installed. If the program needs any, list them in that file.".into());
    }
    if !extra.is_empty() {
        build.push(format!("{bin}/pip install {}", extra.join(" ")));
    }
    build.extend(after);

    let mut w = way(Kind::Service, title);
    w.build = build.join("\n");
    if start.is_empty() {
        warnings.insert(
            0,
            "Orbital couldn't tell which command starts this project. Its README usually says; type it below.".into(),
        );
    }
    w.start = start;
    w.port = listens.then_some(port);
    w.warnings = warnings;
    if !f.systemd {
        w.blocker = Some(NO_SYSTEMD.into());
    }
    if let Some((a, b)) = proj.and_then(|p| python_floor(p)) {
        if f.python.is_some_and(|v| v < (a, b)) {
            let (x, y) = f.python.unwrap_or_default();
            w.blocker = Some(format!(
                "This project needs Python {a}.{b} and the server has {x}.{y}. A Dockerfile in the project would bring its own version."
            ));
        }
    }
    if f.python.is_none() || !f.venv {
        w.needs.push(Need {
            id: "python".into(),
            title: "Python with venv, from the server's packages".into(),
        });
    }
    Some(w)
}

/// `requires-python = ">=3.12"` → (3, 12)
fn python_floor(pyproject: &str) -> Option<(u32, u32)> {
    let c = Regex::new(r#"(?m)^\s*requires-python\s*=\s*["']\s*(?:>=|~=|==|\^)\s*(\d+)\.(\d+)"#)
        .unwrap()
        .captures(pyproject)?;
    Some((c[1].parse().ok()?, c[2].parse().ok()?))
}

fn docker_needs(f: &Found) -> Vec<Need> {
    if f.docker && f.compose {
        return vec![];
    }
    vec![Need {
        id: "docker".into(),
        title: if f.docker {
            "Docker Compose"
        } else {
            "Docker, from the server's packages"
        }
        .into(),
    }]
}

fn dockerfile_way(f: &Found) -> Option<Way> {
    let t = f.files.get("Dockerfile")?;
    let mut w = way(Kind::Docker, "Dockerfile");
    let inner = t
        .lines()
        .rev()
        .find_map(|l| l.trim().strip_prefix("EXPOSE ").and_then(first_number))
        .and_then(|p| u16::try_from(p).ok())
        .filter(|p| *p > 0);
    if inner.is_none() {
        w.warnings
            .push("The Dockerfile doesn't say which port the app uses (EXPOSE). Check the port inside the container below.".into());
    }
    w.inner_port = Some(inner.unwrap_or(3000));
    w.port = Some(free_port(f, 3000));
    w.needs = docker_needs(f);
    Some(w)
}

pub const COMPOSE_NAMES: &[&str] = &["compose.yaml", "compose.yml", "docker-compose.yaml", "docker-compose.yml"];

fn compose_way(f: &Found) -> Option<(Way, bool)> {
    let t = COMPOSE_NAMES.iter().find_map(|n| f.files.get(*n))?;
    let builds = t.lines().any(|l| l.trim_start().starts_with("build:"));
    let mut w = way(Kind::Compose, "Docker Compose");
    w.needs = docker_needs(f);
    let open = Regex::new(r#"(?m)^\s*-\s*["']?(0\.0\.0\.0:)?\d{2,5}:\d{2,5}"#).unwrap().is_match(t);
    if open {
        w.warnings.push(
            "Its Compose file opens ports to everyone, past the firewall. Put 127.0.0.1: before a port that only this server needs, a database above all.".into(),
        );
    }
    Some((w, builds))
}

fn pages_way(f: &Found) -> Option<Way> {
    let dir = if f.names.contains("index.html") {
        "."
    } else {
        f.pages.first().map(String::as_str).filter(|d| WORD.is_match(d))?
    };
    let mut w = way(Kind::Pages, "Ready pages");
    w.output = dir.into();
    Some(w)
}

/// Names every server or framework sets itself: not worth asking for.
const OWN_ENV: &[&str] = &[
    "NODE_ENV",
    "PORT",
    "HOST",
    "HOSTNAME",
    "PATH",
    "HOME",
    "USER",
    "PWD",
    "CI",
    "DEV",
    "PROD",
    "SSR",
    "MODE",
    "BASE_URL",
    "TZ",
    "LANG",
    "SHELL",
    "TMPDIR",
    "TEMP",
    "VERCEL",
    "VERCEL_URL",
    "VERCEL_ENV",
    "NETLIFY",
    "ANALYZE",
    "NEXT_RUNTIME",
    "DJANGO_SETTINGS_MODULE",
    "PYTHONPATH",
    "VIRTUAL_ENV",
];

fn settings(f: &Found, local: &[(String, String)]) -> Vec<Setting> {
    let mut out: Vec<Setting> = Vec::new();
    let mut add = |name: &str, example: &str, value: &str| {
        if !KEY.is_match(name) || out.len() >= 100 {
            return;
        }
        match out.iter_mut().find(|s| s.name == name) {
            Some(s) => {
                if !value.is_empty() {
                    s.value = value.into();
                }
            }
            None => out.push(Setting {
                name: name.into(),
                example: example.into(),
                value: value.into(),
            }),
        }
    };
    for n in [".env.example", ".env.sample", ".env.template", ".env.dist", "env.example"] {
        if let Some(t) = f.files.get(n) {
            for (k, v) in parse_env(t) {
                if !matches!(k.as_str(), "PORT" | "HOST" | "NODE_ENV") {
                    add(&k, &v, "");
                }
            }
        }
    }
    // One that is in the repository holds its own values.
    let tracked = f.files.get(".env").map(|t| parse_env(t)).unwrap_or_default();
    for (k, v) in tracked.iter().chain(local) {
        if !matches!(k.as_str(), "PORT" | "HOST" | "NODE_ENV") {
            add(k, "", v);
        }
    }
    for n in &f.env_names {
        if !OWN_ENV.contains(&n.as_str()) && !n.starts_with("npm_") {
            add(n, "", "");
        }
    }
    out
}

/// What to do with the project: pure, from [`parse`]d facts. `local` holds the
/// values of this computer's own `.env`.
pub fn plan(dir: &str, f: &Found, local: &[(String, String)]) -> Plan {
    let node = node_way(f);
    let python = python_way(f);
    let mut ways = Vec::new();
    let compose = compose_way(f);
    // A Compose file that builds nothing is often only the database for
    // development: then the project itself comes first.
    let (first, last) = match compose {
        Some((w, true)) => (Some(w), None),
        Some((w, false)) => (None, Some(w)),
        None => (None, None),
    };
    ways.extend(first);
    ways.extend(dockerfile_way(f));
    ways.extend(node);
    ways.extend(python);
    if ways.iter().all(|w| matches!(w.kind, Kind::Compose | Kind::Docker)) || ways.is_empty() {
        ways.extend(pages_way(f));
    }
    ways.extend(last);

    let mut folders: Vec<String> = Vec::new();
    for s in &f.subs {
        if let Some((d, _)) = s.rsplit_once('/') {
            if WORD.is_match(d) && !folders.iter().any(|x| x == d) && folders.len() < 20 {
                folders.push(d.into());
            }
        }
    }
    let builds = ways
        .iter()
        .any(|w| w.node.is_some() || w.build.contains("npm") || w.build.contains("npx") || w.kind != Kind::Pages);
    let room = f.mem_available.map(|m| m + f.swap_free);
    let short = builds && room.is_some_and(|m| m < BUILD_MB);
    let size = f.mem_total.map(|m| crate::swap::suggest_mb(u64::from(m) * 1024 * 1024));
    let swap_mb = size.filter(|s| short && f.swap_total == 0 && f.disk_mb.is_some_and(|d| d > s + 3072));
    Plan {
        dir: dir.into(),
        ways,
        settings: settings(f, local),
        env_tracked: f.env_tracked,
        folders,
        branch: f.branch.clone(),
        user: f.user.clone(),
        swap_mb,
        memory_mb: room.filter(|_| short),
    }
}

/// Why nothing could be planned, in words about what was found.
pub fn unknown_reason(f: &Found) -> String {
    let has = |n: &str| f.names.contains(n);
    let lang = if has("composer.json") || has("artisan") {
        Some("PHP")
    } else if has("go.mod") {
        Some("Go")
    } else if has("pom.xml") || has("build.gradle") || has("build.gradle.kts") {
        Some("Java")
    } else if has("Gemfile") {
        Some("Ruby")
    } else if has("Cargo.toml") {
        Some("Rust")
    } else if f.names.iter().any(|n| n.ends_with(".csproj") || n.ends_with(".sln")) {
        Some(".NET")
    } else {
        None
    };
    match lang {
        Some(l) => format!("This looks like a {l} project. Orbital can run it when it has a Dockerfile; your AI assistant can write one."),
        None => "Orbital didn't find a package.json, requirements.txt, Dockerfile or index.html here.".into(),
    }
}

// ---------- starting ----------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartSpec {
    pub name: String,
    /// The folder inside the project, or empty.
    #[serde(default)]
    pub sub: String,
    pub kind: Kind,
    pub build: String,
    #[serde(default)]
    pub start: String,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub inner_port: Option<u16>,
    #[serde(default)]
    pub output: String,
    #[serde(default)]
    pub node: Option<u32>,
    /// Ids from [`Need`].
    #[serde(default)]
    pub needs: Vec<String>,
    #[serde(default)]
    pub swap_mb: Option<u32>,
    #[serde(default)]
    pub env: Vec<(String, String)>,
    /// The branch deployed later; none for a project copied from a folder.
    #[serde(default)]
    pub branch: Option<String>,
    /// The folder on this computer it came from.
    #[serde(default)]
    pub local_folder: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Install {
    Node(u32),
    Python,
    Docker,
}

/// The spec checked, with what has to be installed.
pub fn validate(s: &StartSpec) -> Result<(StartSpec, Vec<Install>)> {
    let bad = |m: &str| Err(Error::InvalidInput(m.into()));
    let mut s = s.clone();
    inside(&s.name, &s.sub)?;
    s.start = s.start.trim().to_string();
    s.output = s.output.trim().trim_matches('/').to_string();
    if s.kind == Kind::Service && s.start.is_empty() {
        return bad("type the command that starts the project");
    }
    for p in [s.port, (s.kind == Kind::Service).then_some(s.port).flatten()]
        .into_iter()
        .flatten()
    {
        crate::apps::validate_port(p)?;
    }
    if s.kind == Kind::Docker && (s.port.is_none() || s.inner_port.unwrap_or(0) == 0) {
        return bad("give both ports: the one on the server and the one inside the container");
    }
    if s.kind == Kind::Pages {
        if s.output.is_empty() {
            s.output = ".".into();
        }
        if s.output != "." && (!WORD.is_match(&s.output) || s.output.split('/').any(|p| p == ".." || p == ".")) {
            return bad("the folder with the pages is a folder inside the project, e.g. dist");
        }
    }
    if let Some(n) = s.node {
        if !NODE_RANGE.contains(&n) {
            return bad("that Node.js version can't be installed");
        }
    }
    if let Some(b) = &s.branch {
        crate::deploy::validate_branch(b)?;
    }
    render_env(&s.env)?;
    let mut installs = Vec::new();
    for n in &s.needs {
        installs.push(match n.as_str() {
            "python" => Install::Python,
            "docker" => Install::Docker,
            n => match n.strip_prefix("node:").and_then(|m| m.parse().ok()) {
                Some(m) if NODE_RANGE.contains(&m) => Install::Node(m),
                _ => return bad("that can't be installed here"),
            },
        });
    }
    Ok((s, installs))
}

/// Root: Node.js from nodejs.org beside the system's own, its checksum compared.
pub fn node_script(major: u32) -> String {
    format!(
        r#"set -e
case $(uname -m) in x86_64|amd64) a=x64 ;; aarch64|arm64) a=arm64 ;; *) echo "nodejs.org has no Node.js for $(uname -m)" >&2; exit 3 ;; esac
d=/opt/orbital/node-{major}
if [ -x "$d/bin/node" ]; then "$d/bin/node" -v; exit 0; fi
t=$(mktemp -d); trap 'rm -rf "$t"' EXIT
b=https://nodejs.org/dist/latest-v{major}.x
get() {{ if command -v curl >/dev/null 2>&1; then curl -fsSL --retry 2 -o "$2" "$1"; else wget -qO "$2" "$1"; fi; }}
get "$b/SHASUMS256.txt" "$t/sums"
f=$(awk -v e="-linux-$a.tar.gz" 'index($2, e) {{ print $2; exit }}' "$t/sums")
[ -n "$f" ] || {{ echo "nodejs.org has no Node.js {major} for this server" >&2; exit 3; }}
echo "Downloading $f …"
get "$b/$f" "$t/$f"
(cd "$t" && grep " $f\$" sums | sha256sum -c -)
mkdir -p /opt/orbital "$t/out"
tar -xzf "$t/$f" -C "$t/out" --strip-components=1 --no-same-owner
chmod 755 /opt/orbital "$t/out"
rm -rf "$d.new"; mv "$t/out" "$d.new"; mv "$d.new" "$d"
"$d/bin/node" -v"#
    )
}

/// Root: packages from the server's own repositories.
pub fn packages_script(apt: &str, dnf: &str) -> String {
    format!(
        "set -e\nif command -v apt-get >/dev/null 2>&1; then export DEBIAN_FRONTEND=noninteractive; apt-get update -q; apt-get install -y -q {apt}\nelif command -v dnf >/dev/null 2>&1; then dnf install -y {dnf}\nelif command -v yum >/dev/null 2>&1; then yum install -y {dnf}\nelse echo 'This server has neither apt nor dnf; install it with its own package manager.' >&2; exit 2; fi"
    )
}

/// The Compose file around a project's Dockerfile.
pub fn compose_file(name: &str, port: u16, inner: u16) -> String {
    format!(
        "# Created by Orbital: runs this project's Dockerfile.\n# It listens on 127.0.0.1:{port} only; a website in nginx leads to it.\nname: {name}\nservices:\n  app:\n    build: .\n    restart: unless-stopped\n    ports:\n      - \"127.0.0.1:{port}:{inner}\"\n    env_file: .env\n    environment:\n      PORT: \"{inner}\"\n"
    )
}

pub fn write_file_script(dir: &str, file: &str) -> Result<String> {
    Ok(format!(
        "cd -- {} && cat > {}",
        quote(crate::shell::validate_path(dir)?),
        quote(file)
    ))
}

/// Starts (and after a change, rebuilds and restarts) a Docker project.
pub fn up_command(kind: Kind) -> String {
    let file = if kind == Kind::Docker {
        format!("-f {COMPOSE_FILE} ")
    } else {
        String::new()
    };
    format!("docker compose {file}up -d --build --remove-orphans")
}

/// The environment the service gets besides the project's own settings.
pub fn service_env(s: &StartSpec, dir: &str) -> Vec<(String, String)> {
    let mut path = Vec::new();
    if s.build.contains(".venv") {
        path.push(format!("{dir}/.venv/bin"));
    }
    path.extend(s.node.map(node_bin));
    let mut env = Vec::new();
    if !path.is_empty() {
        path.push("/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".into());
        env.push(("PATH".to_string(), path.join(":")));
    }
    if let Some(p) = s.port {
        env.push(("PORT".into(), p.to_string()));
        // Nuxt, SvelteKit and Astro listen where HOST says; nginx leads to them.
        if s.start.contains(".output/server") || s.start == "node build" || s.start.contains("dist/server/entry") {
            env.push(("HOST".into(), "127.0.0.1".into()));
        }
    }
    if s.start.contains("python") || s.build.contains(".venv") {
        env.push(("PYTHONUNBUFFERED".into(), "1".into()));
    } else {
        env.push(("NODE_ENV".into(), "production".into()));
    }
    env
}

/// Root, read-only: does the service stay up, and where does it listen?
pub fn service_check_script(unit: &str, wants_port: bool) -> Result<String> {
    let u = quote(crate::shell::validate_unit(unit)?);
    let tries = if wants_port { 40 } else { 6 };
    Ok(format!(
        r#"export LC_ALL=C; i=0; since=$(($(date +%s) - 4))
while [ $i -lt {tries} ]; do
  st=$(systemctl is-active -- {u}); n=$(systemctl show -p NRestarts --value -- {u}); g=$(systemctl show -p ControlGroup --value -- {u})
  [ "$st" = failed ] && break; [ "${{n:-0}}" -ge 3 ] && break
  l=; if [ -n "$g" ]; then p=$(cat "/sys/fs/cgroup$g/cgroup.procs" "/sys/fs/cgroup/systemd$g/cgroup.procs" 2>/dev/null | sort -u | sed 's/.*/pid=&,/' | paste -sd'|' -); [ -n "$p" ] && l=$(ss -Hltnp 2>/dev/null | grep -E "$p" | awk '{{ print $4 }}' | sort -u); fi
  [ {want} = 1 ] && [ -n "$l" ] && break
  i=$((i+1)); sleep 1
done
echo "@@state $st"; echo "@@restarts ${{n:-0}}"
for a in $l; do echo "@@listen $a"; c=$(curl -s -o /dev/null -m 10 -w '%{{http_code}}' "http://127.0.0.1:${{a##*:}}/" 2>/dev/null); echo "@@http ${{a##*:}} ${{c:-000}}"; done
echo "@@log"; journalctl -u {u} --since "@$since" -n 60 --no-pager -o cat 2>/dev/null"#,
        want = u8::from(wants_port)
    ))
}

/// The same for a Compose project in `dir`.
pub fn compose_check_script(dir: &str, kind: Kind) -> Result<String> {
    let d = quote(crate::shell::validate_path(dir)?);
    let file = if kind == Kind::Docker {
        format!("-f {COMPOSE_FILE} ")
    } else {
        String::new()
    };
    Ok(format!(
        r#"export LC_ALL=C; cd -- {d} || exit 3
look() {{ for c in $(docker compose {file}ps -aq); do docker inspect -f '{{{{.State.Status}}}} {{{{.State.ExitCode}}}} {{{{.RestartCount}}}} {{{{range $p, $b := .NetworkSettings.Ports}}}}{{{{range $b}}}}{{{{.HostIp}}}}:{{{{.HostPort}}}} {{{{end}}}}{{{{end}}}}' "$c"; done; }}
i=0; while [ $i -lt 30 ]; do
  sleep 2; i=$((i+2)); r=$(look); ok=
  echo "$r" | grep -qE '^(restarting|dead)|^exited [1-9]|^[a-z]+ [0-9]+ ([3-9]|[1-9][0-9])' && break
  for a in $(echo "$r" | grep -oE '[^ ]+:[0-9]+' | sort -u); do c=$(curl -s -o /dev/null -m 5 -w '%{{http_code}}' "http://127.0.0.1:${{a##*:}}/" 2>/dev/null); [ "${{c:-000}}" != 000 ] && ok=1; done
  [ -n "$ok" ] && break
done
st=active; [ -z "$r" ] && st=failed; echo "$r" | grep -qE '^(restarting|dead)|^exited [1-9]' && st=failed
echo "@@state $st"; echo "@@restarts 0"
for a in $(echo "$r" | grep -oE '[^ ]+:[0-9]+' | sort -u); do echo "@@listen $a"; c=$(curl -s -o /dev/null -m 5 -w '%{{http_code}}' "http://127.0.0.1:${{a##*:}}/" 2>/dev/null); echo "@@http ${{a##*:}} ${{c:-000}}"; done
echo "@@log"; docker compose {file}logs --no-color --tail 60 2>&1"#
    ))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Checked {
    pub active: bool,
    /// (port, open to every address, HTTP code when it answered)
    pub ports: Vec<(u16, bool, Option<u16>)>,
    pub log: String,
}

pub fn parse_check(out: &str) -> Checked {
    let mut c = Checked::default();
    let mut restarts = 0u32;
    let (head, log) = match out.split_once("@@log\n") {
        Some((h, l)) => (h, l),
        None => (out.trim_end_matches("@@log"), ""),
    };
    for l in head.lines() {
        if let Some(v) = l.strip_prefix("@@state ") {
            c.active = v.trim() == "active";
        } else if let Some(v) = l.strip_prefix("@@restarts ") {
            restarts = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = l.strip_prefix("@@listen ") {
            if let Some((a, p)) = v.trim().rsplit_once(':') {
                if let Ok(p) = p.parse::<u16>() {
                    let open = !(a.starts_with("127.") || a == "[::1]" || a == "::1" || a.starts_with("[::ffff:127."));
                    match c.ports.iter_mut().find(|x| x.0 == p) {
                        Some(x) => x.1 |= open,
                        None => c.ports.push((p, open, None)),
                    }
                }
            }
        } else if let Some((p, code)) = l.strip_prefix("@@http ").and_then(|v| v.split_once(' ')) {
            let code = code.trim().parse::<u16>().ok().filter(|c| *c > 0);
            if let (Ok(p), Some(code)) = (p.parse::<u16>(), code) {
                if let Some(x) = c.ports.iter_mut().find(|x| x.0 == p) {
                    x.2 = Some(code);
                }
            }
        }
    }
    // Up at this moment, but only between two crashes.
    if restarts >= 3 {
        c.active = false;
    }
    c.log = log.trim_end().to_string();
    c
}

impl Checked {
    /// The port visitors should be led to: the wanted one if it is there,
    /// else one that answers HTTP, else the first.
    pub fn main_port(&self, wanted: Option<u16>) -> Option<(u16, bool, Option<u16>)> {
        self.ports
            .iter()
            .find(|p| Some(p.0) == wanted)
            .or_else(|| self.ports.iter().find(|p| p.2.is_some()))
            .or_else(|| self.ports.first())
            .copied()
    }
}

/// Where the built pages are: `output`, or the nearest folder inside it that has an index.html.
pub fn find_pages_script(dir: &str, output: &str) -> Result<String> {
    Ok(format!(
        "cd -- {} || exit 3; o={}; if [ -f \"$o/index.html\" ]; then echo \"@@root $o\"; else f=$(find \"$o\" -maxdepth 4 -name index.html -not -path '*/node_modules/*' 2>/dev/null | awk '{{ print length($0), $0 }}' | sort -n | head -n 1 | cut -d' ' -f2-); if [ -n \"$f\" ]; then echo \"@@root $(dirname \"$f\")\"; else echo \"There is no index.html in $o after the build.\" >&2; ls -A | head -n 40 >&2; exit 4; fi; fi",
        quote(crate::shell::validate_path(dir)?),
        quote(output)
    ))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeployKey {
    pub public: String,
    /// The repository's address for this key.
    pub url: String,
    /// The page where the key is added.
    pub page: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fetched {
    /// The repository is private (or doesn't exist): add this key to it and try again.
    pub key: Option<DeployKey>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRead {
    pub plan: Plan,
    /// Why there is no way to run it.
    pub unknown: Option<String>,
}

/// How starting ended. A failed build or program isn't an error of Orbital's:
/// it comes back with what was printed.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Started {
    pub ok: bool,
    /// The step it stopped at.
    pub failed: Option<String>,
    /// The end of what that step, or the program, printed.
    pub output: String,
    pub app_id: Option<String>,
    pub unit: Option<String>,
    pub port: Option<u16>,
    /// Another port than planned.
    pub moved: bool,
    /// It listens on every address, not just for this server.
    pub open: bool,
    pub http: Option<u16>,
    /// Pages: the folder for the website.
    pub root: Option<String>,
}

#[cfg(test)]
#[path = "project_tests.rs"]
mod tests;
