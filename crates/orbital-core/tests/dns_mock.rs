//! DNS checks end to end, against a local DNS-over-HTTPS resolver that answers
//! from a list of records, and the clean-up of provider accounts from older
//! versions. No network needed.

use orbital_core::audit::{AuditFilter, Outcome};
use orbital_core::cloudflare::RecordInput;
use orbital_core::db::Database;
use orbital_core::dns::RecordType;
use orbital_core::domains::DomainInput;
use orbital_core::engine::Engine;
use orbital_core::secrets::{MemoryStore, SecretStore};
use orbital_core::Error;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

type Records = Arc<Mutex<Vec<Value>>>;

/// (method, path with query, headers, body) → (status, JSON body)
type Handler = Arc<dyn Fn(&str, &str, &str, &str) -> (u16, Value) + Send + Sync>;

async fn serve(handler: Handler) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else { return };
            let handler = handler.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let head_end = loop {
                    let n = sock.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break i;
                    }
                };
                let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
                let len = head
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                    })
                    .unwrap_or(0);
                while buf.len() < head_end + 4 + len {
                    let n = sock.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                }
                let body = String::from_utf8_lossy(&buf[head_end + 4..]).to_string();
                let mut first = head.lines().next().unwrap_or_default().split_whitespace();
                let (method, path) = (
                    first.next().unwrap_or_default().to_string(),
                    first.next().unwrap_or_default().to_string(),
                );
                let (code, reply) = handler(&method, &path, &head, &body);
                let text = reply.to_string();
                let resp = format!(
                    "HTTP/1.1 {code} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
                    text.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    format!("http://{addr}")
}

fn ok(result: Value) -> (u16, Value) {
    (
        200,
        json!({ "success": true, "errors": [], "result": result, "result_info": { "page": 1, "total_pages": 1 } }),
    )
}

fn cloudflare(records: Records) -> Handler {
    Arc::new(move |method, path, head, body| {
        if !head.to_ascii_lowercase().contains("authorization: bearer good-token") {
            return (
                403,
                json!({ "success": false, "errors": [{ "code": 9109, "message": "Invalid access token" }] }),
            );
        }
        let path = path.split('?').next().unwrap_or_default();
        let mut recs = records.lock().unwrap();
        match (method, path) {
            ("GET", "/zones") => {
                ok(json!([{ "id": "zone1", "name": "example.com", "status": "active", "name_servers": ["ada.ns.cloudflare.com"] }]))
            }
            ("GET", "/zones/zone1/dns_records") => ok(Value::Array(recs.clone())),
            ("POST", "/zones/zone1/dns_records") => {
                let mut r: Value = serde_json::from_str(body).unwrap();
                r["id"] = json!(format!("rec{}", recs.len() + 1));
                r["proxiable"] = json!(true);
                recs.push(r.clone());
                ok(r)
            }
            (m, p) if p.starts_with("/zones/zone1/dns_records/") => {
                let id = p.rsplit('/').next().unwrap();
                let Some(i) = recs.iter().position(|r| r["id"] == id) else {
                    return (
                        404,
                        json!({ "success": false, "errors": [{ "code": 81044, "message": "Record does not exist." }] }),
                    );
                };
                if m == "DELETE" {
                    recs.remove(i);
                    return ok(json!({ "id": id }));
                }
                assert_eq!(m, "PATCH", "a PUT would drop what isn't sent, such as a comment");
                let sent: Value = serde_json::from_str(body).unwrap();
                for (k, v) in sent.as_object().unwrap() {
                    recs[i][k] = v.clone();
                }
                ok(recs[i].clone())
            }
            _ => (
                404,
                json!({ "success": false, "errors": [{ "code": 7003, "message": "No route" }] }),
            ),
        }
    })
}

fn resolver(records: Records) -> Handler {
    Arc::new(move |_, path, _, _| {
        let q = path.split_once('?').map(|x| x.1).unwrap_or_default();
        let get = |k: &str| {
            q.split('&')
                .find_map(|kv| kv.strip_prefix(&format!("{k}=")))
                .unwrap_or_default()
                .to_string()
        };
        let (name, t) = (get("name"), get("type"));
        let code = match t.as_str() {
            "A" => 1,
            "AAAA" => 28,
            "TXT" => 16,
            _ => 5,
        };
        let recs = records.lock().unwrap();
        let answers: Vec<Value> = recs
            .iter()
            .filter(|r| r["name"] == name.as_str() && r["type"] == t.as_str())
            .map(|r| {
                let data = if t == "TXT" {
                    format!("\"{}\"", r["content"].as_str().unwrap())
                } else {
                    r["content"].as_str().unwrap().to_string()
                };
                json!({ "name": format!("{name}."), "type": code, "TTL": 300, "data": data })
            })
            .collect();
        let exists = recs.iter().any(|r| r["name"] == name.as_str());
        (200, json!({ "Status": if exists { 0 } else { 3 }, "Answer": answers }))
    })
}

#[tokio::test]
async fn names_are_checked_against_the_resolvers() {
    let records: Records = Arc::new(Mutex::new(vec![
        json!({ "name": "www.example.com", "type": "A", "content": "203.0.113.10" }),
        json!({ "name": "example.com", "type": "TXT", "content": "v=spf1 -all" }),
    ]));
    let doh = serve(resolver(records.clone())).await;
    let engine = Engine::new(Arc::new(Database::in_memory().unwrap()), Arc::new(MemoryStore::default()));
    engine.set_dns_resolvers(vec![
        ("Mock A".into(), format!("{doh}/dns-query")),
        ("Mock B".into(), format!("{doh}/resolve")),
    ]);

    let check = engine
        .dns_check("www.example.com", RecordType::A, &["203.0.113.10".into()])
        .await
        .unwrap();
    assert!(check.verified, "{check:?}");
    assert_eq!(check.answers.len(), 2);
    assert!(
        engine
            .dns_check("example.com", RecordType::TXT, &["v=spf1 -all".into()])
            .await
            .unwrap()
            .verified
    );

    // The wrong address, and a name that doesn't exist.
    assert!(
        !engine
            .dns_check("www.example.com", RecordType::A, &["203.0.113.20".into()])
            .await
            .unwrap()
            .verified
    );
    let missing = engine.dns_check("nope.example.com", RecordType::A, &[]).await.unwrap();
    assert!(!missing.verified);
    assert_eq!(missing.answers[0].status, "NXDOMAIN");

    // A record added at the provider shows up on the next check.
    records
        .lock()
        .unwrap()
        .push(json!({ "name": "nope.example.com", "type": "A", "content": "203.0.113.30" }));
    assert!(engine.dns_check("nope.example.com", RecordType::A, &[]).await.unwrap().verified);
}

fn record(t: RecordType, name: &str, content: &str) -> RecordInput {
    RecordInput {
        rtype: t,
        name: name.into(),
        content: content.into(),
        ttl: 1,
        proxied: false,
        priority: None,
    }
}

#[tokio::test]
async fn accounts_records_and_checks() {
    let records: Records = Arc::default();
    let cf = serve(cloudflare(records.clone())).await;
    let doh = serve(resolver(records.clone())).await;
    let store = Arc::new(MemoryStore::default());
    let engine = Engine::new(Arc::new(Database::in_memory().unwrap()), store.clone());
    engine.set_cloudflare_api(&cf);
    engine.set_dns_resolvers(vec![
        ("Mock A".into(), format!("{doh}/dns-query")),
        ("Mock B".into(), format!("{doh}/resolve")),
    ]);

    // A token that doesn't work is refused and nothing is saved.
    let bad = engine.add_cloudflare_account("Personal", "wrong").await;
    assert!(matches!(bad, Err(Error::PermissionDenied(_))), "{bad:?}");
    assert!(engine.cloudflare_accounts().unwrap().is_empty());

    let acc = engine.add_cloudflare_account("Personal", " good-token ").await.unwrap();
    assert_eq!(
        store.get(&format!("cloudflare:{}:token", acc.id)).unwrap().unwrap().as_str(),
        "good-token"
    );
    let zones = engine.cloudflare_zones(&acc.id).await.unwrap();
    assert_eq!((zones[0].id.as_str(), zones[0].name.as_str()), ("zone1", "example.com"));

    // Nothing there yet.
    let before = engine
        .dns_check("www.example.com", RecordType::A, &["203.0.113.10".into()])
        .await
        .unwrap();
    assert!(!before.verified);
    assert_eq!(before.answers[0].status, "NXDOMAIN");

    // Bad input never reaches the provider.
    assert!(matches!(
        engine
            .create_dns_record(&acc.id, "zone1", "example.com", &record(RecordType::A, "www", "not-an-ip"))
            .await,
        Err(Error::InvalidInput(_))
    ));
    let created = engine
        .create_dns_record(&acc.id, "zone1", "example.com", &record(RecordType::A, "www", "203.0.113.10"))
        .await
        .unwrap();
    assert_eq!(created.name, "www.example.com");
    let check = engine
        .dns_check("www.example.com", RecordType::A, &["203.0.113.10".into()])
        .await
        .unwrap();
    assert!(check.verified, "{check:?}");
    assert_eq!(check.answers.len(), 2);

    let txt = engine
        .create_dns_record(&acc.id, "zone1", "example.com", &record(RecordType::TXT, "@", "v=spf1 -all"))
        .await
        .unwrap();
    assert!(
        engine
            .dns_check("example.com", RecordType::TXT, &["v=spf1 -all".into()])
            .await
            .unwrap()
            .verified
    );

    records.lock().unwrap()[0]["comment"] = json!("the shop");
    // Change the address (the comment set at Cloudflare stays): the old one no longer verifies, the new one does.
    engine
        .update_dns_record(
            &acc.id,
            "zone1",
            "example.com",
            &created.id,
            &record(RecordType::A, "www.example.com", "203.0.113.20"),
        )
        .await
        .unwrap();
    assert!(
        !engine
            .dns_check("www.example.com", RecordType::A, &["203.0.113.10".into()])
            .await
            .unwrap()
            .verified
    );
    assert!(
        engine
            .dns_check("www.example.com", RecordType::A, &["203.0.113.20".into()])
            .await
            .unwrap()
            .verified
    );
    let listed = engine.cloudflare_records(&acc.id, "zone1").await.unwrap();
    assert_eq!(listed.len(), 2);
    assert!(listed
        .iter()
        .any(|r| r.id == created.id && r.comment.as_deref() == Some("the shop")));

    engine
        .delete_dns_record(&acc.id, "zone1", &txt.id, "TXT example.com")
        .await
        .unwrap();
    assert!(matches!(
        engine.delete_dns_record(&acc.id, "zone1", "../../zones", "x").await,
        Err(Error::InvalidInput(_))
    ));

    let audit = engine.audit_query(&AuditFilter::default()).unwrap();
    for action in ["dns.account_add", "dns.record_create", "dns.record_update", "dns.record_delete"] {
        assert!(
            audit.iter().any(|e| e.action == action && e.outcome == Outcome::Success),
            "{action} not audited"
        );
    }
    assert!(audit.iter().any(|e| e.action == "dns.account_add" && e.outcome == Outcome::Denied));
    // The token never reaches the activity log.
    assert!(!serde_json::to_string(&audit).unwrap().contains("good-token"));

    // Starting Orbital clears only the accounts of versions before 3.5.0.
    engine.forget_dns_accounts().unwrap();
    assert_eq!(engine.cloudflare_accounts().unwrap().len(), 1);
    assert!(store.get(&format!("cloudflare:{}:token", acc.id)).unwrap().is_some());

    // With the Touch ID gate on, a fresh start can't read the token without the user.
    store.set("app:presence-gate", "1").unwrap();
    let locked = Engine::new(engine.db.clone(), store.clone());
    locked.set_cloudflare_api(&cf);
    let refused = locked.cloudflare_zones(&acc.id).await;
    assert!(refused.is_err() && !matches!(refused, Err(Error::NotFound(_))), "{refused:?}");

    engine.remove_cloudflare_account(&acc.id).await.unwrap();
    assert!(store.get(&format!("cloudflare:{}:token", acc.id)).unwrap().is_none());
    assert!(engine.cloudflare_accounts().unwrap().is_empty());
}

#[tokio::test]
async fn provider_accounts_of_older_versions_are_forgotten() {
    let store = Arc::new(MemoryStore::default());
    let engine = Engine::new(Arc::new(Database::in_memory().unwrap()), store.clone());
    engine.forget_dns_accounts().unwrap(); // nothing to do
    engine
        .db
        .conn()
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS dns_accounts (id TEXT, name TEXT, kind TEXT, created_at TEXT);
             INSERT INTO dns_accounts VALUES ('a1', 'Personal', 'cloudflare', 'x');",
        )
        .unwrap();
    store.set("dns:a1:token", "old-token").unwrap();
    store.set("profile:p1:password", "keep").unwrap();
    engine.forget_dns_accounts().unwrap();
    assert!(store.get("dns:a1:token").unwrap().is_none());
    assert!(store.get("profile:p1:password").unwrap().is_some());
    let left: i64 = engine
        .db
        .conn()
        .query_row("SELECT COUNT(*) FROM sqlite_master WHERE name = 'dns_accounts'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(left, 0);
    engine.forget_dns_accounts().unwrap();
}

#[tokio::test]
async fn domains_look_themselves_up() {
    let base: Arc<Mutex<String>> = Arc::default();
    let registry = base.clone();
    let rdap = serve(Arc::new(move |_, path, _, _| match path {
        "/bootstrap" => (200, json!({ "services": [[["uz", "com"], [registry.lock().unwrap().clone()]]] })),
        "/domain/example.uz" => (
            200,
            json!({ "ldhName": "example.uz", "events": [{ "eventAction": "expiration", "eventDate": "2027-11-09T00:00:00Z" }],
                    "nameservers": [{ "ldhName": "hera.ns.cloudflare.com." }] }),
        ),
        "/domain/example.com" => (
            200,
            json!({ "ldhName": "EXAMPLE.COM", "events": [{ "eventAction": "expiration", "eventDate": "2028-08-13T04:00:00Z" }],
                    "nameservers": [{ "ldhName": "A.IANA-SERVERS.NET" }] }),
        ),
        _ => (404, json!({})),
    }))
    .await;
    *base.lock().unwrap() = rdap.clone();
    let store = Arc::new(MemoryStore::default());
    let engine = Engine::new(Arc::new(Database::in_memory().unwrap()), store.clone());
    engine.set_domain_endpoints(&format!("{rdap}/bootstrap"));

    let d = engine
        .add_domain(&DomainInput {
            name: "https://www.example.uz/".into(),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(d.name, "example.uz");
    assert_eq!(d.found.expires.as_deref(), Some("2027-11-09"));
    assert_eq!(d.dns_host.as_deref(), Some("Cloudflare"));
    let com = engine
        .add_domain(&DomainInput {
            name: "Example.com".into(),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(com.found.expires.as_deref(), Some("2028-08-13"));
    let other = engine
        .add_domain(&DomainInput {
            name: "example.zz".into(),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(other.found.error.is_some() && other.found.expires.is_none());
    engine.remove_domain(&other.id).unwrap();
    assert_eq!(engine.domains().unwrap().len(), 2);
}

/// Against the real registries. `ORBITAL_IT_DOMAIN=name cargo test … -- --ignored`
#[tokio::test]
#[ignore = "needs the internet"]
async fn a_real_registry_answers() {
    let name = std::env::var("ORBITAL_IT_DOMAIN").unwrap_or_else(|_| "example.com".into());
    let engine = Engine::new(Arc::new(Database::in_memory().unwrap()), Arc::new(MemoryStore::default()));
    let d = engine
        .add_domain(&DomainInput {
            name,
            ..Default::default()
        })
        .await
        .unwrap();
    println!("{:?} dns: {:?}", d.found, d.dns_host);
    assert!(d.found.error.is_none(), "{:?}", d.found.error);
    assert!(d.found.expires.is_some());
}
