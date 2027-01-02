//! Every parser of server output must survive whatever a server prints: empty or cut-off
//! output, stray separators, huge or negative numbers, odd bytes. A panic there would end
//! the whole engine call (or worse, a background loop), so feed them generated junk built
//! from the tokens their formats use and check none of them panics.

#![allow(clippy::drop_non_drop)]

use orbital_core::*;
use std::panic::{catch_unwind, AssertUnwindSafe};

type Check = (&'static str, Box<dyn Fn(&str)>);

/// Tokens the parsers split on or look for, plus values that break naive number handling.
const TOKENS: &[&str] = &[
    "",
    " ",
    "  ",
    "\t",
    "\n",
    "\n",
    "\n",
    "\r\n",
    "|",
    "||",
    ":",
    "=",
    ",",
    ";",
    "/",
    "-",
    "%",
    "@@",
    "@@exit",
    "@@size",
    "@@out",
    "@@err",
    "@@progress",
    "@@networks",
    "@@uses",
    "[",
    "]",
    "(",
    ")",
    "{",
    "}",
    "\"",
    "'",
    "0",
    "1",
    "-1",
    "42",
    "3.5",
    "1e9",
    "99999999999999999999999",
    "-99999999999999999999",
    "NaN",
    "inf",
    "é",
    "😀",
    "\u{0}",
    "\u{feff}",
    "MemTotal:",
    "kB",
    "cpu",
    "Status:",
    "active",
    "inactive",
    "failed",
    "running",
    "UID",
    "PID",
    "PPID",
    "root",
    "/dev/sda1",
    "/",
    "ALLOW",
    "DENY",
    "IN",
    "Anywhere",
    "(v6)",
    "Jail list:",
    "sshd",
    "Currently banned:",
    "Banned IP list:",
    "Certificate Name:",
    "Expiry Date:",
    "Domains:",
    "VALID:",
    "days)",
    "server_name",
    "listen",
    "location",
    "# configuration file",
    "server",
    "Inst",
    "Conf",
    "Remv",
    "Listing...",
    "upgradable",
    "LISTEN",
    "users:((",
    "pid=",
    "fd=",
    "*:22",
    "[::]:22",
    "127.0.0.1:80",
    "NAME=",
    "TYPE=",
    "SIZE=",
    "MOUNTPOINT=",
    "true",
    "false",
    "null",
    "{\"a\":1}",
    "[]",
    "key",
    "value",
    "#",
    "*",
    "@reboot",
    "0 3 * * *",
];

/// A small deterministic generator, so a failure can be reproduced from its seed.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn inputs() -> Vec<String> {
    let mut out: Vec<String> = TOKENS.iter().map(|t| t.to_string()).collect();
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for _ in 0..1500 {
        let len = rng.below(60);
        let s: String = (0..len).map(|_| TOKENS[rng.below(TOKENS.len())]).collect();
        // Also every cut-off point near the end, like output that stopped mid-line.
        let cut = s
            .char_indices()
            .nth(rng.below(s.chars().count().max(1)))
            .map(|(i, _)| i)
            .unwrap_or(0);
        out.push(s[..cut].to_string());
        out.push(s);
    }
    out
}

#[test]
fn parsers_never_panic_on_odd_output() {
    let now = chrono::Utc::now();
    let pms = [
        updates::PackageManager::Apt,
        updates::PackageManager::Dnf,
        updates::PackageManager::Yum,
    ];
    let checks: Vec<Check> = vec![
        ("agent::parse_status", Box::new(|s| drop(agent::parse_status(s)))),
        ("apps::parse_preflight", Box::new(|s| drop(apps::parse_preflight(s)))),
        ("backups::parse_list", Box::new(|s| drop(backups::parse_list(s)))),
        ("databases::parse_backup_path", Box::new(|s| drop(databases::parse_backup_path(s)))),
        ("databases::parse_redis_info", Box::new(|s| drop(databases::parse_redis_info(s)))),
        ("vpn::parse", Box::new(|s| drop(vpn::parse(s)))),
        ("caches::parse_memcached", Box::new(|s| drop(caches::parse_memcached(s)))),
        ("caches::parse_redis_settings", Box::new(|s| drop(caches::parse_redis_settings(s)))),
        (
            "cleanup::parse_size",
            Box::new(|s| {
                let _ = cleanup::parse_size(s);
            }),
        ),
        ("cleanup::parse_scan", Box::new(|s| drop(cleanup::parse_scan(s)))),
        ("deploy::parse_checkout", Box::new(|s| drop(deploy::parse_checkout(s)))),
        (
            "project::parse",
            Box::new(|s| drop(project::plan("/srv/x", &project::parse(s), &[]))),
        ),
        ("project::parse_check", Box::new(|s| drop(project::parse_check(s)))),
        ("project::parse_env", Box::new(|s| drop(project::parse_env(s)))),
        ("docker::parse_ps", Box::new(|s| drop(docker::parse_ps(s)))),
        ("docker::parse_stats", Box::new(|s| drop(docker::parse_stats(s)))),
        ("cron::parse_schedule", Box::new(|s| drop(cron::parse_schedule(s)))),
        ("cron::parse", Box::new(|s| drop(cron::parse(s)))),
        ("foldercompare::parse", Box::new(|s| drop(foldercompare::parse(s)))),
        ("disks::parse", Box::new(|s| drop(disks::parse(s)))),
        ("compare::parse", Box::new(|s| drop(compare::parse(s)))),
        ("diagnose::parse", Box::new(|s| drop(diagnose::parse(s)))),
        ("backupcheck::parse_list", Box::new(|s| drop(backupcheck::parse_list(s)))),
        ("autodeploy::parse_status", Box::new(|s| drop(autodeploy::parse_status(s)))),
        ("statuspage::parse", Box::new(|s| drop(statuspage::parse(s)))),
        ("confighistory::parse", Box::new(|s| drop(confighistory::parse(s)))),
        ("harden::parse_state", Box::new(|s| drop(harden::parse_state(s)))),
        ("fail2ban::parse_status", Box::new(|s| drop(fail2ban::parse_status(s)))),
        ("fail2ban::parse_jails_file", Box::new(|s| drop(fail2ban::parse_jails_file(s)))),
        ("fail2ban::parse_jail_options", Box::new(|s| drop(fail2ban::parse_jail_options(s)))),
        ("fail2ban::parse_protection", Box::new(|s| drop(fail2ban::parse_protection(s)))),
        ("kernel::parse_file", Box::new(|s| drop(kernel::parse_file(s)))),
        ("kernel::parse", Box::new(|s| drop(kernel::parse(s)))),
        ("firewall::parse_status", Box::new(|s| drop(firewall::parse_status(s)))),
        ("history::parse", Box::new(|s| drop(history::parse(s)))),
        ("connections::parse", Box::new(|s| drop(orbital_core::connections::parse(s)))),
        ("sudoers::parse", Box::new(|s| drop(orbital_core::sudoers::parse(s, s)))),
        ("dockercheck::analyze", Box::new(|s| drop(orbital_core::dockercheck::analyze(s)))),
        ("autoupdate::parse", Box::new(|s| drop(orbital_core::autoupdate::parse(s)))),
        ("netinfo::parse", Box::new(|s| drop(orbital_core::netinfo::parse(s)))),
        (
            "timeline::parse",
            Box::new(|s| {
                drop(orbital_core::timeline::parse(s, 24));
                drop(orbital_core::timeline::parse(
                    &format!("@@now 1 +0\n@@journal\n{s}\n@@kernel\n{s}\n@@signins\n{s}\n@@dpkg\n{s}\n@@dnf\n{s}\n@@files\n{s}"),
                    24,
                ));
            }),
        ),
        ("logins::parse", Box::new(|s| drop(logins::parse(s)))),
        (
            "hostlog::parse",
            Box::new(|s| {
                drop(orbital_core::hostlog::parse(s));
                drop(orbital_core::hostlog::parse(&format!(
                    "@@now 1766180000 +0000\n@@journal\n{s}\n@@authlog\n{s}\n@@keys\n{s}"
                )));
            }),
        ),
        ("filetools::parse_find", Box::new(|s| drop(filetools::parse_find(s)))),
        ("install::parse_plugins", Box::new(|s| drop(install::parse_plugins(s)))),
        ("metrics::parse_snapshot", Box::new(|s| drop(metrics::parse_snapshot(s)))),
        ("fileops::parse_search", Box::new(|s| drop(fileops::parse_search(s)))),
        ("trash::parse_list", Box::new(|s| drop(orbital_core::trash::parse_list(s)))),
        ("fileops::parse_sizes", Box::new(|s| drop(fileops::parse_sizes("/srv", s)))),
        ("fileops::parse_peek", Box::new(|s| drop(fileops::parse_peek("/srv/a.svg", s)))),
        ("fileops::parse_owner_facts", Box::new(|s| drop(fileops::parse_owner_facts(s)))),
        ("imageupdates::parse", Box::new(|s| drop(imageupdates::parse(s)))),
        ("images::parse", Box::new(|s| drop(images::parse(s)))),
        ("limits::parse_dropin", Box::new(|s| drop(limits::parse_dropin(s)))),
        ("logs::parse_files", Box::new(|s| drop(logs::parse_files(s)))),
        ("migrate::parse_preflight", Box::new(|s| drop(migrate::parse_preflight(s)))),
        ("traffic::parse_line", Box::new(|s| drop(traffic::parse_line(s, "f", "h")))),
        (
            "traffic::parse",
            Box::new(|s| {
                drop(traffic::parse(s));
                drop(traffic::parse(&format!(
                    "@@token t\n@@t file f\n{s}\n@@t conns\n{s}\n@@t nginx\n{s}"
                )));
            }),
        ),
        (
            "traffic::parse_time",
            Box::new(|s| {
                let _ = traffic::parse_time(s);
            }),
        ),
        ("keyaudit::parse", Box::new(|s| drop(keyaudit::parse(s)))),
        (
            "databases::parse_list",
            Box::new(|s| {
                for k in [databases::DbKind::Postgres, databases::DbKind::Mysql, databases::DbKind::Mongo] {
                    drop(databases::parse_list(k, s));
                }
            }),
        ),
        ("limits::parse_state", Box::new(|s| drop(limits::parse_state("a.service", s)))),
        ("procs::parse_detail", Box::new(|s| drop(procs::parse_detail(1, s)))),
        ("firewall::parse_rule_line", Box::new(|s| drop(firewall::parse_rule_line(1, s)))),
        ("packages::parse_holds", Box::new(|s| drop(packages::parse_holds(s)))),
        ("sftp::parse_listing", Box::new(|s| drop(sftp::parse_listing("/tmp", s)))),
        ("agent::parse_model_list", Box::new(|s| drop(agent::parse_model_list(s, s)))),
        ("agent::parse_test", Box::new(|s| drop(agent::parse_test(s, s)))),
        (
            "agent::parse_models",
            Box::new(|s| drop(agent::parse_models(agent::Provider::Openai, s))),
        ),
        (
            "ports::parse",
            Box::new(|s| {
                drop(ports::parse(s, true));
                drop(ports::parse(s, false));
            }),
        ),
        (
            "system::parse*",
            Box::new(|s| {
                drop(system::parse(s));
                drop(system::parse_hosts(s));
                drop(system::parse_boot(s));
            }),
        ),
        (
            "domain answers",
            Box::new(|s| {
                drop(domains::parse_rdap(s.as_bytes()));
                drop(domains::rdap_base(s.as_bytes(), "example.com"));
                drop(domains::clean_name(s));
            }),
        ),
        (
            "dns::parse_doh",
            Box::new(|s| drop(dns::parse_doh(s.as_bytes(), dns::RecordType::A))),
        ),
        (
            "explain::parse_answer",
            Box::new(|s| {
                drop(explain::parse_answer(agent::Provider::Claude, s));
                drop(explain::parse_answer(agent::Provider::Openai, s));
            }),
        ),
        (
            "json parsers",
            Box::new(|s| {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(s) {
                    drop(notify::parse_chats(&v));
                }
            }),
        ),
        ("procs::parse_list", Box::new(|s| drop(procs::parse_list(s)))),
        ("ports::parse_ss", Box::new(|s| drop(ports::parse_ss(s)))),
        ("ports::parse_lsof", Box::new(|s| drop(ports::parse_lsof(s)))),
        ("stacks::parse_list", Box::new(|s| drop(stacks::parse_list(s)))),
        ("services::parse_list", Box::new(|s| drop(services::parse_list(s)))),
        ("services::parse_show", Box::new(|s| drop(services::parse_show(s)))),
        ("services::parse_failed", Box::new(|s| drop(services::parse_failed(s)))),
        ("sysinfo::parse", Box::new(|s| drop(sysinfo::parse(s)))),
        ("sqlconsole::parse_csv", Box::new(|s| drop(sqlconsole::parse_csv(s)))),
        ("sqlconsole::parse_tsv", Box::new(|s| drop(sqlconsole::parse_tsv(s)))),
        ("sshd::parse", Box::new(|s| drop(sshd::parse(s)))),
        ("system::parse", Box::new(|s| drop(system::parse(s)))),
        ("tools::parse_detect", Box::new(|s| drop(tools::parse_detect(s)))),
        ("updates::parse", Box::new(|s| drop(updates::parse(s)))),
        ("terminal::parse_tmux_ls", Box::new(|s| drop(terminal::parse_tmux_ls(s)))),
        ("mosh::parse_ticket", Box::new(|s| drop(orbital_core::mosh::parse_ticket(s)))),
        (
            "firewalld::parse_status",
            Box::new(|s| drop(orbital_core::firewalld::parse_status(s, None, None))),
        ),
        ("uptime::parse_host_port", Box::new(|s| drop(uptime::parse_host_port(s)))),
        ("watch::parse_status", Box::new(|s| drop(watch::parse_status(s)))),
        ("usage::parse_processes", Box::new(|s| drop(usage::parse_processes(s)))),
        ("users::parse_list", Box::new(|s| drop(users::parse_list(s)))),
        ("website::parse_broken", Box::new(|s| drop(website::parse_broken(s)))),
        ("website::parse_probe", Box::new(|s| drop(website::parse_probe(s)))),
        ("webservers::parse_apache", Box::new(|s| drop(webservers::parse_apache(s)))),
        ("webservers::parse_haproxy", Box::new(|s| drop(webservers::parse_haproxy(s)))),
        ("nginx::parse_dump", Box::new(|s| drop(nginx::parse_dump(s, true)))),
        (
            "logsearch::parse",
            Box::new(|s| drop(logsearch::parse(s, logsearch::LogSource::Files))),
        ),
        ("secaudit::parse", Box::new(|s| drop(secaudit::parse(s, true)))),
        ("certbot::parse_status", Box::new(move |s| drop(certbot::parse_status(s, now)))),
        ("sshkeys::parse_authorized", Box::new(|s| drop(sshkeys::parse_authorized(s, &[])))),
        ("timers::parse_calendar", Box::new(|s| drop(timers::parse_calendar(s, 0)))),
        (
            "netcheck::summarize",
            Box::new(|s| {
                for c in [
                    netcheck::NetCheck::Ping,
                    netcheck::NetCheck::Dns,
                    netcheck::NetCheck::Port,
                    netcheck::NetCheck::Http,
                    netcheck::NetCheck::Trace,
                ] {
                    drop(netcheck::summarize(c, s, 1));
                }
            }),
        ),
        (
            "packages::parse_*",
            Box::new(move |s| {
                for pm in pms {
                    let list = packages::parse_list(pm, s);
                    drop(packages::parse_search(pm, s, &list));
                    drop(packages::parse_plan(pm, s));
                }
            }),
        ),
        (
            "findservers::parse_*",
            Box::new(|s| {
                drop(findservers::parse_tailscale(s));
                drop(findservers::parse_proxmox(&format!(
                    "@@proxmox\n@@list {s}\n@@vm 1 {s}\n@@ct 2 {s}"
                )));
            }),
        ),
        (
            "aisessions::parse_*",
            Box::new(|s| {
                drop(aisessions::parse_setup(s));
                drop(aisessions::parse_list(s));
                drop(aisessions::parse_list(&format!(
                    "now {s}\nhost {s}\npane %1|a|@1|1|1|claude|claude||{s}\n {s}\npane {s}"
                )));
            }),
        ),
        (
            "safeupdate::parse_*",
            Box::new(|s| {
                drop(safeupdate::parse_list(s));
                drop(safeupdate::parse_list(&format!("@@update\n{{\"id\":\"a\",\"project\":\"p\",\"service\":\"s\",\"image\":\"i\",\"from\":null,\"to\":null,\"at\":0,\"skipped\":[]}}\n@@e {s}")));
                drop(safeupdate::facts(s, s));
                drop(safeupdate::parse_look(&format!("@@uid 0\n{s}"), "p", "s"));
                let mut look = safeupdate::Look {
                    data: vec![safeupdate::DataDir {
                        path: "/a".into(),
                        label: "a".into(),
                        bytes: None,
                        problem: None,
                        shared_with: vec![],
                    }],
                    ..Default::default()
                };
                safeupdate::apply_sizes(&mut look, &format!("@@size 0 {s}\n@@old\n{s}"));
                let facts = safeupdate::ImageFacts {
                    version: Some(s.into()),
                    created: Some(s.into()),
                    source: Some(s.into()),
                    ..Default::default()
                };
                drop(releasenotes::origin(s, &facts));
                drop(releasenotes::page(s, None));
                let release = [serde_json::json!({ "tag_name": s, "body": s, "published_at": s })];
                drop(releasenotes::between(&release, s, &facts, &facts));
            }),
        ),
    ];
    let all = inputs();
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let mut failures = Vec::new();
    for (name, f) in &checks {
        for input in &all {
            if catch_unwind(AssertUnwindSafe(|| f(input))).is_err() {
                failures.push(format!("{name} panicked on {input:?}"));
                break;
            }
        }
    }
    std::panic::set_hook(prev);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
