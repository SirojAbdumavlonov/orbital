//! Namecheap's API (XML over form posts). It has no call that changes one
//! record: `setHosts` replaces the whole list, so every change reads the list,
//! applies one edit ([`apply`]) and writes it all back, and refuses when the
//! list holds something it couldn't write back unchanged.

use crate::dns::{http_client, net_error, DnsRecord, DnsZone, RecordInput};
use crate::error::{Error, Result};
use crate::secrets::Secret;

pub const NAMECHEAP_API: &str = "https://api.namecheap.com/xml.response";
/// Answers with the caller's public address; Namecheap only takes calls from listed ones.
pub const TRACE_URL: &str = "https://1.1.1.1/cdn-cgi/trace";

/// Types whose `setHosts` form is exactly what `getHosts` gave.
const KEPT: &[&str] = &["A", "AAAA", "CNAME", "MX", "TXT", "NS", "URL", "URL301", "FRAME", "ALIAS", "MXE"];
/// Namecheap's "Automatic".
const AUTO_TTL: u32 = 1799;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    pub id: String,
    /// `@` or the part before the domain.
    pub name: String,
    pub rtype: String,
    pub address: String,
    pub mx_pref: u16,
    pub ttl: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hosts {
    pub email_type: String,
    pub hosts: Vec<Host>,
}

pub enum Change<'a> {
    Add(&'a RecordInput),
    Replace(&'a str, &'a RecordInput),
    Remove(&'a str),
}

/// `example.co.uk` → (`example`, `co.uk`).
fn split(domain: &str) -> Result<(&str, &str)> {
    domain
        .split_once('.')
        .filter(|(a, b)| !a.is_empty() && !b.is_empty())
        .ok_or_else(|| Error::InvalidInput(format!("{domain:?} isn't a domain")))
}

fn host_of(r: &RecordInput, zone: &str, id: &str) -> Host {
    let name = r.name.strip_suffix(zone).map(|p| p.trim_end_matches('.')).filter(|p| !p.is_empty());
    Host {
        id: id.to_string(),
        name: name.unwrap_or("@").to_string(),
        rtype: r.rtype.as_str().to_string(),
        address: r.content.clone(),
        mx_pref: r.priority.unwrap_or(10),
        ttl: if r.ttl == 1 { AUTO_TTL } else { r.ttl.clamp(60, 60000) },
    }
}

/// The list as it should be after one change.
pub fn apply(mut list: Hosts, zone: &str, change: &Change) -> Result<Hosts> {
    if let Some(h) = list.hosts.iter().find(|h| !KEPT.contains(&h.rtype.as_str())) {
        return Err(Error::InvalidInput(format!(
            "this domain has a {} record, which Orbital can't write back safely. Change its records at Namecheap.",
            h.rtype
        )));
    }
    let gone = || Error::NotFound("that record changed meanwhile; reload the list".into());
    let find = |list: &Hosts, id: &str| list.hosts.iter().position(|h| h.id == id).ok_or_else(gone);
    let wants_mx = |r: &RecordInput, list: &Hosts| -> Result<()> {
        if r.rtype.as_str() == "MX" && !matches!(list.email_type.as_str(), "" | "MX" | "MXE" | "NONE") {
            return Err(Error::InvalidInput(
                "Namecheap's e-mail service is on for this domain. Switch Mail Settings to Custom MX at Namecheap first.".into(),
            ));
        }
        Ok(())
    };
    match change {
        Change::Add(r) => {
            wants_mx(r, &list)?;
            list.hosts.push(host_of(r, zone, ""));
        }
        Change::Replace(id, r) => {
            wants_mx(r, &list)?;
            let i = find(&list, id)?;
            list.hosts[i] = host_of(r, zone, id);
        }
        Change::Remove(id) => {
            let i = find(&list, id)?;
            list.hosts.remove(i);
        }
    }
    if matches!(change, Change::Add(r) | Change::Replace(_, r) if r.rtype.as_str() == "MX") {
        list.email_type = "MX".into();
    }
    if list.hosts.is_empty() {
        return Err(Error::InvalidInput(
            "Namecheap can't save an empty list. Delete the last record at Namecheap.".into(),
        ));
    }
    if list.hosts.len() > 150 {
        return Err(Error::InvalidInput("too many records for Namecheap".into()));
    }
    Ok(list)
}

fn record_of(h: &Host, zone: &str) -> DnsRecord {
    DnsRecord {
        id: h.id.clone(),
        name: if h.name == "@" {
            zone.to_string()
        } else {
            format!("{}.{zone}", h.name)
        },
        rtype: h.rtype.clone(),
        content: h.address.clone(),
        ttl: if h.ttl == AUTO_TTL { 1 } else { h.ttl },
        proxied: false,
        proxiable: false,
        priority: (h.rtype == "MX").then_some(h.mx_pref),
        comment: None,
    }
}

type Node<'a, 'b> = roxmltree::Node<'a, 'b>;
fn all<'a, 'b>(doc: &'a roxmltree::Document<'b>, tag: &'static str) -> impl Iterator<Item = Node<'a, 'b>> {
    doc.descendants().filter(move |n| n.tag_name().name().eq_ignore_ascii_case(tag))
}

/// The document of a successful reply; Namecheap's own words otherwise.
fn reply<'a>(body: &'a str, ip: &str) -> Result<roxmltree::Document<'a>> {
    let doc = roxmltree::Document::parse(body).map_err(|_| Error::Other("Namecheap didn't send its usual reply".into()))?;
    if doc.root_element().attribute("Status") == Some("OK") {
        return Ok(doc);
    }
    let (number, message) = all(&doc, "Error")
        .next()
        .map(|e| {
            (
                e.attribute("Number").unwrap_or_default().to_string(),
                e.text().unwrap_or_default().trim().to_string(),
            )
        })
        .unwrap_or_default();
    Err(match number.as_str() {
        "1011150" => Error::PermissionDenied(format!(
            "Namecheap doesn't accept calls from {ip}. Add that address at Namecheap: Profile → Tools → API Access → Whitelisted IPs."
        )),
        "1011102" | "1010101" | "1030408" => Error::PermissionDenied(format!("Namecheap refused the key: {message}")),
        _ => Error::Other(format!("Namecheap: {message} ({number})")),
    })
}

/// `MM/DD/YYYY` → `YYYY-MM-DD`.
fn date(s: &str) -> Option<String> {
    chrono::NaiveDate::parse_from_str(s, "%m/%d/%Y").ok().map(|d| d.to_string())
}

pub fn parse_domains(body: &str, ip: &str) -> Result<(Vec<DnsZone>, usize)> {
    let doc = reply(body, ip)?;
    let zones = all(&doc, "Domain")
        .filter_map(|d| {
            let name = d.attribute("Name")?.to_ascii_lowercase();
            Some(DnsZone {
                id: name.clone(),
                status: if d.attribute("IsExpired") == Some("true") {
                    "expired"
                } else {
                    "active"
                }
                .into(),
                name_servers: vec![],
                expires: d.attribute("Expires").and_then(date),
                name,
            })
        })
        .collect();
    let total = all(&doc, "TotalItems")
        .next()
        .and_then(|n| n.text()?.trim().parse().ok())
        .unwrap_or(0);
    Ok((zones, total))
}

pub fn parse_hosts(body: &str, ip: &str) -> Result<Hosts> {
    let doc = reply(body, ip)?;
    let result = all(&doc, "DomainDNSGetHostsResult")
        .next()
        .ok_or_else(|| Error::Other("Namecheap didn't send the records".into()))?;
    if result.attribute("IsUsingOurDNS") == Some("false") {
        return Err(Error::InvalidInput(
            "this domain uses other nameservers, so its records are kept there, not at Namecheap".into(),
        ));
    }
    let hosts = all(&doc, "host")
        .map(|h| {
            let get = |k: &str| h.attribute(k).unwrap_or_default().to_string();
            Host {
                id: get("HostId"),
                name: get("Name"),
                rtype: get("Type"),
                address: get("Address"),
                mx_pref: get("MXPref").parse().unwrap_or(10),
                ttl: get("TTL").parse().unwrap_or(AUTO_TTL),
            }
        })
        .collect();
    Ok(Hosts {
        email_type: result.attribute("EmailType").unwrap_or_default().to_string(),
        hosts,
    })
}

pub struct Namecheap {
    http: reqwest::Client,
    base: String,
    user: String,
    key: Secret,
    pub ip: String,
}

impl Namecheap {
    pub fn new(base: &str, user: &str, key: Secret, ip: String) -> Result<Self> {
        Ok(Self {
            http: http_client()?,
            base: base.to_string(),
            user: user.to_string(),
            key,
            ip,
        })
    }

    /// The key goes in the body, never in the address.
    async fn call(&self, command: &str, extra: &[(String, String)]) -> Result<String> {
        let mut form: Vec<(&str, &str)> = vec![
            ("ApiUser", &self.user),
            ("UserName", &self.user),
            ("ApiKey", self.key.as_str()),
            ("ClientIp", &self.ip),
            ("Command", command),
        ];
        form.extend(extra.iter().map(|(k, v)| (k.as_str(), v.as_str())));
        let resp = self
            .http
            .post(&self.base)
            .form(&form)
            .send()
            .await
            .map_err(|e| Error::Other(format!("couldn't reach Namecheap: {}", net_error(&e))))?;
        if !resp.status().is_success() {
            return Err(Error::Other(format!("Namecheap answered HTTP {}", resp.status())));
        }
        resp.text().await.map_err(|e| Error::Other(e.to_string()))
    }

    fn zone_params(zone: &str) -> Result<Vec<(String, String)>> {
        let (sld, tld) = split(zone)?;
        Ok(vec![("SLD".into(), sld.into()), ("TLD".into(), tld.into())])
    }

    pub async fn zones(&self) -> Result<Vec<DnsZone>> {
        let mut out = Vec::new();
        for page in 1..=50 {
            let body = self
                .call(
                    "namecheap.domains.getList",
                    &[("PageSize".into(), "100".into()), ("Page".into(), page.to_string())],
                )
                .await?;
            let (zones, total) = parse_domains(&body, &self.ip)?;
            let empty = zones.is_empty();
            out.extend(zones);
            if empty || out.len() >= total {
                break;
            }
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    async fn hosts(&self, zone: &str) -> Result<Hosts> {
        let body = self.call("namecheap.domains.dns.getHosts", &Self::zone_params(zone)?).await?;
        parse_hosts(&body, &self.ip)
    }

    pub async fn records(&self, zone: &str) -> Result<Vec<DnsRecord>> {
        Ok(self.hosts(zone).await?.hosts.iter().map(|h| record_of(h, zone)).collect())
    }

    /// Read, change one record, write the whole list. Returns the records as they are now.
    pub async fn change(&self, zone: &str, change: Change<'_>) -> Result<Vec<DnsRecord>> {
        let next = apply(self.hosts(zone).await?, zone, &change)?;
        let mut params = Self::zone_params(zone)?;
        if !next.email_type.is_empty() {
            params.push(("EmailType".into(), next.email_type.clone()));
        }
        for (i, h) in next.hosts.iter().enumerate() {
            let n = i + 1;
            params.push((format!("HostName{n}"), h.name.clone()));
            params.push((format!("RecordType{n}"), h.rtype.clone()));
            params.push((format!("Address{n}"), h.address.clone()));
            params.push((format!("MXPref{n}"), h.mx_pref.to_string()));
            params.push((format!("TTL{n}"), h.ttl.to_string()));
        }
        let body = self.call("namecheap.domains.dns.setHosts", &params).await?;
        let doc = reply(&body, &self.ip)?;
        if !all(&doc, "DomainDNSSetHostsResult").any(|r| r.attribute("IsSuccess") == Some("true")) {
            return Err(Error::Other("Namecheap didn't save the records".into()));
        }
        self.records(zone).await
    }

    /// (Namecheap's own nameservers?, the nameservers).
    pub async fn nameservers(&self, zone: &str) -> Result<(bool, Vec<String>)> {
        let body = self.call("namecheap.domains.dns.getList", &Self::zone_params(zone)?).await?;
        let doc = reply(&body, &self.ip)?;
        let ours = all(&doc, "DomainDNSGetListResult").any(|r| r.attribute("IsUsingOurDNS") == Some("true"));
        let list = all(&doc, "Nameserver")
            .filter_map(|n| n.text().map(|t| t.trim().to_ascii_lowercase()))
            .collect();
        Ok((ours, list))
    }

    /// An empty list means Namecheap's own.
    pub async fn set_nameservers(&self, zone: &str, list: &[String]) -> Result<()> {
        let mut params = Self::zone_params(zone)?;
        let command = if list.is_empty() {
            "namecheap.domains.dns.setDefault"
        } else {
            params.push(("Nameservers".into(), list.join(",")));
            "namecheap.domains.dns.setCustom"
        };
        let body = self.call(command, &params).await?;
        let doc = reply(&body, &self.ip)?;
        let done = doc
            .descendants()
            .any(|n| n.attribute("Updated") == Some("true") || n.attribute("Update") == Some("true"));
        if done {
            Ok(())
        } else {
            Err(Error::Other("Namecheap didn't change the nameservers".into()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dns::RecordType;

    fn host(id: &str, name: &str, rtype: &str, address: &str) -> Host {
        Host {
            id: id.into(),
            name: name.into(),
            rtype: rtype.into(),
            address: address.into(),
            mx_pref: 10,
            ttl: AUTO_TTL,
        }
    }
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
    fn one_change_keeps_every_other_record() {
        let list = Hosts {
            email_type: "FWD".into(),
            hosts: vec![host("1", "@", "A", "203.0.113.1"), host("2", "www", "CNAME", "example.com.")],
        };
        let add = input(RecordType::A, "api.example.com", "203.0.113.2");
        let next = apply(list.clone(), "example.com", &Change::Add(&add)).unwrap();
        assert_eq!(next.hosts.len(), 3);
        assert_eq!(next.hosts[..2], list.hosts[..]);
        assert_eq!((next.hosts[2].name.as_str(), next.email_type.as_str()), ("api", "FWD"));
        let apex = input(RecordType::A, "example.com", "203.0.113.9");
        let next = apply(list.clone(), "example.com", &Change::Replace("1", &apex)).unwrap();
        assert_eq!((next.hosts[0].name.as_str(), next.hosts[0].address.as_str()), ("@", "203.0.113.9"));
        assert_eq!(apply(list.clone(), "example.com", &Change::Remove("2")).unwrap().hosts.len(), 1);
        assert!(apply(list.clone(), "example.com", &Change::Remove("9")).is_err());
        // E-mail forwarding would be silently switched off by an MX record.
        let mx = input(RecordType::MX, "example.com", "mail.example.net");
        assert!(apply(list.clone(), "example.com", &Change::Add(&mx)).is_err());
    }

    #[test]
    fn a_list_that_cant_be_written_back_is_left_alone() {
        let list = Hosts {
            email_type: "MX".into(),
            hosts: vec![host("1", "@", "A", "203.0.113.1"), host("2", "@", "CAA", "0 issue \"ca\"")],
        };
        assert!(apply(list, "example.com", &Change::Remove("1")).is_err());
        let one = Hosts {
            email_type: String::new(),
            hosts: vec![host("1", "@", "A", "203.0.113.1")],
        };
        assert!(apply(one, "example.com", &Change::Remove("1")).is_err());
    }

    #[test]
    fn replies_are_read_and_errors_explained() {
        let body = r#"<?xml version="1.0"?><ApiResponse Status="OK" xmlns="http://api.namecheap.com/xml.response"><CommandResponse>
          <DomainGetListResult><Domain Name="Example.com" Expires="05/01/2027" IsExpired="false"/></DomainGetListResult>
          <Paging><TotalItems>1</TotalItems></Paging></CommandResponse></ApiResponse>"#;
        let (zones, total) = parse_domains(body, "203.0.113.5").unwrap();
        assert_eq!(
            (zones[0].name.as_str(), zones[0].expires.as_deref(), total),
            ("example.com", Some("2027-05-01"), 1)
        );
        let ip = r#"<ApiResponse Status="ERROR"><Errors><Error Number="1011150">Invalid request IP</Error></Errors></ApiResponse>"#;
        let e = parse_domains(ip, "203.0.113.5").unwrap_err();
        assert!(matches!(&e, Error::PermissionDenied(m) if m.contains("203.0.113.5")), "{e}");
        let elsewhere = r#"<ApiResponse Status="OK"><DomainDNSGetHostsResult IsUsingOurDNS="false"/></ApiResponse>"#;
        assert!(parse_hosts(elsewhere, "").is_err());
        assert!(parse_hosts("<html", "").is_err());
    }

    #[test]
    fn names_split_at_the_first_dot() {
        assert_eq!(split("example.co.uk").unwrap(), ("example", "co.uk"));
        assert!(split("example").is_err());
    }
}
