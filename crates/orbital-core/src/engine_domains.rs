//! The domains list (a child module of engine.rs, so it uses the private audit plumbing).

use super::Engine;
use crate::audit::{Category, NewEvent, Outcome};
use crate::dns;
use crate::domains::{self, Domain, DomainInput, Found};
use crate::error::{Error, Result};
use crate::secrets::SecretStore;

/// Addresses of outside services; tests point them at local fakes.
#[derive(Clone)]
pub(super) struct Endpoints {
    rdap: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            rdap: domains::RDAP_BOOTSTRAP.into(),
        }
    }
}

impl Engine {
    pub fn set_domain_endpoints(&self, rdap_bootstrap: &str) {
        *self.domain_endpoints.write().unwrap_or_else(|p| p.into_inner()) = Endpoints {
            rdap: rdap_bootstrap.into(),
        };
    }

    fn endpoints(&self) -> Endpoints {
        self.domain_endpoints.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// DNS provider accounts from versions before 3.5.0, which removed them and
    /// promised their tokens are gone: delete those and drop the table. (Accounts
    /// connected since then are in `cloudflare_accounts`.) Safe to run
    /// at every start.
    pub fn forget_dns_accounts(&self) -> Result<()> {
        let ids: Vec<String> = {
            let conn = self.db.conn();
            let has: bool = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'dns_accounts'",
                    [],
                    |r| r.get::<_, i64>(0),
                )
                .map(|n| n > 0)
                .unwrap_or(false);
            if !has {
                return Ok(());
            }
            let mut q = conn.prepare("SELECT id FROM dns_accounts")?;
            let rows = q.query_map([], |r| r.get(0))?.collect::<std::result::Result<Vec<String>, _>>()?;
            rows
        };
        for id in &ids {
            self.secrets.delete(&format!("dns:{id}:token"))?;
        }
        self.db.conn().execute_batch("DROP TABLE IF EXISTS dns_accounts;")?;
        Ok(())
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
        let listed = match get(self.endpoints().rdap).await {
            Ok((_, bootstrap)) => domains::rdap_base(&bootstrap, name),
            Err(_) => None,
        };
        let base = listed.or_else(|| domains::builtin_rdap(name)).ok_or_else(|| {
            Error::Other(
                "this ending has no public lookup, or the list of registries couldn't be reached; type the details yourself".into(),
            )
        })?;
        let (status, body) = get(format!("{base}domain/{name}")).await?;
        if status == 404 {
            return Err(Error::Other("the registry doesn't know this name; check the spelling".into()));
        }
        domains::parse_rdap(&body).ok_or_else(|| Error::Other(format!("the registry answered HTTP {status} without the usual details")))
    }
}
