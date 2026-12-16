//! "Safe save" for configuration files — the feature that makes editing
//! /etc/nginx/nginx.conf from a GUI not scary:
//!
//! 1. content is uploaded to a private temp file,
//! 2. validators that accept a file path check the temp file *before* install,
//! 3. the original is backed up (`<file>.orbital-bak-<timestamp>`, last 5 kept; for a
//!    symlink next to the file it points to, never in a folder like sites-enabled),
//! 4. the new content is written in place (owner, mode and inode preserved),
//! 5. whole-config validators (`nginx -t`, `sshd -t`, …) run after install and
//!    the original is restored automatically if they fail.

use crate::error::{Error, Result};
use crate::shell::{parent, quote, validate_path};
use crate::ssh::SshSession;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ValidateStage {
    /// Validate the temp file before touching the real one (`{file}` placeholder).
    PreInstall,
    /// Validate the live config after install; roll back on failure.
    PostInstall,
    /// Validated locally before upload.
    Local,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Validator {
    pub name: String,
    pub command: String,
    pub stage: ValidateStage,
}

fn v(name: &str, command: &str, stage: ValidateStage) -> Option<Validator> {
    Some(Validator {
        name: name.into(),
        command: command.into(),
        stage,
    })
}

pub fn detect_validator(path: &str) -> Option<Validator> {
    use ValidateStage::*;
    let file = path.rsplit('/').next().unwrap_or(path);
    if path.starts_with("/etc/nginx/") || path.starts_with("/usr/local/openresty/nginx/conf/") {
        return v("nginx", "nginx -t", PostInstall);
    }
    if path == "/etc/ssh/sshd_config" || path.starts_with("/etc/ssh/sshd_config.d/") {
        return v("sshd", "sshd -t", PostInstall);
    }
    if path.starts_with("/etc/apache2/") || path.starts_with("/etc/httpd/") {
        return v("apache", "apachectl configtest", PostInstall);
    }
    if path.starts_with("/etc/haproxy/") && file.ends_with(".cfg") {
        return v("haproxy", "haproxy -c -f {file}", PreInstall);
    }
    if path == "/etc/sudoers" || path.starts_with("/etc/sudoers.d/") {
        return v("sudoers", "visudo -cf {file}", PreInstall);
    }
    if path.starts_with("/etc/caddy/") && file == "Caddyfile" {
        return v("caddy", "caddy validate --adapter caddyfile --config {file}", PreInstall);
    }
    if matches!(file, "docker-compose.yml" | "docker-compose.yaml" | "compose.yml" | "compose.yaml") {
        return v("docker compose", "docker compose -f {path} config -q", PostInstall);
    }
    if path.starts_with("/etc/systemd/system/") && (file.ends_with(".service") || file.ends_with(".timer")) {
        return v("systemd", "systemd-analyze verify {path}", PostInstall);
    }
    if path.starts_with("/etc/fail2ban/") && (file.ends_with(".conf") || file.ends_with(".local")) {
        return v("fail2ban", "fail2ban-client --test", PostInstall);
    }
    if path == "/etc/fstab" {
        return v("fstab", "findmnt --verify --tab-file {file}", PreInstall);
    }
    if file.ends_with(".json") {
        return v("json", "", Local);
    }
    None
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SafeWriteReport {
    pub path: String,
    pub bytes: usize,
    pub privileged: bool,
    pub backup_path: Option<String>,
    pub validator: Option<String>,
    pub validator_output: Option<String>,
    pub new_mtime: Option<u32>,
    /// e.g. "nginx" -> UI offers "Reload nginx now".
    pub suggested_reload: Option<String>,
}

/// Sets `$r` to where `path`'s backups belong: the file a symlink points to, else `path`
/// itself. A backup beside a link in `sites-enabled/` would be loaded as another site.
fn resolve_link(path: &str) -> String {
    let f = quote(path);
    format!("r={f}; if [ -L {f} ]; then t=$(readlink -f -- {f}) && [ -n \"$t\" ] && r=$t; fi")
}

/// Backs up `path` and writes `tmp` over it. Prints `BACKUP <backup path>`, `EMPTY` or `NEW`.
/// An empty file (one just made with New file, say) has nothing worth keeping: no backup.
fn install_script(path: &str, tmp: &str, ts: &str) -> String {
    let (f, t) = (quote(path), quote(tmp));
    format!(
        "set -e; trap \"rm -f -- {t}\" EXIT; {resolve}; \
         if [ -s {f} ]; then b=\"$r.orbital-bak-{ts}\"; cp -p -- {f} \"$b\"; cat -- {t} > {f}; printf 'BACKUP %s\\n' \"$b\"; \
         ls -1t -- \"$r\".orbital-bak-* 2>/dev/null | tail -n +6 | while IFS= read -r old; do rm -f -- \"$old\"; done; \
         elif [ -e {f} ]; then cat -- {t} > {f}; echo EMPTY; \
         else mkdir -p -- {d}; cp -- {t} {f}; chmod 644 -- {f}; echo NEW; fi",
        resolve = resolve_link(path),
        d = quote(&parent(path))
    )
}

fn render(cmd: &str, file: &str, path: &str) -> String {
    cmd.replace("{file}", &quote(file)).replace("{path}", &quote(path))
}

fn suggested_reload(validator: &Option<Validator>) -> Option<String> {
    match validator.as_ref()?.name.as_str() {
        "nginx" => Some("nginx.service".into()),
        "sshd" => Some("ssh.service".into()),
        "apache" => Some("apache2.service".into()),
        "haproxy" => Some("haproxy.service".into()),
        "caddy" => Some("caddy.service".into()),
        "fail2ban" => Some("fail2ban.service".into()),
        _ => None,
    }
}

impl SshSession {
    async fn run_maybe_privileged(&self, cmd: &str, privileged: bool) -> Result<crate::ssh::ExecOutput> {
        if privileged {
            self.exec_privileged(cmd).await
        } else {
            self.exec(cmd).await
        }
    }

    pub async fn safe_write(
        &self,
        path: &str,
        content: &str,
        validator: Option<Validator>,
        privileged: bool,
        expected_mtime: Option<u32>,
    ) -> Result<SafeWriteReport> {
        validate_path(path)?;
        if let Some(val) = &validator {
            if val.stage == ValidateStage::Local && path.ends_with(".json") {
                serde_json::from_str::<serde_json::Value>(content).map_err(|e| Error::ValidationFailed {
                    validator: "json".into(),
                    output: format!("invalid JSON: {e}"),
                })?;
            }
        }
        let sftp = self.sftp().await?;
        if let Some(expected) = expected_mtime {
            if let Ok(a) = sftp.metadata(path).await {
                if a.mtime.is_some() && a.mtime != Some(expected) {
                    return Err(Error::Conflict { remote_mtime: a.mtime });
                }
            }
        }

        // 1. stage to a private temp file (0600) the login user can write.
        let tmp = format!("/tmp/.orbital-{}", uuid::Uuid::new_v4().simple());
        {
            use russh_sftp::protocol::{FileAttributes, OpenFlags};
            use tokio::io::AsyncWriteExt;
            let mut attrs = FileAttributes::empty();
            attrs.permissions = Some(0o600);
            let mut f = sftp
                .open_with_flags_and_attributes(tmp.clone(), OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE, attrs)
                .await?;
            f.write_all(content.as_bytes()).await?;
            f.shutdown().await?;
        }
        let cleanup = || async {
            let _ = sftp.remove_file(tmp.clone()).await;
        };

        // 2. pre-install validation against the temp file.
        let mut validator_output = None;
        if let Some(val) = validator.as_ref().filter(|v| v.stage == ValidateStage::PreInstall) {
            let o = self
                .run_maybe_privileged(&format!("{} 2>&1", render(&val.command, &tmp, path)), privileged)
                .await;
            match o {
                Ok(o) if o.ok() => validator_output = Some(o.combined()),
                Ok(o) => {
                    cleanup().await;
                    return Err(Error::ValidationFailed {
                        validator: val.name.clone(),
                        output: o.combined(),
                    });
                }
                Err(e) => {
                    cleanup().await;
                    return Err(e);
                }
            }
        }

        // 3+4. backup and install in place.
        let ts = chrono::Utc::now().format("%Y%m%d%H%M%S").to_string();
        let f = quote(path);
        let script = install_script(path, &tmp, &ts);
        let out = self.run_maybe_privileged(&script, privileged).await?;
        if !out.ok() {
            cleanup().await;
            let msg = out.combined();
            if msg.to_lowercase().contains("permission denied") {
                return Err(Error::PermissionDenied(msg));
            }
            return Err(Error::Remote {
                code: out.exit_code,
                stderr: msg,
            });
        }
        let backup_path = out.stdout.lines().find_map(|l| l.strip_prefix("BACKUP ")).map(String::from);
        let was_empty = out.stdout.lines().any(|l| l == "EMPTY");

        // 5. post-install validation with automatic rollback.
        if let Some(val) = validator.as_ref().filter(|v| v.stage == ValidateStage::PostInstall) {
            let o = self
                .run_maybe_privileged(&format!("{} 2>&1", render(&val.command, path, path)), privileged)
                .await?;
            if !o.ok() {
                let rollback = match &backup_path {
                    Some(b) => format!("cat -- {b} > {f} && rm -f -- {b}", b = quote(b)),
                    // It was there but empty: empty it again, keeping the file.
                    None if was_empty => format!(": > {f}"),
                    None => format!("rm -f -- {f}"),
                };
                let rb = self.run_maybe_privileged(&rollback, privileged).await?;
                let mut output = o.combined();
                if !rb.ok() {
                    output.push_str(&format!("\n\n⚠ ROLLBACK FAILED: {}", rb.combined()));
                    if let Some(b) = &backup_path {
                        output.push_str(&format!(" — backup kept at {b}"));
                    }
                }
                return Err(Error::ValidationFailed {
                    validator: val.name.clone(),
                    output,
                });
            }
            validator_output = Some(o.combined());
        }

        Ok(SafeWriteReport {
            path: path.to_string(),
            bytes: content.len(),
            privileged,
            backup_path,
            suggested_reload: suggested_reload(&validator),
            validator: validator.map(|v| v.name),
            validator_output,
            new_mtime: sftp.metadata(path).await.ok().and_then(|a| a.mtime),
        })
    }

    /// The content of one backup of `path` (root-only backups with `privileged`).
    pub async fn read_backup(&self, path: &str, backup: &str, privileged: bool) -> Result<String> {
        validate_path(path)?;
        validate_path(backup)?;
        if !is_backup_of(path, backup) && !self.is_backup_of_target(path, backup, privileged).await? {
            return Err(Error::InvalidInput(format!("{backup} isn't a backup of {path}")));
        }
        let o = self
            .run_maybe_privileged(&format!("cat -- {}", quote(backup)), privileged)
            .await?
            .check()?;
        if o.stdout.len() as u64 > crate::sftp::MAX_EDIT_BYTES {
            return Err(Error::InvalidInput("the backup is too large to show".into()));
        }
        Ok(o.stdout)
    }

    /// Is `backup` a backup of the file that `path` links to?
    async fn is_backup_of_target(&self, path: &str, backup: &str, privileged: bool) -> Result<bool> {
        let o = self
            .run_maybe_privileged(&format!("{}; printf '%s\\n' \"$r\"", resolve_link(path)), privileged)
            .await?
            .check()?;
        Ok(is_backup_of(o.stdout.trim_end_matches('\n'), backup))
    }

    pub async fn list_backups(&self, path: &str, privileged: bool) -> Result<Vec<String>> {
        validate_path(path)?;
        let o = self
            // Backups made before the app was renamed end in `.outpost-bak-`.
            .run_maybe_privileged(
                // Next to a link's target, and next to the link itself, where older versions put them.
                &format!(
                    "{resolve}; if [ \"$r\" = {p} ]; then ls -1t -- {p}.orbital-bak-* {p}.outpost-bak-* 2>/dev/null; else ls -1t -- \"$r\".orbital-bak-* \"$r\".outpost-bak-* {p}.orbital-bak-* {p}.outpost-bak-* 2>/dev/null; fi || true",
                    resolve = resolve_link(path),
                    p = quote(path)
                ),
                privileged,
            )
            .await?;
        Ok(o.stdout.lines().map(String::from).filter(|l| !l.is_empty()).collect())
    }
}

/// `backup` is `path` followed by `.orbital-bak-<digits>` (or the old `.outpost-bak-`).
pub fn is_backup_of(path: &str, backup: &str) -> bool {
    backup
        .strip_prefix(path)
        .and_then(|rest| rest.strip_prefix(".orbital-bak-").or_else(|| rest.strip_prefix(".outpost-bak-")))
        .is_some_and(|ts| !ts.is_empty() && ts.len() <= 20 && ts.chars().all(|c| c.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_backups_of_a_file_only() {
        assert!(is_backup_of(
            "/etc/nginx/nginx.conf",
            "/etc/nginx/nginx.conf.orbital-bak-20261117093000"
        ));
        assert!(is_backup_of("/etc/hosts", "/etc/hosts.outpost-bak-20261101000000"));
        assert!(!is_backup_of("/etc/hosts", "/etc/shadow"));
        assert!(!is_backup_of("/etc/hosts", "/etc/hosts.orbital-bak-"));
        assert!(!is_backup_of("/etc/hosts", "/etc/hosts.orbital-bak-1/../../shadow"));
        assert!(!is_backup_of("/etc/hosts", "/etc/hostsX.orbital-bak-1"));
    }
    #[cfg(unix)]
    #[test]
    fn a_link_is_backed_up_next_to_the_file_it_points_to() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (available, enabled) = (root.join("sites-available"), root.join("sites enabled"));
        std::fs::create_dir(&available).unwrap();
        std::fs::create_dir(&enabled).unwrap();
        let (real, link) = (available.join("shop"), enabled.join("shop"));
        std::fs::write(&real, "old\n").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let tmp = root.join("staged");
        let run = |path: &std::path::Path, ts: &str| {
            std::fs::write(&tmp, "new\n").unwrap();
            let o = std::process::Command::new("sh")
                .arg("-c")
                .arg(install_script(path.to_str().unwrap(), tmp.to_str().unwrap(), ts))
                .output()
                .unwrap();
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
            assert!(!tmp.exists(), "the staged file is cleaned up");
            String::from_utf8(o.stdout).unwrap()
        };

        let backup = available.join("shop.orbital-bak-20261216120000");
        assert_eq!(run(&link, "20261216120000"), format!("BACKUP {}\n", backup.display()));
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), "old\n");
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "new\n");
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(
            std::fs::read_dir(&enabled).unwrap().count(),
            1,
            "nothing but the link in sites-enabled"
        );

        // Only five are kept, counted where they are.
        for i in 1..=6 {
            run(&link, &format!("2026121612000{i}"));
        }
        let kept = std::fs::read_dir(&available)
            .unwrap()
            .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().contains("orbital-bak-"))
            .count();
        assert_eq!(kept, 5);

        // An ordinary file is still backed up beside itself.
        let plain = root.join("app.conf");
        std::fs::write(&plain, "a\n").unwrap();
        assert_eq!(run(&plain, "1"), format!("BACKUP {}.orbital-bak-1\n", plain.display()));
    }

    #[test]
    fn detection() {
        assert_eq!(detect_validator("/etc/nginx/sites-enabled/shop").unwrap().command, "nginx -t");
        assert_eq!(detect_validator("/etc/ssh/sshd_config").unwrap().name, "sshd");
        assert_eq!(detect_validator("/etc/sudoers.d/deploy").unwrap().stage, ValidateStage::PreInstall);
        assert_eq!(detect_validator("/srv/app/docker-compose.yml").unwrap().name, "docker compose");
        assert_eq!(detect_validator("/srv/app/package.json").unwrap().stage, ValidateStage::Local);
        assert!(detect_validator("/home/me/notes.txt").is_none());
        assert_eq!(
            render("visudo -cf {file}", "/tmp/.orbital-x", "/etc/sudoers"),
            "visudo -cf /tmp/.orbital-x"
        );
    }
}
