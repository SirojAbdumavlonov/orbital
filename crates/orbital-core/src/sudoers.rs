//! Sudo rules (Sudo rules tab): who may run what as root. Reading shows every
//! rule in /etc/sudoers and /etc/sudoers.d. Orbital writes only its own files
//! (`/etc/sudoers.d/90-orbital-<who>`), each checked by `visudo` before it is
//! put in place, and removes only those.

use crate::error::{Error, Result};
use crate::shell::quote;
use crate::ssh::SshSession;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};

pub const PREFIX: &str = "90-orbital-";
const MARK: &str = "# Written by Orbital";

static WHO: Lazy<Regex> = Lazy::new(|| Regex::new(r"^%?[a-z_][a-z0-9_-]{0,31}$").unwrap());
/// A full path, then plain arguments. Nothing sudoers or a shell reads specially.
static COMMAND: Lazy<Regex> = Lazy::new(|| Regex::new(r"^/[A-Za-z0-9._+/-]{1,200}( [A-Za-z0-9._+@/=-]{1,100}){0,10}$").unwrap());

/// A rule to write.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SudoRule {
    /// A user, or `%group`.
    pub who: String,
    /// No password asked.
    #[serde(default)]
    pub no_password: bool,
    /// Full commands; empty means every command.
    #[serde(default)]
    pub commands: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SudoLine {
    pub file: String,
    pub who: String,
    pub text: String,
    pub no_password: bool,
    /// Orbital wrote the file, so it can remove it.
    pub ours: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SudoReport {
    pub rules: Vec<SudoLine>,
    /// The login user and the groups it is in.
    pub login: String,
    pub login_groups: Vec<String>,
    /// The files could be read (needs root).
    pub readable: bool,
}

/// Read as root: every rule line with its file.
pub const SCRIPT: &str = r#"export LC_ALL=C
if [ -r /etc/sudoers ]; then
  for f in /etc/sudoers /etc/sudoers.d/*; do
    [ -f "$f" ] || continue
    echo "@@file $f"
    head -c 20000 "$f"
    echo
  done
fi
true"#;

/// Run as the login user: who we are and our groups.
pub const WHOAMI: &str = "id -un; id -Gn";

pub fn parse(out: &str, whoami: &str) -> SudoReport {
    let mut r = SudoReport::default();
    let mut lines = whoami.lines();
    r.login = lines.next().unwrap_or_default().trim().to_string();
    r.login_groups = lines.next().unwrap_or_default().split_whitespace().map(String::from).collect();
    let mut file = String::new();
    let mut ours = false;
    let mut pending = String::new();
    for line in out.lines() {
        if let Some(f) = line.strip_prefix("@@file ") {
            file = f.trim().to_string();
            ours = false;
            pending.clear();
            r.readable = true;
            continue;
        }
        let t = line.trim();
        if t.starts_with(MARK) {
            ours = file.rsplit('/').next().is_some_and(|n| n.starts_with(PREFIX));
        }
        // A trailing backslash carries the rule onto the next line.
        if let Some(head) = t.strip_suffix('\\') {
            pending.push_str(head);
            continue;
        }
        let full = format!("{pending}{t}");
        pending.clear();
        let full = full.trim();
        let skip = full.is_empty()
            || full.starts_with('#')
            || full.starts_with('@')
            || full.starts_with("Defaults")
            || full.contains("_Alias")
            || !full.contains('=');
        if skip {
            continue;
        }
        r.rules.push(SudoLine {
            file: file.clone(),
            who: full.split_whitespace().next().unwrap_or_default().to_string(),
            text: full.split_whitespace().collect::<Vec<_>>().join(" "),
            no_password: full.contains("NOPASSWD:"),
            ours,
        });
    }
    r
}

/// Whether a rule about `who` applies to the user we sign in as.
pub fn touches_login(who: &str, login: &str, groups: &[String]) -> bool {
    match who.strip_prefix('%') {
        Some(g) => groups.iter().any(|x| x == g),
        None => who == login,
    }
}

pub fn validate(rule: &SudoRule) -> Result<SudoRule> {
    let who = rule.who.trim().to_string();
    if !WHO.is_match(&who) || who == "root" {
        return Err(Error::InvalidInput(
            "name a user (not root) or a %group: lowercase letters, digits, - and _".into(),
        ));
    }
    let commands: Vec<String> = rule
        .commands
        .iter()
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
        .collect();
    if commands.len() > 20 {
        return Err(Error::InvalidInput("at most 20 commands in one rule".into()));
    }
    if let Some(bad) = commands.iter().find(|c| !COMMAND.is_match(c) || c.split('/').any(|p| p == "..")) {
        return Err(Error::InvalidInput(format!(
            "{bad:?} isn't a command with its full path, such as /usr/bin/systemctl restart nginx"
        )));
    }
    Ok(SudoRule {
        who,
        no_password: rule.no_password,
        commands,
    })
}

/// The file's name for `who`.
pub fn file_name(who: &str) -> String {
    match who.strip_prefix('%') {
        Some(g) => format!("{PREFIX}group-{g}"),
        None => format!("{PREFIX}{who}"),
    }
}

pub fn render(rule: &SudoRule) -> Result<String> {
    let r = validate(rule)?;
    let tag = if r.no_password { "NOPASSWD: " } else { "" };
    let commands = if r.commands.is_empty() {
        "ALL".into()
    } else {
        r.commands.join(", ")
    };
    Ok(format!("{MARK} (Sudo rules tab).\n{} ALL=(ALL:ALL) {tag}{commands}\n", r.who))
}

/// Puts the rule (read from stdin) in place after `visudo` accepts it, alone
/// and as part of the whole configuration; the previous file comes back if not.
/// A complaint the server already had about another file doesn't count: only
/// one that appears with the new rule does.
/// Names with a dot are ignored by sudo, so the temporary one can't take effect.
pub fn install_command(who: &str) -> Result<String> {
    if !WHO.is_match(who) {
        return Err(Error::InvalidInput(format!("{who:?} isn't a user or %group")));
    }
    let path = quote(&format!("/etc/sudoers.d/{}", file_name(who)));
    let tmp = quote(&format!("/etc/sudoers.d/{}.tmp", file_name(who)));
    let old = quote(&format!("/etc/sudoers.d/{}.old", file_name(who)));
    Ok(format!(
        r#"set -e
[ -d /etc/sudoers.d ] || {{ echo "this server has no /etc/sudoers.d"; exit 4; }}
umask 227
before=$(visudo -c 2>&1) && was_ok=1 || was_ok=0
rm -f {tmp} {old}
cat > {tmp}
visudo -cf {tmp} >/dev/null || {{ rm -f {tmp}; echo "visudo refused the rule"; exit 3; }}
[ ! -f {path} ] || cp -p {path} {old}
mv -f {tmp} {path}
chmod 440 {path}
if ! after=$(visudo -c 2>&1); then
  new=$(printf '%s\n' "$after" | grep -v 'parsed OK$' | grep -vxF -e "$before" || true)
  if [ "$was_ok" = 1 ] || [ -n "$new" ]; then
    if [ -f {old} ]; then mv -f {old} {path}; else rm -f {path}; fi
    printf '%s\n' "$after"
    echo "visudo refused the configuration, so nothing was changed"; exit 3
  fi
fi
rm -f {old}"#
    ))
}

/// Removes one of Orbital's files (never any other).
pub fn remove_command(file: &str) -> Result<String> {
    let name = file.strip_prefix("/etc/sudoers.d/").unwrap_or(file);
    let who = name.strip_prefix(PREFIX).unwrap_or_default();
    if who.is_empty()
        || !who
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
    {
        return Err(Error::InvalidInput("only rules Orbital added can be removed here".into()));
    }
    let path = quote(&format!("/etc/sudoers.d/{name}"));
    Ok(format!("grep -qF {} {path} && rm -f {path}", quote(MARK)))
}

impl SshSession {
    pub async fn sudo_rules(&self) -> Result<SudoReport> {
        let me = self.exec(WHOAMI).await?;
        let (o, _) = self.exec_inspect(SCRIPT).await?;
        Ok(parse(&o.stdout, &me.stdout))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rules_and_knows_its_own() {
        let out = "@@file /etc/sudoers\nDefaults env_reset\n# comment\nroot ALL=(ALL:ALL) ALL\n%sudo ALL=(ALL:ALL) ALL\nUser_Alias X = a\n@includedir /etc/sudoers.d\n@@file /etc/sudoers.d/90-orbital-deploy\n# Written by Orbital (Sudo rules tab).\ndeploy ALL=(ALL:ALL) NOPASSWD: /usr/bin/systemctl restart nginx, \\\n  /usr/bin/true\n@@file /etc/sudoers.d/custom\n# Written by Orbital\nbob ALL=(ALL) ALL\n";
        let r = parse(out, "deploy\ndeploy sudo docker\n");
        assert_eq!(
            r.rules.iter().map(|x| x.who.as_str()).collect::<Vec<_>>(),
            ["root", "%sudo", "deploy", "bob"]
        );
        assert!(r.rules[2].ours && r.rules[2].no_password && r.rules[2].text.ends_with("/usr/bin/true"));
        assert!(!r.rules[3].ours, "a copied comment doesn't make a file ours");
        assert!(touches_login("%sudo", &r.login, &r.login_groups) && touches_login("deploy", &r.login, &r.login_groups));
        assert!(!touches_login("bob", &r.login, &r.login_groups));
        assert!(!parse("", "").readable);
    }

    /// The install script under sh, with a stand-in `visudo`.
    #[cfg(unix)]
    #[test]
    fn only_complaints_the_rule_causes_undo_it() {
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;
        use std::process::{Command, Stdio};
        let other = "echo '/etc/sudoers.d/runner: bad permissions'; exit 1";
        // (what `visudo -c` says without the rule, with it, whether it stays)
        for (without, with, stays) in [
            ("exit 0", "exit 0", true),
            ("exit 0", "echo 'syntax error'; exit 1", false),
            (other, other, true),
            (other, "echo 'syntax error near line 2'; exit 1", false),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let rules = dir.path().join("sudoers.d");
            std::fs::create_dir(&rules).unwrap();
            let file = rules.join("90-orbital-anna");
            let visudo = dir.path().join("visudo");
            let fake = format!(
                "#!/bin/sh\n[ \"$1\" = -cf ] && exit 0\nif [ -f '{}' ]; then {with}; else {without}; fi\n",
                file.display()
            );
            std::fs::write(&visudo, fake).unwrap();
            std::fs::set_permissions(&visudo, std::fs::Permissions::from_mode(0o755)).unwrap();
            let script = install_command("anna").unwrap().replace("/etc/sudoers.d", rules.to_str().unwrap());
            let path = format!("{}:{}", dir.path().display(), std::env::var("PATH").unwrap());
            let mut child = Command::new("sh")
                .args(["-c", &script])
                .env("PATH", path)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(b"anna ALL=(ALL) ALL\n").unwrap();
            assert_eq!(child.wait().unwrap().success(), stays, "{without} / {with}");
            assert_eq!(file.exists(), stays, "{without} / {with}");
        }
    }

    #[test]
    fn writes_only_checked_rules() {
        let rule = |who: &str, c: &[&str]| SudoRule {
            who: who.into(),
            no_password: true,
            commands: c.iter().map(|s| s.to_string()).collect(),
        };
        assert_eq!(
            render(&rule("%deploy", &[])).unwrap().lines().nth(1).unwrap(),
            "%deploy ALL=(ALL:ALL) NOPASSWD: ALL"
        );
        assert!(render(&rule("anna", &["/usr/bin/systemctl restart nginx"])).is_ok());
        for bad in ["root", "a b", "ALL", "x\ny"] {
            assert!(render(&rule(bad, &[])).is_err(), "{bad}");
        }
        for bad in [
            "systemctl",
            "/bin/sh -c 'x'",
            "/bin/a, ALL",
            "/bin/a\nroot ALL=(ALL) ALL",
            "/usr/../bin/sh",
        ] {
            assert!(render(&rule("anna", &[bad])).is_err(), "{bad}");
        }
        assert_eq!(file_name("%web"), "90-orbital-group-web");
        assert!(remove_command("/etc/sudoers.d/90-orbital-anna").is_ok());
        for bad in [
            "/etc/sudoers",
            "/etc/sudoers.d/custom",
            "/etc/sudoers.d/90-orbital-../x",
            "90-orbital-",
        ] {
            assert!(remove_command(bad).is_err(), "{bad}");
        }
    }
}
