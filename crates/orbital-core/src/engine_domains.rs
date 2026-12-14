//! The domains list and the DNS provider accounts (a child module of engine.rs,
//! so it uses the private audit plumbing).

use super::Engine;
use crate::audit::{Category, NewEvent, Outcome};
use crate::dns::{self, DnsAccount, DnsRecord, DnsZone, ProviderKind, RecordInput};
use crate::domains::{self, Domain, DomainInput, Found};
use crate::error::{Error, Result};
use crate::namecheap::{self, Change, Namecheap};
use crate::secrets::{Secret, SecretStore};
use serde::Serialize;
use std::sync::Arc;
use zeroize::Zeroizing;

/// A connected account's API.
pub(super) enum Provider {
    Cloudflare(dns::Cloudflare),
    Namecheap(Namecheap),
}

/// Addresses outside the provider APIs; tests point them at local fakes.
#[derive(Clone)]
pub(super) struct Endpoints {
    namecheap: String,
    trace: String,
    rdap: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            namecheap: namecheap::NAMECHEAP_API.into(),
            trace: namecheap::TRACE_URL.into(),
            rdap: domains::RDAP_BOOTSTRAP.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Nameservers {
    /// The provider's own.
    pub default: bool,
    pub list: Vec<String>,
}

fn describe(r: &RecordInput) -> String {
    let ttl = if r.ttl == 1 { "auto".to_string() } else { format!("{}s", r.ttl) };
    let prio = r.priority.map(|p| format!("{p} ")).unwrap_or_default();
    let proxy = if r.proxied { ", proxied" } else { "" };
    format!("{} {} {prio}{} (ttl {ttl}{proxy})", r.rtype.as_str(), r.name, r.content)
}

/// The changed record in a list read back from a provider without per-record calls.
fn same(records: Vec<DnsRecord>, r: &RecordInput) -> Result<DnsRecord> {
    records
        .into_iter()
        .find(|x| x.name == r.name && x.rtype == r.rtype.as_str() && x.content.trim_end_matches('.') == r.content.trim_end_matches('.'))
        .ok_or_else(|| Error::Other("saved, but the provider doesn't list the record yet; reload in a moment".into()))
}

impl Engine {
    pub fn set_domain_endpoints(&self, namecheap: &str, trace: &str, rdap_bootstrap: &str) {
        *self.domain_endpoints.write().unwrap_or_else(|p| p.into_inner()) = Endpoints {
            namecheap: namecheap.into(),
            trace: trace.into(),
            rdap: rdap_bootstrap.into(),
        };
    }

    fn endpoints(&self) -> Endpoints {
        self.domain_endpoints.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// This computer's public IPv4 address, as providers see it.
    pub async fn public_address(&self) -> Result<String> {
        let text = dns::http_client()?
            .get(self.endpoints().trace)
            .send()
            .await
            .map_err(|e| Error::Other(format!("couldn't find this computer's public address: {}", dns::net_error(&e))))?
            .text()
            .await
            .map_err(|e| Error::Other(e.to_string()))?;
        text.lines()
            .find_map(|l| l.strip_prefix("ip="))
            .and_then(|ip| ip.trim().parse::<std::net::Ipv4Addr>().ok())
            .map(|ip| ip.to_string())
            .ok_or_else(|| Error::Other("couldn't find this computer's public IPv4 address".into()))
    }

    async fn provider(&self, kind: ProviderKind, user: Option<&str>, token: Secret) -> Result<Provider> {
        Ok(match kind {
            ProviderKind::Cloudflare => Provider::Cloudflare(dns::Cloudflare::new(&self.cloudflare_base(), token)?),
            ProviderKind::Namecheap => {
                let user = user
                    .map(str::trim)
                    .filter(|u| !u.is_empty() && u.len() <= 100 && u.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)))
                    .ok_or_else(|| Error::InvalidInput("type your Namecheap user name".into()))?;
                let ip = self.public_address().await?;
                Provider::Namecheap(Namecheap::new(&self.endpoints().namecheap, user, token, ip)?)
            }
        })
    }

    pub fn dns_accounts(&self) -> Result<Vec<DnsAccount>> {
        dns::list_accounts(&self.db)
    }

    /// Save a provider account after checking that it works (it must be able
    /// to list domains). Nothing is saved when it doesn't.
    pub async fn add_dns_account(&self, name: &str, kind: ProviderKind, token: &str, username: Option<&str>) -> Result<DnsAccount> {
        let token = token.trim();
        if token.is_empty() {
            return Err(Error::InvalidInput("paste the API token".into()));
        }
        let username = username.map(str::trim).filter(|_| kind == ProviderKind::Namecheap);
        let probe = DnsAccount {
            id: String::new(),
            name: name.trim().to_string(),
            kind,
            created_at: String::new(),
            username: None,
        };
        let client = self.provider(kind, username, Zeroizing::new(token.to_string())).await?;
        let works = match &client {
            Provider::Cloudflare(c) => c.zones().await,
            Provider::Namecheap(n) => n.zones().await,
        };
        if let Err(e) = works {
            self.record_dns(
                &probe,
                "dns.account_add",
                &probe.name,
                None,
                &Err::<(), _>(Error::Other(e.to_string())),
            );
            return Err(e);
        }
        let account = dns::insert_account(&self.db, name, kind, username)?;
        if let Err(e) = self.secrets.set(&dns::token_key(&account.id), token) {
            let _ = dns::delete_account(&self.db, &account.id);
            return Err(e);
        }
        self.dns_clients.lock().await.insert(account.id.clone(), Arc::new(client));
        self.record_dns(&account, "dns.account_add", &account.name, None, &Ok(()));
        Ok(account)
    }

    pub async fn remove_dns_account(&self, id: &str) -> Result<()> {
        let account = dns::get_account(&self.db, id)?;
        self.dns_clients.lock().await.remove(id);
        self.secrets.delete(&dns::token_key(id))?;
        dns::delete_account(&self.db, id)?;
        self.record_dns(&account, "dns.account_remove", &account.name, None, &Ok(()));
        Ok(())
    }

    /// The account's client, reading its token (through the Touch ID gate) the first time.
    async fn dns_client(&self, id: &str) -> Result<(DnsAccount, Arc<Provider>)> {
        let account = dns::get_account(&self.db, id)?;
        if let Some(c) = self.dns_clients.lock().await.get(id) {
            return Ok((account, c.clone()));
        }
        let key = dns::token_key(id);
        let _unlock = if self.secrets.gate_enabled() && self.secrets.exists(&key)? {
            self.verify_presence(format!("use the {} DNS token \"{}\"", account.kind.label(), account.name))
                .await?;
            Some(self.secrets.unlock())
        } else {
            None
        };
        let token = self
            .secrets
            .get(&key)?
            .ok_or_else(|| Error::InvalidInput("this account's token is missing; remove the account and add it again".into()))?;
        let client = Arc::new(self.provider(account.kind, account.username.as_deref(), token).await?);
        self.dns_clients.lock().await.insert(id.to_string(), client.clone());
        Ok((account, client))
    }

    /// A refused call may only mean this computer's address changed: ask it again next time.
    async fn forget_refused<T>(&self, id: &str, r: Result<T>) -> Result<T> {
        if matches!(r, Err(Error::PermissionDenied(_))) {
            self.dns_clients.lock().await.remove(id);
        }
        r
    }

    pub async fn dns_zones(&self, account_id: &str) -> Result<Vec<DnsZone>> {
        let (_, p) = self.dns_client(account_id).await?;
        let r = match &*p {
            Provider::Cloudflare(c) => c.zones().await,
            Provider::Namecheap(n) => n.zones().await,
        };
        self.forget_refused(account_id, r).await
    }

    pub async fn dns_records(&self, account_id: &str, zone_id: &str) -> Result<Vec<DnsRecord>> {
        let (_, p) = self.dns_client(account_id).await?;
        let r = match &*p {
            Provider::Cloudflare(c) => c.records(zone_id).await,
            Provider::Namecheap(n) => n.records(&domains::clean_name(zone_id)?).await,
        };
        self.forget_refused(account_id, r).await
    }

    pub async fn create_dns_record(&self, account_id: &str, zone_id: &str, zone: &str, input: &RecordInput) -> Result<DnsRecord> {
        let (account, p) = self.dns_client(account_id).await?;
        let r = dns::validate(input, zone)?;
        let out = match &*p {
            Provider::Cloudflare(c) => c.create(zone_id, &r).await,
            Provider::Namecheap(n) => match n.change(&domains::clean_name(zone_id)?, Change::Add(&r)).await {
                Ok(list) => same(list, &r),
                Err(e) => Err(e),
            },
        };
        self.record_dns(&account, "dns.record_create", &r.name, Some(describe(&r)), &out);
        self.forget_refused(account_id, out).await
    }

    pub async fn update_dns_record(
        &self,
        account_id: &str,
        zone_id: &str,
        zone: &str,
        record_id: &str,
        input: &RecordInput,
    ) -> Result<DnsRecord> {
        let (account, p) = self.dns_client(account_id).await?;
        let r = dns::validate(input, zone)?;
        let out = match &*p {
            Provider::Cloudflare(c) => c.update(zone_id, record_id, &r).await,
            Provider::Namecheap(n) => match n.change(&domains::clean_name(zone_id)?, Change::Replace(record_id, &r)).await {
                Ok(list) => same(list, &r),
                Err(e) => Err(e),
            },
        };
        self.record_dns(&account, "dns.record_update", &r.name, Some(describe(&r)), &out);
        self.forget_refused(account_id, out).await
    }

    /// `label` (type and name) is only for the activity log.
    pub async fn delete_dns_record(&self, account_id: &str, zone_id: &str, record_id: &str, label: &str) -> Result<()> {
        let (account, p) = self.dns_client(account_id).await?;
        let out = match &*p {
            Provider::Cloudflare(c) => c.delete(zone_id, record_id).await,
            Provider::Namecheap(n) => n
                .change(&domains::clean_name(zone_id)?, Change::Remove(record_id))
                .await
                .map(|_| ()),
        };
        self.record_dns(&account, "dns.record_delete", label, None, &out);
        self.forget_refused(account_id, out).await
    }

    pub async fn dns_nameservers(&self, account_id: &str, zone: &str) -> Result<Nameservers> {
        let (_, p) = self.dns_client(account_id).await?;
        let Provider::Namecheap(n) = &*p else {
            return Err(Error::InvalidInput("nameservers are changed where the domain is registered".into()));
        };
        let r = n.nameservers(&domains::clean_name(zone)?).await;
        let (default, list) = self.forget_refused(account_id, r).await?;
        Ok(Nameservers { default, list })
    }

    /// Point a domain at other nameservers; an empty list means the provider's own.
    pub async fn set_dns_nameservers(&self, account_id: &str, zone: &str, list: &[String]) -> Result<Nameservers> {
        let (account, p) = self.dns_client(account_id).await?;
        let Provider::Namecheap(n) = &*p else {
            return Err(Error::InvalidInput("nameservers are changed where the domain is registered".into()));
        };
        let zone = domains::clean_name(zone)?;
        let list = list
            .iter()
            .filter(|x| !x.trim().is_empty())
            .map(|x| domains::clean_name(x))
            .collect::<Result<Vec<_>>>()?;
        if list.len() == 1 || list.len() > 12 {
            return Err(Error::InvalidInput("give between 2 and 12 nameservers".into()));
        }
        // The old ones go in the log, so they can be put back.
        let before = n.nameservers(&zone).await?;
        let out = n.set_nameservers(&zone, &list).await;
        let what = |l: &[String]| {
            if l.is_empty() {
                "Namecheap's own".to_string()
            } else {
                l.join(", ")
            }
        };
        self.record_dns(
            &account,
            "dns.nameservers",
            &zone,
            Some(format!("{} (was {})", what(&list), what(&before.1))),
            &out,
        );
        self.forget_refused(account_id, out).await?;
        self.dns_nameservers(account_id, &zone).await
    }

    // ---------- the domains list ----------

    pub fn domains(&self) -> Result<Vec<Domain>> {
        domains::list(&self.db)
    }

    fn record_domain<T>(&self, action: &str, name: &str, r: &Result<T>) {
        self.record(
            None,
            NewEvent {
                category: Some(Category::Dns),
                action: action.into(),
                server: Some("Domains".into()),
                target: Some(name.into()),
                outcome: Some(if r.is_ok() { Outcome::Success } else { Outcome::Failure }),
                ..Default::default()
            },
        );
    }

    /// Save a domain and look it up.
    pub async fn add_domain(&self, input: &DomainInput) -> Result<Domain> {
        let input = domains::validate(input)?;
        let out = domains::insert(&self.db, &input);
        self.record_domain("domain.add", &input.name, &out);
        self.refresh_domain(&out?.id).await
    }

    pub fn update_domain(&self, id: &str, input: &DomainInput) -> Result<Domain> {
        let old = domains::get(&self.db, id)?;
        let input = domains::validate(&DomainInput {
            name: old.name.clone(),
            ..input.clone()
        })?;
        let out = domains::update(&self.db, id, &input);
        self.record_domain("domain.update", &old.name, &out);
        out
    }

    pub fn remove_domain(&self, id: &str) -> Result<()> {
        let old = domains::get(&self.db, id)?;
        let out = domains::delete(&self.db, id);
        self.record_domain("domain.remove", &old.name, &out);
        out
    }

    /// The saved sign-in page, checked again before anything opens it.
    pub fn domain_login_url(&self, id: &str) -> Result<String> {
        let url = domains::get(&self.db, id)?
            .login_url
            .ok_or_else(|| Error::NotFound("this domain has no sign-in page yet".into()))?;
        domains::check_link(&url)?;
        Ok(url)
    }

    /// Ask the registry again. A failed lookup keeps what was known and says why.
    pub async fn refresh_domain(&self, id: &str) -> Result<Domain> {
        let domain = domains::get(&self.db, id)?;
        let mut found = match self.lookup(&domain.name).await {
            Ok(f) => f,
            Err(e) => Found {
                error: Some(e.to_string()),
                ..domain.found
            },
        };
        found.checked_at = chrono::Utc::now().to_rfc3339();
        domains::set_found(&self.db, id, &found)
    }

    async fn lookup(&self, name: &str) -> Result<Found> {
        let http = dns::http_client()?;
        let get = |url: String| {
            let req = http.get(url).header("accept", "application/rdap+json, application/json");
            async move {
                let resp = req
                    .send()
                    .await
                    .map_err(|e| Error::Other(format!("couldn't reach the registry: {}", dns::net_error(&e))))?;
                let status = resp.status();
                let body = resp.bytes().await.map_err(|e| Error::Other(e.to_string()))?;
                Ok::<_, Error>((status, body))
            }
        };
        let (_, bootstrap) = get(self.endpoints().rdap).await?;
        let base = domains::rdap_base(&bootstrap, name)
            .ok_or_else(|| Error::Other("this ending has no public lookup; type the details yourself".into()))?;
        let (status, body) = get(format!("{base}domain/{name}")).await?;
        if status == 404 {
            return Err(Error::Other("the registry doesn't know this name; check the spelling".into()));
        }
        domains::parse_rdap(&body).ok_or_else(|| Error::Other(format!("the registry answered HTTP {status} without the usual details")))
    }
}
