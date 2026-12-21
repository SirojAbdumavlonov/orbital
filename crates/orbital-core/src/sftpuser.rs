//! SFTP-only accounts: a user who can move files in one folder over SFTP and
//! nothing else (no shell, no port forwarding). Orbital makes it the standard
//! way: a group `orbital-sftp`, one sshd drop-in with a `Match Group` block
//! (`ChrootDirectory`, `ForceCommand internal-sftp`), and per user a
//! root-owned folder `/srv/sftp/<name>` holding a `files` folder the user owns.
//! The sign-in uses the same SSH port as everything else: from Orbital, add it
//! as an SFTP server with this user.
//!
//! Every script is fixed text; the only values are the validated user name and
//! public key, quoted. The password goes over stdin to chpasswd, never into a script.

use crate::error::{Error, Result};
use crate::shell::quote;
use crate::users::{validate_key, validate_user};
use serde::Serialize;

pub const GROUP: &str = "orbital-sftp";
pub const DROPIN: &str = "/etc/ssh/sshd_config.d/20-orbital-sftp.conf";
pub const ROOT: &str = "/srv/sftp";
pub const KEYS: &str = "/etc/ssh/orbital-sftp-keys";

/// The drop-in: applies to every member of the group, and to nobody else.
pub fn dropin() -> String {
    format!(
        "# Managed by Orbital: SFTP-only accounts (members of the group {GROUP}).\n\
         Match Group {GROUP}\n\
         \x20   ChrootDirectory {ROOT}/%u\n\
         \x20   ForceCommand internal-sftp\n\
         \x20   AuthorizedKeysFile {KEYS}/%u\n\
         \x20   AllowTcpForwarding no\n\
         \x20   AllowAgentForwarding no\n\
         \x20   X11Forwarding no\n\
         \x20   PermitTTY no\n\
         \x20   PermitTunnel no\n"
    )
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SftpState {
    /// sshd_config reads /etc/ssh/sshd_config.d (without it the drop-in would do nothing).
    pub includes_dropins: bool,
    /// Orbital's drop-in is in place.
    pub enabled: bool,
    pub users: Vec<String>,
    /// Whether sshd allows password sign-in at all (None when it couldn't be read).
    pub password_login: Option<bool>,
}

/// The sshd serving this connection may have been started with its own config file
/// (`sshd -f`). Then /etc/ssh is not what it reads: a rule written there would
/// pass `sshd -T` and still confine nobody. Walks up from this shell to find out.
const OTHER_CONFIG: &str = "p=$$; cfg=\n\
while [ \"${p:-0}\" -gt 1 ]; do\n\
  if [ \"$(cat /proc/$p/comm 2>/dev/null)\" = sshd ]; then\n\
    a=$(tr '\\0' ' ' < /proc/$p/cmdline 2>/dev/null)\n\
    case \"$a\" in *\" -f \"*) cfg=${a#* -f }; cfg=${cfg%% *};; esac\n\
  fi\n\
  p=$(awk '/^PPid:/{print $2}' /proc/$p/status 2>/dev/null)\n\
done\n\
case \"$cfg\" in ''|/etc/ssh/sshd_config) ;; *) echo @@otherconfig; exit 5;; esac\n";

/// One read-only look: the Include line, our drop-in, the group's members and whether passwords are allowed.
pub fn state_script() -> String {
    format!(
        "export LC_ALL=C\n\
         grep -Eiq '^[[:space:]]*Include[[:space:]]+.*sshd_config\\.d' /etc/ssh/sshd_config 2>/dev/null && echo @@include\n\
         [ -f {d} ] && echo @@dropin\n\
         g=$(getent group {GROUP} 2>/dev/null | cut -d: -f3)\n\
         [ -n \"$g\" ] && echo \"@@members $(getent passwd | awk -F: -v g=\"$g\" '$4==g {{print $1}}' | paste -sd, -)\"\n\
         S=$(command -v sshd || echo /usr/sbin/sshd)\n\
         \"$S\" -T 2>/dev/null | grep -i '^passwordauthentication ' | head -n1 | sed 's/^/@@pw /'\n\
         true\n",
        d = quote(DROPIN)
    )
}

pub fn parse_state(out: &str) -> SftpState {
    let mut s = SftpState::default();
    for l in out.lines() {
        let l = l.trim();
        if l == "@@include" {
            s.includes_dropins = true;
        } else if l == "@@dropin" {
            s.enabled = true;
        } else if let Some(m) = l.strip_prefix("@@members") {
            s.users = m.split(',').map(str::trim).filter(|n| !n.is_empty()).map(String::from).collect();
        } else if let Some(p) = l.strip_prefix("@@pw ") {
            s.password_login = p.split_whitespace().nth(1).map(|v| v.eq_ignore_ascii_case("yes"));
        }
    }
    s
}

/// Creates the account, its folders and (if missing) the drop-in; checks the config with `sshd -t`
/// and that sshd now really treats the user as SFTP-only, undoing everything when it doesn't.
/// With `with_password` it reads `name:password` for chpasswd from stdin.
pub fn create_script(name: &str, key: Option<&str>, with_password: bool) -> Result<String> {
    let user = validate_user(name)?;
    if user == "root" {
        return Err(Error::InvalidInput("root can't be an SFTP-only account".into()));
    }
    if !with_password && key.is_none() {
        return Err(Error::InvalidInput(
            "give the account a password or a public key, or it couldn't sign in".into(),
        ));
    }
    let u = quote(user);
    let home = quote(&format!("{ROOT}/{user}"));
    let keyfile = quote(&format!("{KEYS}/{user}"));
    let key_step = match key {
        Some(k) => format!(
            "mkdir -p {keys} && chmod 755 {keys} && printf '%s\\n' {k} > {keyfile} && chmod 644 {keyfile}\n",
            keys = quote(KEYS),
            k = quote(validate_key(k)?)
        ),
        None => String::new(),
    };
    let pass_step = if with_password { "chpasswd\n" } else { "" };
    Ok(format!(
        "export LC_ALL=C\n\
         {OTHER_CONFIG}\
         S=$(command -v sshd || echo /usr/sbin/sshd)\n\
         grep -Eiq '^[[:space:]]*Include[[:space:]]+.*sshd_config\\.d' /etc/ssh/sshd_config 2>/dev/null || {{ echo @@noinclude; exit 5; }}\n\
         command -v internal-sftp >/dev/null 2>&1 || [ -x /usr/lib/openssh/sftp-server ] || [ -x /usr/libexec/openssh/sftp-server ] || [ -x /usr/lib/ssh/sftp-server ] || {{ echo @@nosftp; exit 5; }}\n\
         id {u} >/dev/null 2>&1 && {{ echo @@exists; exit 6; }}\n\
         [ -e {home} ] && {{ echo @@folderexists; exit 6; }}\n\
         NL=$(command -v nologin || echo /usr/sbin/nologin)\n\
         made=0; [ -f {d} ] || made=1\n\
         undo() {{ userdel {u} >/dev/null 2>&1; rm -rf -- {home}; rm -f -- {keyfile}; [ $made = 1 ] && rm -f -- {d}; }}\n\
         getent group {g} >/dev/null || groupadd {g} || exit 1\n\
         mkdir -p {root} && chown root:root {root} && chmod 755 {root} || exit 1\n\
         mkdir {home} && chown root:root {home} && chmod 755 {home} || exit 1\n\
         useradd -M -g {g} -d /files -s \"$NL\" -- {u} </dev/null || {{ undo; exit 1; }}\n\
         mkdir {home}/files && chown {u}:{g} {home}/files && chmod 750 {home}/files || {{ undo; exit 1; }}\n\
         {pass_step}\
         {key_step}\
         if [ $made = 1 ]; then\n\
           mkdir -p /etc/ssh/sshd_config.d && cat > {d} <<'ORBITAL_SFTP_EOF' && chmod 644 {d} || {{ undo; exit 1; }}\n\
         {dropin}ORBITAL_SFTP_EOF\n\
         fi\n\
         mkdir -p /run/sshd 2>/dev/null\n\
         if ! out=$(\"$S\" -t 2>&1); then printf '%s\\n' \"$out\"; undo; echo @@restored; exit 3; fi\n\
         if ! \"$S\" -T -C user={user},host=localhost,addr=127.0.0.1 2>/dev/null | grep -qi '^forcecommand internal-sftp'; then undo; echo @@notapplied; exit 4; fi\n\
         systemctl reload ssh 2>/dev/null || systemctl reload sshd 2>/dev/null || service ssh reload 2>/dev/null || service sshd reload 2>/dev/null || echo @@noreload\n\
         echo @@done\n",
        d = quote(DROPIN),
        g = quote(GROUP),
        root = quote(ROOT),
        dropin = dropin(),
    ))
}

/// Takes the account away (only one that is in the group). Its files stay unless `delete_files`.
pub fn remove_script(name: &str, delete_files: bool) -> Result<String> {
    let user = validate_user(name)?;
    let u = quote(user);
    let home = quote(&format!("{ROOT}/{user}"));
    let files = if delete_files {
        format!("rm -rf -- {home}\n")
    } else {
        String::new()
    };
    Ok(format!(
        "export LC_ALL=C\n\
         id -nG {u} 2>/dev/null | tr ' ' '\\n' | grep -qx {g} || {{ echo @@notours; exit 6; }}\n\
         userdel {u} || exit 1\n\
         rm -f -- {keyfile}\n\
         {files}echo @@done\n",
        g = quote(GROUP),
        keyfile = quote(&format!("{KEYS}/{user}")),
    ))
}

/// What the result of `create_script` means for the user, as words.
pub fn explain(out: &str, _code: i32) -> Option<String> {
    let has = |m: &str| out.contains(m);
    Some(
        if has("@@otherconfig") {
            "This server's SSH service runs from its own config file (sshd -f), not /etc/ssh/sshd_config, so a rule added there would confine nobody. Nothing was changed."
        } else if has("@@noinclude") {
            "This server's sshd doesn't read /etc/ssh/sshd_config.d, so the SFTP-only rule couldn't be added. Nothing was changed."
        } else if has("@@nosftp") {
            "This server has no SFTP server for sshd (internal-sftp), so an SFTP-only account wouldn't work. Nothing was changed."
        } else if has("@@exists") {
            "An account with that name already exists. Pick another name; Orbital won't turn an existing account into an SFTP-only one."
        } else if has("@@folderexists") {
            "The folder for that account already exists. Nothing was changed."
        } else if has("@@restored") {
            "sshd refused the new setting, so Orbital took everything back. Nothing was changed."
        } else if has("@@notapplied") {
            "sshd didn't apply the SFTP-only rule to the account (another setting wins), so Orbital took everything back."
        } else if has("@@notours") {
            "That account isn't one of Orbital's SFTP-only accounts, so Orbital won't remove it."
        } else {
            return None;
        }
        .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh_ok(s: &str) {
        let o = std::process::Command::new("sh").arg("-n").arg("-c").arg(s).output().unwrap();
        assert!(o.status.success(), "{s}\n{}", String::from_utf8_lossy(&o.stderr));
    }

    #[test]
    fn scripts_are_valid_shell() {
        sh_ok(&state_script());
        sh_ok(&create_script("upload", None, true).unwrap());
        sh_ok(&create_script("upload", Some("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIabc user@host"), false).unwrap());
        sh_ok(&remove_script("upload", true).unwrap());
        sh_ok(&remove_script("upload", false).unwrap());
    }

    #[test]
    fn names_and_credentials_are_checked() {
        assert!(create_script("up load", None, true).is_err());
        assert!(create_script("a;rm -rf /", None, true).is_err());
        assert!(create_script("root", None, true).is_err());
        assert!(create_script("upload", None, false).is_err(), "needs a way to sign in");
        assert!(create_script("upload", Some("ssh-ed25519 AAAA\nssh-rsa BBBB"), false).is_err());
        assert!(remove_script("../x", false).is_err());
    }

    #[test]
    fn the_password_never_enters_a_script() {
        let s = create_script("upload", None, true).unwrap();
        assert!(s.contains("chpasswd\n"));
        assert!(!s.contains("hunter"), "passwords go over stdin");
    }

    #[test]
    fn the_dropin_only_matches_the_group_and_locks_it_down() {
        let d = dropin();
        assert!(d.contains("Match Group orbital-sftp"));
        for l in [
            "ForceCommand internal-sftp",
            "ChrootDirectory /srv/sftp/%u",
            "PermitTTY no",
            "AllowTcpForwarding no",
        ] {
            assert!(d.contains(l), "{l}");
        }
        // The drop-in text is the one the script writes.
        assert!(create_script("upload", None, true).unwrap().contains(&d));
    }

    #[test]
    fn state_is_read_from_the_script_output() {
        let s = parse_state("@@include\n@@dropin\n@@members alice,bob\n@@pw passwordauthentication no\n");
        assert_eq!(
            s,
            SftpState {
                includes_dropins: true,
                enabled: true,
                users: vec!["alice".into(), "bob".into()],
                password_login: Some(false)
            }
        );
        assert_eq!(parse_state(""), SftpState::default());
        assert_eq!(parse_state("@@members \n").users, Vec::<String>::new());
    }

    #[test]
    fn failures_are_explained_in_words() {
        assert!(explain("@@noinclude\n", 5).unwrap().contains("sshd_config.d"));
        assert!(explain("@@exists\n", 6).unwrap().contains("already exists"));
        assert!(explain("@@done\n", 0).is_none());
    }
}
