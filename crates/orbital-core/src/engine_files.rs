//! Engine calls for searching inside files, archives, owners, and newer
//! container images. A child module of `engine`, so it uses the same audit plumbing.

use super::*;
use crate::fileops;

impl Engine {
    /// Lines containing `text` in the files below `dir` (read-only).
    pub async fn search_text(&self, sid: &str, dir: &str, text: &str, match_case: bool) -> Result<fileops::TextReport> {
        self.session(sid).await?.search_text(dir, text, match_case).await
    }

    /// What each folder in `dir` takes on the disk (read-only).
    pub async fn folder_sizes(&self, sid: &str, dir: &str) -> Result<fileops::SizeReport> {
        self.session(sid).await?.folder_sizes(dir).await
    }

    /// A look at a file without opening it: a picture, or both ends of a text (read-only).
    pub async fn peek_file(&self, sid: &str, path: &str) -> Result<fileops::Peek> {
        self.session(sid).await?.peek(path).await
    }

    /// Move a file or folder to another place on the same server. Nothing is replaced.
    pub async fn move_within(&self, sid: &str, from: &str, to: &str) -> Result<()> {
        let s = self.session(sid).await?;
        let target = format!("{from} → {to}");
        let cmd = fileops::move_command(from, to).map_err(|e| self.refused_as(&s, Category::File, "file.move", &target, e))?;
        progress::step(format!("Moving {from} to {to} …"));
        self.audited(&s, Category::File, "file.move", Some(&target), None, s.move_within(&cmd))
            .await
    }

    /// Delete a file or folder so that it can be put back for a month (trash.rs).
    pub async fn trash(&self, sid: &str, path: &str) -> Result<crate::trash::TrashRef> {
        let s = self.session(sid).await?;
        let t = Instant::now();
        let r = s.trash(path).await;
        match &r {
            Ok(it) => self.record(
                Some(&s),
                NewEvent {
                    category: Some(Category::File),
                    action: "file.trash".into(),
                    target: Some(path.into()),
                    outcome: Some(Outcome::Success),
                    duration_ms: Some(t.elapsed().as_millis() as i64),
                    details: Some(serde_json::json!({ "trash": it.id, "root": it.root })),
                    ..Default::default()
                },
            ),
            Err(e) => self.record_error(&s, Category::File, "file.trash", path, None, e),
        }
        r
    }

    /// What was deleted and can still be put back (read-only).
    pub async fn trash_list(&self, sid: &str) -> Result<Vec<crate::trash::TrashItem>> {
        self.session(sid).await?.trash_list().await
    }

    /// Put a deleted item back where it was. Nothing is replaced.
    pub async fn trash_restore(&self, sid: &str, item: &crate::trash::TrashRef, path: &str) -> Result<()> {
        let s = self.session(sid).await?;
        let home = s.home_dir().await?;
        let script = crate::trash::restore_script(&item.id, path, &home, item.root)
            .map_err(|e| self.refused_as(&s, Category::File, "file.restore", path, e))?;
        self.audited(
            &s,
            Category::File,
            "file.restore",
            Some(path),
            None,
            s.trash_run(&script, item.root),
        )
        .await
    }

    /// Delete these for good.
    pub async fn trash_empty(&self, sid: &str, items: &[crate::trash::TrashRef]) -> Result<()> {
        let s = self.session(sid).await?;
        let home = s.home_dir().await?;
        for root in [false, true] {
            let ids: Vec<String> = items.iter().filter(|i| i.root == root).map(|i| i.id.clone()).collect();
            if ids.is_empty() {
                continue;
            }
            let target = format!(
                "{} from the trash",
                if ids.len() == 1 {
                    "1 item".into()
                } else {
                    format!("{} items", ids.len())
                }
            );
            let script = crate::trash::empty_script(&ids, &home, root)
                .map_err(|e| self.refused_as(&s, Category::File, "file.trash_empty", &target, e))?;
            self.audited(
                &s,
                Category::File,
                "file.trash_empty",
                Some(&target),
                None,
                s.trash_run(&script, root),
            )
            .await?;
        }
        Ok(())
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
