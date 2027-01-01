//! Cloudflare: the domains of a connected account and their DNS records.
//!
//! Accounts are rows in `cloudflare_accounts`; their API tokens live in the
//! vault under `cloudflare:<id>:token` and are read through the gated store
//! like server credentials. (An earlier version kept them in `dns_accounts`,
//! which `Engine::forget_dns_accounts` still clears.)

use crate::db::Database;
use crate::dns::{http_client, net_error, valid_hostname, RecordType};
use crate::error::{Error, Result};
use crate::secrets::Secret;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::net::{Ipv4Addr, Ipv6Addr};

pub const API: &str = "https://api.cloudflare.com/client/v4";

/// Cloudflare's "create a token" page with the two permissions Orbital needs
/// already chosen: DNS: Edit, and Zone: Read (listing domains needs it, and the
/// "Edit zone DNS" template leaves it out).
pub const TOKEN_PAGE: &str = "https://dash.cloudflare.com/profile/api-tokens?permissionGroupKeys=%5B%7B%22key%22%3A%22dns%22%2C%22type%22%3A%22edit%22%7D%2C%7B%22key%22%3A%22zone%22%2C%22type%22%3A%22read%22%7D%5D&accountId=%2A&zoneId=all&name=Orbital";

pub fn token_key(account_id: &str) -> String {
    format!("cloudflare:{account_id}:token")
}

/// A token as pasted: without the spaces around it, and nothing that can't be one.
pub fn clean_token(token: &str) -> Result<&str> {
    let t = token.trim();
    if t.is_empty() {
        return Err(Error::InvalidInput("paste the API token".into()));
    }
    if t.len() > 500 || !t.chars().all(|c| c.is_ascii_graphic()) {
        return Err(Error::InvalidInput(
            "this doesn't look like an API token: copy only the token itself".into(),
        ));
    }
    Ok(t)
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub name: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DnsZone {
    pub id: String,
    pub name: String,
    /// `active`, `pending` (nameservers not switched yet), …
    pub status: String,
    /// Where the domain's registrar must point for the zone to be active.
    pub name_servers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DnsRecord {
    pub id: String,
    /// Full name, e.g. `www.example.com`.
    pub name: String,
    /// As the provider names it; may be a type Orbital can't create (SRV, NS, …).
    #[serde(rename = "type")]
    pub rtype: String,
    pub content: String,
    /// Seconds; 1 means automatic.
    pub ttl: u32,
    pub proxied: bool,
    pub proxiable: bool,
    pub priority: Option<u16>,
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecordInput {
    #[serde(rename = "type")]
    pub rtype: RecordType,
    /// `@` for the zone itself, `www`, or a full name in the zone.
    pub name: String,
    pub content: String,
    /// 1 = automatic, else 60…86400 seconds.
    pub ttl: u32,
    #[serde(default)]
    pub proxied: bool,
    #[serde(default)]
    pub priority: Option<u16>,
}

fn proxiable(t: RecordType) -> bool {
    matches!(t, RecordType::A | RecordType::AAAA | RecordType::CNAME)
}

/// A record in one line, for the activity log.
pub fn describe(r: &RecordInput) -> String {
    let ttl = if r.ttl == 1 { "auto".to_string() } else { format!("{}s", r.ttl) };
    let prio = r.priority.map(|p| format!("{p} ")).unwrap_or_default();
    let proxy = if r.proxied { ", proxied" } else { "" };
    format!("{} {} {prio}{} (ttl {ttl}{proxy})", r.rtype.as_str(), r.name, r.content)
}

// ---------- names and values ----------

/// A record name as typed (`@`, `www`, `www.example.com`) → the full name in `zone`.
pub fn fqdn(name: &str, zone: &str) -> Result<String> {
    let zone = zone.trim().trim_end_matches('.').to_ascii_lowercase();
    let name = name.trim().trim_end_matches('.').to_ascii_lowercase();
    let full = if name.is_empty() || name == "@" || name == zone {
        zone.clone()
    } else if name.ends_with(&format!(".{zone}")) {
        name
    } else {
        format!("{name}.{zone}")
    };
    if !valid_hostname(&full, true) {
        return Err(Error::InvalidInput(format!("{full:?} isn't a valid DNS name")));
    }
    Ok(full)
}

/// Check a record before it is sent, and put it in the provider's form.
pub fn validate(input: &RecordInput, zone: &str) -> Result<RecordInput> {
    let name = fqdn(&input.name, zone)?;
    let raw = input.content.trim();
    let bad = |what: &str| Error::InvalidInput(format!("{what} for a {} record: {raw:?}", input.rtype.as_str()));
    let content = match input.rtype {
        RecordType::A => raw.parse::<Ipv4Addr>().map_err(|_| bad("not an IPv4 address"))?.to_string(),
        RecordType::AAAA => raw.parse::<Ipv6Addr>().map_err(|_| bad("not an IPv6 address"))?.to_string(),
        RecordType::CNAME | RecordType::MX => {
            let host = raw.trim_end_matches('.').to_ascii_lowercase();
            if !valid_hostname(&host, false) {
                return Err(bad("not a host name"));
            }
            if input.rtype == RecordType::CNAME && host == name {
                return Err(Error::InvalidInput("a CNAME can't point at itself".into()));
            }
            host
        }
        RecordType::TXT => {
            if raw.is_empty() || raw.len() > 2048 || raw.chars().any(|c| c.is_control()) {
                return Err(bad("empty, too long or with line breaks"));
            }
            raw.to_string()
        }
    };
    if input.ttl != 1 && !(60..=86400).contains(&input.ttl) {
        return Err(Error::InvalidInput("TTL must be automatic or between 60 and 86400 seconds".into()));
    }
    let priority = match input.rtype {
        RecordType::MX => Some(input.priority.unwrap_or(10)),
        _ => None,
    };
    let proxied = input.proxied && proxiable(input.rtype);
    Ok(RecordInput {
        rtype: input.rtype,
        name,
        content,
        // Cloudflare picks the TTL of a proxied record itself.
        ttl: if proxied { 1 } else { input.ttl },
        proxied,
        priority,
    })
}

// ---------- the API ----------

/// Zone and record ids go into URL paths: only the characters Cloudflare uses.
fn check_id(id: &str) -> Result<&str> {
    if !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric()) {
        Ok(id)
    } else {
        Err(Error::InvalidInput(format!("invalid id {id:?}")))
    }
}

pub struct Client {
    http: reqwest::Client,
    base: String,
    token: Secret,
}

/// Cloudflare's error text from an API reply.
pub fn cloudflare_error(v: &Value) -> Option<String> {
    if v["success"].as_bool() == Some(true) {
        return None;
    }
    let msgs: Vec<String> = v["errors"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|e| {
                    let m = e["message"].as_str().unwrap_or("error");
                    match e["code"].as_u64() {
                        Some(c) => format!("{m} ({c})"),
                        None => m.to_string(),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    Some(if msgs.is_empty() {
        "Cloudflare refused the request".into()
    } else {
        msgs.join("; ")
    })
}

pub fn parse_zone(v: &Value) -> Option<DnsZone> {
    Some(DnsZone {
        id: v["id"].as_str()?.to_string(),
        name: v["name"].as_str()?.to_string(),
        status: v["status"].as_str().unwrap_or("unknown").to_string(),
        name_servers: v["name_servers"]
            .as_array()
            .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
            .unwrap_or_default(),
    })
}

pub fn parse_record(v: &Value) -> Option<DnsRecord> {
    Some(DnsRecord {
        id: v["id"].as_str()?.to_string(),
        name: v["name"].as_str()?.to_string(),
        rtype: v["type"].as_str()?.to_string(),
        content: v["content"].as_str().unwrap_or_default().to_string(),
        ttl: v["ttl"].as_u64().unwrap_or(1) as u32,
        proxied: v["proxied"].as_bool().unwrap_or(false),
        proxiable: v["proxiable"].as_bool().unwrap_or(false),
        priority: v["priority"].as_u64().map(|p| p as u16),
        comment: v["comment"].as_str().filter(|s| !s.is_empty()).map(String::from),
    })
}

fn record_body(r: &RecordInput) -> Value {
    let mut b = json!({ "type": r.rtype.as_str(), "name": r.name, "content": r.content, "ttl": r.ttl });
    if proxiable(r.rtype) {
        b["proxied"] = json!(r.proxied);
    }
    if let Some(p) = r.priority {
        b["priority"] = json!(p);
    }
    b
}

impl Client {
    pub fn new(base: &str, token: Secret) -> Result<Self> {
        Ok(Self {
            http: http_client()?,
            base: base.trim_end_matches('/').to_string(),
            token,
        })
    }

    async fn call(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> Result<Value> {
        let mut req = self
            .http
            .request(method, format!("{}{path}", self.base))
            .bearer_auth(self.token.as_str());
        if let Some(b) = body {
            req = req.header("content-type", "application/json").body(b.to_string());
        }
        let resp = req
            .send()
            .await
            .map_err(|e| Error::Other(format!("couldn't reach Cloudflare: {}", net_error(&e))))?;
        let status = resp.status();
        let bytes = resp.bytes().await.map_err(|e| Error::Other(e.to_string()))?;
        let v: Value = serde_json::from_slice(&bytes)
            .map_err(|_| Error::Other(format!("Cloudflare answered HTTP {status} without the usual reply")))?;
        if let Some(msg) = cloudflare_error(&v) {
            return Err(if status == 401 || status == 403 || msg.contains("(6003)") {
                Error::PermissionDenied(format!("Cloudflare refused: {msg}. The token may be wrong, expired, or not allowed to do this; it needs Zone: Read and DNS: Edit"))
            } else {
                Error::Other(format!("Cloudflare: {msg}"))
            });
        }
        Ok(v)
    }

    /// Every page of a list.
    async fn all(&self, path: &str, per_page: u32) -> Result<Vec<Value>> {
        let mut out = Vec::new();
        for page in 1..=50 {
            let sep = if path.contains('?') { '&' } else { '?' };
            let v = self
                .call(reqwest::Method::GET, &format!("{path}{sep}page={page}&per_page={per_page}"), None)
                .await?;
            out.extend(v["result"].as_array().cloned().unwrap_or_default());
            let pages = v["result_info"]["total_pages"].as_u64().unwrap_or(1);
            if page as u64 >= pages {
                break;
            }
        }
        Ok(out)
    }

    pub async fn zones(&self) -> Result<Vec<DnsZone>> {
        let mut z: Vec<_> = self.all("/zones", 50).await?.iter().filter_map(parse_zone).collect();
        z.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(z)
    }

    pub async fn records(&self, zone_id: &str) -> Result<Vec<DnsRecord>> {
        let mut r: Vec<_> = self
            .all(&format!("/zones/{}/dns_records", check_id(zone_id)?), 100)
            .await?
            .iter()
            .filter_map(parse_record)
            .collect();
        r.sort_by(|a, b| (a.name.len(), &a.name, &a.rtype).cmp(&(b.name.len(), &b.name, &b.rtype)));
        Ok(r)
    }

    pub async fn create(&self, zone_id: &str, r: &RecordInput) -> Result<DnsRecord> {
        let v = self
            .call(
                reqwest::Method::POST,
                &format!("/zones/{}/dns_records", check_id(zone_id)?),
                Some(record_body(r)),
            )
            .await?;
        parse_record(&v["result"]).ok_or_else(|| Error::Other("Cloudflare didn't return the new record".into()))
    }

    pub async fn update(&self, zone_id: &str, record_id: &str, r: &RecordInput) -> Result<DnsRecord> {
        let v = self
            .call(
                // PATCH, not PUT: a comment or tags set at Cloudflare stay.
                reqwest::Method::PATCH,
                &format!("/zones/{}/dns_records/{}", check_id(zone_id)?, check_id(record_id)?),
                Some(record_body(r)),
            )
            .await?;
        parse_record(&v["result"]).ok_or_else(|| Error::Other("Cloudflare didn't return the record".into()))
    }

    pub async fn delete(&self, zone_id: &str, record_id: &str) -> Result<()> {
        self.call(
            reqwest::Method::DELETE,
            &format!("/zones/{}/dns_records/{}", check_id(zone_id)?, check_id(record_id)?),
            None,
        )
        .await?;
        Ok(())
    }
}

// ---------- saved accounts ----------

fn row_account(r: &rusqlite::Row) -> rusqlite::Result<Account> {
    Ok(Account {
        id: r.get("id")?,
        name: r.get("name")?,
        created_at: r.get("created_at")?,
    })
}

pub fn list_accounts(db: &Database) -> Result<Vec<Account>> {
    let conn = db.conn();
    let mut st = conn.prepare("SELECT * FROM cloudflare_accounts ORDER BY name COLLATE NOCASE")?;
    let rows = st.query_map([], row_account)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn get_account(db: &Database, id: &str) -> Result<Account> {
    use rusqlite::OptionalExtension;
    db.conn()
        .query_row("SELECT * FROM cloudflare_accounts WHERE id = ?1", [id], row_account)
        .optional()?
        .ok_or_else(|| Error::NotFound(format!("Cloudflare account {id}")))
}

/// A new account, not saved yet.
pub fn new_account(name: &str) -> Result<Account> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
        return Err(Error::InvalidInput("give the account a name of up to 100 characters".into()));
    }
    Ok(Account {
        id: uuid::Uuid::new_v4().to_string(),
        name: name.to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
    })
}

pub fn insert_account(db: &Database, a: &Account) -> Result<()> {
    db.conn().execute(
        "INSERT INTO cloudflare_accounts (id, name, created_at) VALUES (?1, ?2, ?3)",
        rusqlite::params![a.id, a.name, a.created_at],
    )?;
    Ok(())
}

pub fn delete_account(db: &Database, id: &str) -> Result<()> {
    db.conn().execute("DELETE FROM cloudflare_accounts WHERE id = ?1", [id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(t: RecordType, name: &str, content: &str) -> RecordInput {
        RecordInput {
            rtype: t,
            name: name.into(),
            content: content.into(),
            ttl: 1,
            proxied: false,
            priority: None,
        }
    }

    #[test]
    fn names_in_a_zone() {
        assert_eq!(fqdn("@", "example.com").unwrap(), "example.com");
        assert_eq!(fqdn("", "example.com.").unwrap(), "example.com");
        assert_eq!(fqdn("WWW", "example.com").unwrap(), "www.example.com");
        assert_eq!(fqdn("api.example.com.", "example.com").unwrap(), "api.example.com");
        assert_eq!(fqdn("*", "example.com").unwrap(), "*.example.com");
        assert_eq!(fqdn("_dmarc", "example.com").unwrap(), "_dmarc.example.com");
        assert!(fqdn("a b", "example.com").is_err());
        assert!(fqdn("-x", "example.com").is_err());
        assert!(fqdn("a.*", "example.com").is_err());
        assert!(fqdn("x/y", "example.com").is_err());
    }

    #[test]
    fn validates_records() {
        let a = validate(&input(RecordType::A, "www", " 203.0.113.10 "), "example.com").unwrap();
        assert_eq!((a.name.as_str(), a.content.as_str()), ("www.example.com", "203.0.113.10"));
        assert!(validate(&input(RecordType::A, "www", "2001:db8::1"), "example.com").is_err());
        let v6 = validate(&input(RecordType::AAAA, "@", "2001:DB8:0::1"), "example.com").unwrap();
        assert_eq!(v6.content, "2001:db8::1");
        let c = validate(&input(RecordType::CNAME, "blog", "Hosting.Example.net."), "example.com").unwrap();
        assert_eq!(c.content, "hosting.example.net");
        assert!(validate(&input(RecordType::CNAME, "blog", "blog.example.com"), "example.com").is_err());
        let mx = validate(&input(RecordType::MX, "@", "mail.example.com"), "example.com").unwrap();
        assert_eq!(mx.priority, Some(10));
        assert!(validate(&input(RecordType::TXT, "@", "a\nb"), "example.com").is_err());
        let mut t = input(RecordType::TXT, "@", "v=spf1 -all");
        t.proxied = true;
        t.ttl = 30;
        assert!(validate(&t, "example.com").is_err());
        t.ttl = 300;
        assert!(!validate(&t, "example.com").unwrap().proxied, "TXT can't be proxied");
    }

    #[test]
    fn parses_cloudflare_replies() {
        let ok = json!({"success":true,"errors":[],"result":{"id":"abc123","name":"www.example.com","type":"A","content":"203.0.113.10","ttl":1,"proxied":true,"proxiable":true}});
        assert_eq!(cloudflare_error(&ok), None);
        let r = parse_record(&ok["result"]).unwrap();
        assert_eq!((r.rtype.as_str(), r.proxied, r.priority), ("A", true, None));
        let bad = json!({"success":false,"errors":[{"code":81057,"message":"Record already exists."}]});
        assert_eq!(cloudflare_error(&bad).unwrap(), "Record already exists. (81057)");
        let z = parse_zone(&json!({"id":"z1","name":"example.com","status":"pending","name_servers":["ada.ns.cloudflare.com"]})).unwrap();
        assert_eq!(z.name_servers, vec!["ada.ns.cloudflare.com"]);
        assert!(check_id("../zones").is_err());
        assert!(check_id("023e105f4ecef8ad9ca31a8372d0c353").is_ok());
    }

    #[test]
    fn record_bodies() {
        let mut r = validate(&input(RecordType::MX, "@", "mail.example.com"), "example.com").unwrap();
        r.priority = Some(5);
        let b = record_body(&r);
        assert_eq!(b["priority"], 5);
        assert!(b.get("proxied").is_none());
        let a = validate(&input(RecordType::A, "x", "203.0.113.1"), "example.com").unwrap();
        assert_eq!(record_body(&a)["proxied"], false);
    }

    #[test]
    fn a_proxied_record_leaves_the_ttl_to_cloudflare() {
        let mut r = input(RecordType::A, "www", "203.0.113.10");
        (r.ttl, r.proxied) = (300, true);
        let v = validate(&r, "example.com").unwrap();
        assert_eq!((v.ttl, v.proxied), (1, true));
    }

    #[test]
    fn tokens_as_pasted() {
        assert_eq!(clean_token("  abc_DEF-123\n").unwrap(), "abc_DEF-123");
        for bad in ["", "  ", "Bearer abc", "a\nb", "tok\u{e9}n"] {
            assert!(clean_token(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn saved_accounts() {
        let db = Database::in_memory().unwrap();
        assert!(new_account("  ").is_err());
        let a = new_account(" Personal ").unwrap();
        insert_account(&db, &a).unwrap();
        assert_eq!(list_accounts(&db).unwrap(), vec![a.clone()]);
        assert_eq!(get_account(&db, &a.id).unwrap().name, "Personal");
        delete_account(&db, &a.id).unwrap();
        assert!(matches!(get_account(&db, &a.id), Err(Error::NotFound(_))));
    }
}
