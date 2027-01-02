//! Deploy on git push. The server asks its own git remote once a minute (a systemd timer),
//! so nothing has to reach it from outside. A new commit is fast-forwarded to, built,
//! restarted and checked; if any of that fails the previous commit is put back and built
//! again, and the failing commit is left alone until a newer one is pushed.
//!
//! git and the build run as the login user; only a service or Compose restart runs as root.

use crate::deploy::{self, App, RestartKind};
use crate::error::{Error, Result};
use crate::shell::{quote, validate_unit};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};

pub const BASE: &str = "/opt/orbital-autodeploy";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoDeployInput {
    /// Asked after the restart; an error or no answer means the deploy is rolled back.
    pub health_url: Option<String>,
    /// A saved Telegram alert channel to tell about each deploy.
    pub channel_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoDeploy {
    pub on: bool,
    pub health_url: Option<String>,
    pub telegram: bool,
    /// Unix seconds of the last deploy this did; `None` before the first push.
    pub last_at: Option<i64>,
    pub last_ok: bool,
    pub last_message: Option<String>,
}

static ID: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9-]{0,63}$").unwrap());
static USER: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_.-]{0,63}$").unwrap());

fn check_id(id: &str) -> Result<&str> {
    if ID.is_match(id) {
        Ok(id)
    } else {
        Err(Error::InvalidInput(format!("{id:?} isn't an app id")))
    }
}

pub fn validate_health(url: Option<&str>) -> Result<Option<String>> {
    let Some(u) = url.map(str::trim).filter(|u| !u.is_empty()) else {
        return Ok(None);
    };
    let ok = (u.starts_with("http://") || u.starts_with("https://"))
        && u.len() <= 500
        && !u.chars().any(|c| c.is_whitespace() || c.is_control());
    if !ok {
        return Err(Error::InvalidInput("the address to check starts with http:// or https://".into()));
    }
    Ok(Some(u.to_string()))
}

/// The script the timer runs, for an app whose files are in `base`/<id>.
pub fn run_script(app: &App, user: &str, health: Option<&str>, base: &str) -> Result<String> {
    let dir = quote(&format!("{base}/{}", check_id(&app.id)?));
    if !USER.is_match(user) {
        return Err(Error::InvalidInput(format!("{user:?} isn't a user name")));
    }
    let path = quote(crate::shell::validate_path(&app.path)?);
    let branch = quote(deploy::validate_branch(&app.branch)?);
    let target = app.restart_target.clone().unwrap_or_default();
    let restart = match app.restart_kind {
        RestartKind::None => "true".to_string(),
        RestartKind::Service => {
            let u = quote(validate_unit(&target)?);
            format!("systemctl restart {u} && sleep 3 && systemctl is-active --quiet {u}")
        }
        RestartKind::Compose => format!("( cd -- {path} && docker compose up -d )"),
        RestartKind::Command => {
            if target.trim().is_empty() || target.contains('\n') {
                return Err(Error::InvalidInput("enter the restart command, on one line".into()));
            }
            r#"as_user sh "$d/restart.sh""#.to_string()
        }
    };
    let check = match validate_health(health)? {
        None => "true".to_string(),
        Some(u) => format!(
            r#"healthy() {{
  i=0
  while [ "$i" -lt 10 ]; do
    code=$(curl -s -o /dev/null -w '%{{http_code}}' --max-time 10 {u}) || code=000
    case "$code" in 2*|3*|401|403) return 0;; esac
    i=$((i+1)); sleep 3
  done
  echo "the app didn't answer properly after the restart (HTTP $code)"
  return 1
}}
healthy"#,
            u = quote(&u)
        ),
    };
    Ok(format!(
        r#"#!/bin/sh
# Written by Orbital (Deploy). Runs every minute; does nothing until a new commit is pushed.
set -u
export LC_ALL=C GIT_TERMINAL_PROMPT=0
d={dir}
app={name}
user={user}
home=$(eval echo "~$user")
as_user() {{
  if [ "$(id -u)" = 0 ] && [ "$user" != root ]; then runuser -u "$user" -- env HOME="$home" "$@"; else "$@"; fi
}}
g() {{ as_user git -C {path} "$@"; }}
say() {{
  echo "$(date +%s) $1 $2" > "$d/status"
  [ -f "$d/telegram" ] || return 0
  {{ read -r token; read -r chat; }} < "$d/telegram"
  printf 'url = "https://api.telegram.org/bot%s/sendMessage"\n' "$token" \
    | curl -s -o /dev/null --max-time 15 -K - --data-urlencode "chat_id=$chat" --data-urlencode "text=$app on $(hostname): $2" || true
}}
if ! mkdir "$d/lock" 2>/dev/null; then
  # A run that was killed leaves its lock behind.
  [ -n "$(find "$d/lock" -prune -mmin +120 2>/dev/null)" ] || exit 0
fi
trap 'rmdir "$d/lock" 2>/dev/null' EXIT
# Rolled back by hand, or someone is working on another branch here: leave it alone.
[ "$(g symbolic-ref --short -q HEAD)" = {branch} ] || exit 0
g fetch -q origin {branch} || exit 0
new=$(g rev-parse FETCH_HEAD) || exit 0
old=$(g rev-parse HEAD) || exit 0
[ "$new" = "$old" ] && exit 0
# Already behind us (someone rolled forward by hand), or already tried and failed.
g merge-base --is-ancestor "$new" "$old" && exit 0
[ "$new" = "$(cat "$d/skip" 2>/dev/null)" ] && exit 0
subject=$(g log -1 --format=%s "$new")
if [ -n "$(g status --porcelain --untracked-files=no)" ]; then
  echo "$new" > "$d/skip"
  say fail "not deployed: files were changed on the server and aren't committed"
  exit 0
fi
ship() {{
  as_user sh "$d/build.sh" && {{ {restart}; }} && {{
{check}
  }}
}}
if ! g merge -q --ff-only "$new" > "$d/last.log" 2>&1; then
  echo "$new" > "$d/skip"
  say fail "not deployed: the branch was rewritten, so it can't be fast-forwarded"
  exit 0
fi
if ship >> "$d/last.log" 2>&1; then
  rm -f "$d/skip"
  say ok "deployed $subject"
else
  why=$(grep -v '^[[:space:]]*$' "$d/last.log" | tail -n 2 | tr '\n' ' ' | cut -c 1-300)
  echo "$new" > "$d/skip"
  g reset -q --hard "$old"
  if ship >> "$d/last.log" 2>&1; then
    say fail "$subject failed and was rolled back. $why"
  else
    say fail "$subject failed, and the previous version didn't come back up either. $why"
  fi
fi
"#,
        name = quote(&app.name.replace(['\n', '\r'], " ")),
        user = quote(user),
    ))
}

/// The build commands as a script that stops at the first failure.
pub fn build_script(app: &App) -> String {
    format!("set -e\ncd -- {}\n{}\n", quote(&app.path), app.build)
}

pub fn restart_script(app: &App) -> String {
    format!("cd -- {} && {}\n", quote(&app.path), app.restart_target.clone().unwrap_or_default())
}

/// What is run (as root, on stdin) to turn it on. `telegram` is the bot token and chat id.
pub fn install_script(app: &App, user: &str, health: Option<&str>, telegram: Option<(&str, &str)>) -> Result<String> {
    let id = check_id(&app.id)?;
    let dir = format!("{BASE}/{id}");
    let run = run_script(app, user, health, BASE)?;
    let meta = serde_json::json!({ "healthUrl": validate_health(health)?, "telegram": telegram.is_some() }).to_string();
    let mut files = vec![
        ("run.sh", run, "755"),
        ("build.sh", build_script(app), "644"),
        ("restart.sh", restart_script(app), "644"),
        ("meta.json", meta + "\n", "644"),
    ];
    if let Some((token, chat)) = telegram {
        if token
            .chars()
            .chain(chat.chars())
            .any(|c| c.is_whitespace() || c.is_control() || c == '"' || c == '\\')
        {
            return Err(Error::InvalidInput("that Telegram channel's details don't look right".into()));
        }
        files.push(("telegram", format!("{token}\n{chat}\n"), "600"));
    }
    let end = format!("ORBITAL_FILE_{}", uuid::Uuid::new_v4().simple());
    let mut out = String::from(
        "set -e\n[ -d /run/systemd/system ] || { echo \"deploy on push needs systemd, which this server doesn't run\" >&2; exit 3; }\ncommand -v curl >/dev/null 2>&1 || { echo \"deploy on push needs curl on the server\" >&2; exit 3; }\n",
    );
    out += &format!(
        "d={}\nmkdir -p \"$d\"\nchmod 755 \"$d\"\nrm -f \"$d/telegram\" \"$d/skip\"\n",
        quote(&dir)
    );
    for (name, text, mode) in files {
        out += &format!("( umask 077; cat > \"$d/{name}\" <<'{end}'\n{text}{end}\n)\nchmod {mode} \"$d/{name}\"\n");
    }
    let unit = format!("orbital-autodeploy-{id}");
    out += &format!(
        "cat > /etc/systemd/system/{unit}.service <<'{end}'\n[Unit]\nDescription=Orbital: deploy on push\nAfter=network-online.target\n\n[Service]\nType=oneshot\nExecStart=/bin/sh {dir}/run.sh\nTimeoutStartSec=1h\n{end}\ncat > /etc/systemd/system/{unit}.timer <<'{end}'\n[Unit]\nDescription=Orbital: deploy on push, every minute\n\n[Timer]\nOnBootSec=60\nOnUnitInactiveSec=60\nAccuracySec=5\n\n[Install]\nWantedBy=timers.target\n{end}\nsystemctl daemon-reload\nsystemctl enable --now {unit}.timer\n"
    );
    Ok(out)
}

pub fn remove_command(id: &str) -> Result<String> {
    let unit = format!("orbital-autodeploy-{}", check_id(id)?);
    Ok(format!(
        "systemctl disable --now {unit}.timer 2>/dev/null || true; rm -f /etc/systemd/system/{unit}.timer /etc/systemd/system/{unit}.service; systemctl daemon-reload; rm -rf -- {BASE}/{id}"
    ))
}

/// Read as the login user: none of these files is secret.
pub fn status_command(id: &str) -> Result<String> {
    let dir = format!("{BASE}/{}", check_id(id)?);
    Ok(format!(
        "[ -f {dir}/meta.json ] || exit 0; cat {dir}/meta.json; [ -f {dir}/status ] && cat {dir}/status; exit 0"
    ))
}

pub fn parse_status(out: &str) -> AutoDeploy {
    let mut lines = out.lines();
    let Some(meta) = lines.next().and_then(|l| serde_json::from_str::<serde_json::Value>(l).ok()) else {
        return AutoDeploy::default();
    };
    let mut a = AutoDeploy {
        on: true,
        health_url: meta["healthUrl"].as_str().map(String::from),
        telegram: meta["telegram"].as_bool().unwrap_or(false),
        ..Default::default()
    };
    if let Some(l) = lines.next() {
        let mut p = l.splitn(3, ' ');
        a.last_at = p.next().and_then(|t| t.parse().ok());
        a.last_ok = p.next() == Some("ok");
        a.last_message = p.next().map(|m| m.trim().to_string()).filter(|m| !m.is_empty());
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::path::Path;
    use std::process::Command;

    fn app(path: &str, build: &str) -> App {
        App {
            id: "a1".into(),
            profile_id: "p1".into(),
            name: "Shop".into(),
            path: path.into(),
            branch: "main".into(),
            build: build.into(),
            restart_kind: RestartKind::None,
            restart_target: None,
            local_folder: None,
            created_at: String::new(),
        }
    }

    #[cfg(unix)]
    fn git(dir: &Path, args: &[&str]) {
        let o = Command::new("git")
            .args([
                "-c",
                "user.email=t@example.com",
                "-c",
                "user.name=t",
                "-c",
                "init.defaultBranch=main",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    }

    // The scripts are for Linux servers: they need a POSIX shell, tar and git paths.
    #[cfg(unix)]
    #[test]
    fn a_push_is_deployed_and_a_broken_one_is_rolled_back() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let (origin, work, live) = (root.join("origin.git"), root.join("work"), root.join("live"));
        git(&root, &["init", "-q", "--bare", origin.to_str().unwrap()]);
        git(&root, &["clone", "-q", origin.to_str().unwrap(), "work"]);
        let push = |text: &str, message: &str| {
            std::fs::write(work.join("version"), text).unwrap();
            git(&work, &["add", "."]);
            git(&work, &["commit", "-q", "-m", message]);
            git(&work, &["push", "-q", "origin", "HEAD:main"]);
        };
        push("one", "first");
        git(&root, &["clone", "-q", "-b", "main", origin.to_str().unwrap(), "live"]);

        // The "build" copies the version out, and refuses to build a broken one.
        let a = app(live.to_str().unwrap(), "grep -qv broken version\ncp version ../running");
        let dir = root.join("a1");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("build.sh"), build_script(&a)).unwrap();
        let user = String::from_utf8(Command::new("id").arg("-un").output().unwrap().stdout).unwrap();
        let script = run_script(&a, user.trim(), None, root.to_str().unwrap()).unwrap();
        let run = || assert!(Command::new("sh").arg("-c").arg(&script).status().unwrap().success());
        let status = || std::fs::read_to_string(dir.join("status")).unwrap_or_default();

        run();
        assert_eq!(status(), "", "nothing new, nothing done");
        push("two", "second");
        run();
        assert!(status().contains(" ok deployed second"), "{}", status());
        assert_eq!(std::fs::read_to_string(root.join("running")).unwrap(), "two");

        push("broken", "third");
        run();
        assert!(status().contains(" fail third failed and was rolled back"), "{}", status());
        assert_eq!(std::fs::read_to_string(live.join("version")).unwrap(), "two");
        std::fs::remove_file(dir.join("status")).unwrap();
        run();
        assert_eq!(status(), "", "the failing commit isn't tried again every minute");

        push("four", "fix");
        run();
        assert!(status().contains(" ok deployed fix"), "{}", status());
        assert_eq!(std::fs::read_to_string(root.join("running")).unwrap(), "four");

        // A manual rollback leaves a detached checkout, which is left where it is.
        std::fs::remove_file(dir.join("status")).unwrap();
        git(&live, &["checkout", "-q", "--detach", "HEAD~2"]);
        run();
        assert_eq!(status(), "");
        assert_eq!(std::fs::read_to_string(live.join("version")).unwrap(), "two");
        git(&live, &["checkout", "-q", "main"]);

        // Uncommitted work on the server is never overwritten.
        std::fs::write(live.join("version"), "edited by hand").unwrap();
        push("five", "fifth");
        run();
        assert!(status().contains("aren't committed"), "{}", status());
        assert_eq!(std::fs::read_to_string(live.join("version")).unwrap(), "edited by hand");
    }

    #[test]
    fn the_install_script_is_valid_and_checks_its_input() {
        let mut a = app("/srv/shop", "npm ci\nnpm run build");
        a.restart_kind = RestartKind::Service;
        a.restart_target = Some("shop.service".into());
        let s = install_script(&a, "deploy", Some("https://example.com/health"), Some(("123:abc", "42"))).unwrap();
        assert!(Command::new("sh").arg("-n").arg("-c").arg(&s).status().unwrap().success(), "{s}");
        assert!(install_script(&a, "bad user;", None, None).is_err());
        assert!(install_script(&a, "deploy", Some("file:///etc/passwd"), None).is_err());
        assert!(install_script(&a, "deploy", None, Some(("tok\"en", "42"))).is_err());
        assert!(remove_command("../etc").is_err());
    }

    #[test]
    fn status_is_read_back() {
        assert!(!parse_status("").on);
        let s = parse_status("{\"healthUrl\":null,\"telegram\":true}\n1767225600 fail third failed and was rolled back\n");
        assert!(s.on && s.telegram && !s.last_ok);
        assert_eq!(s.last_at, Some(1767225600));
        assert_eq!(s.last_message.as_deref(), Some("third failed and was rolled back"));
    }
}
