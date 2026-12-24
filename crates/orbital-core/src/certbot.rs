//! HTTPS certificates from Let's Encrypt through certbot: list them with their
//! expiry, see whether automatic renewal is set up, and build the commands
//! that issue, renew and delete certificates.
//!
//! Domain names, e-mail addresses, certificate names and folders are validated
//! and quoted before they go into a command.

use crate::error::{Error, Result};
use crate::shell::{quote, validate_path};
use crate::ssh::SshSession;
use chrono::{DateTime, FixedOffset, Utc};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Certificate {
    /// certbot's name for it (usually the first domain), used to renew or delete it.
    pub name: String,
    pub domains: Vec<String>,
    /// RFC 3339 expiry time.
    pub expires: Option<String>,
    /// Whole days until expiry; negative once expired.
    pub days_left: Option<i64>,
    pub valid: bool,
    pub key_type: Option<String>,
    pub certificate_path: Option<String>,
    pub private_key_path: Option<String>,
    /// certbot's own verdict, e.g. `VALID: 56 days` or `INVALID: EXPIRED`.
    pub status: String,
    /// How a renewal proves the names: `nginx`, `webroot`, `dns-cloudflare`, `manual`, …
    pub authenticator: Option<String>,
    /// Something reloads the web server after a renewal; without it the old certificate is served on.
    pub reloads: bool,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AutoRenew {
    /// `certbot.timer`, `snap.certbot.renew.timer` or `/etc/cron.d/certbot`.
    pub via: String,
    pub active: bool,
    /// When the timer fires next, as systemd prints it.
    pub next_run: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CertbotStatus {
    pub version: Option<String>,
    pub certificates: Vec<Certificate>,
    pub auto_renew: Option<AutoRenew>,
    /// Installed authenticator plugins: `nginx`, `apache`, `webroot`, `standalone`, …
    pub plugins: Vec<String>,
    /// What certbot said when it couldn't list certificates.
    pub error: Option<String>,
    /// Another certbot holds the lock, so the list is unavailable for now.
    #[serde(default)]
    pub busy: bool,
    /// DNS providers whose token is on the server already.
    pub dns_tokens: Vec<DnsProvider>,
}

/// How certbot proves to Let's Encrypt that the domain points at this server.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CertMethod {
    /// Uses the running nginx and adds the certificate to the matching server blocks.
    Nginx,
    /// The same for Apache.
    Apache,
    /// Puts a file in a folder the web server already serves.
    Webroot,
    /// Starts its own web server on port 80 (nothing else may be using it).
    Standalone,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IssueRequest {
    pub domains: Vec<String>,
    /// For expiry warnings from Let's Encrypt. Optional.
    pub email: Option<String>,
    pub method: CertMethod,
    /// The folder the site serves, for `Webroot`.
    pub webroot: Option<String>,
    /// With nginx or Apache: also redirect plain HTTP to HTTPS.
    pub redirect: bool,
    /// Use Let's Encrypt's test servers (untrusted certificate, no rate limits).
    pub staging: bool,
    /// The user accepted the Let's Encrypt Subscriber Agreement.
    pub agree_tos: bool,
    /// Change this certificate to exactly these names, instead of making or extending one.
    #[serde(default)]
    pub cert_name: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RenewMode {
    /// Rehearse against the test servers; nothing changes.
    DryRun,
    /// Renew certificates that are due (within 30 days of expiry).
    Renew,
    /// Renew now even if not due.
    Force,
}

pub(crate) const STATUS_SCRIPT: &str = r#"export LC_ALL=C
command -v certbot >/dev/null 2>&1 || { echo @@missing; exit 0; }
echo "@@version $(certbot --version 2>&1 | head -1)"
echo @@certificates
certbot certificates 2>&1
echo @@plugins
certbot plugins 2>/dev/null | sed -n 's/^\* //p'
echo @@dns
ls /etc/letsencrypt/orbital-dns 2>/dev/null
echo @@conf
for f in /etc/letsencrypt/renewal/*.conf; do
  [ -f "$f" ] || continue
  n=$(basename "$f" .conf)
  sed -n "s/^authenticator *= *\([A-Za-z0-9_-]*\).*/$n authenticator \1/p; s/^installer *= *\([A-Za-z0-9_-]*\).*/$n installer \1/p; s/^\(renew_hook\|post_hook\) *= *..*/$n hook yes/p" "$f"
done
grep -qsE '^[[:space:]]*(deploy|renew|post)-hook' /etc/letsencrypt/cli.ini && echo "* hook yes"
[ -n "$(find -L /etc/letsencrypt/renewal-hooks/deploy /etc/letsencrypt/renewal-hooks/post -type f -perm -u+x 2>/dev/null | head -1)" ] && echo "* hook yes"
echo @@renew
for t in certbot.timer snap.certbot.renew.timer; do
  st=$(systemctl show -p LoadState -p ActiveState -p NextElapseUSecRealtime "$t" 2>/dev/null | tr '\n' '|')
  case "$st" in *LoadState=loaded*) echo "timer=$t|$st"; break;; esac
done
[ -f /etc/cron.d/certbot ] && echo "cron=/etc/cron.d/certbot"
"#;

fn parse_expiry(s: &str) -> Option<DateTime<FixedOffset>> {
    // "2027-01-10 12:00:00+00:00"
    DateTime::parse_from_str(s.trim(), "%Y-%m-%d %H:%M:%S%:z").ok()
}

/// Parse the status script's output. `None` when certbot is not installed.
pub fn parse_status(out: &str, now: DateTime<Utc>) -> Option<CertbotStatus> {
    let mut st = CertbotStatus::default();
    let mut section = "";
    let mut cur: Option<Certificate> = None;
    let mut listing: Vec<&str> = Vec::new();
    for line in out.lines() {
        let l = line.trim();
        if l == "@@missing" {
            return None;
        }
        if let Some(v) = l.strip_prefix("@@version") {
            let v = v.trim().trim_start_matches("certbot").trim();
            st.version = (!v.is_empty()).then(|| v.to_string());
            continue;
        }
        if let Some(name) = l.strip_prefix("@@") {
            section = match name {
                "certificates" => "certificates",
                "plugins" => "plugins",
                "renew" => "renew",
                "dns" => "dns",
                "conf" => "conf",
                _ => "",
            };
            continue;
        }
        match section {
            "certificates" => {
                listing.push(l);
                if let Some(name) = l.strip_prefix("Certificate Name:") {
                    st.certificates.extend(cur.take());
                    cur = Some(Certificate {
                        name: name.trim().to_string(),
                        ..Default::default()
                    });
                    continue;
                }
                let Some(c) = cur.as_mut() else { continue };
                let Some((k, v)) = l.split_once(':') else { continue };
                let v = v.trim();
                match k {
                    "Domains" => c.domains = v.split_whitespace().map(String::from).collect(),
                    "Key Type" => c.key_type = Some(v.to_string()),
                    "Certificate Path" => c.certificate_path = Some(v.to_string()),
                    "Private Key Path" => c.private_key_path = Some(v.to_string()),
                    "Expiry Date" => {
                        // "2027-01-10 12:00:00+00:00 (VALID: 56 days)"
                        let (date, verdict) = match v.split_once(" (") {
                            Some((d, rest)) => (d, rest.trim_end_matches(')')),
                            None => (v, ""),
                        };
                        c.status = verdict.to_string();
                        c.valid = verdict.starts_with("VALID");
                        if let Some(exp) = parse_expiry(date) {
                            c.expires = Some(exp.to_rfc3339());
                            c.days_left = Some((exp.with_timezone(&Utc) - now).num_days());
                        }
                    }
                    _ => {}
                }
            }
            "plugins" if !l.is_empty() => st.plugins.push(l.to_string()),
            "dns" => st
                .dns_tokens
                .extend(DnsProvider::ALL.into_iter().filter(|p| l == format!("{}.ini", p.id()))),
            "conf" => {
                let mut w = l.split_whitespace();
                let (Some(name), Some(key), Some(value)) = (w.next(), w.next(), w.next()) else {
                    continue;
                };
                let of = |c: &&mut Certificate| name == "*" || c.name == name;
                for c in st.certificates.iter_mut().chain(cur.as_mut()).filter(of) {
                    match key {
                        "authenticator" => c.authenticator = Some(value.to_string()),
                        "installer" => c.reloads |= value != "None",
                        "hook" => c.reloads = true,
                        _ => {}
                    }
                }
            }
            "renew" => {
                if let Some(v) = l.strip_prefix("timer=") {
                    let mut parts = v.split('|');
                    let unit = parts.next().unwrap_or("").to_string();
                    let mut ar = AutoRenew {
                        via: unit,
                        ..Default::default()
                    };
                    for p in parts {
                        if let Some(s) = p.strip_prefix("ActiveState=") {
                            ar.active = s == "active";
                        } else if let Some(n) = p.strip_prefix("NextElapseUSecRealtime=") {
                            ar.next_run = (!n.is_empty() && n != "n/a").then(|| n.to_string());
                        }
                    }
                    st.auto_renew = Some(ar);
                } else if let Some(v) = l.strip_prefix("cron=") {
                    st.auto_renew.get_or_insert(AutoRenew {
                        via: v.to_string(),
                        active: true,
                        next_run: None,
                    });
                }
            }
            _ => {}
        }
    }
    st.certificates.extend(cur.take());
    let text = listing.join("\n");
    if st.certificates.is_empty() && !text.contains("No certificates found") && !text.trim().is_empty() {
        // certbot printed something other than a listing: an error worth showing.
        let msg: Vec<&str> = listing
            .iter()
            .copied()
            .filter(|l| !l.is_empty() && !l.starts_with("Saving debug log") && !l.starts_with("- - -"))
            .collect();
        st.error = Some(msg.join("\n"));
    }
    Some(st)
}

static DOMAIN_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z][a-z0-9-]{0,61}[a-z0-9]$").unwrap());
static EMAIL_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9._%+-]{1,64}@[A-Za-z0-9.-]{1,253}\.[A-Za-z]{2,63}$").unwrap());
static CERT_NAME_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,252}$").unwrap());

pub fn validate_domain(d: &str) -> Result<String> {
    let d = d.trim().trim_end_matches('.').to_ascii_lowercase();
    if d.starts_with("*.") {
        return Err(Error::InvalidInput(format!(
            "{d}: a wildcard is proved through DNS; choose DNS as the way to prove the domain"
        )));
    }
    if d.len() > 253 || !DOMAIN_RE.is_match(&d) {
        return Err(Error::InvalidInput(format!("{d:?} is not a domain name")));
    }
    Ok(d)
}

pub fn validate_cert_name(n: &str) -> Result<&str> {
    if CERT_NAME_RE.is_match(n) {
        Ok(n)
    } else {
        Err(Error::InvalidInput(format!("invalid certificate name: {n:?}")))
    }
}

/// A DNS provider that certbot has a plugin for, in the distributions' own packages.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DnsProvider {
    Cloudflare,
    Digitalocean,
    Linode,
}

impl DnsProvider {
    pub const ALL: [Self; 3] = [Self::Cloudflare, Self::Digitalocean, Self::Linode];

    pub fn id(self) -> &'static str {
        match self {
            Self::Cloudflare => "cloudflare",
            Self::Digitalocean => "digitalocean",
            Self::Linode => "linode",
        }
    }

    /// Where its token is kept on the server: root only, as certbot reads it again at every renewal.
    pub fn token_file(self) -> String {
        format!("{DNS_DIR}/{}.ini", self.id())
    }

    fn ini(self, token: &str) -> String {
        match self {
            Self::Cloudflare => format!("dns_cloudflare_api_token = {token}\n"),
            Self::Digitalocean => format!("dns_digitalocean_token = {token}\n"),
            Self::Linode => format!("dns_linode_key = {token}\ndns_linode_version = 4\n"),
        }
    }
}

const DNS_DIR: &str = "/etc/letsencrypt/orbital-dns";
static TOKEN_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9_.-]{20,300}$").unwrap());

/// A certificate proved by a DNS record, which certbot adds and removes itself:
/// the only way to a wildcard, and it works for names that don't point here.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DnsIssueRequest {
    pub domains: Vec<String>,
    pub email: Option<String>,
    pub provider: DnsProvider,
    pub staging: bool,
    pub agree_tos: bool,
    #[serde(default)]
    pub cert_name: Option<String>,
}

/// The provider's token as the plugin's file holds it. It goes to the server over stdin only.
pub fn dns_token_file(p: DnsProvider, token: &str) -> Result<zeroize::Zeroizing<String>> {
    let t = token.trim();
    if !TOKEN_RE.is_match(t) {
        return Err(Error::InvalidInput(
            "that isn't an API token: it's one word of letters, digits, - and _".into(),
        ));
    }
    Ok(zeroize::Zeroizing::new(p.ini(t)))
}

/// Installs the provider's certbot plugin when it's missing, the way certbot itself was installed.
pub fn dns_plugin_script(p: DnsProvider) -> String {
    let id = p.id();
    format!(
        "export LC_ALL=C DEBIAN_FRONTEND=noninteractive\n\
         has() {{ certbot plugins 2>/dev/null | grep -q '^\\* dns-{id}$'; }}\n\
         has && exit 0\n\
         case \"$(readlink -f \"$(command -v certbot)\")\" in\n\
         */snap*) snap set certbot trust-plugin-with-root=ok && snap install certbot-dns-{id} ;;\n\
         *) if command -v apt-get >/dev/null 2>&1; then apt-get install -y -q python3-certbot-dns-{id} || {{ apt-get update -q && apt-get install -y -q python3-certbot-dns-{id}; }}\n\
         elif command -v dnf >/dev/null 2>&1; then dnf install -y python3-certbot-dns-{id}\n\
         else echo 'install the certbot-dns-{id} plugin with this server'\"'\"'s package manager' >&2; exit 2; fi ;;\n\
         esac\n\
         has || {{ echo 'certbot still has no dns-{id} plugin' >&2; exit 2; }}"
    )
}

/// Keeps the token given on stdin; the one before it waits in `.old` until [`dns_token_done`].
pub fn dns_token_save(p: DnsProvider) -> String {
    let f = p.token_file();
    format!(
        "umask 077; rm -f {f}.old; mkdir -p {DNS_DIR} && chmod 700 {DNS_DIR} && : > {f}.new && chmod 600 {f}.new && cat > {f}.new && {{ [ ! -f {f} ] || mv -f {f} {f}.old; }} && mv -f {f}.new {f}"
    )
}

/// After the request: the old token goes when the new one worked, and comes back when it didn't.
pub fn dns_token_done(p: DnsProvider, worked: bool) -> String {
    let f = p.token_file();
    if worked {
        format!("rm -f {f}.old")
    } else {
        format!("if [ -f {f}.old ]; then mv -f {f}.old {f}; else rm -f {f}; fi")
    }
}

/// Removes the tokens that no certificate renews with any more.
pub fn dns_tokens_tidy() -> String {
    format!("for f in {DNS_DIR}/*.ini; do [ -f \"$f\" ] || continue; grep -qsF -- \"$f\" /etc/letsencrypt/renewal/*.conf || rm -f -- \"$f\"; done; rmdir {DNS_DIR} 2>/dev/null; true")
}

/// Web servers read a certificate when they start: certbot runs this after each renewal.
const RELOAD_HOOK: &str = "for u in nginx apache2 httpd; do systemctl is-active -q $u && systemctl reload $u; done; true";

pub fn dns_issue_command(r: &DnsIssueRequest) -> Result<String> {
    let domains = names_of(&r.domains, r.agree_tos, |d| match d.trim().strip_prefix("*.") {
        Some(rest) => Ok(format!("*.{}", validate_domain(rest)?)),
        None => validate_domain(d),
    })?;
    let id = r.provider.id();
    let mut cmd = format!(
        "certbot certonly --dns-{id} --dns-{id}-credentials {} --dns-{id}-propagation-seconds {}",
        r.provider.token_file(),
        // Linode publishes its zones only every few minutes.
        if r.provider == DnsProvider::Linode { 180 } else { 30 },
    );
    for d in &domains {
        cmd.push_str(&format!(" -d {}", quote(d)));
    }
    cmd.push_str(&account_args(r.email.as_deref())?);
    cmd.push_str(&existing_args(r.cert_name.as_deref())?);
    cmd.push_str(&format!(" --deploy-hook {}", quote(RELOAD_HOOK)));
    if r.staging {
        cmd.push_str(" --staging");
    }
    Ok(cmd)
}

/// The names to ask for, checked and without repeats.
fn names_of(given: &[String], agree_tos: bool, check: impl Fn(&str) -> Result<String>) -> Result<Vec<String>> {
    if !agree_tos {
        return Err(Error::InvalidInput(
            "accept the Let's Encrypt Subscriber Agreement to request a certificate".into(),
        ));
    }
    if given.is_empty() || given.len() > 100 {
        return Err(Error::InvalidInput("give between 1 and 100 domain names".into()));
    }
    let mut domains: Vec<String> = Vec::new();
    for d in given {
        let d = check(d)?;
        if !domains.contains(&d) {
            domains.push(d);
        }
    }
    Ok(domains)
}

/// What certbot does with a certificate that has some of these names already. Without a
/// terminal it can't ask, and fails: names are added to it, or it is changed to them.
fn existing_args(cert_name: Option<&str>) -> Result<String> {
    Ok(match cert_name {
        Some(n) => format!(" --cert-name {} --renew-with-new-domains", quote(validate_cert_name(n)?)),
        None => " --expand".into(),
    })
}

/// The certificate a request changes: the named one, the one with exactly these names, or
/// the one whose names are all among them (as certbot itself chooses).
pub fn existing<'a>(certs: &'a [Certificate], cert_name: Option<&str>, domains: &[String]) -> Option<&'a Certificate> {
    if let Some(n) = cert_name {
        return certs.iter().find(|c| c.name == n);
    }
    let asked: Vec<String> = domains
        .iter()
        .map(|d| d.trim().trim_end_matches('.').to_ascii_lowercase())
        .collect();
    let part = |c: &&Certificate| !c.domains.is_empty() && c.domains.iter().all(|d| asked.contains(d));
    certs
        .iter()
        .filter(part)
        .find(|c| asked.iter().all(|d| c.domains.contains(d)))
        .or_else(|| certs.iter().filter(part).max_by_key(|c| c.domains.len()))
}

impl Certificate {
    /// From Let's Encrypt's test servers: browsers don't trust it.
    pub fn is_test(&self) -> bool {
        self.status.contains("TEST_CERT")
    }
}

/// Does a certificate for `pattern` (a name or `*.example.com`) cover `name`?
fn covers(pattern: &str, name: &str) -> bool {
    match pattern.strip_prefix("*.") {
        Some(rest) => name.split_once('.').is_some_and(|(_, parent)| parent.eq_ignore_ascii_case(rest)),
        None => pattern.eq_ignore_ascii_case(name),
    }
}

/// Names this certificate covers that nginx serves without HTTPS, with the files that
/// would get it. nginx's stock files are left out: certbot doesn't change those.
pub fn waiting_for_https(cfg: &crate::nginx::NginxConfig, domains: &[String]) -> (Vec<String>, Vec<String>) {
    let secure = |n: &str| {
        cfg.sites
            .iter()
            .any(|x| x.ssl && x.server_names.iter().any(|m| m.eq_ignore_ascii_case(n)))
    };
    let (mut names, mut files) = (Vec::new(), Vec::new());
    for site in cfg.sites.iter().filter(|x| !x.ssl && !is_nginx_default_file(&x.file)) {
        for n in &site.server_names {
            let n = n.to_ascii_lowercase();
            if !DOMAIN_RE.is_match(&n) || secure(&n) || !domains.iter().any(|d| covers(d, &n)) {
                continue;
            }
            if !names.contains(&n) {
                names.push(n);
            }
            if !files.contains(&site.file) {
                files.push(site.file.clone());
            }
        }
    }
    (names, files)
}

/// Turns HTTPS on in nginx with a certificate that is on the server already.
pub fn install_command(name: &str, domains: &[String], redirect: bool) -> Result<String> {
    let mut cmd = format!(
        "certbot install --non-interactive --nginx --cert-name {}",
        quote(validate_cert_name(name)?)
    );
    for d in domains {
        cmd.push_str(&format!(" -d {}", quote(&validate_domain(d)?)));
    }
    cmd.push_str(if redirect { " --redirect" } else { " --no-redirect" });
    Ok(cmd)
}

/// Makes renewals reach visitors: a hook that reloads the web server after each one
/// (certbot runs what is in that folder for every certificate), and certbot's timer.
pub fn renewal_fix_script(hook: bool, timer: Option<&str>) -> Result<String> {
    let mut cmd = String::from("set -e\n");
    if hook {
        const FILE: &str = "/etc/letsencrypt/renewal-hooks/deploy/orbital-reload-web-server";
        cmd.push_str(&format!(
            "mkdir -p \"$(dirname {FILE})\"\nprintf '%s\\n' '#!/bin/sh' '# Added by Orbital: web servers read a certificate only when they load their config.' {} > {FILE}\nchmod 755 {FILE}\n",
            quote(RELOAD_HOOK)
        ));
    }
    if let Some(t) = timer {
        cmd.push_str(&format!("systemctl enable --now {}\n", quote(crate::shell::validate_unit(t)?)));
    }
    Ok(cmd)
}

fn account_args(email: Option<&str>) -> Result<String> {
    Ok(match email.map(str::trim).filter(|e| !e.is_empty()) {
        Some(e) if EMAIL_RE.is_match(e) => format!(" --non-interactive --agree-tos -m {}", quote(e)),
        Some(e) => return Err(Error::InvalidInput(format!("{e:?} is not an e-mail address"))),
        None => " --non-interactive --agree-tos --register-unsafely-without-email".into(),
    })
}

/// The certbot command for a new certificate.
pub fn issue_command(r: &IssueRequest) -> Result<String> {
    issue_command_with(r, true)
}

/// nginx's own files Orbital never lets certbot change: the stock `default`
/// site and the main nginx.conf. HTTPS for a name goes only into that name's
/// own site file.
pub fn is_nginx_default_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    matches!(name, "default" | "default.conf" | "nginx.conf")
}

/// Whether certbot's nginx installer may turn HTTPS on for `domains`: each
/// name must be served (an exact `server_name`) by a site in its own file,
/// and no stock file (`default`, nginx.conf) may name it, because certbot
/// writes into whichever block it picks and, when none matches, into the
/// default server. Ok: the files it will change. Err: why it may not.
pub fn nginx_install_targets(cfg: &crate::nginx::NginxConfig, domains: &[String]) -> std::result::Result<Vec<String>, String> {
    let mut files: Vec<String> = Vec::new();
    for d in domains {
        let d = d.trim().to_ascii_lowercase();
        let serving: Vec<&crate::nginx::NginxSite> = cfg
            .sites
            .iter()
            .filter(|site| site.server_names.iter().any(|n| n.eq_ignore_ascii_case(&d)))
            .collect();
        if let Some(stock) = serving.iter().find(|site| is_nginx_default_file(&site.file)) {
            return Err(format!(
                "{d} is named in {}, one of nginx's own files, which Orbital doesn't let certbot change",
                stock.file
            ));
        }
        let Some(site) = serving.first() else {
            return Err(format!(
                "no nginx site serves {d} yet, so certbot would put HTTPS into nginx's default site; create the site first (Nginx tab → New website)"
            ));
        };
        if !files.contains(&site.file) {
            files.push(site.file.clone());
        }
    }
    Ok(files)
}

/// `install`: false gets the certificate only (`certonly`), with nginx or
/// Apache answering Let's Encrypt's check through a temporary config, and
/// changes no web-server file.
pub fn issue_command_with(r: &IssueRequest, install: bool) -> Result<String> {
    let installs = install && matches!(r.method, CertMethod::Nginx | CertMethod::Apache);
    let domains = names_of(&r.domains, r.agree_tos, validate_domain)?;
    let mut cmd = String::from("certbot");
    match r.method {
        CertMethod::Nginx if !install => cmd.push_str(" certonly --nginx"),
        CertMethod::Apache if !install => cmd.push_str(" certonly --apache"),
        CertMethod::Nginx => cmd.push_str(" --nginx"),
        CertMethod::Apache => cmd.push_str(" --apache"),
        CertMethod::Webroot => {
            let w = r
                .webroot
                .as_deref()
                .map(str::trim)
                .filter(|w| !w.is_empty())
                .ok_or_else(|| Error::InvalidInput("choose the folder the site serves files from".into()))?;
            validate_path(w)?;
            cmd.push_str(&format!(" certonly --webroot -w {}", quote(w)));
        }
        CertMethod::Standalone => cmd.push_str(" certonly --standalone"),
    }
    for d in &domains {
        cmd.push_str(&format!(" -d {}", quote(d)));
    }
    cmd.push_str(&account_args(r.email.as_deref())?);
    cmd.push_str(&existing_args(r.cert_name.as_deref())?);
    if installs {
        cmd.push_str(if r.redirect { " --redirect" } else { " --no-redirect" });
    } else {
        // certbot reloads the web server only for a certificate it installed itself.
        cmd.push_str(&format!(" --deploy-hook {}", quote(RELOAD_HOOK)));
    }
    if r.staging {
        cmd.push_str(" --staging");
    }
    Ok(cmd)
}

pub fn renew_command(name: Option<&str>, mode: RenewMode) -> Result<String> {
    // Without a terminal, certbot renew first sleeps a random 0-8 minutes (so
    // cron jobs everywhere don't hit Let's Encrypt at once). Someone clicked
    // this button and is waiting: start now.
    let mut cmd = String::from("certbot renew --non-interactive --no-random-sleep-on-renew");
    if let Some(n) = name {
        cmd.push_str(&format!(" --cert-name {}", quote(validate_cert_name(n)?)));
    }
    match mode {
        RenewMode::DryRun => cmd.push_str(" --dry-run"),
        RenewMode::Force => cmd.push_str(" --force-renewal"),
        RenewMode::Renew => {}
    }
    Ok(cmd)
}

pub fn delete_command(name: &str) -> Result<String> {
    Ok(format!(
        "certbot delete --non-interactive --cert-name {}",
        quote(validate_cert_name(name)?)
    ))
}

/// Lists the web-server config files that still point at a certificate, so it
/// isn't deleted out from under a running site. nginx is asked for every file
/// it really loads (`nginx -T`, which also covers includes outside /etc/nginx
/// and folders reached through links); Apache's folders are searched,
/// following links (`grep -R`).
pub fn usage_check_command(name: &str) -> Result<String> {
    let dir = quote(&format!("/etc/letsencrypt/live/{}/", validate_cert_name(name)?));
    Ok(format!(
        "{{ if command -v nginx >/dev/null 2>&1; then nginx -T 2>/dev/null | awk -v d={dir} '/^# configuration file /{{f=$4; sub(/:$/, \"\", f)}} index($0, d) && f != \"\" {{print f}}'; fi; \
grep -RlF -- {dir} /etc/nginx /etc/apache2 /etc/httpd 2>/dev/null; }} | sort -u; true"
    ))
}

/// What the certificate list says while another certbot (a renewal, a test or
/// the timer's own run) holds certbot's lock.
pub const BUSY: &str = "certbot is busy: another certbot run (a renewal or a renewal test) is in progress on this server. The list comes back when it finishes.";

/// certbot refused because another instance holds its lock.
pub fn is_busy(err: &str) -> bool {
    err.contains("Another instance of Certbot is already running")
}

impl SshSession {
    pub async fn certbot_status(&self) -> Result<CertbotStatus> {
        let (o, _) = self.exec_inspect(STATUS_SCRIPT).await?;
        let mut st =
            parse_status(&o.stdout, Utc::now()).ok_or_else(|| Error::NotFound("certbot is not installed on this server".into()))?;
        if st.error.as_deref().is_some_and(is_busy) {
            st.busy = true;
            st.error = Some(BUSY.into());
        }
        if st
            .error
            .as_deref()
            .is_some_and(|e| e.contains("root") || e.contains("Permission denied"))
        {
            return Err(Error::PermissionDenied(
                "reading certificates needs root: turn on sudo in this server's settings (with the sudo password if it asks for one), then reconnect".into(),
            ));
        }
        Ok(st)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUT: &str = "@@version certbot 2.9.0
@@certificates
Saving debug log to /var/log/letsencrypt/letsencrypt.log

- - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - -
Found the following certs:
  Certificate Name: shop.example.com
    Serial Number: 4a1f
    Key Type: ECDSA
    Domains: shop.example.com www.shop.example.com
    Expiry Date: 2027-01-10 12:00:00+00:00 (VALID: 56 days)
    Certificate Path: /etc/letsencrypt/live/shop.example.com/fullchain.pem
    Private Key Path: /etc/letsencrypt/live/shop.example.com/privkey.pem
  Certificate Name: old.example.com
    Domains: old.example.com
    Expiry Date: 2026-11-01 08:00:00+00:00 (INVALID: EXPIRED)
    Certificate Path: /etc/letsencrypt/live/old.example.com/fullchain.pem
    Private Key Path: /etc/letsencrypt/live/old.example.com/privkey.pem
- - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - -
@@plugins
nginx
standalone
webroot
@@renew
timer=certbot.timer|ActiveState=active|LoadState=loaded|NextElapseUSecRealtime=Sun 2026-11-15 22:41:00 UTC|
";

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-11-15T12:00:00Z").unwrap().with_timezone(&Utc)
    }

    fn dns(domains: &[&str], provider: DnsProvider) -> DnsIssueRequest {
        DnsIssueRequest {
            domains: domains.iter().map(|d| d.to_string()).collect(),
            email: None,
            provider,
            staging: false,
            agree_tos: true,
            cert_name: None,
        }
    }

    #[test]
    fn wildcards_are_asked_for_through_dns() {
        let c = dns_issue_command(&dns(&["*.Example.com", "example.com", "example.com."], DnsProvider::Cloudflare)).unwrap();
        assert!(
            c.starts_with("certbot certonly --dns-cloudflare --dns-cloudflare-credentials /etc/letsencrypt/orbital-dns/cloudflare.ini --dns-cloudflare-propagation-seconds 30 -d '*.example.com' -d example.com --non-interactive --agree-tos --register-unsafely-without-email --expand --deploy-hook 'for u in nginx"),
            "{c}"
        );
        for bad in ["*.*.example.com", "a.*.example.com", "*", "*.com", "*example.com", "*.x.com; id"] {
            assert!(dns_issue_command(&dns(&[bad], DnsProvider::Linode)).is_err(), "{bad}");
        }
        let mut r = dns(&["*.example.com"], DnsProvider::Digitalocean);
        r.agree_tos = false;
        assert!(dns_issue_command(&r).is_err());
        let e = issue_command(&req(&["*.example.com"], CertMethod::Nginx)).unwrap_err().to_string();
        assert!(e.contains("choose DNS"), "{e}");
    }

    #[test]
    fn dns_tokens_are_one_word_and_never_in_a_command() {
        let t = "abcdefghijklmnopqrstuvwx-0123_4";
        assert_eq!(
            *dns_token_file(DnsProvider::Cloudflare, &format!(" {t}\n")).unwrap(),
            format!("dns_cloudflare_api_token = {t}\n")
        );
        assert!(dns_token_file(DnsProvider::Linode, t)
            .unwrap()
            .ends_with("dns_linode_version = 4\n"));
        for bad in ["", "short", &format!("{t}\nx = y"), &format!("{t} x")] {
            assert!(dns_token_file(DnsProvider::Cloudflare, bad).is_err(), "{bad:?}");
        }
        let st = parse_status(&OUT.replace("@@renew", "@@dns\ncloudflare.ini\nother.ini\n@@renew"), now()).unwrap();
        assert_eq!(st.dns_tokens, [DnsProvider::Cloudflare]);
        assert!(st.auto_renew.is_some() && st.plugins.len() == 3);
    }

    #[cfg(unix)]
    #[test]
    fn dns_scripts_are_valid_sh() {
        for p in DnsProvider::ALL {
            for s in [
                dns_plugin_script(p),
                dns_token_save(p),
                dns_token_done(p, true),
                dns_token_done(p, false),
                dns_tokens_tidy(),
                RELOAD_HOOK.into(),
            ] {
                let o = std::process::Command::new("sh").arg("-n").arg("-c").arg(&s).output().unwrap();
                assert!(o.status.success(), "{s}\n{}", String::from_utf8_lossy(&o.stderr));
            }
        }
    }

    #[test]
    fn parses_certificates_and_renewal() {
        let st = parse_status(OUT, now()).unwrap();
        assert_eq!(st.version.as_deref(), Some("2.9.0"));
        assert!(st.error.is_none());
        assert_eq!(st.certificates.len(), 2);
        let c = &st.certificates[0];
        assert_eq!(c.name, "shop.example.com");
        assert_eq!(c.domains, ["shop.example.com", "www.shop.example.com"]);
        assert!(c.valid);
        assert_eq!(c.days_left, Some(56));
        assert_eq!(c.status, "VALID: 56 days");
        assert_eq!(c.key_type.as_deref(), Some("ECDSA"));
        assert_eq!(
            c.private_key_path.as_deref(),
            Some("/etc/letsencrypt/live/shop.example.com/privkey.pem")
        );
        let old = &st.certificates[1];
        assert!(!old.valid);
        assert_eq!(old.days_left, Some(-14));
        assert_eq!(st.plugins, ["nginx", "standalone", "webroot"]);
        let ar = st.auto_renew.unwrap();
        assert_eq!(ar.via, "certbot.timer");
        assert!(ar.active);
        assert_eq!(ar.next_run.as_deref(), Some("Sun 2026-11-15 22:41:00 UTC"));
    }

    #[test]
    fn empty_missing_and_error() {
        let st = parse_status("@@version certbot 2.1.0\n@@certificates\nSaving debug log to /x\n\nNo certificates found.\n@@plugins\n@@renew\ncron=/etc/cron.d/certbot\n", now()).unwrap();
        assert!(st.certificates.is_empty() && st.error.is_none());
        assert_eq!(st.auto_renew.unwrap().via, "/etc/cron.d/certbot");
        assert!(parse_status("@@missing\n", now()).is_none());
        let st = parse_status("@@certificates\nThe following error was encountered:\n[Errno 13] Permission denied: '/var/log/letsencrypt/.certbot.lock'\nEither run as root, or set --config-dir\n", now()).unwrap();
        assert!(st.error.unwrap().contains("run as root"));
    }

    fn req(domains: &[&str], method: CertMethod) -> IssueRequest {
        IssueRequest {
            domains: domains.iter().map(|d| d.to_string()).collect(),
            email: Some("ops@example.com".into()),
            method,
            webroot: None,
            redirect: true,
            staging: false,
            agree_tos: true,
            cert_name: None,
        }
    }

    #[test]
    fn builds_issue_commands() {
        assert_eq!(
            issue_command(&req(
                &["Shop.Example.com", "www.shop.example.com", "shop.example.com"],
                CertMethod::Nginx
            ))
            .unwrap(),
            "certbot --nginx -d shop.example.com -d www.shop.example.com --non-interactive --agree-tos -m ops@example.com --expand --redirect"
        );
        let web = IssueRequest {
            webroot: Some("/srv/my site".into()),
            email: None,
            staging: true,
            ..req(&["example.org"], CertMethod::Webroot)
        };
        assert_eq!(
            issue_command(&web).unwrap(),
            format!("certbot certonly --webroot -w '/srv/my site' -d example.org --non-interactive --agree-tos --register-unsafely-without-email --expand --deploy-hook '{RELOAD_HOOK}' --staging")
        );
        assert!(
            issue_command(&req(&["example.org"], CertMethod::Webroot)).is_err(),
            "webroot needs a folder"
        );
        assert!(issue_command(&IssueRequest {
            agree_tos: false,
            ..req(&["example.org"], CertMethod::Nginx)
        })
        .is_err());
        assert!(issue_command(&req(&[], CertMethod::Nginx)).is_err());
        for bad in [
            "*.example.org",
            "localhost",
            "exa mple.org",
            "a.org; reboot",
            "-d.org",
            "$(id).org",
            "1.2.3.4",
        ] {
            assert!(issue_command(&req(&[bad], CertMethod::Standalone)).is_err(), "{bad}");
        }
        let bad_mail = IssueRequest {
            email: Some("x' -d evil.org".into()),
            ..req(&["example.org"], CertMethod::Nginx)
        };
        assert!(issue_command(&bad_mail).is_err());
    }

    #[test]
    fn a_certificate_here_is_extended_or_changed() {
        let named = |n: &str| IssueRequest {
            cert_name: Some(n.into()),
            ..req(&["example.org"], CertMethod::Nginx)
        };
        assert_eq!(
            issue_command(&named("example.org-0001")).unwrap(),
            "certbot --nginx -d example.org --non-interactive --agree-tos -m ops@example.com --cert-name example.org-0001 --renew-with-new-domains --redirect"
        );
        assert!(issue_command(&named("x; id")).is_err());

        let c = |name: &str, domains: &[&str], status: &str| Certificate {
            name: name.into(),
            domains: domains.iter().map(|d| d.to_string()).collect(),
            status: status.into(),
            ..Default::default()
        };
        let certs = [
            c("a.org", &["a.org"], "VALID: 80 days"),
            c("a.org-0001", &["a.org", "www.a.org"], "INVALID: TEST_CERT"),
            c("b.org", &["b.org", "old.b.org"], "VALID: 80 days"),
        ];
        let find = |names: &[&str]| {
            let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
            existing(&certs, None, &names).map(|c| c.name.as_str())
        };
        assert_eq!(find(&["a.org"]), Some("a.org"));
        assert_eq!(find(&["WWW.a.org", "a.org"]), Some("a.org-0001"));
        assert_eq!(find(&["a.org", "www.a.org", "x.a.org"]), Some("a.org-0001"));
        assert_eq!(find(&["b.org"]), None, "certbot makes a new one when names would be dropped");
        assert_eq!(existing(&certs, Some("b.org"), &[]).unwrap().name, "b.org");
        assert!(certs[1].is_test() && !certs[0].is_test());
    }

    #[test]
    fn renewal_settings_are_read() {
        let conf = "@@conf\nshop.example.com authenticator nginx\nshop.example.com installer None\nold.example.com authenticator manual\nold.example.com installer nginx\n@@renew";
        let st = parse_status(&OUT.replace("@@renew", conf), now()).unwrap();
        let [shop, old] = &st.certificates[..] else { panic!() };
        assert_eq!((shop.authenticator.as_deref(), shop.reloads), (Some("nginx"), false));
        assert_eq!((old.authenticator.as_deref(), old.reloads), (Some("manual"), true));
        for hook in ["shop.example.com hook yes", "* hook yes"] {
            let st = parse_status(&OUT.replace("@@renew", &format!("@@conf\n{hook}\n@@renew")), now()).unwrap();
            assert!(st.certificates[0].reloads, "{hook}");
            assert_eq!(st.certificates[1].reloads, hook.starts_with('*'));
        }
    }

    #[cfg(unix)]
    #[test]
    fn renewal_fix_is_valid_sh_and_only_for_a_unit() {
        let s = renewal_fix_script(true, Some("snap.certbot.renew.timer")).unwrap();
        assert!(s.contains("systemctl enable --now snap.certbot.renew.timer"));
        for s in [s.as_str(), STATUS_SCRIPT] {
            let o = std::process::Command::new("sh").arg("-n").arg("-c").arg(s).output().unwrap();
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        }
        assert!(!renewal_fix_script(false, None).unwrap().contains("orbital"));
        assert!(renewal_fix_script(true, Some("/etc/cron.d/certbot; id")).is_err());
    }

    #[test]
    fn only_names_without_https_in_their_own_files_are_connected() {
        let https = |mut x: crate::nginx::NginxSite| {
            x.ssl = true;
            x
        };
        let cfg = crate::nginx::NginxConfig {
            test_ok: true,
            test_output: String::new(),
            files: vec![],
            sites: vec![
                site("/etc/nginx/sites-enabled/default", &["stock.example.com", "_"]),
                site("/etc/nginx/sites-enabled/a", &["Example.com", "www.example.com"]),
                site("/etc/nginx/sites-enabled/b", &["done.example.com", "~^x\\.example\\.com$"]),
                https(site("/etc/nginx/sites-enabled/b", &["done.example.com"])),
                site("/etc/nginx/sites-enabled/c", &["other.test", "a.b.example.com"]),
            ],
            upstreams: vec![],
        };
        let d = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(
            waiting_for_https(&cfg, &d(&["example.com", "*.example.com"])),
            (d(&["example.com", "www.example.com"]), d(&["/etc/nginx/sites-enabled/a"]))
        );
        assert_eq!(
            waiting_for_https(&cfg, &d(&["done.example.com", "stock.example.com"])),
            (vec![], vec![])
        );
        assert_eq!(
            install_command("example.com", &d(&["example.com"]), false).unwrap(),
            "certbot install --non-interactive --nginx --cert-name example.com -d example.com --no-redirect"
        );
        assert!(install_command("x y", &d(&["example.com"]), true).is_err());
    }

    #[test]
    fn a_running_certbot_is_reported_as_busy() {
        assert!(is_busy("Another instance of Certbot is already running."));
        assert!(!is_busy("The requested nginx plugin does not appear to be installed"));
    }

    #[test]
    fn builds_renew_and_delete_commands() {
        assert_eq!(
            renew_command(None, RenewMode::DryRun).unwrap(),
            "certbot renew --non-interactive --no-random-sleep-on-renew --dry-run"
        );
        assert_eq!(
            renew_command(Some("shop.example.com"), RenewMode::Force).unwrap(),
            "certbot renew --non-interactive --no-random-sleep-on-renew --cert-name shop.example.com --force-renewal"
        );
        assert_eq!(
            delete_command("old.example.com-0001").unwrap(),
            "certbot delete --non-interactive --cert-name old.example.com-0001"
        );
        assert!(delete_command("--all").is_err());
        assert!(delete_command("a b").is_err());
        assert!(usage_check_command("x/../../etc").is_err());
        assert!(usage_check_command("shop.example.com")
            .unwrap()
            .contains("grep -RlF -- /etc/letsencrypt/live/shop.example.com/ /etc/nginx"));
    }

    fn site(file: &str, names: &[&str]) -> crate::nginx::NginxSite {
        crate::nginx::NginxSite {
            file: file.into(),
            line: 1,
            server_names: names.iter().map(|n| n.to_string()).collect(),
            listens: vec!["80".into()],
            ssl: false,
            ssl_certificate: None,
            root: None,
            redirect: None,
            locations: vec![],
        }
    }

    #[test]
    fn certbot_may_only_change_the_names_own_site_file() {
        let cfg = |sites: Vec<crate::nginx::NginxSite>| crate::nginx::NginxConfig {
            test_ok: true,
            test_output: String::new(),
            files: vec![],
            sites,
            upstreams: vec![],
        };
        let d = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let ok = cfg(vec![
            site("/etc/nginx/sites-enabled/default", &["_"]),
            site(
                "/etc/nginx/sites-enabled/stats.example.com",
                &["stats.example.com", "www.stats.example.com"],
            ),
        ]);
        assert_eq!(
            nginx_install_targets(&ok, &d(&["Stats.example.com", "www.stats.example.com"])).unwrap(),
            ["/etc/nginx/sites-enabled/stats.example.com"]
        );
        // Not served by any site: certbot would pick the default server.
        let e = nginx_install_targets(&ok, &d(&["new.example.com"])).unwrap_err();
        assert!(e.contains("no nginx site serves new.example.com"), "{e}");
        // Named in the stock default file: never edited.
        let in_default = cfg(vec![site("/etc/nginx/sites-enabled/default", &["_", "shop.example.com"])]);
        assert!(nginx_install_targets(&in_default, &d(&["shop.example.com"]))
            .unwrap_err()
            .contains("nginx's own files"));
        let conf_d = cfg(vec![site("/etc/nginx/conf.d/default.conf", &["a.example.com"])]);
        assert!(nginx_install_targets(&conf_d, &d(&["a.example.com"])).is_err());
        assert!(
            is_nginx_default_file("/etc/nginx/nginx.conf") && !is_nginx_default_file("/etc/nginx/sites-available/defaults.example.com")
        );
    }

    #[test]
    fn certificate_only_changes_no_web_server_file() {
        let mut r = req(&["stats.example.com"], CertMethod::Nginx);
        r.redirect = true;
        let only = issue_command_with(&r, false).unwrap();
        assert!(only.starts_with("certbot certonly --nginx -d stats.example.com"), "{only}");
        assert!(!only.contains("redirect"), "{only}");
        assert!(issue_command(&r).unwrap().starts_with("certbot --nginx") && issue_command(&r).unwrap().contains("--redirect"));
    }

    /// The in-use check finds a site nginx loads from outside /etc/nginx (here a
    /// fake `nginx -T`), lists each file once, and ignores other certificates.
    #[cfg(unix)]
    #[test]
    fn usage_check_asks_nginx_for_every_loaded_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("nginx");
        std::fs::write(
            &fake,
            "#!/bin/sh\ncat <<'EOF'\n# configuration file /etc/nginx/nginx.conf:\nhttp { include /opt/sites/*.conf; }\n\n# configuration file /opt/sites/stats.conf:\nserver {\n    ssl_certificate /etc/letsencrypt/live/stats.example.com/fullchain.pem;\n    ssl_certificate_key /etc/letsencrypt/live/stats.example.com/privkey.pem;\n}\n# configuration file /opt/sites/other.conf:\n    ssl_certificate /etc/letsencrypt/live/stats.example.com-0001/fullchain.pem;\nEOF\n",
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let run = |name: &str| {
            let o = std::process::Command::new("sh")
                .arg("-c")
                .arg(usage_check_command(name).unwrap())
                .env("PATH", format!("{}:/usr/bin:/bin", dir.path().display()))
                .output()
                .unwrap();
            assert!(o.status.success());
            String::from_utf8(o.stdout).unwrap()
        };
        assert_eq!(run("stats.example.com"), "/opt/sites/stats.conf\n");
        assert_eq!(run("stats.example.com-0001"), "/opt/sites/other.conf\n");
        assert_eq!(run("unused.example.com"), "");
    }

    // Runs the script meant for Linux servers through a local sh; Windows lacks the tools it reads.
    #[cfg(unix)]
    #[test]
    fn script_runs_under_sh() {
        let out = std::process::Command::new("sh").arg("-c").arg(STATUS_SCRIPT).output().unwrap();
        assert!(out.status.success());
    }
}
