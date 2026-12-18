//! Engine calls for export and import (bundle.rs) and for notes, which are
//! kept encrypted in the vault. A child module of `engine`, so it uses the
//! same audit plumbing. Nothing secret is ever put into an export.

use super::*;
use crate::bundle::{self, Bundle, Choice, Imported};
use crate::profiles::{Profile, ProfileInput};
use std::collections::BTreeMap;

const MAX_NOTES: usize = 512 * 1024;

fn notes_key(profile_id: &str) -> String {
    format!("notes:{profile_id}")
}

fn input_of(p: &Profile, jump: Option<String>) -> ProfileInput {
    ProfileInput {
        name: p.name.clone(),
        host: p.host.clone(),
        port: Some(p.port),
        username: p.username.clone(),
        auth_method: p.auth_method,
        key_path: p.key_path.clone(),
        sudo_mode: Some(p.sudo_mode),
        group_name: p.group_name.clone(),
        color: p.color.clone(),
        initial_path: p.initial_path.clone(),
        jump_profile_id: jump,
        protocol: p.protocol,
        region: p.region.clone(),
        path_style: p.path_style,
    }
}

impl Engine {
    /// A server's notes, as the window stored them. Kept encrypted in the vault.
    pub fn notes(&self, profile_id: &str) -> Result<Option<String>> {
        Ok(self.secrets.get(&notes_key(profile_id))?.map(|s| s.to_string()))
    }

    /// Save a server's notes (empty removes them). Not in the activity log:
    /// they change nothing on a server, and are saved as you type.
    pub fn save_notes(&self, profile_id: &str, text: &str) -> Result<()> {
        if text.len() > MAX_NOTES {
            return Err(Error::InvalidInput("these notes are too long (at most 512 KB per server)".into()));
        }
        if text.is_empty() {
            self.secrets.delete(&notes_key(profile_id))
        } else {
            self.secrets.set(&notes_key(profile_id), text)
        }
    }

    /// The export file's text. `local` is the window's own data.
    pub fn export_data(&self, choice: &Choice, local: BTreeMap<String, String>, password: Option<&str>) -> Result<String> {
        let mut b = Bundle {
            kind: bundle::KIND.into(),
            app_version: env!("CARGO_PKG_VERSION").into(),
            local,
            ..Default::default()
        };
        if choice.servers {
            b.servers = self.list_profiles()?;
            for p in &b.servers {
                if let Some(n) = self.notes(&p.id)? {
                    b.notes.insert(p.id.clone(), n);
                }
            }
        }
        if choice.servers {
            let ids: Vec<String> = b.servers.iter().map(|p| p.id.clone()).collect();
            b.tags = crate::profile_tags::all(&self.db)?
                .into_iter()
                .filter(|(k, _)| ids.contains(k))
                .collect();
            b.proxies = crate::proxy::all(&self.db)?.into_iter().filter(|(k, _)| ids.contains(k)).collect();
        }
        if choice.snippets {
            b.snippets = self
                .snippets()?
                .into_iter()
                .map(|s| crate::snippets::SnippetInput {
                    name: s.name,
                    command: s.command,
                    description: s.description,
                    sudo: s.sudo,
                })
                .collect();
        }
        if choice.uptime {
            b.uptime = crate::uptime::list_checks(&self.db)?.iter().map(|c| c.input()).collect();
        }
        let text = bundle::write(&b, password)?;
        self.record(
            None,
            NewEvent {
                category: Some(Category::Security),
                action: "data.export".into(),
                details: Some(serde_json::json!({
                    "servers": b.servers.len(),
                    "snippets": b.snippets.len(),
                    "uptimeChecks": b.uptime.len(),
                    "protected": password.is_some_and(|p| !p.is_empty()),
                })),
                ..Default::default()
            },
        );
        Ok(text)
    }

    /// Add what an export holds to this computer. Nothing existing is changed
    /// or removed: what is already there is skipped.
    pub fn import_data(&self, text: &str, password: Option<&str>) -> Result<Imported> {
        let b = bundle::read(text, password)?;
        let mut out = Imported {
            local: b.local.clone(),
            ..Default::default()
        };

        let mut have = self.list_profiles()?;
        let have_before: std::collections::HashSet<String> = have.iter().map(|p| p.id.clone()).collect();
        // Jump hosts first, so a server can point at the one made for it.
        let mut left: Vec<&Profile> = b.servers.iter().collect();
        while !left.is_empty() {
            let ready = left.iter().position(|p| {
                p.jump_profile_id
                    .as_ref()
                    .is_none_or(|j| out.ids.contains_key(j) || !left.iter().any(|o| &o.id == j))
            });
            // A loop of jump hosts can't be made: take one without it.
            let p = left.remove(ready.unwrap_or(0));
            if let Some(same) = have.iter().find(|h| crate::profiles::same_account(h, p)) {
                out.ids.insert(p.id.clone(), same.id.clone());
                out.skipped += 1;
                continue;
            }
            let jump = p.jump_profile_id.as_ref().and_then(|j| out.ids.get(j).cloned());
            match self.create_profile(input_of(p, jump)) {
                Ok(made) => {
                    out.ids.insert(p.id.clone(), made.id.clone());
                    out.servers += 1;
                    have.push(made);
                }
                Err(e) => out.problems.push(format!("server {}: {e}", p.name)),
            }
        }
        for (old, notes) in &b.notes {
            if let Some(id) = out.ids.get(old) {
                // Never over notes already written here.
                if self.notes(id)?.is_none() {
                    self.save_notes(id, notes)?;
                }
            }
        }

        // Tags and proxies only for servers made by this import: what exists is left as it is.
        let made: std::collections::HashSet<&String> = out
            .ids
            .iter()
            .filter(|(_, new)| !have_before.contains(*new))
            .map(|(_, n)| n)
            .collect();
        for (old, tags) in &b.tags {
            if let Some(id) = out.ids.get(old).filter(|id| made.contains(id)) {
                if let Err(e) = crate::profile_tags::set(&self.db, id, tags) {
                    out.problems.push(format!("tags: {e}"));
                }
            }
        }
        for (old, proxy) in &b.proxies {
            if let Some(id) = out.ids.get(old).filter(|id| made.contains(id)) {
                if let Err(e) = crate::proxy::set(&self.db, id, Some(proxy)) {
                    out.problems.push(format!("proxy: {e}"));
                }
            }
        }

        let snippets = self.snippets()?;
        for s in &b.snippets {
            if snippets.iter().any(|x| x.name == s.name && x.command == s.command) {
                out.skipped += 1;
                continue;
            }
            match self.save_snippet(None, s) {
                Ok(_) => out.snippets += 1,
                Err(e) => out.problems.push(format!("snippet {}: {e}", s.name)),
            }
        }

        let checks = crate::uptime::list_checks(&self.db)?;
        for c in &b.uptime {
            if checks.iter().any(|x| x.kind == c.kind && x.target == c.target.trim()) {
                out.skipped += 1;
                continue;
            }
            match self.save_uptime_check(None, c.clone()) {
                Ok(_) => out.uptime += 1,
                Err(e) => out.problems.push(format!("uptime check {}: {e}", c.target)),
            }
        }
        self.record(
            None,
            NewEvent {
                category: Some(Category::Security),
                action: "data.import".into(),
                details: Some(serde_json::json!({
                    "servers": out.servers,
                    "snippets": out.snippets,
                    "uptimeChecks": out.uptime,
                    "skipped": out.skipped,
                })),
                ..Default::default()
            },
        );
        Ok(out)
    }
}
