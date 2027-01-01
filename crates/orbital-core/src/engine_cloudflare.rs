//! Connected Cloudflare accounts (a child module of engine.rs, so it uses the
//! private audit plumbing). Reading domains and records isn't audited; every
//! change is.

use super::Engine;
use crate::audit::{Category, NewEvent, Outcome};
use crate::cloudflare::{self, Account, Client, DnsRecord, DnsZone, RecordInput};
use crate::error::{Error, Result};
use crate::secrets::{SecretStore, Unlock};
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tokio::sync::Mutex;
use zeroize::Zeroizing;

/// Clients whose token was read, kept like a connection, and the API's address
/// (tests point it at a local fake).
pub(super) struct Cloudflare {
    clients: Mutex<HashMap<String, Arc<Client>>>,
    base: std::sync::RwLock<String>,
}

impl Default for Cloudflare {
    fn default() -> Self {
        Self {
            clients: Default::default(),
            base: std::sync::RwLock::new(cloudflare::API.into()),
        }
    }
}

impl Engine {
    #[doc(hidden)]
    pub fn set_cloudflare_api(&self, base: &str) {
        *self.cloudflare.base.write().unwrap_or_else(|p| p.into_inner()) = base.into();
    }

    fn cloudflare_base(&self) -> String {
        self.cloudflare.base.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    fn record_cloudflare<T>(&self, account: &Account, action: &str, target: &str, command: Option<String>, r: &Result<T>) {
        let (outcome, details) = match r {
            Ok(_) => (Outcome::Success, None),
            Err(Error::PermissionDenied(m)) => (Outcome::Denied, Some(serde_json::json!({ "error": m }))),
            Err(e) => (
                Outcome::Failure,
                Some(serde_json::json!({ "error": e.to_string(), "kind": e.kind() })),
            ),
        };
        self.record(
            None,
            NewEvent {
                category: Some(Category::Dns),
                action: action.into(),
                server: Some(format!("Cloudflare: {}", account.name)),
                target: Some(target.into()),
                command,
                outcome: Some(outcome),
                details,
                ..Default::default()
            },
        );
    }

    pub fn cloudflare_accounts(&self) -> Result<Vec<Account>> {
        cloudflare::list_accounts(&self.db)
    }

    /// Save an account after checking that its token can list domains. Nothing
    /// is saved when it can't.
    pub async fn add_cloudflare_account(&self, name: &str, token: &str) -> Result<Account> {
        let token = cloudflare::clean_token(token)?;
        let account = cloudflare::new_account(name)?;
        let client = Client::new(&self.cloudflare_base(), Zeroizing::new(token.to_string()))?;
        let out = match client.zones().await {
            Ok(_) => self.save_cloudflare(&account, token),
            Err(e) => Err(e),
        };
        self.record_cloudflare(&account, "dns.account_add", &account.name, None, &out);
        out?;
        self.cloudflare.clients.lock().await.insert(account.id.clone(), Arc::new(client));
        Ok(account)
    }

    /// The token first: an account without one could never be used.
    fn save_cloudflare(&self, account: &Account, token: &str) -> Result<()> {
        let key = cloudflare::token_key(&account.id);
        self.secrets.set(&key, token)?;
        cloudflare::insert_account(&self.db, account).inspect_err(|_| {
            let _ = self.secrets.delete(&key);
        })
    }

    pub async fn remove_cloudflare_account(&self, id: &str) -> Result<()> {
        let account = cloudflare::get_account(&self.db, id)?;
        self.cloudflare.clients.lock().await.remove(id);
        let out = self
            .secrets
            .delete(&cloudflare::token_key(id))
            .and_then(|()| cloudflare::delete_account(&self.db, id));
        self.record_cloudflare(&account, "dns.account_remove", &account.name, None, &out);
        out
    }

    /// Asked at most once per launch, like the servers' saved credentials.
    async fn unlock_cloudflare(&self, account: &Account) -> Result<Option<Unlock>> {
        if !self.secrets.gate_enabled() {
            return Ok(None);
        }
        if !self.launch_verified.load(Ordering::SeqCst) {
            self.verify_presence(format!("use the saved Cloudflare token \"{}\"", account.name))
                .await?;
            self.launch_verified.store(true, Ordering::SeqCst);
        }
        Ok(Some(self.secrets.unlock()))
    }

    async fn cloudflare_client(&self, id: &str) -> Result<(Account, Arc<Client>)> {
        let account = cloudflare::get_account(&self.db, id)?;
        // Held while the token is read, so two calls at once ask for Touch ID once.
        let mut clients = self.cloudflare.clients.lock().await;
        if let Some(c) = clients.get(id) {
            return Ok((account, c.clone()));
        }
        let token = {
            let _unlock = self.unlock_cloudflare(&account).await?;
            self.secrets.get(&cloudflare::token_key(id))?
        }
        .ok_or_else(|| Error::InvalidInput("this account's token is missing; remove the account and connect it again".into()))?;
        let client = Arc::new(Client::new(&self.cloudflare_base(), token)?);
        clients.insert(id.to_string(), client.clone());
        Ok((account, client))
    }

    pub async fn cloudflare_zones(&self, account_id: &str) -> Result<Vec<DnsZone>> {
        self.cloudflare_client(account_id).await?.1.zones().await
    }

    pub async fn cloudflare_records(&self, account_id: &str, zone_id: &str) -> Result<Vec<DnsRecord>> {
        self.cloudflare_client(account_id).await?.1.records(zone_id).await
    }

    pub async fn create_dns_record(&self, account_id: &str, zone_id: &str, zone: &str, input: &RecordInput) -> Result<DnsRecord> {
        let (account, client) = self.cloudflare_client(account_id).await?;
        let r = cloudflare::validate(input, zone)?;
        let out = client.create(zone_id, &r).await;
        self.record_cloudflare(&account, "dns.record_create", &r.name, Some(cloudflare::describe(&r)), &out);
        out
    }

    pub async fn update_dns_record(
        &self,
        account_id: &str,
        zone_id: &str,
        zone: &str,
        record_id: &str,
        input: &RecordInput,
    ) -> Result<DnsRecord> {
        let (account, client) = self.cloudflare_client(account_id).await?;
        let r = cloudflare::validate(input, zone)?;
        let out = client.update(zone_id, record_id, &r).await;
        self.record_cloudflare(&account, "dns.record_update", &r.name, Some(cloudflare::describe(&r)), &out);
        out
    }

    /// `label` (type, name and value) is only for the activity log.
    pub async fn delete_dns_record(&self, account_id: &str, zone_id: &str, record_id: &str, label: &str) -> Result<()> {
        let (account, client) = self.cloudflare_client(account_id).await?;
        let out = client.delete(zone_id, record_id).await;
        self.record_cloudflare(&account, "dns.record_delete", label, None, &out);
        out
    }
}
