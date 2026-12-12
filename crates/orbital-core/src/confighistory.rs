//! Config history: every file that safe save has kept earlier versions of
//! (`<file>.orbital-bak-<UTC stamp>`, or the old `.outpost-bak-`), found in the
//! places configs live. Read-only; reading and restoring one go through
//! `config_edit` (`read_backup`, `restore_backup`) like the editor's Versions.

use serde::Serialize;

/// Looks in the usual config places only, one filesystem, a few levels deep.
pub const SCRIPT: &str = "find /etc /usr/local/etc /opt /srv /var/www /home /root -xdev -maxdepth 8 -type f \
\\( -name '*.orbital-bak-*' -o -name '*.outpost-bak-*' \\) -printf '%p\\t%s\\t%T@\\n' 2>/dev/null | head -n 3000";

/// More than this many backups on one server isn't listed (the rest are cut off).
pub const MAX_LINES: usize = 3000;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConfigVersion {
    /// The backup file's path.
    pub path: String,
    pub size: u64,
    /// The stamp in its name (UTC `YYYYMMDDHHMMSS`).
    pub stamp: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConfigFile {
    /// The file the backups belong to.
    pub path: String,
    /// Newest first.
    pub versions: Vec<ConfigVersion>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ConfigHistory {
    /// The file with the newest backup first.
    pub files: Vec<ConfigFile>,
    /// The search stopped at `MAX_LINES`; older backups may be missing.
    pub truncated: bool,
}

/// Split `<file>.orbital-bak-<digits>` into the file and the stamp.
fn split(backup: &str) -> Option<(&str, &str)> {
    for mark in [".orbital-bak-", ".outpost-bak-"] {
        if let Some(i) = backup.rfind(mark) {
            let (file, stamp) = (&backup[..i], &backup[i + mark.len()..]);
            if !file.is_empty() && !stamp.is_empty() && stamp.len() <= 20 && stamp.chars().all(|c| c.is_ascii_digit()) {
                return Some((file, stamp));
            }
        }
    }
    None
}

/// Group the script's lines by the file they back up. Anything that isn't a
/// backup path is ignored, so odd names can't reach the restore call.
pub fn parse(out: &str) -> ConfigHistory {
    let mut files: Vec<ConfigFile> = Vec::new();
    let mut n = 0;
    for line in out.lines() {
        n += 1;
        let mut f = line.split('\t');
        let (Some(path), Some(size)) = (f.next(), f.next()) else { continue };
        let Some((file, stamp)) = split(path) else { continue };
        if crate::shell::validate_path(path).is_err() || !path.starts_with('/') {
            continue;
        }
        let v = ConfigVersion {
            path: path.to_string(),
            size: size.trim().parse().unwrap_or(0),
            stamp: stamp.to_string(),
        };
        match files.iter_mut().find(|c| c.path == file) {
            Some(c) => c.versions.push(v),
            None => files.push(ConfigFile {
                path: file.to_string(),
                versions: vec![v],
            }),
        }
    }
    for c in &mut files {
        c.versions.sort_by(|a, b| b.stamp.cmp(&a.stamp).then_with(|| a.path.cmp(&b.path)));
        c.versions.dedup_by(|a, b| a.path == b.path);
    }
    files.sort_by(|a, b| b.versions[0].stamp.cmp(&a.versions[0].stamp).then_with(|| a.path.cmp(&b.path)));
    ConfigHistory {
        files,
        truncated: n >= MAX_LINES,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backups_are_grouped_by_file_newest_first() {
        let out = "/etc/nginx/nginx.conf.orbital-bak-20261101120000\t900\t1.0\n\
                   /etc/nginx/nginx.conf.orbital-bak-20261105090000\t950\t2.0\n\
                   /etc/hosts.outpost-bak-20261201000000\t120\t3.0\n\
                   /srv/app/.env.orbital-bak-20261003101010\t40\t4.0\n";
        let h = parse(out);
        assert!(!h.truncated);
        let names: Vec<&str> = h.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(names, ["/etc/hosts", "/etc/nginx/nginx.conf", "/srv/app/.env"]);
        let nginx = &h.files[1];
        assert_eq!(nginx.versions.len(), 2);
        assert_eq!(nginx.versions[0].stamp, "20261105090000");
        assert_eq!(nginx.versions[0].size, 950);
        // Every version is something `read_backup` accepts.
        for f in &h.files {
            for v in &f.versions {
                assert!(crate::config_edit::is_backup_of(&f.path, &v.path), "{v:?}");
            }
        }
    }

    #[test]
    fn other_files_and_odd_names_are_ignored() {
        let out = "/etc/hosts\t1\t1\n\
                   /etc/hosts.orbital-bak-\t1\t1\n\
                   /etc/hosts.orbital-bak-12x\t1\t1\n\
                   relative.orbital-bak-1\t1\t1\n\
                   /etc/a b.orbital-bak-20261101000000\t7\t1\n\
                   /etc/x.orbital-bak-1\n\
                   \n\
                   garbage\n";
        let h = parse(out);
        assert_eq!(h.files.len(), 1, "{h:?}");
        assert_eq!(h.files[0].path, "/etc/a b");
        assert_eq!(h.files[0].versions[0].size, 7);
    }

    #[test]
    fn a_full_search_is_marked_cut_off() {
        let out: String = (0..MAX_LINES)
            .map(|i| format!("/etc/f{i}.orbital-bak-20261101000000\t1\t1\n"))
            .collect();
        assert!(parse(&out).truncated);
    }
}
