//! Files tab operations that run a script on the server: searching inside
//! files, packing and unpacking archives, and changing who owns something.

use crate::error::{Error, Result};
use crate::shell::{quote, validate_path};
use crate::ssh::{ExecOutput, SshSession};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use std::time::Duration;

/// Packing and unpacking big folders.
const LONG: Duration = Duration::from_secs(3600);

// ---------- searching inside files ----------

/// The most matching lines returned.
pub const MAX_LINES: usize = 500;
/// The most matching lines from one file, so one log can't fill the list.
pub const MAX_PER_FILE: usize = 20;
/// Seconds before the search stops with what it has.
const SEARCH_SECS: u32 = 45;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TextMatch {
    pub path: String,
    pub line: u32,
    /// The line itself, cut when long.
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TextReport {
    pub matches: Vec<TextMatch>,
    /// More lines matched than [`MAX_LINES`].
    pub truncated: bool,
    /// Stopped after [`SEARCH_SECS`]: some files weren't read.
    pub timed_out: bool,
}

/// Lines containing `text` exactly (never a pattern) in files up to 4 MB below
/// `dir`, on the same filesystem, without .git, node_modules and binary files.
pub fn search_script(dir: &str, text: &str, match_case: bool) -> Result<String> {
    validate_path(dir)?;
    if text.trim().is_empty() || text.len() > 200 || text.chars().any(|c| c.is_control() && c != '\t') {
        return Err(Error::InvalidInput("type the text to look for, on one line".into()));
    }
    Ok(format!(
        "T=; command -v timeout >/dev/null 2>&1 && T='timeout {SEARCH_SECS}'\n\
         O=nF{i}; echo x | grep -I x >/dev/null 2>&1 && O=${{O}}I\n\
         {{ $T find {d} -xdev \\( -name .git -o -name node_modules \\) -prune -o -type f -size -4097k \
         -exec grep -$O -m {MAX_PER_FILE} -e {t} /dev/null {{}} + 2>/dev/null; echo \"@@end $?\"; }} | cut -c1-600 | head -n {n}",
        i = if match_case { "" } else { "i" },
        d = quote(dir),
        t = quote(text),
        n = MAX_LINES + 1,
    ))
}

pub fn parse_search(out: &str) -> TextReport {
    static LINE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^(/.*?):(\d{1,9}):(.*)$").unwrap());
    let mut r = TextReport::default();
    let mut ended = false;
    let mut lines = 0;
    for l in out.lines() {
        if let Some(code) = l.strip_prefix("@@end ") {
            ended = true;
            // 124: timeout(1) stopped it; 143: BusyBox's says so with SIGTERM.
            r.timed_out = matches!(code.trim(), "124" | "143");
            continue;
        }
        lines += 1;
        let Some(c) = LINE.captures(l) else { continue };
        let Ok(line) = c[2].parse() else { continue };
        r.matches.push(TextMatch {
            path: c[1].to_string(),
            line,
            text: c[3].trim().chars().take(300).collect(),
        });
    }
    r.truncated = !ended && lines > MAX_LINES;
    r.matches.truncate(MAX_LINES);
    // find's order is the disk's; files together, by path.
    r.matches.sort_by(|a, b| a.path.cmp(&b.path).then(a.line.cmp(&b.line)));
    r
}

// ---------- archives ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Tar(&'static str),
    Zip,
    /// One compressed file, not a folder.
    Gz,
}

fn kind_of(path: &str) -> Option<Kind> {
    let p = path.to_ascii_lowercase();
    let is = |ends: &[&str]| ends.iter().any(|e| p.ends_with(e));
    Some(match () {
        _ if is(&[".tar.gz", ".tgz"]) => Kind::Tar("gzip"),
        _ if is(&[".tar.bz2", ".tbz2", ".tbz"]) => Kind::Tar("bzip2"),
        _ if is(&[".tar.xz", ".txz"]) => Kind::Tar("xz"),
        _ if is(&[".tar.zst", ".tzst"]) => Kind::Tar("zstd"),
        _ if is(&[".tar"]) => Kind::Tar("cat"),
        _ if is(&[".zip"]) => Kind::Zip,
        _ if is(&[".gz"]) => Kind::Gz,
        _ => return None,
    })
}

/// Shell function shared by both scripts: a tool that must exist.
const NEED: &str = "need() { command -v \"$1\" >/dev/null 2>&1 || { echo \"$1 isn't installed on this server\" >&2; exit 1; }; }\n";

/// Unpack `archive` into `dest`, a folder that must not exist yet, so nothing
/// can be overwritten. A failure removes that folder again. The unpacked files
/// belong to whoever unpacks them and lose setuid and setgid.
pub fn extract_script(archive: &str, dest: &str) -> Result<String> {
    validate_path(archive)?;
    validate_path(dest)?;
    let kind = kind_of(archive)
        .ok_or_else(|| Error::InvalidInput("Orbital can unpack .tar, .tar.gz, .tar.bz2, .tar.xz, .tar.zst, .zip and .gz files".into()))?;
    let run = match kind {
        // From stdin: tar takes a name with a colon for another computer.
        Kind::Tar(z) => format!(
            // Both must succeed: a cut-off download can still look complete to tar. (2: gzip's
            // warning about bytes after the end; 141: tar had all it needed.)
            "need tar; need {z}; r=$( {{ {{ {z} {} < \"$a\"; echo $? >&3; }} | tar -x -o -f - -C \"$d\" >&2; }} 3>&1 ) && case $r in 0|2|141) ;; *) exit 1;; esac",
            if z == "cat" { "" } else { "-dc" }
        ),
        // 1 is only a warning.
        Kind::Zip => "if command -v unzip >/dev/null 2>&1; then unzip -q -o \"$a\" -d \"$d\" </dev/null; [ $? -le 1 ]; \
                      elif command -v python3 >/dev/null 2>&1; then python3 -I -m zipfile -e \"$a\" \"$d\"; else need unzip; fi"
            .into(),
        Kind::Gz => {
            let name = archive.rsplit('/').next().unwrap_or("file");
            format!("need gzip; gzip -dc < \"$a\" > \"$d\"/{}", quote(&name[..name.len() - 3]))
        }
    };
    Ok(format!(
        "a={a}; d={d}\n{NEED}\
         [ -f \"$a\" ] || {{ [ -e \"$a\" ] || ls -- \"$a\" >/dev/null || exit 1; echo \"that isn't a file\" >&2; exit 1; }}\n\
         [ -r \"$a\" ] || {{ echo \"$a: Permission denied\" >&2; exit 1; }}\n\
         if [ -e \"$d\" ] || [ -L \"$d\" ]; then echo \"$d already exists\" >&2; exit 1; fi\n\
         mkdir -- \"$d\" || exit 1\n\
         trap 'rm -rf -- \"$d\"; exit 1' HUP INT TERM\n\
         if ( {run} ); then :; else rm -rf -- \"$d\"; echo \"couldn't unpack it; nothing was left behind\" >&2; exit 1; fi\n\
         find \"$d\" \\( -type b -o -type c \\) -exec rm -f -- {{}} + 2>/dev/null\n\
         chmod -R ug-s -- \"$d\" 2>/dev/null; exit 0",
        a = quote(archive),
        d = quote(dest),
    ))
}

/// Pack `names` (entries of `dir`) into `archive`, a new .tar.gz or .zip. It
/// appears under its own name only when complete, readable by its owner only:
/// it may hold files others can't read. chmod before anything is written, because a folder's
/// default ACL overrides umask.
pub fn compress_script(dir: &str, names: &[String], archive: &str) -> Result<String> {
    validate_path(dir)?;
    validate_path(archive)?;
    if names.is_empty() || names.len() > 500 {
        return Err(Error::InvalidInput("choose what to pack".into()));
    }
    if names
        .iter()
        .any(|n| n.is_empty() || n == "." || n == ".." || n.contains('/') || n.contains('\0'))
    {
        return Err(Error::InvalidInput("only entries of this folder can be packed".into()));
    }
    let list = names.iter().map(|n| quote(&format!("./{n}"))).collect::<Vec<_>>().join(" ");
    let run = match kind_of(archive) {
        // 1: a file changed while it was read; the archive is still good.
        Some(Kind::Tar("gzip")) => format!("need tar; need gzip; tar -c -z -f \"$t\" -- {list}; [ $? -le 1 ]"),
        Some(Kind::Zip) => format!("need zip; zip -q -r -y - {list} > \"$t\""),
        _ => return Err(Error::InvalidInput("name the archive .tar.gz or .zip".into())),
    };
    Ok(format!(
        "o={o}; t=./.orbital-pack-$$\n{NEED}\
         cd -- {d} || exit 1\n\
         if [ -e \"$o\" ] || [ -L \"$o\" ]; then echo \"$o already exists\" >&2; exit 1; fi\n\
         umask 077\n\
         trap 'rm -f -- \"$t\"; exit 1' HUP INT TERM\n\
         : > \"$t\" && chmod 600 \"$t\" || {{ rm -f -- \"$t\"; exit 1; }}\n\
         if ( {run} ); then :; else rm -f -- \"$t\"; exit 1; fi\n\
         [ -z \"${{SUDO_USER:-}}\" ] || chown -- \"$SUDO_USER\" \"$t\"\n\
         mv -- \"$t\" \"$o\" || {{ rm -f -- \"$t\"; exit 1; }}",
        o = quote(archive),
        d = quote(dir),
    ))
}

// ---------- owner and group ----------

/// What the server says about a path before its owner changes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwnerFacts {
    /// The path with every link in it resolved.
    pub real: String,
    /// The login user's home, resolved.
    pub home: String,
    pub uid: String,
}

pub fn owner_facts_script(path: &str) -> Result<String> {
    validate_path(path)?;
    // The entry itself isn't followed (chown -h), only the folders above it.
    let p = path.trim_end_matches('/');
    let (dir, name) = p.rsplit_once('/').unwrap_or(("", ""));
    let dir = if dir.is_empty() { "/" } else { dir };
    Ok(format!(
        "echo \"dir $(readlink -f -- {} 2>/dev/null)\"; printf 'name %s\\n' {}; echo \"home $(readlink -f -- \"$HOME\" 2>/dev/null)\"; echo \"uid $(id -u)\"",
        quote(dir),
        quote(name)
    ))
}

pub fn parse_owner_facts(out: &str) -> OwnerFacts {
    let get = |k: &str| out.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").to_string();
    OwnerFacts {
        real: format!("{}/{}", get("dir ").trim_end_matches('/'), get("name ")),
        home: get("home "),
        uid: get("uid "),
    }
}

/// Folders the system needs to stay as they are, all the way down.
const SYSTEM: &[&str] = &[
    "/bin", "/boot", "/dev", "/etc", "/home", "/lib", "/lib32", "/lib64", "/proc", "/root", "/run", "/sbin", "/sys", "/usr", "/var",
];
/// Files sshd, sudo and sign-ins refuse to use when somebody else owns them.
const ACCESS: &[&str] = &[
    "/etc/ssh",
    "/etc/sudoers",
    "/etc/sudoers.d",
    "/etc/sudo.conf",
    "/etc/pam.d",
    "/etc/passwd",
    "/etc/group",
    "/etc/shadow",
    "/etc/gshadow",
];

fn within(path: &str, dir: &str) -> bool {
    path == dir || path.strip_prefix(dir).is_some_and(|r| r.starts_with('/'))
}

/// Whether the change is refused (`Err`), or could cost the user their access
/// (`Ok(Some(why))`, which they may override).
pub fn owner_check(f: &OwnerFacts, user: &str, owner: Option<&str>, recursive: bool) -> Result<Option<String>> {
    let real = f.real.as_str();
    if real.is_empty() || real == "/" || (recursive && SYSTEM.contains(&real)) {
        return Err(Error::InvalidInput(format!(
            "changing who owns {} would break the system",
            if real.is_empty() { "/" } else { real }
        )));
    }
    let root = matches!(owner, None | Some("root") | Some("0"));
    if !root && ACCESS.iter().any(|a| within(real, a)) {
        return Ok(Some(format!(
            "{real} must belong to root. With another owner, SSH or sudo can refuse to work, and you may not be able to sign in or put it back."
        )));
    }
    let same = root || owner == Some(user) || owner == Some(f.uid.as_str());
    if same || f.home.is_empty() || f.home == "/" {
        return Ok(None);
    }
    let ssh = format!("{}/.ssh", f.home);
    if real == f.home || within(real, &ssh) || (recursive && within(&f.home, real)) {
        return Ok(Some(format!(
            "SSH ignores your keys when your home folder or its .ssh folder belongs to somebody else. After this, {user} may not be able to sign in with a key."
        )));
    }
    Ok(None)
}

pub fn chown_command(path: &str, owner: Option<&str>, group: Option<&str>, recursive: bool) -> Result<String> {
    static NAME: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9_][A-Za-z0-9_.@+-]{0,63}\$?$").unwrap());
    validate_path(path)?;
    if owner.is_none() && group.is_none() {
        return Err(Error::InvalidInput("choose an owner or a group".into()));
    }
    for n in [owner, group].into_iter().flatten() {
        if !NAME.is_match(n) {
            return Err(Error::InvalidInput(format!("{n} isn't a user or group name")));
        }
    }
    let spec = format!("{}{}", owner.unwrap_or(""), group.map(|g| format!(":{g}")).unwrap_or_default());
    // -h: a link's own owner, never that of what it points to somewhere else.
    Ok(format!(
        "chown -h{} -- {} {}",
        if recursive { " -R" } else { "" },
        quote(&spec),
        quote(path)
    ))
}

// ---------- moving ----------

/// Move `from` to the new place `to`, also to another disk. Nothing is ever replaced.
pub fn move_command(from: &str, to: &str) -> Result<String> {
    crate::sftp::check_copy(from, to)?;
    let t = quote(to);
    Ok(format!(
        "if [ -e {t} ] || [ -L {t} ]; then echo 'already exists' >&2; exit 1; fi; mv -- {} {t}",
        quote(from)
    ))
}

// ---------- folder sizes ----------

/// Seconds before measuring stops with what it has.
const SIZE_SECS: u32 = 60;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FolderSize {
    pub path: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SizeReport {
    /// The folders directly in it, biggest first.
    pub folders: Vec<FolderSize>,
    /// Everything together, its own files included. `None` when it wasn't finished.
    pub total: Option<u64>,
    pub timed_out: bool,
}

/// How much each folder in `dir` takes on the disk, on the same filesystem.
pub fn sizes_script(dir: &str) -> Result<String> {
    validate_path(dir)?;
    Ok(format!(
        "T=; command -v timeout >/dev/null 2>&1 && T='timeout {SIZE_SECS}'\n$T du -H -x -k -d 1 {} 2>/dev/null; echo \"@@end $?\"",
        quote(dir)
    ))
}

pub fn parse_sizes(dir: &str, out: &str) -> SizeReport {
    let mut r = SizeReport::default();
    let own = dir.trim_end_matches('/');
    for l in out.lines() {
        if let Some(code) = l.strip_prefix("@@end ") {
            r.timed_out = matches!(code.trim(), "124" | "143");
            continue;
        }
        let Some((kb, path)) = l.split_once('\t') else { continue };
        let Ok(kb) = kb.trim().parse::<u64>() else { continue };
        let bytes = kb.saturating_mul(1024);
        if path.trim_end_matches('/') == own {
            r.total = Some(bytes);
        } else if path.starts_with('/') {
            r.folders.push(FolderSize {
                path: path.to_string(),
                bytes,
            });
        }
    }
    r.folders.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    r
}

// ---------- quick look ----------

/// What quick look reads of a text from each end.
const PEEK: usize = 64 * 1024;
/// The biggest picture shown.
pub const MAX_PICTURE: u64 = 10 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PeekKind {
    Text,
    Picture,
    /// A picture over [`MAX_PICTURE`].
    BigPicture,
    /// Neither: only its size is known.
    Other,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Peek {
    pub kind: PeekKind,
    pub size: u64,
    /// For a picture, such as `image/png`.
    pub mime: Option<&'static str>,
    /// A picture's bytes in base64.
    pub data: Option<String>,
    /// The whole text, or its beginning.
    pub start: String,
    /// The last part of a text too long to show whole.
    pub end: Option<String>,
}

/// The size, and both ends of the file in base64 (bytes pass through a terminal's text otherwise).
pub fn peek_script(path: &str) -> Result<String> {
    validate_path(path)?;
    Ok(format!(
        "f={}; [ -f \"$f\" ] || {{ echo 'not a file' >&2; exit 1; }}\n\
         s=$(wc -c < \"$f\") || exit 1; echo $s; head -c {PEEK} < \"$f\" | base64 | tr -d '\\n'; echo\n\
         if [ \"$s\" -gt {PEEK} ]; then tail -c {PEEK} < \"$f\" | base64 | tr -d '\\n'; echo; fi",
        quote(path)
    ))
}

/// What the first bytes say it is; the name counts only for SVG, which is text.
fn picture(path: &str, b: &[u8]) -> Option<&'static str> {
    let at = |i: usize, m: &[u8]| b.get(i..i + m.len()) == Some(m);
    Some(match () {
        _ if at(0, b"\x89PNG\r\n\x1a\n") => "image/png",
        _ if at(0, b"\xff\xd8\xff") => "image/jpeg",
        _ if at(0, b"GIF8") => "image/gif",
        _ if at(0, b"RIFF") && at(8, b"WEBP") => "image/webp",
        _ if at(4, b"ftypavif") => "image/avif",
        _ if at(0, b"\0\0\x01\0") => "image/x-icon",
        _ if at(0, b"BM") && at(6, b"\0\0\0\0") => "image/bmp",
        _ if path.to_ascii_lowercase().ends_with(".svg") && String::from_utf8_lossy(b).contains("<svg") => "image/svg+xml",
        _ => return None,
    })
}

/// Text without the half lines and half characters a cut leaves.
fn text_of(b: &[u8], cut_start: bool, cut_end: bool) -> String {
    let t = String::from_utf8_lossy(b);
    let mut t = &t[..];
    if cut_start {
        t = t.split_once('\n').map_or(t, |x| x.1);
    }
    if cut_end {
        t = t.rsplit_once('\n').map_or(t, |x| x.0);
    }
    t.trim_end_matches('\u{fffd}').to_string()
}

/// Everything but a picture's bytes, which are read separately.
pub fn parse_peek(path: &str, out: &str) -> Option<Peek> {
    use base64::Engine as _;
    let read = |l: Option<&str>| {
        base64::engine::general_purpose::STANDARD
            .decode(l.unwrap_or_default().trim())
            .unwrap_or_default()
    };
    let mut lines = out.lines();
    let size: u64 = lines.next()?.trim().parse().ok()?;
    let start = read(lines.next());
    let end = read(lines.next());
    let mut p = Peek {
        kind: PeekKind::Other,
        size,
        mime: picture(path, &start),
        data: None,
        start: String::new(),
        end: None,
    };
    if p.mime.is_some() {
        p.kind = if size > MAX_PICTURE {
            PeekKind::BigPicture
        } else {
            PeekKind::Picture
        };
    } else if !start.contains(&0) && !end.contains(&0) {
        p.kind = PeekKind::Text;
        p.start = text_of(&start, false, !end.is_empty());
        p.end = (!end.is_empty()).then(|| text_of(&end, true, false));
    }
    Some(p)
}

impl SshSession {
    pub async fn move_within(&self, command: &str) -> Result<()> {
        self.script_or_root(command, LONG).await.map(|_| ())
    }

    pub async fn folder_sizes(&self, dir: &str) -> Result<SizeReport> {
        let (out, _) = self.exec_inspect(&sizes_script(dir)?).await?;
        Ok(parse_sizes(dir, &out.stdout))
    }

    pub async fn peek(&self, path: &str) -> Result<Peek> {
        let (out, _) = self.exec_inspect(&peek_script(path)?).await?;
        let out = out.check()?;
        let mut p = parse_peek(path, &out.stdout).ok_or_else(|| Error::Other("the file couldn't be read".into()))?;
        if p.kind == PeekKind::Picture {
            let (o, _) = self
                .exec_inspect(&format!("head -c {MAX_PICTURE} < {} | base64 | tr -d '\\n'", quote(path)))
                .await?;
            p.data = Some(o.check()?.stdout.trim().to_string());
        }
        Ok(p)
    }

    /// Run a script as the login user, and with sudo when that is refused and
    /// the profile allows it.
    async fn script_or_root(&self, script: &str, limit: Duration) -> Result<ExecOutput> {
        let cmd = format!("sh -c {}", quote(script));
        match self.exec_with_input(&cmd, None, limit).await?.check() {
            Err(e) if crate::sftp::denied(&e) && self.elevation_needed() => self.exec_privileged_with(&cmd, None, limit).await?.check(),
            r => r,
        }
    }

    pub async fn search_text(&self, dir: &str, text: &str, match_case: bool) -> Result<TextReport> {
        // As root when sudo works, like finding files by name.
        let (out, _) = self.exec_inspect(&search_script(dir, text, match_case)?).await?;
        Ok(parse_search(&out.stdout))
    }

    pub async fn extract(&self, script: &str) -> Result<()> {
        self.script_or_root(script, LONG).await.map(|_| ())
    }

    pub async fn compress(&self, script: &str) -> Result<()> {
        self.script_or_root(script, LONG).await.map(|_| ())
    }

    pub async fn owner_facts(&self, path: &str) -> Result<OwnerFacts> {
        // As the login user: it's their home that matters.
        let o = self.exec(&format!("sh -c {}", quote(&owner_facts_script(path)?))).await?.check()?;
        Ok(parse_owner_facts(&o.stdout))
    }

    pub async fn chown(&self, command: &str) -> Result<()> {
        self.script_or_root(command, Duration::from_secs(600)).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_reads_grep_lines_and_says_when_it_stopped() {
        let r = parse_search("/srv/b.conf:12:  listen 80;\n/srv/a:b.env:3:URL=http://x:80\nBinary file /srv/c matches\n@@end 0\n");
        assert_eq!(r.matches.len(), 2);
        assert_eq!(
            (r.matches[0].path.as_str(), r.matches[0].line, r.matches[0].text.as_str()),
            ("/srv/a:b.env", 3, "URL=http://x:80")
        );
        assert_eq!(r.matches[1].text, "listen 80;");
        assert!(!r.truncated && !r.timed_out);
        assert!(parse_search("@@end 124\n").timed_out);
        let many = parse_search(&"/a:1:x\n".repeat(MAX_LINES + 1));
        assert!(many.truncated && many.matches.len() == MAX_LINES);
    }

    #[test]
    fn folder_sizes_are_read_biggest_first() {
        let r = parse_sizes("/srv", "8\t/srv/a b\n2048\t/srv/data\n2060\t/srv\n@@end 1\n");
        assert_eq!(r.total, Some(2060 * 1024));
        assert_eq!((r.folders[0].path.as_str(), r.folders[0].bytes), ("/srv/data", 2048 * 1024));
        assert_eq!(r.folders[1].path, "/srv/a b");
        let cut = parse_sizes("/", "4\t/bin\n@@end 124\n");
        assert!(cut.timed_out && cut.total.is_none() && cut.folders.len() == 1);
        assert_eq!(parse_sizes("/", "4\t/bin\n9\t/\n@@end 0\n").total, Some(9 * 1024));
        assert!(sizes_script("srv").is_err());
    }

    #[test]
    fn a_move_never_replaces_anything() {
        let c = move_command("/srv/it's", "/tmp/x").unwrap();
        assert!(
            c.contains("already exists") && c.ends_with(r"mv -- '/srv/it'\''s' /tmp/x") || c.ends_with(r"mv -- '/srv/it'\''s' '/tmp/x'")
        );
        assert!(move_command("/srv/a", "/srv/a/b").is_err());
        assert!(move_command("/srv/a", "/srv/a").is_err());
    }

    #[test]
    fn quick_look_knows_pictures_text_and_the_rest() {
        use base64::Engine as _;
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        let png = parse_peek("/a", &format!("40\n{}\n", b64(b"\x89PNG\r\n\x1a\n\0\0"))).unwrap();
        assert_eq!((png.kind, png.mime), (PeekKind::Picture, Some("image/png")));
        let big = parse_peek("/a", &format!("99999999\n{}\n{}\n", b64(b"GIF89a"), b64(b"x"))).unwrap();
        assert_eq!(big.kind, PeekKind::BigPicture);
        let text = parse_peek("/a.txt", &format!("6\n{}\n", b64("hé\nx".as_bytes()))).unwrap();
        assert_eq!((text.kind, text.start.as_str(), text.end), (PeekKind::Text, "hé\nx", None));
        // Cut in the middle of lines: only whole ones are shown.
        let long = parse_peek("/a.log", &format!("900000\n{}\n{}\n", b64(b"one\ntw"), b64(b"st\nlast\n"))).unwrap();
        assert_eq!((long.start.as_str(), long.end.as_deref()), ("one", Some("last\n")));
        assert_eq!(parse_peek("/a", &format!("3\n{}\n", b64(b"a\0b"))).unwrap().kind, PeekKind::Other);
        let svg = format!("9\n{}\n", b64(b"<svg/>"));
        assert_eq!(parse_peek("/a.svg", &svg).unwrap().mime, Some("image/svg+xml"));
        assert_eq!(parse_peek("/a.txt", &svg).unwrap().kind, PeekKind::Text);
        assert_eq!(parse_peek("/empty", "0\n\n").unwrap().kind, PeekKind::Text);
        assert!(parse_peek("/a", "").is_none());
    }

    #[test]
    fn search_takes_text_literally() {
        let s = search_script("/srv/it's", "a'b $(id) .*", false).unwrap();
        assert!(s.contains(r"-e 'a'\''b $(id) .*'") && s.contains("O=nFi;"));
        assert!(search_script("/srv", "x", true).unwrap().contains("O=nF;"));
        assert!(search_script("srv", "x", true).is_err());
        assert!(search_script("/srv", " ", true).is_err());
        assert!(search_script("/srv", "a\nb", true).is_err());
    }

    #[cfg(unix)]
    fn sh(s: &str) -> std::process::Output {
        std::process::Command::new("sh").arg("-c").arg(s).output().unwrap()
    }

    // The script runs here, on a real folder.
    #[cfg(unix)]
    #[test]
    fn archives_round_trip_and_never_overwrite() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path().to_str().unwrap().to_string();
        std::fs::create_dir(format!("{d}/my site")).unwrap();
        std::fs::write(format!("{d}/my site/a'b.txt"), "hello needle\n").unwrap();
        std::fs::write(format!("{d}/-n"), "dash").unwrap();
        let names = vec!["my site".to_string(), "-n".to_string()];
        let mut kinds = vec!["tar.gz"];
        if sh("command -v zip && command -v unzip").status.success() {
            kinds.push("zip");
        }
        for ext in kinds {
            let ar = format!("{d}/out: 1.{ext}");
            let c = compress_script(&d, &names, &ar).unwrap();
            let o = sh(&c);
            assert!(o.status.success(), "{ext}: {}", String::from_utf8_lossy(&o.stderr));
            assert!(String::from_utf8_lossy(&sh(&c).stderr).contains("already exists"));
            let dest = format!("{d}/un {ext}");
            let x = extract_script(&ar, &dest).unwrap();
            let o = sh(&x);
            assert!(o.status.success(), "{ext}: {}", String::from_utf8_lossy(&o.stderr));
            assert_eq!(
                std::fs::read_to_string(format!("{dest}/my site/a'b.txt")).unwrap(),
                "hello needle\n"
            );
            assert_eq!(std::fs::read_to_string(format!("{dest}/-n")).unwrap(), "dash");
            assert!(String::from_utf8_lossy(&sh(&x).stderr).contains("already exists"));
        }
        // A damaged archive leaves nothing behind.
        std::fs::write(format!("{d}/bad.tar.gz"), "not an archive").unwrap();
        assert!(!sh(&extract_script(&format!("{d}/bad.tar.gz"), &format!("{d}/bad")).unwrap())
            .status
            .success());
        assert!(!std::path::Path::new(&format!("{d}/bad")).exists());
        assert!(!std::fs::read_dir(&d)
            .unwrap()
            .any(|e| e.unwrap().file_name().to_string_lossy().starts_with(".orbital")));
        // And the search finds the line it holds.
        let o = sh(&search_script(&d, "NEEDLE", false).unwrap());
        let r = parse_search(&String::from_utf8_lossy(&o.stdout));
        assert!(
            r.matches.iter().any(|m| m.path.ends_with("my site/a'b.txt") && m.line == 1),
            "{r:?}"
        );
    }

    #[test]
    fn archive_inputs_are_checked() {
        assert!(extract_script("/a/notes.txt", "/a/notes").is_err());
        assert!(extract_script("/a/x.zip", "rel").is_err());
        assert!(compress_script("/a", &["../etc".into()], "/a/x.zip").is_err());
        assert!(compress_script("/a", &["..".into()], "/a/x.zip").is_err());
        assert!(compress_script("/a", &[], "/a/x.zip").is_err());
        assert!(compress_script("/a", &["b".into()], "/a/x.rar").is_err());
    }

    fn facts(real: &str) -> OwnerFacts {
        OwnerFacts {
            real: real.into(),
            home: "/home/deploy".into(),
            uid: "1000".into(),
        }
    }

    #[test]
    fn owner_changes_that_break_access_are_caught() {
        let risky = |p: &str, o: &str, r: bool| owner_check(&facts(p), "deploy", Some(o), r).unwrap().is_some();
        assert!(risky("/home/deploy", "www-data", false));
        assert!(risky("/home/deploy/.ssh/authorized_keys", "www-data", false));
        assert!(risky("/etc/sudoers.d/app", "deploy", false));
        assert!(risky("/etc/ssh", "deploy", true));
        assert!(!risky("/home/deploy/site", "www-data", true));
        assert!(!risky("/home/deploy/.sshx", "www-data", true));
        assert!(!risky("/home/deploy", "1000", true) && !risky("/home/deploy", "root", false));
        assert!(!risky("/srv/www", "www-data", true));
        // Only the group.
        assert!(owner_check(&facts("/home/deploy"), "deploy", None, true).unwrap().is_none());
        for p in ["/", "/etc", "/usr", "/home"] {
            assert!(owner_check(&facts(p), "deploy", Some("deploy"), true).is_err(), "{p}");
        }
        let f = parse_owner_facts("dir /\nname srv\nhome /home/deploy\nuid 1000\n");
        assert_eq!(f, facts("/srv"));
    }

    #[test]
    fn chown_is_quoted_and_checked() {
        assert_eq!(
            chown_command("/srv/a b", Some("www-data"), Some("www-data"), true).unwrap(),
            "chown -h -R -- www-data:www-data '/srv/a b'"
        );
        assert_eq!(chown_command("/srv", None, Some("web"), false).unwrap(), "chown -h -- :web /srv");
        assert!(chown_command("/srv", None, None, false).is_err());
        assert!(chown_command("/srv", Some("a:b"), None, false).is_err());
        assert!(chown_command("/srv", Some("-R"), None, false).is_err());
    }
}
