//! Engine calls for "Explain this" (explain.rs): setting it up, the text to
//! review, and asking. A child module of `engine`, so it uses the same audit
//! plumbing. The log says that something was sent, where and how much; never
//! the text, the answer or the key.

use super::*;
use crate::agent::{AiModel, Provider};
use crate::explain::{self as ex, AiSettings, Bases, Explanation, Prepared, Subject};
use crate::secrets::Unlock;

const PROVIDER: &str = "ai.provider";
const MODEL: &str = "ai.model";
const ADDRESS: &str = "ai.address";

impl Engine {
    /// Tests point these at a local stand-in.
    pub fn set_ai_bases(&self, bases: Bases) {
        *self.ai_bases.write().unwrap_or_else(|p| p.into_inner()) = bases;
    }

    fn ai_bases(&self) -> Bases {
        self.ai_bases.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    fn record_ai(&self, action: &str, target: &str, r: std::result::Result<serde_json::Value, &Error>) {
        let (outcome, details) = match r {
            Ok(d) => (Outcome::Success, d),
            Err(e @ Error::PresenceRequired(_)) => (Outcome::Denied, serde_json::json!({ "kind": e.kind() })),
            Err(e) => (Outcome::Failure, serde_json::json!({ "kind": e.kind() })),
        };
        self.record(
            None,
            NewEvent {
                category: Some(Category::Security),
                action: action.into(),
                target: Some(target.into()),
                outcome: Some(outcome),
                details: Some(details),
                ..Default::default()
            },
        );
    }

    /// What's set up; None without a key. Reads no key.
    pub fn ai_settings(&self) -> Result<Option<AiSettings>> {
        let provider = self.db.get_setting(PROVIDER)?;
        if provider.as_deref() == Some("local") {
            let set = self.db.get_setting(ADDRESS)?.zip(self.db.get_setting(MODEL)?);
            return Ok(set.map(|(address, model)| AiSettings {
                provider: Provider::Local,
                model,
                address: Some(address),
            }));
        }
        if !self.secrets.exists(ex::KEY)? {
            return Ok(None);
        }
        let provider = match provider.as_deref() {
            Some("claude") => Provider::Claude,
            Some("openai") => Provider::Openai,
            _ => return Ok(None),
        };
        let model = self.db.get_setting(MODEL)?.unwrap_or_else(|| ex::default_model(provider).into());
        Ok(Some(AiSettings {
            provider,
            model,
            address: None,
        }))
    }

    /// The saved key, after asking the user when the gate is on.
    async fn ai_key(&self, why: &str) -> Result<(crate::secrets::Secret, Option<Unlock>)> {
        let unlock = if self.secrets.gate_enabled() && self.secrets.exists(ex::KEY)? {
            self.verify_presence(why.to_string()).await?;
            Some(self.secrets.unlock())
        } else {
            None
        };
        let key = self
            .secrets
            .get(ex::KEY)?
            .ok_or_else(|| Error::InvalidInput("add your AI key first".into()))?;
        Ok((key, unlock))
    }

    /// The models the saved key can use.
    pub async fn ai_models(&self) -> Result<Vec<AiModel>> {
        let s = self
            .ai_settings()?
            .ok_or_else(|| Error::InvalidInput("add your AI key first".into()))?;
        if let Some(a) = &s.address {
            return ex::local_models(a).await;
        }
        let (key, _unlock) = self.ai_key("list the AI models your key can use").await?;
        ex::models(&self.ai_bases(), s.provider, &key).await
    }

    /// Save a key (checked with its provider first, which costs nothing) and
    /// the model to use; without a model, the usual one if the key has it.
    pub async fn save_ai_key(&self, provider: Provider, key: &str, model: Option<&str>) -> Result<AiSettings> {
        let name = provider.id();
        let r = async {
            let key = ex::check_key(provider, key)?;
            let wanted = model.map(ex::check_model).transpose()?;
            let found = ex::models(&self.ai_bases(), provider, key).await?;
            let has = |m: &str| found.iter().any(|x| x.id == m);
            let model = match wanted {
                Some(m) if has(m) => m.to_string(),
                Some(m) => return Err(Error::InvalidInput(format!("this key can't use {m}"))),
                None if has(ex::default_model(provider)) => ex::default_model(provider).to_string(),
                None => found[0].id.clone(),
            };
            // The key last, so settings never point to a key for the other provider.
            self.secrets.delete(ex::KEY)?;
            self.db.set_setting(PROVIDER, name)?;
            self.db.set_setting(MODEL, &model)?;
            self.secrets.set(ex::KEY, key)?;
            Ok(AiSettings {
                provider,
                model,
                address: None,
            })
        }
        .await;
        self.record_ai(
            "ai.setup",
            name,
            r.as_ref().map(|s: &AiSettings| serde_json::json!({ "model": s.model })),
        );
        r
    }

    /// The models at an address of the user's own. Nothing about a server is sent.
    pub async fn local_ai_models(&self, address: &str) -> Result<Vec<AiModel>> {
        ex::local_models(&ex::check_address(address)?).await
    }

    /// Use a model that runs at `address`; it replaces a saved key.
    pub async fn save_local_ai(&self, address: &str, model: Option<&str>) -> Result<AiSettings> {
        let r = async {
            let address = ex::check_address(address)?;
            let found = ex::local_models(&address).await?;
            let model = match model.map(ex::check_model).transpose()? {
                Some(m) if found.iter().any(|x| x.id == m) => m.to_string(),
                Some(m) => return Err(Error::InvalidInput(format!("{address} has no model called {m}"))),
                None => found[0].id.clone(),
            };
            self.secrets.delete(ex::KEY)?;
            self.db.set_setting(ADDRESS, &address)?;
            self.db.set_setting(MODEL, &model)?;
            self.db.set_setting(PROVIDER, Provider::Local.id())?;
            Ok(AiSettings {
                provider: Provider::Local,
                model,
                address: Some(address),
            })
        }
        .await;
        self.record_ai(
            "ai.setup",
            Provider::Local.id(),
            r.as_ref().map(|s: &AiSettings| serde_json::json!({ "model": s.model })),
        );
        r
    }

    pub fn set_ai_model(&self, model: &str) -> Result<AiSettings> {
        let s = self
            .ai_settings()?
            .ok_or_else(|| Error::InvalidInput("add your AI key first".into()))?;
        let model = ex::check_model(model)?.to_string();
        self.db.set_setting(MODEL, &model)?;
        self.record_ai("ai.model", &model, Ok(serde_json::json!({})));
        Ok(AiSettings { model, ..s })
    }

    pub fn remove_ai_key(&self) -> Result<()> {
        self.secrets.delete(ex::KEY)?;
        self.db.set_setting(PROVIDER, "")?;
        self.record_ai("ai.remove", "AI key", Ok(serde_json::json!({})));
        Ok(())
    }

    /// The text to review. Nothing is sent.
    pub fn explain_preview(&self, subject: &Subject) -> Result<Prepared> {
        ex::prepare(subject)
    }

    /// Send the reviewed text and return the answer, which is only shown.
    pub async fn explain(&self, text: &str) -> Result<Explanation> {
        let s = self
            .ai_settings()?
            .ok_or_else(|| Error::InvalidInput("add your AI key first".into()))?;
        let text = ex::outgoing(text)?;
        let chars = text.chars().count();
        let r = async {
            // A model of the user's own has no key to unlock.
            let (key, _unlock) = match s.provider {
                Provider::Local => (String::new().into(), None),
                _ => self.ai_key("send this to your AI provider").await?,
            };
            let bases = self.ai_bases();
            tokio::select! {
                r = ex::ask(&bases, &s, &key, &text) => r,
                _ = progress::cancelled() => Err(Error::Cancelled),
            }
        }
        .await;
        self.record_ai(
            "ai.explain",
            &s.model,
            r.as_ref().map(|_| serde_json::json!({ "characters": chars })),
        );
        r
    }
}
