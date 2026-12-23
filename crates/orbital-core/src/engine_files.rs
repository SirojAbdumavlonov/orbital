//! Engine calls for searching inside files, archives, owners, and newer
//! container images. A child module of `engine`, so it uses the same audit plumbing.

use super::*;
use crate::fileops;

impl Engine {
    /// Lines containing `text` in the files below `dir` (read-only).
    pub async fn search_text(&self, sid: &str, dir: &str, text: &str, match_case: bool) -> Result<fileops::TextReport> {
        self.session(sid).await?.search_text(dir, text, match_case).await
    }

    /// Unpack `archive` into the new folder `dest`.
    pub async fn extract_archive(&self, sid: &str, archive: &str, dest: &str) -> Result<()> {
        let s = self.session(sid).await?;
        let target = format!("{archive} → {dest}");
        let script = fileops::extract_script(archive, dest).map_err(|e| self.refused_as(&s, Category::File, "file.extract", &target, e))?;
        progress::step(format!("Unpacking {archive} …"));
        self.audited(&s, Category::File, "file.extract", Some(&target), None, s.extract(&script))
            .await
    }

    /// Pack entries of `dir` into the new `archive`.
    pub async fn compress(&self, sid: &str, dir: &str, names: &[String], archive: &str) -> Result<()> {
        let s = self.session(sid).await?;
        let target = format!("{} → {archive}", names.join(", "));
        let script =
            fileops::compress_script(dir, names, archive).map_err(|e| self.refused_as(&s, Category::File, "file.compress", &target, e))?;
        progress::step(format!("Packing {archive} …"));
        self.audited(&s, Category::File, "file.compress", Some(&target), None, s.compress(&script))
            .await
    }

    /// Change who owns `path`. Refused for whole system folders; one that could
    /// cost the user their SSH access or sudo needs `force`.
    pub async fn chown(&self, sid: &str, path: &str, owner: Option<&str>, group: Option<&str>, recursive: bool, force: bool) -> Result<()> {
        let s = self.session(sid).await?;
        let no = |e| self.refused_as(&s, Category::File, "file.chown", path, e);
        let cmd = fileops::chown_command(path, owner, group, recursive).map_err(no)?;
        let facts = s.owner_facts(path).await?;
        if let Some(why) = fileops::owner_check(&facts, &s.profile.username, owner, recursive).map_err(no)? {
            if !force {
                return Err(no(Error::PreflightFailed {
                    check: "SSH access".into(),
                    output: why,
                }));
            }
        }
        self.audited(&s, Category::File, "file.chown", Some(path), Some(cmd.clone()), s.chown(&cmd))
            .await
    }

    /// Which containers run an older image than their tag has now (read-only).
    pub async fn image_updates(&self, sid: &str) -> Result<Vec<crate::imageupdates::ImageUpdate>> {
        let s = self.session(sid).await?;
        let (o, _) = s.exec_inspect(crate::imageupdates::SCRIPT).await?;
        Ok(crate::imageupdates::parse(&o.check()?.stdout))
    }
}
