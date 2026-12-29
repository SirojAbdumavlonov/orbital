//! The trash: files deleted in the Files tab are kept on the server for
//! [`KEEP_DAYS`] days, in `.orbital-trash` (0700) in the login user's home, or
//! in root's when only root may delete them.
//!
//! Deleting is a rename on the same disk, so it's instant and needs no room.
//! What is on another disk can't be kept that way: `trash` says so
//! (`PreflightFailed`, check "trash") and touches nothing.
//!
//! One folder per item: `<unix seconds>-<pid>/item` is what was deleted and
//! `from` its old path, written before anything is moved.

use crate::error::{Error, Result};
use crate::shell::{quote, validate_path};
use crate::ssh::SshSession;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const KEEP_DAYS: u32 = 30;
const LIMIT: Duration = Duration::from_secs(600);
/// The most items listed, and seconds spent on measuring them.
const MAX_ITEMS: usize = 500;
const SIZE_SECS: u32 = 20;

/// Which item: its folder's name, and whether it's in root's trash.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TrashRef {
    pub id: String,
    pub root: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TrashItem {
    pub id: String,
    pub root: bool,
    /// Where it was.
    pub path: String,
    pub dir: bool,
    /// Unix seconds.
    pub deleted: i64,
    /// `None` when measuring took too long.
    pub bytes: Option<u64>,
}

/// Folders a server doesn't work without; their contents can go, they can't.
const SYSTEM: &[&str] = &[
    "/bin", "/boot", "/dev", "/etc", "/home", "/lib", "/lib32", "/lib64", "/opt", "/proc", "/root", "/run", "/sbin", "/srv", "/sys",
    "/tmp", "/usr", "/var",
];

fn check_id(id: &str) -> Result<&str> {
    static ID: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\d{9,11}-\d{1,10}$").unwrap());
    if ID.is_match(id) {
        Ok(id)
    } else {
        Err(Error::InvalidInput("that isn't something in the trash".into()))
    }
}

/// Sets `T`: root's own trash, or the one in the login user's home.
fn folder(home: &str, root: bool) -> String {
    if root {
        "H=$(getent passwd 0 2>/dev/null | cut -d: -f6); T=\"${H:-/root}/.orbital-trash\"\n".into()
    } else {
        format!("T={}/.orbital-trash\n", quote(home.trim_end_matches('/')))
    }
}

/// Move `path` into the trash, and drop what has been there too long. Prints
/// the new id, or `@@elsewhere` when the path is on another disk.
pub fn trash_script(path: &str, home: &str, root: bool) -> Result<String> {
    validate_path(path)?;
    let p = path.trim_end_matches('/');
    if p.is_empty() || p.split('/').any(|x| x == "." || x == "..") {
        return Err(Error::InvalidInput("give the file's plain path".into()));
    }
    if SYSTEM.contains(&p) {
        return Err(Error::InvalidInput(format!("the server needs {p}, so it can't be deleted here")));
    }
    if p.split('/').any(|x| x == ".orbital-trash") {
        return Err(Error::InvalidInput(
            "this is the trash itself; empty it from the trash window".into(),
        ));
    }
    Ok(format!(
        "P={p}\n{folder}\
         [ -e \"$P\" ] || [ -L \"$P\" ] || {{ ls -d -- \"$P\" >/dev/null || exit 1; }}\n\
         case \"$T/\" in \"$P\"/*) echo 'the trash is inside this folder' >&2; exit 1;; esac\n\
         umask 077; mkdir -p -- \"$T\" && chmod 700 \"$T\" || exit 1\n\
         A=$(stat -c %d -- \"$P\") && B=$(stat -c %d -- \"$T\") || exit 1\n\
         [ \"$A\" = \"$B\" ] || {{ echo @@elsewhere; exit 0; }}\n\
         I=$(date +%s)-$$; mkdir -- \"$T/$I\" && printf '%s\\n' \"$P\" > \"$T/$I/from\" || exit 1\n\
         mv -- \"$P\" \"$T/$I/item\" || {{ [ -e \"$T/$I/item\" ] || rm -rf -- \"$T/$I\"; exit 1; }}\n\
         find \"$T\" -mindepth 1 -maxdepth 1 -type d -name '[0-9]*-[0-9]*' -mtime +{KEEP_DAYS} -exec rm -rf -- {{}} + 2>/dev/null\n\
         echo \"@@id $I\"",
        p = quote(p),
        folder = folder(home, root),
    ))
}

/// Put an item back where it was. `path` is what the user was shown: if the
/// server says something else by now, nothing is moved.
pub fn restore_script(id: &str, path: &str, home: &str, root: bool) -> Result<String> {
    check_id(id)?;
    validate_path(path)?;
    Ok(format!(
        "P={p}\n{folder}E=\"$T/{id}\"\n\
         [ -r \"$E/from\" ] || {{ ls -d -- \"$E/from\" >/dev/null && cat -- \"$E/from\" >/dev/null; exit 1; }}\n\
         [ \"$(cat -- \"$E/from\")\" = \"$P\" ] || {{ echo 'the trash changed; open it again' >&2; exit 1; }}\n\
         if [ -e \"$P\" ] || [ -L \"$P\" ]; then echo \"$P already exists\" >&2; exit 1; fi\n\
         [ -d \"${{P%/*}}/\" ] || {{ echo \"the folder ${{P%/*}} doesn't exist any more; make it first\" >&2; exit 1; }}\n\
         mv -- \"$E/item\" \"$P\" || exit 1\n\
         rm -f -- \"$E/from\"; rmdir -- \"$E\" 2>/dev/null; exit 0",
        p = quote(path),
        folder = folder(home, root),
    ))
}

/// Delete items for good.
pub fn empty_script(ids: &[String], home: &str, root: bool) -> Result<String> {
    if ids.is_empty() || ids.len() > MAX_ITEMS {
        return Err(Error::InvalidInput("choose what to delete".into()));
    }
    for id in ids {
        check_id(id)?;
    }
    Ok(format!(
        "{}[ -d \"$T\" ] || exit 0\ncd -- \"$T\" && rm -rf -- {}",
        folder(home, root),
        ids.join(" ")
    ))
}

/// What both trashes hold (root's only when it can be read).
pub fn list_script(home: &str) -> String {
    let one = |root: bool| {
        format!(
            "{}[ -d \"$T\" ] && show {}\n",
            folder(home, root),
            if root { "root" } else { "user" }
        )
    };
    format!(
        "S=; command -v timeout >/dev/null 2>&1 && S='timeout {SIZE_SECS}'\nseen=\n\
         show() {{ [ \"$T\" = \"$seen\" ] && return; seen=$T\n\
         for E in \"$T\"/[0-9]*-[0-9]*; do [ -r \"$E/from\" ] || continue\n\
         K=f; [ -d \"$E/item\" ] && [ ! -L \"$E/item\" ] && K=d\n\
         printf '%s\\t%s\\t%s\\t%s\\n' \"$1\" \"${{E##*/}}\" \"$K\" \"$(head -n 1 -- \"$E/from\")\"; done\n\
         $S du -s -k -x -- \"$T\"/[0-9]*-[0-9]*/item 2>/dev/null | while read -r n p; do p=${{p%/item}}; printf 'size\\t%s\\t%s\\t%s\\n' \"$1\" \"${{p##*/}}\" \"$n\"; done; }}\n\
         {}{}exit 0",
        one(false),
        one(true)
    )
}

/// Newest first.
pub fn parse_list(out: &str) -> Vec<TrashItem> {
    let mut items: Vec<TrashItem> = Vec::new();
    for l in out.lines() {
        let c: Vec<&str> = l.splitn(4, '\t').collect();
        let [kind, a, b, rest] = c[..] else { continue };
        if kind == "size" {
            let root = a == "root";
            if let Some(i) = items.iter_mut().find(|i| i.root == root && i.id == b) {
                i.bytes = rest.trim().parse::<u64>().ok().map(|kb| kb.saturating_mul(1024));
            }
            continue;
        }
        if !matches!(kind, "root" | "user") || check_id(a).is_err() || validate_path(rest).is_err() {
            continue;
        }
        items.push(TrashItem {
            id: a.into(),
            root: kind == "root",
            path: rest.into(),
            dir: b == "d",
            deleted: a.split('-').next().and_then(|t| t.parse().ok()).unwrap_or(0),
            bytes: None,
        });
    }
    items.sort_by(|a, b| b.deleted.cmp(&a.deleted).then_with(|| b.id.cmp(&a.id)));
    items.truncate(MAX_ITEMS);
    items
}

impl SshSession {
    pub async fn trash(&self, path: &str) -> Result<TrashRef> {
        let home = self.home_dir().await?;
        let run = |root| trash_script(path, &home, root).map(|s| format!("sh -c {}", quote(&s)));
        let (out, root) = match self.exec_with_input(&run(false)?, None, LIMIT).await?.check() {
            Err(e) if crate::sftp::denied(&e) && self.elevation_needed() => {
                (self.exec_privileged_with(&run(true)?, None, LIMIT).await?.check()?, true)
            }
            r => (r?, false),
        };
        if out.stdout.lines().any(|l| l == "@@elsewhere") {
            return Err(Error::PreflightFailed {
                check: "trash".into(),
                output: format!("{path} is on another disk than the trash, so it can't be kept there."),
            });
        }
        let id = out.stdout.lines().find_map(|l| l.strip_prefix("@@id ")).unwrap_or_default();
        Ok(TrashRef {
            id: check_id(id.trim())?.into(),
            root,
        })
    }

    pub async fn trash_list(&self) -> Result<Vec<TrashItem>> {
        let (out, _) = self.exec_inspect(&list_script(&self.home_dir().await?)).await?;
        Ok(parse_list(&out.check()?.stdout))
    }

    /// Root's trash needs root; from the user's own, only when it's refused.
    pub async fn trash_run(&self, script: &str, root: bool) -> Result<()> {
        let cmd = format!("sh -c {}", quote(script));
        if root {
            return self.exec_privileged_with(&cmd, None, LIMIT).await?.check().map(|_| ());
        }
        match self.exec_with_input(&cmd, None, LIMIT).await?.check() {
            Err(e) if crate::sftp::denied(&e) && self.elevation_needed() => {
                self.exec_privileged_with(&cmd, None, LIMIT).await?.check().map(|_| ())
            }
            r => r.map(|_| ()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn some_things_never_go_to_the_trash() {
        for bad in [
            "/",
            "//",
            "/etc",
            "/etc/",
            "/var",
            "srv/x",
            "/srv/../etc",
            "/srv/.",
            "/home/me/.orbital-trash",
            "/home/me/.orbital-trash/1-2/item",
            "/a\nb",
        ] {
            assert!(trash_script(bad, "/home/me", false).is_err(), "{bad:?}");
        }
        let s = trash_script("/srv/it's $(x)/", "/home/me", false).unwrap();
        assert!(s.starts_with("P='/srv/it'\\''s $(x)'\n") || s.starts_with("P=\"/srv/it's"), "{s}");
        assert!(s.contains("/home/me/.orbital-trash") || s.contains("'/home/me'/.orbital-trash"));
        assert!(trash_script("/srv/x", "/home/me", true).unwrap().contains("getent passwd 0"));
    }

    #[test]
    fn ids_are_only_ids() {
        for bad in ["", "..", "1700000000", "1700000000-1/../x", "1700000000-1 /", "-rf-1"] {
            assert!(restore_script(bad, "/srv/x", "/home/me", false).is_err(), "{bad:?}");
            assert!(empty_script(&[bad.into()], "/home/me", false).is_err(), "{bad:?}");
        }
        assert!(empty_script(&[], "/home/me", false).is_err());
        assert!(empty_script(&["1700000000-12".into(), "1700000001-9".into()], "/home/me", false)
            .unwrap()
            .ends_with("rm -rf -- 1700000000-12 1700000001-9"));
    }

    #[test]
    fn the_list_is_read_newest_first() {
        let l = parse_list(
            "user\t1700000000-5\tf\t/srv/a b.txt\nuser\t1700000100-6\td\t/srv/site\nsize\tuser\t1700000100-6\t2048\nroot\t1700000050-7\tf\t/etc/x.conf\nsize\troot\t1700000050-7\t4\nroot\tnope\tf\t/x\nuser\t1700000000-8\tf\tnot a path\n",
        );
        assert_eq!(
            l.iter().map(|i| i.path.as_str()).collect::<Vec<_>>(),
            ["/srv/site", "/etc/x.conf", "/srv/a b.txt"]
        );
        assert_eq!((l[0].dir, l[0].bytes, l[0].deleted), (true, Some(2048 * 1024), 1700000100));
        assert_eq!((l[1].root, l[1].bytes, l[2].bytes), (true, Some(4096), None));
    }

    /// The scripts themselves, on Linux (macOS has another stat).
    #[cfg(target_os = "linux")]
    #[test]
    fn deleting_and_putting_back() {
        let run = |s: &str| std::process::Command::new("sh").args(["-c", s]).output().unwrap();
        let d = tempfile::tempdir().unwrap();
        let home = d.path().to_str().unwrap();
        let f = format!("{home}/it's a file");
        std::fs::write(&f, "x").unwrap();
        let o = run(&trash_script(&f, home, false).unwrap());
        let out = String::from_utf8(o.stdout).unwrap();
        let id = out.trim().strip_prefix("@@id ").unwrap().to_string();
        assert!(!std::path::Path::new(&f).exists());
        std::fs::write(&f, "new").unwrap();
        assert!(!run(&restore_script(&id, &f, home, false).unwrap()).status.success());
        std::fs::remove_file(&f).unwrap();
        assert!(!run(&restore_script(&id, "/tmp/other", home, false).unwrap()).status.success());
        assert!(run(&restore_script(&id, &f, home, false).unwrap()).status.success());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "x");
    }
}
