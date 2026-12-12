//! Compare two folders, on one server or two: which files are only on one
//! side, which differ in size, and how many match. Read-only: a fixed `find`
//! on each side (GNU find, as everywhere in Files), then compared here.
//! Sizes decide "different"; times are shown but don't, since a copy rarely
//! keeps them.

use crate::error::{Error, Result};
use crate::shell::{quote, validate_path};
use serde::Serialize;
use std::collections::BTreeMap;

/// Files listed per side; more is cut off and said so.
pub const MAX_FILES: usize = 20_000;

/// Regular files below `dir` (not crossing into other filesystems), as `relative path TAB size TAB mtime`.
pub fn command(dir: &str) -> Result<String> {
    validate_path(dir)?;
    if !dir.starts_with('/') {
        return Err(Error::InvalidInput("give the folder as a full path".into()));
    }
    Ok(format!(
        "find {} -xdev -type f -printf '%P\\t%s\\t%T@\\n' 2>/dev/null | head -n {}",
        quote(dir),
        MAX_FILES + 1
    ))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub files: BTreeMap<String, (u64, i64)>,
    pub truncated: bool,
}

/// Parse `command`'s output; anything that isn't `path TAB size TAB mtime` is ignored.
pub fn parse(out: &str) -> Listed {
    let mut files = BTreeMap::new();
    let mut n = 0;
    for line in out.lines() {
        n += 1;
        if n > MAX_FILES {
            break;
        }
        let mut f = line.split('\t');
        let (Some(path), Some(size)) = (f.next(), f.next()) else { continue };
        if path.is_empty() {
            continue;
        }
        let size = size.trim().parse().unwrap_or(0);
        let mtime = f.next().and_then(|t| t.split('.').next()).and_then(|t| t.parse().ok()).unwrap_or(0);
        files.insert(path.to_string(), (size, mtime));
    }
    Listed {
        files,
        truncated: n > MAX_FILES,
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Differ {
    pub path: String,
    pub a_size: u64,
    pub b_size: u64,
    pub a_mtime: i64,
    pub b_mtime: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileSide {
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct FolderDiff {
    pub only_a: Vec<FileSide>,
    pub only_b: Vec<FileSide>,
    pub differ: Vec<Differ>,
    pub same: usize,
    /// One side had more files than are compared; the result covers the first ones only.
    pub truncated: bool,
}

pub fn diff(a: &Listed, b: &Listed) -> FolderDiff {
    let mut d = FolderDiff {
        truncated: a.truncated || b.truncated,
        ..Default::default()
    };
    for (p, (sa, ta)) in &a.files {
        match b.files.get(p) {
            None => d.only_a.push(FileSide {
                path: p.clone(),
                size: *sa,
            }),
            Some((sb, tb)) if sb != sa => d.differ.push(Differ {
                path: p.clone(),
                a_size: *sa,
                b_size: *sb,
                a_mtime: *ta,
                b_mtime: *tb,
            }),
            Some(_) => d.same += 1,
        }
    }
    for (p, (sb, _)) in &b.files {
        if !a.files.contains_key(p) {
            d.only_b.push(FileSide {
                path: p.clone(),
                size: *sb,
            });
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_is_quoted_and_wants_a_full_path() {
        let c = command("/srv/my site").unwrap();
        assert!(c.starts_with("find '/srv/my site' -xdev -type f -printf"), "{c}");
        assert!(command("relative/dir").is_err());
        assert!(command("/a\nb").is_err());
    }

    #[test]
    fn folders_are_compared_by_name_and_size() {
        let a = parse("index.html\t100\t1700000000.5\nimg/logo.png\t900\t1700000001.0\nonly-a.txt\t5\t1\n");
        let b = parse("index.html\t100\t1700009999.0\nimg/logo.png\t901\t1700000001.0\nonly-b.txt\t7\t2\ngarbage\n\n");
        let d = diff(&a, &b);
        assert_eq!(d.same, 1, "same size, other time: still the same");
        assert_eq!(
            d.only_a,
            vec![FileSide {
                path: "only-a.txt".into(),
                size: 5
            }]
        );
        assert_eq!(
            d.only_b,
            vec![FileSide {
                path: "only-b.txt".into(),
                size: 7
            }]
        );
        assert_eq!(d.differ.len(), 1);
        assert_eq!(
            (d.differ[0].path.as_str(), d.differ[0].a_size, d.differ[0].b_size),
            ("img/logo.png", 900, 901)
        );
        assert!(!d.truncated);
    }

    #[test]
    fn a_long_listing_is_cut_off_and_said_so() {
        let big: String = (0..MAX_FILES + 5).map(|i| format!("f{i}\t1\t1\n")).collect();
        let l = parse(&big);
        assert!(l.truncated && l.files.len() == MAX_FILES);
        assert!(diff(&l, &parse("")).truncated);
    }
}
