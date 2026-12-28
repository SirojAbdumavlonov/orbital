//! What changed between two versions of a container image: which project it comes from,
//! and that project's release notes from GitHub. Only the project's public name is sent,
//! and only when the user opens the update window.

use crate::error::Error;
use crate::safeupdate::ImageFacts;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use serde_json::Value;

const MAX_NOTES: usize = 20;
const MAX_PAGES: usize = 4;
const MAX_TEXT: usize = 12_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub version: String,
    pub date: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notes {
    /// Where to read more.
    pub page: Option<String>,
    /// Newest first.
    pub notes: Vec<Note>,
    /// Lines that speak of something to do or something that no longer works.
    pub breaking: Vec<String>,
    /// The first number of the version changes.
    pub major: bool,
    /// Why there are none, in words.
    pub problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    GitHub(String, String),
    Page(String),
}

/// Images that name their packaging (the official ones) or no project at all: where the
/// program's own notes are.
const OFFICIAL: &[(&str, &str)] = &[
    ("caddy", "caddyserver/caddy"),
    ("eclipse-mosquitto", "https://mosquitto.org/ChangeLog.txt"),
    ("elasticsearch", "https://www.elastic.co/docs/release-notes/elasticsearch"),
    ("getmeili/meilisearch", "meilisearch/meilisearch"),
    ("ghcr.io/immich-app/immich-machine-learning", "immich-app/immich"),
    ("ghcr.io/immich-app/immich-server", "immich-app/immich"),
    ("ghost", "TryGhost/Ghost"),
    ("gitea/gitea", "go-gitea/gitea"),
    ("grafana/grafana", "grafana/grafana"),
    ("grafana/loki", "grafana/loki"),
    ("haproxy", "https://www.haproxy.org/"),
    ("homeassistant/home-assistant", "home-assistant/core"),
    ("httpd", "https://downloads.apache.org/httpd/CHANGES_2.4"),
    ("influxdb", "influxdata/influxdb"),
    ("jc21/nginx-proxy-manager", "NginxProxyManager/nginx-proxy-manager"),
    ("jellyfin/jellyfin", "jellyfin/jellyfin"),
    ("louislam/uptime-kuma", "louislam/uptime-kuma"),
    ("mariadb", "https://mariadb.com/kb/en/release-notes/"),
    ("memcached", "https://github.com/memcached/memcached/wiki/ReleaseNotes"),
    ("mongo", "https://www.mongodb.com/docs/manual/release-notes/"),
    ("mysql", "https://dev.mysql.com/doc/relnotes/mysql/en/"),
    ("nextcloud", "nextcloud-releases/server"),
    ("nginx", "https://nginx.org/en/CHANGES"),
    ("portainer/portainer-ce", "portainer/portainer"),
    ("postgres", "https://www.postgresql.org/docs/release/"),
    ("prom/prometheus", "prometheus/prometheus"),
    ("rabbitmq", "rabbitmq/rabbitmq-server"),
    ("redis", "redis/redis"),
    ("registry", "distribution/distribution"),
    ("traefik", "traefik/traefik"),
    ("valkey", "valkey-io/valkey"),
    ("vaultwarden/server", "dani-garcia/vaultwarden"),
    ("wordpress", "https://wordpress.org/news/category/releases/"),
];

static REPO: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"^(?:https?://|git@|git://)github\.com[/:]([A-Za-z0-9][A-Za-z0-9-]{0,38})/([A-Za-z0-9._-]{1,100}?)(?:\.git)?(?:[/#?].*)?$")
        .unwrap()
});
static NUMBER: Lazy<Regex> = Lazy::new(|| Regex::new(r"\d+(?:\.\d+)+").unwrap());
static TAG: Lazy<Regex> = Lazy::new(|| Regex::new(r"^(.*?)[-@/_ ]?v?(\d+(?:\.\d+)+)(.*)$").unwrap());
static WARN: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\bbreaking\b|action required|manual (?:step|migration|intervention|action)|before (?:you )?(?:upgrad|updat)|backwards?[- ]incompatib|not backwards?[- ]compatible|no longer support|must (?:be )?(?:migrat|upgrad|updat|chang|renam|run)|requires? (?:a )?migration").unwrap()
});

pub fn origin(image: &str, facts: &ImageFacts) -> Option<Origin> {
    let name = image.split('@').next().unwrap_or("");
    // The tag is after the last colon, unless that belongs to a registry's port.
    let name = match name.rsplit_once(':') {
        Some((n, t)) if !t.contains('/') => n,
        _ => name,
    };
    let short = name
        .trim_start_matches("docker.io/")
        .trim_start_matches("library/")
        .trim_start_matches("public.ecr.aws/docker/library/");
    if let Some((_, to)) = OFFICIAL.iter().find(|o| o.0 == short) {
        return Some(match to.split_once('/') {
            Some((o, r)) if !to.starts_with("http") => Origin::GitHub(o.into(), r.into()),
            _ => Origin::Page(to.to_string()),
        });
    }
    if let Some(c) = facts.source.as_deref().and_then(|s| REPO.captures(s.trim())) {
        return Some(Origin::GitHub(c[1].into(), c[2].into()));
    }
    // GitHub's own registry names images after their owner, and nearly always their repository.
    let mut p = short.strip_prefix("ghcr.io/")?.split('/');
    let c = format!("https://github.com/{}/{}", p.next()?, p.next()?);
    REPO.captures(&c).map(|c| Origin::GitHub(c[1].into(), c[2].into()))
}

/// The page to open when there are no notes to show.
pub fn page(image: &str, origin: Option<&Origin>) -> Option<String> {
    match origin {
        Some(Origin::GitHub(o, r)) => Some(format!("https://github.com/{o}/{r}/releases")),
        Some(Origin::Page(p)) => Some(p.clone()),
        None => {
            let name = image.split(['@', ':']).next()?;
            let first = name.split('/').next()?;
            let plain = name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_./".contains(&b));
            // Only Docker Hub's images have no address in front.
            (plain && !first.contains('.') && name.matches('/').count() == 1).then(|| format!("https://hub.docker.com/r/{name}"))
        }
    }
}

fn numbers(v: &str) -> Option<Vec<u64>> {
    NUMBER
        .find(v)
        .and_then(|m| m.as_str().split('.').map(|n| n.parse().ok()).collect::<Option<Vec<u64>>>())
}

fn same(a: &[u64], b: &[u64]) -> std::cmp::Ordering {
    let n = a.len().max(b.len());
    let at = |v: &[u64], i: usize| v.get(i).copied().unwrap_or(0);
    (0..n)
        .map(|i| at(a, i).cmp(&at(b, i)))
        .find(|o| o.is_ne())
        .unwrap_or(std::cmp::Ordering::Equal)
}

fn cut(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

/// GitHub's list of releases, kept to the ones after `from` up to `to`.
pub fn between(all: &[Value], repo: &str, from: &ImageFacts, to: &ImageFacts) -> Notes {
    let (a, b) = (from.version.as_deref().and_then(numbers), to.version.as_deref().and_then(numbers));
    let mut out = Notes::default();
    if let (Some(a), Some(b)) = (&a, &b) {
        out.major = a.first() != b.first();
    }
    let day = |f: &ImageFacts| f.created.as_deref().and_then(|c| c.get(..10)).map(String::from);
    let days = day(from).zip(day(to));
    let mut picked: Vec<(Option<Vec<u64>>, Note)> = Vec::new();
    for r in all {
        if r["draft"].as_bool() == Some(true) || r["prerelease"].as_bool() == Some(true) {
            continue;
        }
        let tag = r["tag_name"].as_str().unwrap_or("");
        let date = r["published_at"].as_str().and_then(|d| d.get(..10)).map(String::from);
        let part = TAG.captures(tag);
        // One repository can release several programs: "chart-1.2.3" isn't this one.
        let prefix = part
            .as_ref()
            .map(|c| c[1].trim_end_matches(['-', '@', '/', '_', ' ']).to_lowercase());
        let ours = prefix
            .as_deref()
            .is_none_or(|p| matches!(p, "" | "v" | "release" | "version" | "stable") || p == repo.to_lowercase());
        let v = part.as_ref().and_then(|c| numbers(&c[2]));
        let wanted = match (&a, &b, &v) {
            (Some(a), Some(b), Some(v)) => same(v, a).is_gt() && same(v, b).is_le(),
            (Some(_), Some(_), None) => false,
            // Without versions, by when the two images were built.
            _ => matches!((&days, &date), (Some((a, b)), Some(d)) if d > a && d <= b),
        };
        if !ours || !wanted {
            continue;
        }
        let text = r["body"].as_str().unwrap_or("").replace('\r', "");
        picked.push((
            v,
            Note {
                version: cut(tag, 80),
                date,
                text: cut(text.trim(), MAX_TEXT),
            },
        ));
    }
    picked.sort_by(|x, y| match (&x.0, &y.0) {
        (Some(p), Some(q)) => same(q, p),
        _ => y.1.date.cmp(&x.1.date),
    });
    for (_, n) in &picked {
        for l in n.text.lines().filter(|l| WARN.is_match(l)) {
            let l = l.replace("**", "");
            let l = l.trim_matches(|c: char| c.is_whitespace() || "#*->_".contains(c));
            let l = format!("{}: {}", n.version, cut(l, 280));
            if out.breaking.len() < 12 && !out.breaking.contains(&l) {
                out.breaking.push(l);
            }
        }
    }
    out.notes = picked.into_iter().map(|p| p.1).take(MAX_NOTES).collect();
    out
}

/// The newest release comes first, so a page whose last one is newer than the old image
/// leaves releases between the two unread.
fn goes_back_further(page: &[Value], from: &ImageFacts) -> bool {
    let last = page.last().and_then(|r| r["published_at"].as_str()).and_then(|d| d.get(..10));
    match (last, from.created.as_deref().and_then(|c| c.get(..10))) {
        (Some(last), Some(old)) => last > old,
        _ => true,
    }
}

pub async fn fetch(image: &str, from: &ImageFacts, to: &ImageFacts) -> Notes {
    fetch_from("https://api.github.com", image, from, to).await
}

async fn fetch_from(api: &str, image: &str, from: &ImageFacts, to: &ImageFacts) -> Notes {
    let origin = origin(image, to).or_else(|| origin(image, from));
    let page = page(image, origin.as_ref());
    let major = |n: Notes| Notes {
        major: matches!((from.version.as_deref().and_then(numbers), to.version.as_deref().and_then(numbers)), (Some(a), Some(b)) if a.first() != b.first()),
        page: page.clone(),
        ..n
    };
    let Some(Origin::GitHub(owner, repo)) = &origin else {
        return major(Notes::default());
    };
    let r = async {
        let http = crate::dns::http_client()?;
        let mut all: Vec<Value> = Vec::new();
        for n in 1..=MAX_PAGES {
            let resp = http
                .get(format!("{api}/repos/{owner}/{repo}/releases?per_page=100&page={n}"))
                .header("accept", "application/vnd.github+json")
                .send()
                .await
                .map_err(|_| Error::Other("GitHub didn't answer".into()))?;
            match resp.status().as_u16() {
                200 => {}
                403 | 429 => return Err(Error::Other("GitHub allows only so many requests an hour; try again later".into())),
                404 => return Err(Error::NotFound("the project's page wasn't found on GitHub".into())),
                s => return Err(Error::Other(format!("GitHub answered with an error ({s})"))),
            }
            let body = resp.text().await.map_err(|_| Error::Other("GitHub didn't answer".into()))?;
            let page: Vec<Value> = serde_json::from_str(&body).map_err(|_| Error::Other("GitHub's answer couldn't be read".into()))?;
            let more = page.len() == 100 && goes_back_further(&page, from);
            all.extend(page);
            if !more {
                break;
            }
        }
        Ok(between(&all, repo, from, to))
    }
    .await;
    let missing = matches!(&r, Err(Error::NotFound(_)));
    let mut n = major(r.unwrap_or_else(|e| Notes {
        problem: Some(e.to_string()),
        ..Default::default()
    }));
    if missing {
        n.page = None;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(version: &str, created: &str, source: &str) -> ImageFacts {
        let some = |s: &str| (!s.is_empty()).then(|| s.to_string());
        ImageFacts {
            version: some(version),
            created: some(created),
            source: some(source),
            ..Default::default()
        }
    }

    #[test]
    fn finds_the_project() {
        let none = f("", "", "");
        let gh = |o: &str, r: &str| Some(Origin::GitHub(o.into(), r.into()));
        assert_eq!(origin("redis:8", &none), gh("redis", "redis"));
        assert_eq!(origin("docker.io/library/traefik:v3", &none), gh("traefik", "traefik"));
        assert!(matches!(
            origin("postgres:17", &f("", "", "https://github.com/docker-library/postgres.git#5f4f:17")),
            Some(Origin::Page(_))
        ));
        assert_eq!(
            origin("n8nio/n8n", &f("", "", "https://github.com/n8n-io/n8n")),
            gh("n8n-io", "n8n")
        );
        assert_eq!(
            origin("x/y", &f("", "", "https://github.com/a/b.git#0f97:main/debian")),
            gh("a", "b")
        );
        assert_eq!(origin("ghcr.io/acme/app:release", &none), gh("acme", "app"));
        assert_eq!(origin("registry.example.com:5000/x", &none), None);
        for bad in [
            "https://github.com.example.com/a/b",
            "https://example.com/a/b",
            "https://github.com/a",
            "https://github.com/../b",
        ] {
            assert_eq!(origin("x/y", &f("", "", bad)), None, "{bad}");
        }
        assert_eq!(
            page("louislam/uptime-kuma:2", None).as_deref(),
            Some("https://hub.docker.com/r/louislam/uptime-kuma")
        );
        assert_eq!(page("registry.example.com/x:1", None), None);
    }

    #[test]
    fn keeps_what_lies_between() {
        let r = |tag: &str, day: &str, body: &str, pre: bool| serde_json::json!({ "tag_name": tag, "published_at": format!("{day}T00:00:00Z"), "body": body, "prerelease": pre });
        let json = serde_json::json!([
            r("v2.1.0", "2026-05-01", "newer than the image", false),
            r(
                "n8n@2.0.0",
                "2026-04-01",
                "## Breaking changes\r\n- **BREAKING:** the config file moved\n- faster",
                false
            ),
            r("chart-1.9.0", "2026-03-20", "another program", false),
            r("v1.10.0", "2026-03-01", "ten", false),
            r("v1.9.1-rc1", "2026-02-20", "", true),
            r("v1.9.0", "2026-02-01", "the old one", false),
            r("nightly", "2026-03-15", "", false)
        ]);
        let json = json.as_array().unwrap().as_slice();
        let n = between(json, "n8n", &f("1.9.0", "", ""), &f("2.0.0", "", ""));
        assert_eq!(
            n.notes.iter().map(|n| n.version.as_str()).collect::<Vec<_>>(),
            ["n8n@2.0.0", "v1.10.0"]
        );
        assert!(n.major);
        assert_eq!(
            n.breaking,
            ["n8n@2.0.0: Breaking changes", "n8n@2.0.0: BREAKING: the config file moved"]
        );
        let by_day = between(json, "n8n", &f("", "2026-02-10T0", ""), &f("", "2026-03-05T0", ""));
        assert_eq!(by_day.notes.iter().map(|n| n.version.as_str()).collect::<Vec<_>>(), ["v1.10.0"]);
        assert!(between(json, "n8n", &f("", "", ""), &f("", "", "")).notes.is_empty());
        assert!(goes_back_further(json, &f("", "2026-01-01T0", "")) && !goes_back_further(json, &f("", "2026-04-01T0", "")));
    }

    /// Asks GitHub for real: `cargo test -p orbital-core --lib real_notes -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn real_notes() {
        for (image, a, b) in [
            ("traefik:v3", "3.1.0", "3.2.0"),
            ("grafana/grafana:12", "12.0.0", "12.1.0"),
            ("redis:7", "7.4.0", "7.4.2"),
            ("ghcr.io/immich-app/immich-server:release", "1.118.0", "1.119.0"),
        ] {
            let n = fetch(image, &f(a, "", ""), &f(b, "", "")).await;
            println!(
                "{image}: {:?} {:?} breaking={:?}",
                n.problem,
                n.notes.iter().map(|x| (&x.version, x.text.len())).collect::<Vec<_>>(),
                n.breaking
            );
        }
    }
}
