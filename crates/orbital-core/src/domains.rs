//! The list of domains, whoever they are registered with. A domain is added by
//! name; the registry's public RDAP answer says who the registrar is, when it
//! expires and which nameservers it uses, so nothing has to be remembered. No
//! account or API key is involved. What the person types (registrar, sign-in
//! page, date, notes) wins over what was looked up.

use crate::db::Database;
use crate::error::{Error, Result};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// IANA's list of which RDAP server answers for which ending.
pub const RDAP_BOOTSTRAP: &str = "https://data.iana.org/rdap/dns.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub registrar: Option<String>,
    /// `YYYY-MM-DD`.
    pub expires: Option<String>,
    pub nameservers: Vec<String>,
    pub checked_at: String,
    /// Why the last lookup told nothing (older facts are kept).
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Domain {
    pub id: String,
    pub name: String,
    pub registrar: Option<String>,
    pub login_url: Option<String>,
    pub expires: Option<String>,
    pub notes: Option<String>,
    pub found: Found,
    /// Who serves its DNS, judging by the nameservers.
    pub dns_host: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DomainInput {
    pub name: String,
    pub registrar: Option<String>,
    pub login_url: Option<String>,
    pub expires: Option<String>,
    pub notes: Option<String>,
}

/// `https://www.Example.uz/page` → `example.uz`.
pub fn clean_name(input: &str) -> Result<String> {
    let mut s = input.trim().to_ascii_lowercase();
    if let Some((_, rest)) = s.split_once("://") {
        s = rest.to_string();
    }
    let s = s.split(['/', '?', '#', ':']).next().unwrap_or_default().trim_end_matches('.');
    let s = s.strip_prefix("www.").unwrap_or(s);
    let label = |l: &str| {
        !l.is_empty()
            && l.len() <= 63
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    let labels: Vec<&str> = s.split('.').collect();
    if s.len() > 253
        || labels.len() < 2
        || !labels.iter().all(|l| label(l))
        || labels.last().is_some_and(|t| t.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err(Error::InvalidInput(format!("{input:?} isn't a domain name, like example.com")));
    }
    Ok(s.to_string())
}

fn optional(v: &Option<String>, max: usize, what: &str) -> Result<Option<String>> {
    match v.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(s) if s.len() > max => Err(Error::InvalidInput(format!("the {what} is too long"))),
        Some(s) => Ok(Some(s.to_string())),
    }
}

/// Only ordinary web pages can be opened from a saved domain.
pub fn check_link(s: &str) -> Result<()> {
    let ok = url::Url::parse(s).is_ok_and(|u| {
        matches!(u.scheme(), "https" | "http") && u.host_str().is_some() && u.username().is_empty() && u.password().is_none()
    });
    if ok {
        Ok(())
    } else {
        Err(Error::InvalidInput(
            "the sign-in page must be a web address, like https://example.com/login".into(),
        ))
    }
}

/// The checked, tidied form of what was typed.
pub fn validate(input: &DomainInput) -> Result<DomainInput> {
    let mut login_url = optional(&input.login_url, 300, "sign-in page")?;
    if let Some(u) = &login_url {
        if !u.contains("://") {
            login_url = Some(format!("https://{u}"));
        }
    }
    if let Some(u) = &login_url {
        check_link(u)?;
    }
    let expires = optional(&input.expires, 10, "date")?;
    if let Some(d) = &expires {
        if chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_err() {
            return Err(Error::InvalidInput("write the date as YYYY-MM-DD".into()));
        }
    }
    Ok(DomainInput {
        name: clean_name(&input.name)?,
        registrar: optional(&input.registrar, 100, "registrar")?,
        login_url,
        expires,
        notes: optional(&input.notes, 2000, "note")?,
    })
}

/// The RDAP server for `domain`, from IANA's list.
pub fn rdap_base(bootstrap: &[u8], domain: &str) -> Option<String> {
    let v: Value = serde_json::from_slice(bootstrap).ok()?;
    let tld = domain.rsplit('.').next()?;
    let service = v["services"].as_array()?.iter().find(|s| {
        s[0].as_array()
            .is_some_and(|t| t.iter().any(|x| x.as_str().is_some_and(|x| x.eq_ignore_ascii_case(tld))))
    })?;
    let urls: Vec<&str> = service[1].as_array()?.iter().filter_map(Value::as_str).collect();
    let url = urls.iter().find(|u| u.starts_with("https://")).or(urls.first())?;
    Some(format!("{}/", url.trim_end_matches('/')))
}

/// The registries of the endings people here use most, free and without an account,
/// asked when IANA's list can't be fetched.
const BUILTIN_RDAP: [(&str, &str); 2] = [("com", "https://rdap.verisign.com/com/v1/"), ("uz", "https://rdap.cctld.uz/")];

pub fn builtin_rdap(domain: &str) -> Option<String> {
    let tld = domain.rsplit('.').next()?;
    BUILTIN_RDAP
        .iter()
        .find(|(t, _)| t.eq_ignore_ascii_case(tld))
        .map(|(_, u)| (*u).to_string())
}

/// Registrar, expiry date and nameservers from a registry's RDAP answer.
pub fn parse_rdap(body: &[u8]) -> Option<Found> {
    let v: Value = serde_json::from_slice(body).ok()?;
    v.get("ldhName").or_else(|| v.get("objectClassName"))?;
    let text = |x: &Value| {
        x.as_str()
            .map(|s| {
                s.chars()
                    .filter(|c| !c.is_control())
                    .take(100)
                    .collect::<String>()
                    .trim()
                    .to_string()
            })
            .filter(|s| !s.is_empty())
    };
    let registrar = v["entities"].as_array().and_then(|list| {
        let e = list
            .iter()
            .find(|e| e["roles"].as_array().is_some_and(|r| r.iter().any(|x| x == "registrar")))?;
        let card = e["vcardArray"][1].as_array();
        let field = |name: &str| card.and_then(|c| c.iter().find(|f| f[0] == name)).and_then(|f| text(&f[3]));
        // .uz puts a person in `fn` and the company in `org`.
        field("org").or_else(|| field("fn"))
    });
    let expires = v["events"]
        .as_array()
        .and_then(|list| list.iter().find(|e| e["eventAction"] == "expiration"))
        .and_then(|e| e["eventDate"].as_str())
        .and_then(|d| d.get(..10))
        .and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
        // Reserved names answer with a date like 2100-01-01.
        .filter(|d| chrono::Datelike::year(d) < 2090)
        .map(|d| d.to_string());
    let mut nameservers: Vec<String> = v["nameservers"]
        .as_array()
        .map(|l| {
            l.iter()
                .filter_map(|n| text(&n["ldhName"]))
                .map(|n| n.trim_end_matches('.').to_ascii_lowercase())
                .take(13)
                .collect()
        })
        .unwrap_or_default();
    // .uz pads the list with "not.defined".
    nameservers.retain(|n| n != "not.defined" && n.contains('.'));
    nameservers.sort();
    Some(Found {
        registrar,
        expires,
        nameservers,
        checked_at: String::new(),
        error: None,
    })
}

/// A familiar name for whoever runs these nameservers, else their domain.
pub fn dns_host(nameservers: &[String]) -> Option<String> {
    let first = nameservers.first()?;
    let known = [
        (".ns.cloudflare.com", "Cloudflare"),
        (".registrar-servers.com", "Namecheap"),
        (".namecheaphosting.com", "Namecheap hosting"),
        (".domaincontrol.com", "GoDaddy"),
        (".porkbun.com", "Porkbun"),
        (".digitalocean.com", "DigitalOcean"),
        (".hetzner.com", "Hetzner"),
        (".googledomains.com", "Google"),
        (".vercel-dns.com", "Vercel"),
    ];
    if let Some((_, name)) = known.iter().find(|(end, _)| first.ends_with(end)) {
        return Some(name.to_string());
    }
    if first.contains(".awsdns-") {
        return Some("Amazon Route 53".into());
    }
    let labels: Vec<&str> = first.split('.').collect();
    Some(labels[labels.len().saturating_sub(2)..].join("."))
}

// ---------- saved domains ----------

fn row(r: &rusqlite::Row) -> rusqlite::Result<Domain> {
    let found: Option<String> = r.get("found")?;
    let found: Found = found.and_then(|f| serde_json::from_str(&f).ok()).unwrap_or_default();
    Ok(Domain {
        id: r.get("id")?,
        name: r.get("name")?,
        registrar: r.get("registrar")?,
        login_url: r.get("login_url")?,
        expires: r.get("expires")?,
        notes: r.get("notes")?,
        dns_host: dns_host(&found.nameservers),
        found,
    })
}

pub fn list(db: &Database) -> Result<Vec<Domain>> {
    let conn = db.conn();
    let mut st = conn.prepare("SELECT * FROM domains ORDER BY name")?;
    let rows = st.query_map([], row)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn get(db: &Database, id: &str) -> Result<Domain> {
    db.conn()
        .query_row("SELECT * FROM domains WHERE id = ?1", [id], row)
        .optional()?
        .ok_or_else(|| Error::NotFound(format!("domain {id}")))
}

/// `input` must come from [`validate`].
pub fn insert(db: &Database, input: &DomainInput) -> Result<Domain> {
    if list(db)?.iter().any(|d| d.name == input.name) {
        return Err(Error::InvalidInput(format!("{} is already in the list", input.name)));
    }
    let id = uuid::Uuid::new_v4().to_string();
    db.conn().execute(
        "INSERT INTO domains (id, name, registrar, login_url, expires, notes, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        rusqlite::params![
            id,
            input.name,
            input.registrar,
            input.login_url,
            input.expires,
            input.notes,
            chrono::Utc::now().to_rfc3339()
        ],
    )?;
    get(db, &id)
}

/// Everything but the name.
pub fn update(db: &Database, id: &str, input: &DomainInput) -> Result<Domain> {
    db.conn().execute(
        "UPDATE domains SET registrar = ?2, login_url = ?3, expires = ?4, notes = ?5 WHERE id = ?1",
        rusqlite::params![id, input.registrar, input.login_url, input.expires, input.notes],
    )?;
    get(db, id)
}

pub fn set_found(db: &Database, id: &str, found: &Found) -> Result<Domain> {
    db.conn().execute(
        "UPDATE domains SET found = ?2 WHERE id = ?1",
        rusqlite::params![id, serde_json::to_string(found).map_err(|e| Error::Other(e.to_string()))?],
    )?;
    get(db, id)
}

pub fn delete(db: &Database, id: &str) -> Result<()> {
    db.conn().execute("DELETE FROM domains WHERE id = ?1", [id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_tidied_and_junk_refused() {
        assert_eq!(clean_name("  https://www.Example.UZ/page?x=1 ").unwrap(), "example.uz");
        assert_eq!(clean_name("shop.example.co.uk.").unwrap(), "shop.example.co.uk");
        for bad in ["", "localhost", "-a.com", "a..com", "exa mple.com", "203.0.113.10", "пример.uz"] {
            assert!(clean_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn typed_details_are_checked() {
        let mut i = DomainInput {
            name: "example.com".into(),
            login_url: Some("example.com/login".into()),
            expires: Some("2027-05-01".into()),
            registrar: Some("  ".into()),
            notes: None,
        };
        let v = validate(&i).unwrap();
        assert_eq!((v.login_url.as_deref(), v.registrar), (Some("https://example.com/login"), None));
        for bad in ["file:///etc/passwd", "javascript://x/%0aalert(1)", "https://user:pw@example.com"] {
            i.login_url = Some(bad.into());
            assert!(validate(&i).is_err(), "{bad}");
        }
        i.login_url = None;
        i.expires = Some("01.05.2027".into());
        assert!(validate(&i).is_err());
    }

    #[test]
    fn rdap_answers_are_read() {
        let body = br#"{"objectClassName":"domain","ldhName":"example.uz","events":[
            {"eventAction":"registration","eventDate":"2010-11-09T00:09:50Z"},
            {"eventAction":"expiration","eventDate":"2027-11-09T14:16:18Z"}],
          "entities":[{"roles":["registrant"],"vcardArray":["vcard",[["fn",{},"text","Someone"]]]},
            {"roles":["registrar"],"vcardArray":["vcard",[["fn",{},"text","A Person"],["org",{},"text","Some Registrar"]]]}],
          "nameservers":[{"ldhName":"NS2.example.net."},{"ldhName":"not.defined"},{"ldhName":"ns1.example.net"}]}"#;
        let f = parse_rdap(body).unwrap();
        assert_eq!(f.registrar.as_deref(), Some("Some Registrar"));
        assert_eq!(f.expires.as_deref(), Some("2027-11-09"));
        assert_eq!(f.nameservers, ["ns1.example.net", "ns2.example.net"]);
        let reserved = br#"{"ldhName":"r.uz","events":[{"eventAction":"expiration","eventDate":"2100-01-01T00:00:00Z"}]}"#;
        assert_eq!(parse_rdap(reserved).unwrap().expires, None);
        assert!(parse_rdap(b"<html>").is_none());
        assert!(parse_rdap(b"{}").is_none());
    }

    #[test]
    fn the_right_registry_is_asked_and_the_dns_host_named() {
        let boot = br#"{"services":[[["com","net"],["https://rdap.example.net/com/v1/"]],[["uz"],["http://old.example/","https://rdap.example.uz"]]]}"#;
        assert_eq!(rdap_base(boot, "example.uz").unwrap(), "https://rdap.example.uz/");
        assert_eq!(rdap_base(boot, "a.example.com").unwrap(), "https://rdap.example.net/com/v1/");
        assert_eq!(rdap_base(boot, "example.zz"), None);
        assert_eq!(builtin_rdap("shop.Example.COM").unwrap(), "https://rdap.verisign.com/com/v1/");
        assert_eq!(builtin_rdap("example.uz").unwrap(), "https://rdap.cctld.uz/");
        assert_eq!(builtin_rdap("example.zz"), None);
        let host = |n: &str| dns_host(&[n.to_string()]).unwrap();
        assert_eq!(host("hera.ns.cloudflare.com"), "Cloudflare");
        assert_eq!(host("dns1.registrar-servers.com"), "Namecheap");
        assert_eq!(host("ns-1.awsdns-04.co.uk"), "Amazon Route 53");
        assert_eq!(host("ns1.hosting.example.uz"), "example.uz");
        assert_eq!(dns_host(&[]), None);
    }

    #[test]
    fn domains_are_saved_once() {
        let db = Database::in_memory().unwrap();
        let input = validate(&DomainInput {
            name: "example.com".into(),
            ..Default::default()
        })
        .unwrap();
        let d = insert(&db, &input).unwrap();
        assert!(insert(&db, &input).is_err());
        let found = Found {
            nameservers: vec!["hera.ns.cloudflare.com".into()],
            checked_at: "2026-12-14T00:00:00Z".into(),
            ..Default::default()
        };
        assert_eq!(set_found(&db, &d.id, &found).unwrap().dns_host.as_deref(), Some("Cloudflare"));
        delete(&db, &d.id).unwrap();
        assert!(list(&db).unwrap().is_empty());
    }
}
