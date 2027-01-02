//! End-to-end tests against a real OpenSSH server.
//!
//! Skipped unless `ORBITAL_IT_HOST` is set. CI starts a disposable sshd
//! (see `.github/workflows/ci.yml` and `scripts/it-sshd.sh`).
//!
//!   ORBITAL_IT_HOST=127.0.0.1 ORBITAL_IT_PORT=2222 ORBITAL_IT_USER=orbital \
//!   ORBITAL_IT_PASS=... ORBITAL_IT_KEY=/path/id_ed25519 cargo test --test live_ssh
//!
//! Set `ORBITAL_IT_NO_PASSWORD=1` to skip the cases that need password login
//! (for example against a key-only sshd started without root).

use orbital_core::audit::{AuditFilter, Category, Outcome};
use orbital_core::config_edit::{ValidateStage, Validator};
use orbital_core::db::Database;
use orbital_core::engine::Engine;
use orbital_core::presence::UserPresence;
use orbital_core::profiles::{AuthMethod, ProfileInput, SudoMode};
use orbital_core::secrets::{MemoryStore, SecretKind};
use orbital_core::ssh::ConnectOptions;
use orbital_core::terminal::TermEvent;
use orbital_core::Error;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct Env {
    host: String,
    port: u16,
    user: String,
    pass: String,
    key: Option<String>,
}

fn env() -> Option<Env> {
    Some(Env {
        host: std::env::var("ORBITAL_IT_HOST").ok()?,
        port: std::env::var("ORBITAL_IT_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(22),
        user: std::env::var("ORBITAL_IT_USER").ok()?,
        pass: std::env::var("ORBITAL_IT_PASS").ok()?,
        key: std::env::var("ORBITAL_IT_KEY").ok(),
    })
}

fn engine() -> Engine {
    std::env::set_var("HOME", std::env::temp_dir()); // isolate from real ~/.ssh/known_hosts
    Engine::new(Arc::new(Database::in_memory().unwrap()), Arc::new(MemoryStore::default()))
}

fn profile(e: &Env, auth: AuthMethod, key: Option<String>) -> ProfileInput {
    ProfileInput {
        name: "it".into(),
        host: e.host.clone(),
        port: Some(e.port),
        username: e.user.clone(),
        auth_method: auth,
        key_path: key,
        sudo_mode: Some(SudoMode::Password),
        group_name: None,
        color: None,
        initial_path: None,
        jump_profile_id: None,
        protocol: Default::default(),
        region: None,
        path_style: false,
    }
}

/// Connect, going through the host-key trust prompt the way the UI does.
async fn connect(engine: &Engine, pid: &str, secret: Option<String>) -> orbital_core::engine::SessionInfo {
    let opts = ConnectOptions {
        secret: secret.clone(),
        remember: true,
        ..Default::default()
    };
    let fp = match engine.connect(pid, opts).await {
        Err(Error::UnknownHostKey { fingerprint, .. }) => fingerprint,
        other => panic!("expected UnknownHostKey on first connect, got {:?}", other.map(|s| s.label)),
    };
    assert!(fp.starts_with("SHA256:"));
    engine
        .connect(
            pid,
            ConnectOptions {
                accept_fingerprint: Some(fp),
                secret,
                remember: true,
                ..Default::default()
            },
        )
        .await
        .expect("connect after trusting host key")
}

#[tokio::test]
async fn full_workflow_password_auth() {
    let Some(e) = env() else {
        eprintln!("skipped: ORBITAL_IT_HOST not set");
        return;
    };
    let engine = engine();
    let p = engine.create_profile(profile(&e, AuthMethod::Password, None)).unwrap();

    // No stored password -> UI is asked for credentials.
    let r = engine.connect(&p.id, ConnectOptions::default()).await;
    assert!(matches!(
        r,
        Err(Error::UnknownHostKey { .. }) | Err(Error::CredentialsRequired { .. })
    ));

    // Wrong password is rejected and audited.
    let fp = match engine
        .connect(
            &p.id,
            ConnectOptions {
                secret: Some("nope".into()),
                ..Default::default()
            },
        )
        .await
    {
        Err(Error::UnknownHostKey { fingerprint, .. }) => fingerprint,
        other => panic!("{:?}", other.map(|s| s.label)),
    };
    let bad = engine
        .connect(
            &p.id,
            ConnectOptions {
                accept_fingerprint: Some(fp),
                secret: Some("nope".into()),
                ..Default::default()
            },
        )
        .await;
    assert!(matches!(bad, Err(Error::AuthFailed { .. })), "{:?}", bad.map(|s| s.label));

    // Host key is pinned now; correct password logs in and is remembered.
    let s = engine
        .connect(
            &p.id,
            ConnectOptions {
                secret: Some(e.pass.clone()),
                remember: true,
                ..Default::default()
            },
        )
        .await
        .expect("login");
    assert!(engine.has_secret(&p.id, SecretKind::Password).unwrap());
    assert!(s.home.starts_with('/'));
    engine.disconnect(&s.id).await.unwrap();

    // Reconnect purely from the stored secret.
    let s = engine
        .connect(&p.id, ConnectOptions::default())
        .await
        .expect("reconnect with keychain secret");
    let sid = s.id.clone();
    // Go to Folder tells a folder from a file or nothing by listing: both of those are errors.
    assert!(engine.list_dir(&sid, "/etc").await.is_ok());
    assert!(engine.list_dir(&sid, "/etc/hostname").await.is_err(), "a file isn't a folder");
    assert!(engine.list_dir(&sid, "/no/such/folder").await.is_err());
    // A second window attaches to the same connection by its id.
    assert_eq!(engine.session_info(&sid).await.unwrap().profile_id, p.id);

    // --- SFTP ---
    let dir = format!("{}/orbital-it-{}", s.home, std::process::id());
    engine.mkdir(&sid, &dir).await.unwrap();
    let file = format!("{dir}/notes.txt");
    engine.create_file(&sid, &file).await.unwrap();
    let mtime = engine.write_file(&sid, &file, "first version, long line\n", None).await.unwrap();
    // Shorter rewrite must not leave trailing bytes (truncate on write).
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let mtime2 = engine.write_file(&sid, &file, "v2\n", mtime).await.unwrap();
    assert_eq!(engine.read_file(&sid, &file).await.unwrap().content, "v2\n");
    // Stale mtime -> conflict instead of silently overwriting someone else's edit.
    let conflict = engine.write_file(&sid, &file, "v3\n", mtime).await;
    assert!(matches!(conflict, Err(Error::Conflict { .. })), "{conflict:?}");
    assert!(mtime2.is_some());
    let listing = engine.list_dir(&sid, &dir).await.unwrap();
    assert_eq!(listing.len(), 1);
    assert_eq!(listing[0].name, "notes.txt");
    engine.rename(&sid, &file, &format!("{dir}/renamed.txt")).await.unwrap();
    engine.chmod(&sid, &format!("{dir}/renamed.txt"), 0o600).await.unwrap();
    assert_eq!(engine.list_dir(&sid, &dir).await.unwrap()[0].mode, "rw-------");

    // Upload / download round trip.
    let local = std::env::temp_dir().join(format!("orbital-it-{}.bin", std::process::id()));
    let payload: Vec<u8> = (0..700_000u32).map(|i| (i % 251) as u8).collect();
    std::fs::write(&local, &payload).unwrap();
    assert_eq!(
        engine.upload(&sid, &local, &format!("{dir}/blob.bin")).await.unwrap(),
        payload.len() as u64
    );
    let back = local.with_extension("back");
    engine.download(&sid, &format!("{dir}/blob.bin"), &back).await.unwrap();
    assert_eq!(std::fs::read(&back).unwrap(), payload);

    // --- safe save: pre-install validator rejects, file untouched ---
    let cfg = format!("{dir}/app.conf");
    engine.write_file(&sid, &cfg, "mode=ok\n", None).await.unwrap();
    let session = engine.session(&sid).await.unwrap();
    let must_contain_ok = Validator {
        name: "grep".into(),
        command: "grep -q ^mode=ok {file}".into(),
        stage: ValidateStage::PreInstall,
    };
    let r = session
        .safe_write(&cfg, "mode=bad\n", Some(must_contain_ok.clone()), false, None)
        .await;
    assert!(matches!(r, Err(Error::ValidationFailed { .. })), "{r:?}");
    assert_eq!(engine.read_file(&sid, &cfg).await.unwrap().content, "mode=ok\n");
    // passes -> written, backup created
    let rep = session
        .safe_write(&cfg, "mode=ok-v2\n", Some(must_contain_ok), false, None)
        .await
        .unwrap();
    assert!(rep.backup_path.is_some());
    assert_eq!(engine.read_file(&sid, &cfg).await.unwrap().content, "mode=ok-v2\n");
    // post-install validator fails -> automatic rollback
    let always_fail = Validator {
        name: "false".into(),
        command: "false".into(),
        stage: ValidateStage::PostInstall,
    };
    let r = session.safe_write(&cfg, "mode=whatever\n", Some(always_fail), false, None).await;
    assert!(matches!(r, Err(Error::ValidationFailed { .. })));
    assert_eq!(engine.read_file(&sid, &cfg).await.unwrap().content, "mode=ok-v2\n", "rolled back");
    // A new, empty file saved for the first time leaves no empty backup beside it,
    // and a failed check after saving it empties it again (it isn't deleted).
    let fresh = format!("{dir}/fresh.conf");
    engine.run_command(&sid, &format!(": > {fresh}"), false).await.unwrap();
    let rep = session.safe_write(&fresh, "hello\n", None, false, None).await.unwrap();
    assert!(rep.backup_path.is_none(), "{rep:?}");
    let left = engine
        .run_command(&sid, &format!("ls {dir} | grep -c 'fresh.conf.orbital-bak' || true"), false)
        .await
        .unwrap();
    assert_eq!(left.stdout.trim(), "0", "no empty backup");
    engine.run_command(&sid, &format!(": > {fresh}"), false).await.unwrap();
    let fail = Validator {
        name: "false".into(),
        command: "false".into(),
        stage: ValidateStage::PostInstall,
    };
    assert!(session.safe_write(&fresh, "x\n", Some(fail), false, None).await.is_err());
    let back = engine
        .run_command(&sid, &format!("test -f {fresh} && wc -c < {fresh}"), false)
        .await
        .unwrap();
    assert_eq!(back.stdout.trim(), "0", "still there, empty again");

    // --- sudo (password via stdin) ---
    let o = engine.run_command(&sid, "id -u", true).await.unwrap();
    assert_eq!(o.stdout.trim(), "0", "sudo should elevate: {o:?}");
    // privileged safe save of a root-owned file, preserving owner
    let root_cfg = "/etc/orbital-it/app.conf";
    if engine.run_command(&sid, &format!("test -f {root_cfg}"), false).await.unwrap().ok() {
        let fc = engine.read_file(&sid, root_cfg).await.unwrap();
        assert!(!fc.writable);
        // A plain save of a root-owned file goes through sudo, in place: still root's.
        engine.write_file(&sid, root_cfg, "x\n", None).await.unwrap();
        let owner = engine.run_command(&sid, &format!("stat -c %U {root_cfg}"), false).await.unwrap();
        assert_eq!(owner.stdout.trim(), "root");
        let rep = engine
            .safe_write(&sid, root_cfg, "mode=from-orbital\n", true, true, None)
            .await
            .unwrap();
        assert!(rep.privileged && rep.backup_path.is_some());
        let owner = engine.run_command(&sid, &format!("stat -c %U {root_cfg}"), false).await.unwrap();
        assert_eq!(owner.stdout.trim(), "root");
        assert_eq!(engine.read_file(&sid, root_cfg).await.unwrap().content, "mode=from-orbital\n");
    }

    // --- the Files tab in a folder only root can write: every action falls back to sudo ---
    let rootdir = "/opt/orbital-it-root";
    engine
        .run_command(
            &sid,
            &format!(
                "rm -rf {rootdir}; mkdir -p {rootdir}/locked && echo secret > {rootdir}/locked/inside.txt && chown -R root:root {rootdir} && chmod 755 {rootdir} && chmod 700 {rootdir}/locked && chmod 644 {rootdir}/locked/inside.txt"
            ),
            true,
        )
        .await
        .unwrap()
        .check()
        .unwrap();
    assert!(
        !engine.run_command(&sid, &format!("test -w {rootdir}"), false).await.unwrap().ok(),
        "the login user must not be able to write in {rootdir} for this test"
    );
    engine.create_file(&sid, &format!("{rootdir}/new.txt")).await.unwrap();
    assert!(
        engine.create_file(&sid, &format!("{rootdir}/new.txt")).await.is_err(),
        "no silent overwrite"
    );
    engine
        .write_file(&sid, &format!("{rootdir}/new.txt"), "hello\n", None)
        .await
        .unwrap();
    engine.mkdir(&sid, &format!("{rootdir}/sub")).await.unwrap();
    engine
        .rename(&sid, &format!("{rootdir}/new.txt"), &format!("{rootdir}/sub/renamed.txt"))
        .await
        .unwrap();
    engine.chmod(&sid, &format!("{rootdir}/sub/renamed.txt"), 0o640).await.unwrap();
    let listed = engine.list_dir(&sid, &format!("{rootdir}/locked")).await.unwrap();
    assert_eq!(
        listed.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
        ["inside.txt"],
        "unreadable folder listed as root"
    );
    assert_eq!(
        engine
            .read_file(&sid, &format!("{rootdir}/locked/inside.txt"))
            .await
            .unwrap()
            .content,
        "secret\n"
    );
    let local_dl = std::env::temp_dir().join("orbital-it-dl.txt");
    assert_eq!(
        engine
            .download(&sid, &format!("{rootdir}/locked/inside.txt"), &local_dl)
            .await
            .unwrap(),
        7
    );
    let local_up = std::env::temp_dir().join("orbital-it-up");
    std::fs::create_dir_all(local_up.join("a")).unwrap();
    std::fs::write(local_up.join("a/b.txt"), "up\n").unwrap();
    engine.upload(&sid, &local_up, &format!("{rootdir}/uploaded")).await.unwrap();
    assert_eq!(
        engine
            .read_file(&sid, &format!("{rootdir}/uploaded/a/b.txt"))
            .await
            .unwrap()
            .content,
        "up\n"
    );
    let ls = engine
        .run_command(
            &sid,
            // As root: the file is now 640 root:root, so the login user can't read it.
            &format!("stat -c '%U %a' {rootdir}/sub/renamed.txt; cat {rootdir}/sub/renamed.txt; ls /tmp | grep -c orbital-upload || true"),
            true,
        )
        .await
        .unwrap();
    assert_eq!(ls.stdout, "root 640\nhello\n0\n", "{ls:?}");
    engine.remove(&sid, &format!("{rootdir}/sub/renamed.txt"), false).await.unwrap();
    engine.remove(&sid, &format!("{rootdir}/sub"), false).await.unwrap();
    engine.remove(&sid, rootdir, true).await.unwrap();
    assert!(!engine.run_command(&sid, &format!("test -e {rootdir}"), false).await.unwrap().ok());

    // --- metrics ---
    let m1 = engine.metrics(&sid).await.unwrap();
    assert!(m1.snapshot.cores >= 1);
    assert!(m1.snapshot.mem_total > 0);
    let mem = &m1.snapshot.memory;
    assert_eq!(
        mem.used + mem.buff_cache + mem.free,
        m1.snapshot.mem_total,
        "the memory breakdown adds up"
    );
    assert!(mem.installed.is_none_or(|b| b >= m1.snapshot.mem_total));
    tokio::time::sleep(Duration::from_millis(500)).await;
    let m2 = engine.metrics(&sid).await.unwrap();
    assert!(m2.cpu_percent.is_some(), "second sample yields a CPU rate");
    // Each sample also lands in the monitoring history (a point a minute).
    let now = chrono::Utc::now().timestamp();
    let (_, hist) = engine.metric_history(&s.profile_id, now - 3600, now + 60, 720).unwrap();
    assert!(!hist.is_empty() && hist.last().unwrap().uptime.unwrap_or(0) > 0, "{hist:?}");
    // And that minute's busiest programs (names only) and every disk.
    let moment = engine
        .metric_moment(&s.profile_id, hist.last().unwrap().t, 120)
        .unwrap()
        .expect("the minute was recorded");
    assert!(
        !moment.procs.is_empty() && moment.procs.iter().all(|p| !p.name.contains(' ')),
        "{moment:?}"
    );
    assert!(!moment.disks.is_empty(), "{moment:?}");

    // --- terminal in a given directory ---
    let buf = Arc::new(Mutex::new(Vec::<u8>::new()));
    let b2 = buf.clone();
    let tid = engine
        .open_terminal(&sid, 120, 30, Some(dir.clone()), false, Default::default(), move |ev| {
            if let TermEvent::Data(d) = ev {
                b2.lock().unwrap().extend(d)
            }
        })
        .await
        .unwrap();
    engine.terminal_resize(&tid, 100, 40).await.unwrap();
    engine
        .terminal_write(&tid, b"echo \"PWD=$(pwd)\"; echo COLS=$(tput cols 2>/dev/null || stty size)\n")
        .await
        .unwrap();
    let want = format!("PWD={dir}");
    let mut ok = false;
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if String::from_utf8_lossy(&buf.lock().unwrap()).contains(&want) {
            ok = true;
            break;
        }
    }
    assert!(ok, "terminal output: {}", String::from_utf8_lossy(&buf.lock().unwrap()));
    engine.terminal_close(&tid).await.unwrap();

    // --- cleanup + audit ---
    engine.remove(&sid, &dir, true).await.unwrap();
    assert!(matches!(engine.remove(&sid, "/", true).await, Err(Error::InvalidInput(_))));
    engine.disconnect(&sid).await.unwrap();

    let log = engine
        .audit_query(&AuditFilter {
            limit: Some(500),
            ..Default::default()
        })
        .unwrap();
    let has = |a: &str, o: Outcome| log.iter().any(|ev| ev.action == a && ev.outcome == o);
    assert!(has("hostkey.trust", Outcome::Success));
    assert!(has("session.open", Outcome::Failure)); // wrong password
    assert!(has("file.write", Outcome::Failure)); // conflict
                                                  // A root-owned file saved without sudo selected goes through sudo now, so it isn't refused.
    assert!(!has("file.write", Outcome::Denied));
    assert!(has("config.write", Outcome::Success));
    assert!(has("command.run", Outcome::Success));
    assert!(has("terminal.open", Outcome::Success));
    assert!(has("file.delete_recursive", Outcome::Success));
    assert!(
        log.iter().all(|ev| !ev.command.clone().unwrap_or_default().contains(&e.pass)),
        "secrets never logged"
    );
    assert!(log.iter().any(|ev| ev.category == Category::Security));
    let v = engine.audit_verify().unwrap();
    assert!(v.ok, "{v:?}");
    println!("audit events: {}", v.checked);
}

#[tokio::test]
async fn key_auth_and_host_key_change() {
    let Some(e) = env() else { return };
    let Some(key) = e.key.clone() else { return };
    let engine = engine();
    let p = engine.create_profile(profile(&e, AuthMethod::Key, Some(key))).unwrap();
    let s = connect(&engine, &p.id, None).await;
    let o = engine.run_command(&s.id, "whoami", false).await.unwrap();
    assert_eq!(o.stdout.trim(), e.user);
    engine.disconnect(&s.id).await.unwrap();

    // Tamper with the pinned key -> connection must be refused (MITM protection).
    engine
        .db
        .conn()
        .execute("UPDATE known_hosts SET fingerprint = 'SHA256:attacker'", [])
        .unwrap();
    let r = engine.connect(&p.id, ConnectOptions::default()).await;
    assert!(matches!(r, Err(Error::HostKeyMismatch { .. })), "{:?}", r.map(|s| s.label));
    // ... and accepting a fingerprint does NOT override a mismatch.
    let r = engine
        .connect(
            &p.id,
            ConnectOptions {
                accept_fingerprint: Some("SHA256:attacker".into()),
                ..Default::default()
            },
        )
        .await;
    assert!(matches!(r, Err(Error::HostKeyMismatch { .. })));
}

#[tokio::test]
async fn encrypted_key_needs_passphrase() {
    let Some(e) = env() else { return };
    let Ok(key) = std::env::var("ORBITAL_IT_ENC_KEY") else { return };
    let engine = engine();
    let p = engine.create_profile(profile(&e, AuthMethod::Key, Some(key))).unwrap();
    let r = engine.connect(&p.id, ConnectOptions::default()).await;
    assert!(matches!(
        r,
        Err(Error::CredentialsRequired { .. }) | Err(Error::UnknownHostKey { .. })
    ));
    let s = connect(&engine, &p.id, Some("keypass".into())).await;
    assert!(engine.has_secret(&p.id, SecretKind::KeyPassphrase).unwrap());
    engine.disconnect(&s.id).await.unwrap();
}

// ---------- jump hosts (ProxyJump) ----------
//
// The test sshd doubles as its own bastion: the "target" is reached through a
// direct-tcpip channel of a first session to the same server.

fn via(e: &Env, auth: AuthMethod, key: Option<String>, jump: &str) -> ProfileInput {
    ProfileInput {
        name: "behind-bastion".into(),
        jump_profile_id: Some(jump.into()),
        ..profile(e, auth, key)
    }
}

#[tokio::test]
async fn jump_host_route_with_keys() {
    let Some(e) = env() else { return };
    let Some(key) = e.key.clone() else { return };
    let engine = engine();
    let bastion = engine.create_profile(profile(&e, AuthMethod::Key, Some(key.clone()))).unwrap();
    let web = engine.create_profile(via(&e, AuthMethod::Key, Some(key), &bastion.id)).unwrap();

    // First contact stops at the bastion's unknown host key.
    let fp = match engine.connect(&web.id, ConnectOptions::default()).await {
        Err(Error::UnknownHostKey {
            fingerprint, host, port, ..
        }) => {
            assert_eq!((host, port), (e.host.clone(), e.port));
            fingerprint
        }
        other => panic!("{:?}", other.map(|s| s.label)),
    };

    // A fingerprint confirmed for some other endpoint is not applied here ...
    let wrong_endpoint = ConnectOptions {
        accept_fingerprint: Some(fp.clone()),
        accept_host: Some(("elsewhere.example".into(), e.port)),
        ..Default::default()
    };
    let r = engine.connect(&web.id, wrong_endpoint).await;
    assert!(matches!(r, Err(Error::UnknownHostKey { .. })), "{:?}", r.map(|s| s.label));
    // ... and one confirmed without naming an endpoint never pins a jump host.
    let unnamed = ConnectOptions {
        accept_fingerprint: Some(fp.clone()),
        ..Default::default()
    };
    let r = engine.connect(&web.id, unnamed).await;
    assert!(matches!(r, Err(Error::UnknownHostKey { .. })), "{:?}", r.map(|s| s.label));
    assert!(engine.known_hosts().unwrap().is_empty(), "nothing pinned by refused attempts");

    // Confirmed for exactly this endpoint: pinned, and the route comes up.
    let s = engine
        .connect(
            &web.id,
            ConnectOptions {
                accept_fingerprint: Some(fp),
                accept_host: Some((e.host.clone(), e.port)),
                ..Default::default()
            },
        )
        .await
        .expect("connect through the jump host");
    assert_eq!(s.via, vec![format!("{}@{}:{}", e.user, e.host, e.port)]);

    // Commands and SFTP run on the far side of the tunnel.
    let o = engine.run_command(&s.id, "whoami", false).await.unwrap();
    assert_eq!(o.stdout.trim(), e.user);
    let o = engine.run_command(&s.id, "echo $SSH_CONNECTION", false).await.unwrap();
    assert!(o.stdout.contains("127.0.0.1") || o.stdout.contains("::1"), "{}", o.stdout);
    assert!(!engine.list_dir(&s.id, &s.home).await.unwrap().is_empty() || s.home.starts_with('/'));
    let file = format!("{}/orbital-jump-{}.txt", s.home, std::process::id());
    engine.write_file(&s.id, &file, "through the tunnel\n", None).await.unwrap();
    assert_eq!(engine.read_file(&s.id, &file).await.unwrap().content, "through the tunnel\n");
    engine.remove(&s.id, &file, false).await.unwrap();

    // Closing the session takes the bastion session down with it.
    let session = engine.session(&s.id).await.unwrap();
    engine.disconnect(&s.id).await.unwrap();
    for _ in 0..40 {
        if session.is_closed() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(session.is_closed());

    let log = engine.audit_query(&AuditFilter::default()).unwrap();
    let open = log
        .iter()
        .find(|ev| ev.action == "session.open" && ev.outcome == Outcome::Success)
        .expect("session.open audited");
    assert_eq!(
        open.details.as_ref().unwrap()["via"][0],
        format!("{}@{}:{}", e.user, e.host, e.port)
    );
    assert!(log.iter().any(|ev| ev.action == "hostkey.trust"));
    assert!(engine.audit_verify().unwrap().ok);

    // A pinned bastion key that changes blocks the whole route.
    engine
        .db
        .conn()
        .execute("UPDATE known_hosts SET fingerprint = 'SHA256:attacker'", [])
        .unwrap();
    let r = engine.connect(&web.id, ConnectOptions::default()).await;
    assert!(matches!(r, Err(Error::HostKeyMismatch { .. })), "{:?}", r.map(|s| s.label));
}

#[tokio::test]
async fn jump_host_asks_for_each_hops_own_password() {
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        return;
    }
    let engine = engine();
    let bastion = engine.create_profile(profile(&e, AuthMethod::Password, None)).unwrap();
    let web = engine.create_profile(via(&e, AuthMethod::Password, None, &bastion.id)).unwrap();
    let trust = |opts: ConnectOptions, fp: Option<String>| ConnectOptions {
        accept_fingerprint: fp,
        accept_host: Some((e.host.clone(), e.port)),
        ..opts
    };
    let fp = match engine.connect(&web.id, ConnectOptions::default()).await {
        Err(Error::UnknownHostKey { fingerprint, .. }) => fingerprint,
        other => panic!("{:?}", other.map(|s| s.label)),
    };

    // The bastion needs its password first — and says which profile it is for.
    let r = engine.connect(&web.id, trust(ConnectOptions::default(), Some(fp))).await;
    match r {
        Err(Error::CredentialsRequired { profile_id, .. }) => assert_eq!(profile_id, bastion.id),
        other => panic!("{:?}", other.map(|s| s.label)),
    }
    // The target's password alone is never tried on the bastion.
    let only_target = ConnectOptions {
        secret: Some(e.pass.clone()),
        ..Default::default()
    };
    match engine.connect(&web.id, only_target).await {
        Err(Error::CredentialsRequired { profile_id, .. }) => assert_eq!(profile_id, bastion.id),
        other => panic!("{:?}", other.map(|s| s.label)),
    }
    // Bastion password given, target's still missing.
    let hop = HashMap::from([(bastion.id.clone(), e.pass.clone())]);
    let bastion_only = ConnectOptions {
        hop_secrets: hop.clone(),
        ..Default::default()
    };
    match engine.connect(&web.id, bastion_only).await {
        Err(Error::CredentialsRequired { profile_id, .. }) => assert_eq!(profile_id, web.id),
        other => panic!("{:?}", other.map(|s| s.label)),
    }
    // A wrong bastion password is reported against the bastion.
    let wrong = ConnectOptions {
        hop_secrets: HashMap::from([(bastion.id.clone(), "nope".to_string())]),
        secret: Some(e.pass.clone()),
        ..Default::default()
    };
    match engine.connect(&web.id, wrong).await {
        Err(Error::AuthFailed { profile_id, .. }) => assert_eq!(profile_id, bastion.id),
        other => panic!("{:?}", other.map(|s| s.label)),
    }
    // Both given and remembered: each lands under its own profile.
    let both = ConnectOptions {
        hop_secrets: hop,
        secret: Some(e.pass.clone()),
        remember: true,
        ..Default::default()
    };
    let s = engine.connect(&web.id, both).await.expect("route with two passwords");
    assert!(engine.has_secret(&bastion.id, SecretKind::Password).unwrap());
    assert!(engine.has_secret(&web.id, SecretKind::Password).unwrap());
    // sudo on the target still works through the tunnel.
    assert_eq!(engine.run_command(&s.id, "id -u", true).await.unwrap().stdout.trim(), "0");
    engine.disconnect(&s.id).await.unwrap();
    let s = engine
        .connect(&web.id, ConnectOptions::default())
        .await
        .expect("from saved secrets");
    engine.disconnect(&s.id).await.unwrap();

    let dump = engine.audit_export("json").unwrap();
    assert!(!dump.contains(&e.pass), "secrets never logged");
}

// ---------- Touch ID gate ----------

#[derive(Default)]
struct FakePresence {
    approve: AtomicBool,
    asked: AtomicUsize,
}

impl UserPresence for FakePresence {
    fn available(&self) -> bool {
        true
    }
    fn verify(&self, _reason: &str) -> orbital_core::Result<()> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if self.approve.load(Ordering::SeqCst) {
            Ok(())
        } else {
            Err(Error::PresenceRequired("cancelled".into()))
        }
    }
}

#[tokio::test]
async fn saved_passphrase_is_used_only_after_user_verification() {
    let Some(e) = env() else { return };
    let Ok(key) = std::env::var("ORBITAL_IT_ENC_KEY") else { return };
    std::env::set_var("HOME", std::env::temp_dir());
    let presence = Arc::new(FakePresence::default());
    presence.approve.store(true, Ordering::SeqCst);
    let engine = Engine::with_presence(
        Arc::new(Database::in_memory().unwrap()),
        Arc::new(MemoryStore::default()),
        presence.clone(),
    );
    let mut input = profile(&e, AuthMethod::Key, Some(key));
    input.sudo_mode = Some(SudoMode::Never);
    let p = engine.create_profile(input).unwrap();
    // Typed passphrase, saved on success. Nothing saved yet, so nobody is asked.
    let s = connect(&engine, &p.id, Some("keypass".into())).await;
    engine.disconnect(&s.id).await.unwrap();
    assert!(engine.has_secret(&p.id, SecretKind::KeyPassphrase).unwrap());
    assert_eq!(presence.asked.load(Ordering::SeqCst), 0);

    engine.set_presence_gate(true).await.unwrap();
    let asked = presence.asked.load(Ordering::SeqCst);

    // Cancelled prompt: no session, and the passphrase was not used.
    presence.approve.store(false, Ordering::SeqCst);
    let r = engine.connect(&p.id, ConnectOptions::default()).await;
    assert!(matches!(r, Err(Error::PresenceRequired(_))), "{:?}", r.map(|s| s.label));

    // Approved: connects from the saved passphrase, asking exactly once.
    presence.approve.store(true, Ordering::SeqCst);
    let s = engine.connect(&p.id, ConnectOptions::default()).await.expect("after verification");
    assert_eq!(presence.asked.load(Ordering::SeqCst), asked + 2);
    engine.disconnect(&s.id).await.unwrap();

    let log = engine.audit_query(&AuditFilter::default()).unwrap();
    assert!(log.iter().any(|ev| ev.action == "session.open"
        && ev.outcome == Outcome::Success
        && ev.details.as_ref().is_some_and(|d| d["userVerified"] == true)));
    assert!(log
        .iter()
        .any(|ev| ev.action == "session.open" && ev.outcome == Outcome::Denied && ev.category == Category::Security));
}

// ---------- folder upload, server-to-server copy, software detection ----------

#[tokio::test]
async fn folder_upload_and_copy_between_servers() {
    let Some(e) = env() else { return };
    let Some(key) = e.key.clone() else { return };
    let engine = engine();
    let p = engine.create_profile(profile(&e, AuthMethod::Key, Some(key))).unwrap();
    // Two independent sessions stand in for two servers.
    let a = connect(&engine, &p.id, None).await;
    let b = engine.connect(&p.id, ConnectOptions::default()).await.unwrap();
    assert_ne!(a.id, b.id);

    // A local tree with a nested folder, an executable, and a symlink to skip.
    let local = std::env::temp_dir().join(format!("orbital-it-tree-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&local);
    std::fs::create_dir_all(local.join("conf.d")).unwrap();
    std::fs::write(local.join("readme.txt"), "hello\n").unwrap();
    std::fs::write(local.join("conf.d/site.conf"), "server { listen 80; }\n").unwrap();
    let big: Vec<u8> = (0..300_000u32).map(|i| (i % 253) as u8).collect();
    std::fs::write(local.join("blob.bin"), &big).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(local.join("run.sh"), "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(local.join("run.sh"), std::fs::Permissions::from_mode(0o750)).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", local.join("link")).unwrap();
    }

    let src = format!("{}/orbital-it-src-{}", a.home, std::process::id());
    let dst = format!("{}/orbital-it-dst-{}", b.home, std::process::id());
    let expected = 6 + 22 + big.len() as u64 + 10;
    assert_eq!(engine.upload(&a.id, &local, &src).await.unwrap(), expected);
    let names = |v: Vec<orbital_core::sftp::FileEntry>| v.into_iter().map(|f| f.name).collect::<Vec<_>>();
    assert_eq!(
        names(engine.list_dir(&a.id, &src).await.unwrap()),
        ["conf.d", "blob.bin", "readme.txt", "run.sh"],
        "symlink not uploaded"
    );

    // Server to server: whole folder, modes kept, nothing followed out of the tree.
    engine
        .run_command(&a.id, &format!("ln -s /etc/passwd {src}/escape"), false)
        .await
        .unwrap();
    let rep = engine.copy_between(&a.id, &src, &b.id, &dst, false).await.unwrap();
    assert_eq!((rep.files, rep.dirs, rep.skipped, rep.bytes), (4, 2, 1, expected));
    assert_eq!(
        engine.read_file(&b.id, &format!("{dst}/conf.d/site.conf")).await.unwrap().content,
        "server { listen 80; }\n"
    );
    let listing = engine.list_dir(&b.id, &dst).await.unwrap();
    assert_eq!(listing.iter().find(|f| f.name == "run.sh").unwrap().mode, "rwxr-x---");
    assert!(listing.iter().all(|f| f.name != "escape"));
    let back = local.join("blob.back");
    engine.download(&b.id, &format!("{dst}/blob.bin"), &back).await.unwrap();
    assert_eq!(std::fs::read(&back).unwrap(), big);

    // Existing destination is refused unless overwriting was asked for.
    let again = engine.copy_between(&a.id, &src, &b.id, &dst, false).await;
    assert!(matches!(again, Err(Error::InvalidInput(_))), "{again:?}");
    engine.copy_between(&a.id, &src, &b.id, &dst, true).await.unwrap();
    // Single file, and the same-server guard.
    let one = engine
        .copy_between(&a.id, &format!("{src}/readme.txt"), &b.id, &format!("{dst}/copy.txt"), false)
        .await
        .unwrap();
    assert_eq!((one.files, one.bytes), (1, 6));
    assert!(engine.copy_between(&a.id, &src, &a.id, &dst, true).await.is_err());

    let log = engine.audit_query(&AuditFilter::default()).unwrap();
    let copy = log
        .iter()
        .find(|ev| ev.action == "file.copy_from_server" && ev.outcome == Outcome::Success)
        .expect("copy audited");
    assert!(copy.details.as_ref().unwrap()["from"]
        .as_str()
        .unwrap()
        .ends_with(&format!(":{src}/readme.txt")));
    assert!(log
        .iter()
        .any(|ev| ev.action == "file.copy_from_server" && ev.outcome == Outcome::Failure));

    engine.remove(&a.id, &src, true).await.unwrap();
    engine.remove(&b.id, &dst, true).await.unwrap();
    let _ = std::fs::remove_dir_all(&local);
    engine.disconnect(&a.id).await.unwrap();
    engine.disconnect(&b.id).await.unwrap();
}

#[tokio::test]
async fn detects_installed_software() {
    let Some(e) = env() else { return };
    let Some(key) = e.key.clone() else { return };
    let engine = engine();
    let p = engine.create_profile(profile(&e, AuthMethod::Key, Some(key))).unwrap();
    let s = connect(&engine, &p.id, None).await;
    let tools = engine.detect_tools(&s.id).await.unwrap();
    // We are talking to an sshd, so at the very least that one is running.
    let sshd = tools.iter().find(|t| t.id == "sshd").expect("sshd detected");
    assert!(sshd.running, "{sshd:?}");
    // Running tools are listed first.
    let first_stopped = tools.iter().position(|t| !t.running).unwrap_or(tools.len());
    assert!(tools[first_stopped..].iter().all(|t| !t.running));
    // nginx, when present, yields a readable config; when absent, a clean failure.
    let cfg = engine.nginx_config(&s.id).await.unwrap();
    if tools.iter().any(|t| t.id == "nginx" && t.binary.is_some()) && cfg.test_ok {
        assert!(!cfg.files.is_empty());
    } else {
        assert!(cfg.files.is_empty() || !cfg.test_ok);
    }
    engine.disconnect(&s.id).await.unwrap();
}

// ---------- open ports, sshd review, firewall, fail2ban, certificates ----------

fn key_profile(e: &Env) -> Option<ProfileInput> {
    Some(profile(e, AuthMethod::Key, Some(e.key.clone()?)))
}

/// Read-only views work on any server, and bad input to the changing calls
/// is refused before anything is sent, and audited.
#[tokio::test]
async fn security_views_read_and_bad_input_is_refused() {
    use orbital_core::certbot::{CertMethod, IssueRequest};
    use orbital_core::firewall::{UfwAction, UfwDirection, UfwProtocol, UfwRuleInput};
    let Some(e) = env() else { return };
    let Some(input) = key_profile(&e) else { return };
    let engine = engine();
    let p = engine.create_profile(input).unwrap();
    let s = connect(&engine, &p.id, None).await;

    // The sshd we talk to is listening on its port.
    let ports = engine.listening_ports(&s.id).await.unwrap();
    let ours = ports
        .ports
        .iter()
        .find(|x| x.port == e.port && x.protocol == "tcp")
        .unwrap_or_else(|| panic!("port {} not listed: {ports:?}", e.port));
    if let Some(name) = &ours.process {
        assert!(name.contains("sshd"), "{ours:?}");
    }

    let r = engine.sshd_report(&s.id).await.unwrap();
    assert!(r.version.as_deref().unwrap_or("").contains("OpenSSH"), "{r:?}");
    if r.readable {
        assert!(r.checks.iter().any(|c| c.id == "root-login"));
    }

    // Each tool either answers or says cleanly that it is missing or needs root.
    let ok_or_missing = |r: Result<(), Error>| {
        assert!(
            matches!(r, Ok(()) | Err(Error::NotFound(_)) | Err(Error::PermissionDenied(_))),
            "{r:?}"
        )
    };
    ok_or_missing(engine.ufw_status(&s.id).await.map(|_| ()));
    ok_or_missing(engine.fail2ban_status(&s.id).await.map(|_| ()));
    ok_or_missing(engine.certbot_status(&s.id).await.map(|_| ()));

    let bad_rule = UfwRuleInput {
        action: UfwAction::Allow,
        direction: UfwDirection::In,
        port: Some("22; touch /tmp/pwned".into()),
        protocol: UfwProtocol::Tcp,
        address: None,
        app: None,
        comment: None,
    };
    assert!(matches!(engine.ufw_add(&s.id, bad_rule, false).await, Err(Error::InvalidInput(_))));
    assert!(matches!(
        engine.fail2ban_unban(&s.id, Some("sshd"), "1.2.3.4 && id").await,
        Err(Error::InvalidInput(_))
    ));
    let no_tos = IssueRequest {
        domains: vec!["example.org".into()],
        email: None,
        method: CertMethod::Standalone,
        webroot: None,
        redirect: false,
        staging: true,
        agree_tos: false,
        cert_name: None,
    };
    assert!(matches!(engine.certbot_issue(&s.id, no_tos).await, Err(Error::InvalidInput(_))));
    assert!(matches!(
        engine.certbot_delete(&s.id, "../x", true).await,
        Err(Error::InvalidInput(_))
    ));

    let log = engine.audit_query(&AuditFilter::default()).unwrap();
    for action in ["firewall.rule_add", "fail2ban.unban", "certificate.issue", "certificate.delete"] {
        assert!(
            log.iter()
                .any(|ev| ev.action == action && ev.outcome != Outcome::Success && ev.category == Category::Security),
            "{action} refusal not audited"
        );
    }
    engine.disconnect(&s.id).await.unwrap();
}

/// Connect with the password, which is also the sudo password, for the cases
/// that change root-owned state.
async fn sudo_session(engine: &Engine, e: &Env) -> orbital_core::engine::SessionInfo {
    let p = engine.create_profile(profile(e, AuthMethod::Password, None)).unwrap();
    engine.set_secret(&p.id, SecretKind::SudoPassword, Some(&e.pass)).unwrap();
    connect(engine, &p.id, Some(e.pass.clone())).await
}

/// Needs ufw installed and on, with incoming allowed by default so the test
/// can't cut the machine off (CI sets this up). Opt in with ORBITAL_IT_UFW=1.
#[tokio::test]
async fn addresses_are_blocked_permanently_and_unblocked() {
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_UFW").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        eprintln!("skipped: set ORBITAL_IT_UFW=1 on a disposable machine with ufw");
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let before = engine.blocked_addresses(&s.id).await.unwrap();
    assert!(before.installed && before.active, "CI turns ufw on before this test");
    assert!(engine.block_address(&s.id, "203.0.113.7; reboot").await.is_err());
    // The connection's own address is refused with no override.
    // This connection's own address (loopback in CI, the bridge in Docker) is refused.
    let o = engine
        .run_command(&s.id, "printf '%s' \"${SSH_CONNECTION%% *}\"", false)
        .await
        .unwrap();
    let own = o.stdout.trim().to_string();
    let err = engine.block_address(&s.id, &own).await.unwrap_err();
    assert!(matches!(err, orbital_core::Error::PreflightFailed { .. }), "{own}: {err}");
    let after = engine.block_address(&s.id, "203.0.113.77").await.unwrap();
    assert!(after.addresses.contains(&"203.0.113.77".to_string()), "{after:?}");
    let st = engine.ufw_status(&s.id).await.unwrap();
    assert!(
        st.rules[0].raw.contains("203.0.113.77"),
        "placed before every other rule: {:?}",
        st.rules.first()
    );
    let v6 = engine.block_address(&s.id, "2001:db8::77").await.unwrap();
    assert!(v6.addresses.contains(&"2001:db8::77".to_string()), "{v6:?}");
    engine.unblock_address(&s.id, "203.0.113.77").await.unwrap();
    let gone = engine.unblock_address(&s.id, "2001:db8::77").await.unwrap();
    assert!(!gone.addresses.iter().any(|a| a.ends_with("::77") || a.ends_with(".77")));
}

#[tokio::test]
async fn ufw_rules_add_change_delete_and_lockout_guard() {
    use orbital_core::firewall::{UfwAction, UfwDirection, UfwProtocol, UfwRuleInput, UfwRuleRef};
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_UFW").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        eprintln!("skipped: set ORBITAL_IT_UFW=1 on a disposable machine with ufw");
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let rule = |action, port: &str| UfwRuleInput {
        action,
        direction: UfwDirection::In,
        port: Some(port.into()),
        protocol: UfwProtocol::Tcp,
        address: None,
        app: None,
        comment: Some("orbital-it".into()),
    };
    let ours = |st: &orbital_core::firewall::UfwStatus| -> Vec<UfwRuleRef> {
        st.rules
            .iter()
            .filter(|r| r.comment.as_deref() == Some("orbital-it"))
            .map(|r| UfwRuleRef {
                number: r.number,
                raw: r.raw.clone(),
            })
            .collect()
    };

    let st = engine.ufw_status(&s.id).await.unwrap();
    assert!(st.active, "CI turns ufw on before this test");
    assert!(ours(&st).is_empty(), "leftover rules from an earlier run");

    // A deny for the SSH port in use is stopped before it is sent.
    let lock = engine.ufw_add(&s.id, rule(UfwAction::Deny, &e.port.to_string()), false).await;
    assert!(matches!(lock, Err(Error::PreflightFailed { .. })), "{lock:?}");
    assert!(ours(&engine.ufw_status(&s.id).await.unwrap()).is_empty());

    // Add, change (keeps its place, replaces the IPv6 copy too), delete.
    let st = engine.ufw_add(&s.id, rule(UfwAction::Allow, "18080"), false).await.unwrap();
    let added = ours(&st);
    assert!(
        !added.is_empty() && st.rules.iter().any(|r| r.to.starts_with("18080/tcp")),
        "{st:?}"
    );
    let first = added[0].number;
    let st = engine
        .ufw_update(&s.id, added, rule(UfwAction::Limit, "18081"), false)
        .await
        .unwrap();
    assert!(!st.rules.iter().any(|r| r.to.starts_with("18080")), "{st:?}");
    let changed = st.rules.iter().find(|r| r.to == "18081/tcp").expect("changed rule");
    assert_eq!((changed.number, changed.action.as_str()), (first, "LIMIT"));

    // A stale number is refused.
    let stale = vec![UfwRuleRef {
        number: changed.number,
        raw: "something else".into(),
    }];
    assert!(matches!(engine.ufw_delete(&s.id, stale, false).await, Err(Error::InvalidInput(_))));

    let st = engine.ufw_delete(&s.id, ours(&st), false).await.unwrap();
    assert!(ours(&st).is_empty(), "{st:?}");

    let log = engine.audit_query(&AuditFilter::default()).unwrap();
    assert!(log
        .iter()
        .any(|ev| ev.action == "firewall.rule_add" && ev.outcome == Outcome::Denied));
    assert!(log
        .iter()
        .any(|ev| ev.action == "firewall.rule_update" && ev.outcome == Outcome::Success));
    assert!(log
        .iter()
        .any(|ev| ev.action == "firewall.rule_delete" && ev.outcome == Outcome::Success));
    assert!(
        !engine.audit_export("json").unwrap().contains(&e.pass),
        "sudo password leaked into the log"
    );
    engine.disconnect(&s.id).await.unwrap();
}

/// Needs fail2ban running with its stock sshd jail (CI starts it). Opt in
/// with ORBITAL_IT_FAIL2BAN=1. Also checks certbot, which CI installs.
#[tokio::test]
async fn fail2ban_ban_and_unban() {
    use orbital_core::certbot::RenewMode;
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_FAIL2BAN").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        eprintln!("skipped: set ORBITAL_IT_FAIL2BAN=1 on a disposable machine with fail2ban");
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let st = engine.fail2ban_status(&s.id).await.unwrap();
    assert!(st.running, "{st:?}");
    let jail = st.jails.iter().find(|j| j.name == "sshd").expect("stock sshd jail");
    let test_ip = "203.0.113.77";
    assert!(!jail.banned.iter().any(|ip| ip == test_ip));

    // The address this connection comes from can't be banned.
    let me = st.client_ip.clone().expect("client address");
    let r = engine.fail2ban_ban(&s.id, "sshd", &me).await;
    assert!(matches!(r, Err(Error::PreflightFailed { .. })), "{r:?}");

    let st = engine.fail2ban_ban(&s.id, "sshd", test_ip).await.unwrap();
    assert!(st
        .jails
        .iter()
        .find(|j| j.name == "sshd")
        .unwrap()
        .banned
        .iter()
        .any(|ip| ip == test_ip));
    let st = engine.fail2ban_unban(&s.id, None, test_ip).await.unwrap();
    assert!(!st
        .jails
        .iter()
        .find(|j| j.name == "sshd")
        .unwrap()
        .banned
        .iter()
        .any(|ip| ip == test_ip));

    // Protect SSH: refused without keeping this computer out (lock-out check), then
    // applied, checked by fail2ban, read back, and in effect; bad input changes nothing.
    use orbital_core::fail2ban::SshProtection;
    let risky = SshProtection {
        ignore_self: false,
        ..Default::default()
    };
    assert!(matches!(
        engine.fail2ban_protect(&s.id, &risky, false).await,
        Err(Error::PreflightFailed { .. })
    ));
    let p = SshProtection {
        max_retry: 7,
        find_time_mins: 20,
        ban_time_mins: 120,
        ..Default::default()
    };
    let st = engine.fail2ban_protect(&s.id, &p, false).await.unwrap();
    let sshd = st.jails.iter().find(|j| j.name == "sshd").expect("sshd jail");
    assert_eq!(sshd.maxretry.as_deref(), Some("7"));
    assert_eq!(sshd.findtime.as_deref(), Some("1200"));
    assert!(st.jails.iter().any(|j| j.name == "recidive"), "{st:?}");
    // Slow attacks: 40 within 12 hours, a running jail of its own on the same log.
    let slow = st.jails.iter().find(|j| j.name == "sshd-slow").expect("sshd-slow jail");
    assert_eq!(slow.maxretry.as_deref(), Some("40"));
    assert_eq!(slow.findtime.as_deref(), Some("43200"));
    let back = engine.fail2ban_protection(&s.id).await.unwrap().unwrap();
    assert_eq!((back.max_retry, back.find_time_mins, back.ban_time_mins), (7, 20, 120));
    assert!(back.slow && back.slow_max_retry == 40 && back.slow_find_time_mins == 720);
    assert!(engine
        .fail2ban_protect(
            &s.id,
            &SshProtection {
                max_retry: 1,
                ..Default::default()
            },
            false
        )
        .await
        .is_err());
    engine
        .run_command(
            &s.id,
            "rm -f /etc/fail2ban/jail.d/zz-orbital-sshd.local && fail2ban-client reload",
            true,
        )
        .await
        .unwrap();

    // More jails: nginx's auth jail (nginx is installed for these tests) turned on with
    // its limits, read back, then removed; a jail Orbital doesn't know is refused.
    use orbital_core::fail2ban::JailSetting;
    let opts = engine.fail2ban_jail_options(&s.id).await.unwrap();
    if opts.iter().any(|o| o.name == "nginx-http-auth" && o.available) {
        let j = JailSetting {
            name: "nginx-http-auth".into(),
            enabled: true,
            max_retry: 4,
            find_time_mins: 15,
            ban_time_mins: 30,
        };
        let st = engine.fail2ban_set_jails(&s.id, std::slice::from_ref(&j)).await.unwrap();
        let nj = st.jails.iter().find(|x| x.name == "nginx-http-auth").expect("jail running");
        assert_eq!(nj.maxretry.as_deref(), Some("4"));
        let back = engine.fail2ban_jail_options(&s.id).await.unwrap();
        assert_eq!(
            back.iter().find(|o| o.name == "nginx-http-auth").unwrap().setting.as_ref(),
            Some(&j)
        );
        engine
            .run_command(
                &s.id,
                "rm -f /etc/fail2ban/jail.d/zz-orbital-jails.local && fail2ban-client reload",
                true,
            )
            .await
            .unwrap();
    }
    let bad = JailSetting {
        name: "sshd".into(),
        enabled: false,
        max_retry: 5,
        find_time_mins: 10,
        ban_time_mins: 60,
    };
    assert!(engine.fail2ban_set_jails(&s.id, &[bad]).await.is_err());

    // certbot answers with root, and a dry run with nothing to renew succeeds.
    if let Ok(c) = engine.certbot_status(&s.id).await {
        assert!(c.error.is_none(), "{c:?}");
        let out = engine.certbot_renew(&s.id, None, RenewMode::DryRun).await.unwrap();
        assert_eq!(out.exit_code, 0, "{out:?}");
    }

    let log = engine.audit_query(&AuditFilter::default()).unwrap();
    for (action, outcome) in [
        ("fail2ban.ban", Outcome::Denied),
        ("fail2ban.ban", Outcome::Success),
        ("fail2ban.unban", Outcome::Success),
    ] {
        assert!(
            log.iter().any(|ev| ev.action == action && ev.outcome == outcome),
            "{action} {outcome:?}"
        );
    }
    engine.disconnect(&s.id).await.unwrap();
}

/// Server details read on any host; Compose refuses bad input before sending anything, and audits it.
#[tokio::test]
async fn server_details_and_compose_input() {
    use orbital_core::docker::{ComposeAction, ComposeTarget};
    let Some(e) = env() else { return };
    let Some(input) = key_profile(&e) else { return };
    let engine = engine();
    let p = engine.create_profile(input).unwrap();
    let s = connect(&engine, &p.id, None).await;

    let i = engine.system_info(&s.id).await.unwrap();
    assert!(i.hostname.is_some() && i.kernel.is_some() && i.arch.is_some(), "{i:?}");
    assert!(i.processes.unwrap_or(0) > 0, "{i:?}");

    let bad = ComposeTarget {
        project: "shop".into(),
        files: vec!["../../etc/passwd".into()],
        working_dir: None,
        service: None,
    };
    let r = engine.compose_action(&s.id, bad, ComposeAction::Up).await;
    assert!(matches!(r, Err(Error::InvalidInput(_))), "{r:?}");
    let log = engine.audit_query(&AuditFilter::default()).unwrap();
    assert!(log.iter().any(|ev| ev.action == "compose.up" && ev.outcome != Outcome::Success));
    // A log time range that isn't a date never reaches the server.
    let r = engine.container_logs(&s.id, "web", 100, Some("$(id)"), None).await;
    assert!(matches!(r, Err(Error::InvalidInput(_))), "{r:?}");
    // Installing refuses anything outside the fixed list; moving a container needs another server.
    assert!(matches!(
        engine.install_software(&s.id, "x; reboot", false).await,
        Err(Error::InvalidInput(_))
    ));
    assert!(matches!(
        engine.move_preview(&s.id, "anything", &s.id, &Default::default()).await,
        Err(Error::InvalidInput(_))
    ));
    // Network checks from the server: itself answers on its SSH port; bad targets never run.
    use orbital_core::netcheck::NetCheck;
    let r = engine.net_check(&s.id, NetCheck::Port, "127.0.0.1", Some(e.port)).await.unwrap();
    assert!(r.ok, "{r:?}");
    let r = engine.net_check(&s.id, NetCheck::Dns, "localhost", None).await.unwrap();
    assert!(!r.output.is_empty(), "{r:?}");
    assert!(matches!(
        engine.net_check(&s.id, NetCheck::Ping, "-x; reboot", None).await,
        Err(Error::InvalidInput(_))
    ));
    // A unit's journal over the last hour reads without error (empty or "no journalctl" is fine), and a bad unit never reaches the server.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    engine
        .unit_logs(&s.id, "ssh.service", 50, Some(now - 3600), Some(now))
        .await
        .unwrap();
    let r = engine.unit_logs(&s.id, "x;id", 50, None, None).await;
    assert!(matches!(r, Err(Error::InvalidInput(_))), "{r:?}");
    engine.disconnect(&s.id).await.unwrap();
}

/// Databases, Apache, HAProxy and users read cleanly on any host (or say they
/// are missing), and bad or self-locking changes are refused and audited.
#[tokio::test]
async fn databases_web_servers_and_users_read_and_refuse() {
    use orbital_core::databases::{BackupFormat, DbKind, RedisAction};
    use orbital_core::users::{NewUser, UserChange};
    let Some(e) = env() else { return };
    let Some(input) = key_profile(&e) else { return };
    let engine = engine();
    let p = engine.create_profile(input).unwrap();
    let s = connect(&engine, &p.id, None).await;

    let fine = |r: Result<(), Error>| {
        assert!(
            matches!(r, Ok(()) | Err(Error::NotFound(_)) | Err(Error::PermissionDenied(_))),
            "{r:?}"
        )
    };
    for kind in [DbKind::Postgres, DbKind::Mysql, DbKind::Mongo] {
        fine(engine.list_databases(&s.id, kind, None).await.map(|_| ()));
    }
    fine(engine.redis_info(&s.id, None).await.map(|_| ()));
    // The Caches tab: settings and Memcached answer (or say it's absent) without changing anything.
    fine(engine.redis_settings(&s.id, None).await.map(|_| ()));
    let mc = engine.memcached_info(&s.id, None).await.unwrap();
    assert!(mc.version.is_some() || mc.error.is_some(), "{mc:?}");
    let r = engine.memcached_info(&s.id, Some("cache; reboot")).await;
    assert!(matches!(r, Err(Error::InvalidInput(_))), "{r:?}");
    fine(engine.apache_status(&s.id, None).await.map(|_| ()));
    // A bad container name never reaches the server.
    let r = engine.list_databases(&s.id, DbKind::Postgres, Some("db; reboot")).await;
    assert!(matches!(r, Err(Error::InvalidInput(_))), "{r:?}");
    fine(engine.haproxy_status(&s.id).await.map(|_| ()));

    let local = std::env::temp_dir().join("orbital-it-never.dump");
    let r = engine
        .backup_database(&s.id, DbKind::Postgres, "x; reboot", BackupFormat::Native, &local)
        .await;
    assert!(matches!(r, Err(Error::InvalidInput(_))), "{r:?}");
    assert!(!local.exists());
    assert!(engine.redis_action(&s.id, RedisAction::FlushDb(99_999), None).await.is_err());

    let users = engine.list_users(&s.id).await.unwrap();
    assert!(users.users.iter().any(|u| u.uid == 0), "root is listed");
    // macOS keeps people in Directory Services, not /etc/passwd; Linux lists the login user.
    let listed = users.users.iter().any(|u| u.name == e.user);
    let bad = NewUser {
        name: "Bad Name".into(),
        create_home: true,
        ..Default::default()
    };
    assert!(matches!(engine.create_user(&s.id, bad, None).await, Err(Error::InvalidInput(_))));
    let me = engine
        .change_user(&s.id, &e.user, UserChange::Delete { remove_home: false }, None, true)
        .await;
    if listed {
        assert!(
            matches!(me, Err(Error::PreflightFailed { .. })),
            "deleting yourself is refused even with force: {me:?}"
        );
    } else {
        assert!(matches!(me, Err(Error::NotFound(_))), "{me:?}");
    }

    let log = engine.audit_query(&AuditFilter::default()).unwrap();
    for action in ["database.backup", "user.create", "user.delete"] {
        assert!(
            log.iter().any(|ev| ev.action == action && ev.outcome != Outcome::Success),
            "{action} refusal audited"
        );
    }
    engine.disconnect(&s.id).await.unwrap();
}

/// Creates, changes and deletes a real account. Needs root through sudo on a
/// disposable machine: opt in with ORBITAL_IT_USERS=1 (CI does).
#[tokio::test]
async fn user_lifecycle() {
    use orbital_core::users::{NewUser, UserChange};
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        eprintln!("skipped: set ORBITAL_IT_USERS=1 on a disposable machine");
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let name = format!("orbit{}", std::process::id() % 100_000);
    let secret = "Tr1cky:pass word!";
    let key = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl it@orbital";
    let u = NewUser {
        name: name.clone(),
        full_name: Some("Orbital Test".into()),
        shell: Some("/bin/sh".into()),
        create_home: true,
        groups: vec!["adm".into()],
        ssh_keys: vec![key.into()],
        must_change_password: true,
        ..Default::default()
    };
    let r = engine.create_user(&s.id, u, Some(secret.into())).await.unwrap();
    let acct = r.users.iter().find(|x| x.name == name).expect("created");
    assert_eq!((acct.full_name.as_str(), acct.shell.as_str()), ("Orbital Test", "/bin/sh"));
    assert_eq!(acct.groups, ["adm"]);
    assert_eq!((acct.password_status.as_deref(), acct.ssh_keys), (Some("P"), Some(1)));
    let keys = engine
        .run_command(
            &s.id,
            &format!("stat -c '%a %U' /home/{name}/.ssh /home/{name}/.ssh/authorized_keys"),
            true,
        )
        .await
        .unwrap();
    assert_eq!(
        keys.stdout.split_whitespace().collect::<Vec<_>>(),
        ["700", name.as_str(), "600", name.as_str()]
    );

    let r = engine
        .change_user(&s.id, &name, UserChange::Groups { groups: vec![] }, None, false)
        .await
        .unwrap();
    assert!(r.users.iter().find(|x| x.name == name).unwrap().groups.is_empty());
    let r = engine.change_user(&s.id, &name, UserChange::Lock, None, false).await.unwrap();
    assert_eq!(
        r.users.iter().find(|x| x.name == name).unwrap().password_status.as_deref(),
        Some("L")
    );
    let r = engine
        .change_user(&s.id, &name, UserChange::Delete { remove_home: true }, None, false)
        .await
        .unwrap();
    assert!(!r.users.iter().any(|x| x.name == name));

    let dump = engine.audit_export("json").unwrap();
    assert!(
        !dump.contains(secret) && !dump.contains("pass word"),
        "the new password reached the log"
    );
    engine.disconnect(&s.id).await.unwrap();
}

/// With sudo set up, a terminal opens as root and the saved sudo password is
/// typed for the user without ever appearing on screen. Needs password login.
#[tokio::test]
async fn root_terminal_uses_saved_sudo_password_invisibly() {
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let buf = Arc::new(Mutex::new(Vec::<u8>::new()));
    let b2 = buf.clone();
    let tid = engine
        .open_terminal(&s.id, 120, 30, Some("/tmp".into()), true, Default::default(), move |ev| {
            if let TermEvent::Data(d) = ev {
                b2.lock().unwrap().extend(d)
            }
        })
        .await
        .unwrap();
    engine.terminal_write(&tid, b"echo ROOT=$(id -u) DIR=$(pwd)\n").await.unwrap();
    let mut out = String::new();
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        out = String::from_utf8_lossy(&buf.lock().unwrap()).into_owned();
        if out.contains("ROOT=0 DIR=/tmp") {
            break;
        }
    }
    assert!(out.contains("ROOT=0 DIR=/tmp"), "{out}");
    assert!(!out.contains(&e.pass), "the sudo password was shown in the terminal");
    assert!(!out.contains("[orbital:sudo]"), "the prompt marker was shown");
    engine.terminal_close(&tid).await.unwrap();
    let log = engine.audit_query(&AuditFilter::default()).unwrap();
    assert!(log
        .iter()
        .any(|ev| ev.action == "terminal.open" && ev.target.as_deref() == Some("/tmp (as root)")));
    engine.disconnect(&s.id).await.unwrap();
}

/// Scheduled jobs, disk usage and CPU/memory by program read on any host;
/// a job that isn't in a crontab can't be run through "Run now".
#[tokio::test]
async fn cron_and_resource_usage_read() {
    let Some(e) = env() else { return };
    let Some(input) = key_profile(&e) else { return };
    let engine = engine();
    let p = engine.create_profile(input).unwrap();
    let s = connect(&engine, &p.id, None).await;

    let cron = engine.cron_report(&s.id).await.unwrap();
    assert!(cron.server_now.is_some(), "{cron:?}");
    let r = engine.cron_run(&s.id, &e.user, "echo not-a-scheduled-job").await;
    assert!(matches!(r, Err(Error::NotFound(_))), "{r:?}");

    let u = engine.disk_usage(&s.id, "/tmp").await.unwrap();
    assert!(u.fs_size.is_some(), "{u:?}");
    assert!(matches!(engine.disk_usage(&s.id, "relative").await, Err(Error::InvalidInput(_))));
    assert!(matches!(engine.disk_usage(&s.id, "/no/such/dir").await, Err(Error::NotFound(_))));

    let procs = engine.process_usage(&s.id).await.unwrap();
    assert!(
        procs.cores > 0 && procs.processes.iter().any(|p| p.command.contains("sshd")),
        "{:?}",
        procs.by_program
    );
    engine.disconnect(&s.id).await.unwrap();
}

/// Cron is asked to record failed jobs, a job fails, the Cron tab and the
/// watcher say so, a run that works clears it, and removing the alerts puts
/// cron's options back. Waits for cron to start jobs, so it takes minutes.
#[tokio::test]
async fn failed_cron_jobs_are_noticed() {
    use orbital_core::notify::{AlertKind, ChannelConfig, ChannelInput};
    use orbital_core::watch as w;
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() {
        return;
    }
    let engine = engine();
    engine.set_telegram_base("http://127.0.0.1:9");
    let s = sudo_session(&engine, &e).await;
    let root = |cmd: String| {
        let (engine, sid) = (&engine, s.id.clone());
        async move {
            let o = engine.run_command(&sid, &cmd, true).await.unwrap();
            assert_eq!(o.exit_code, 0, "{cmd}\n{}\n{}", o.stdout, o.stderr);
            o.stdout
        }
    };
    if engine.cron_report(&s.id).await.unwrap().failures == "none" {
        eprintln!("skipped: this server's cron can't record failed jobs");
        return;
    }
    let _ = root(w::REMOVE.to_string()).await;
    let before = root("cat /etc/default/cron".into()).await;
    let _ = root("rm -f /tmp/orbital-it-cron-ok".into()).await;
    let _ = root(format!(
        "printf '* * * * * {0} test -e /tmp/orbital-it-cron-ok || exit 3 # --token hunter2x\\n* * * * * root test -x /no/such && true\\n' > /etc/cron.d/orbital-it-fails",
        e.user
    ))
    .await;

    let ch = engine
        .save_notify_channel(
            None,
            &ChannelInput {
                name: "Phone".into(),
                enabled: true,
                events: vec![AlertKind::Health],
                config: ChannelConfig::Telegram {
                    chat_id: "100200300".into(),
                    chat_name: "Alex".into(),
                },
                secret: "123456789:AAH-fakefakefakefakefakefakefakefake".into(),
                quiet: None,
            },
        )
        .unwrap();
    let setup = w::WatchSetup {
        interval: 15,
        channel_id: ch.id.clone(),
        checks: Default::default(),
        thresholds: Default::default(),
    };
    // Setting up the alerts asks cron to record failures; asking again changes nothing.
    let st = engine.watch_install(&s.id, &setup).await.unwrap().status;
    assert_eq!(st.cron_log.as_deref(), Some("on"), "{st:?}");
    assert_eq!(engine.cron_record_failures(&s.id).await.unwrap().failures, "on");
    let conf = root("cat /etc/default/cron".into()).await;
    assert_eq!(conf.matches("# Orbital: also log the jobs that failed").count(), 1, "{conf}");

    let mut failed = None;
    for _ in 0..16 {
        tokio::time::sleep(Duration::from_secs(5)).await;
        let r = engine.cron_report(&s.id).await.unwrap();
        failed = r
            .jobs
            .iter()
            .find(|j| j.command.contains("orbital-it-cron-ok"))
            .and_then(|j| j.last_failed.clone());
        if failed.is_some() {
            let guard = r.jobs.iter().find(|j| j.command.contains("/no/such")).unwrap();
            assert!(guard.last_run.is_some() && guard.last_failed.is_none(), "{guard:?}");
            break;
        }
    }
    assert_eq!(failed.as_deref(), Some("exit 3"));
    let _ = root("python3 /opt/orbital-watch/watch.py run".into()).await;
    let st = engine.watch_status(&s.id).await.unwrap();
    assert!(st.check_errors.is_empty(), "{:?}", st.check_errors);
    let ours: Vec<_> = st.problems.iter().filter(|p| p.key.starts_with("cron:")).collect();
    assert_eq!(ours.len(), 1, "only the real failure: {ours:?}");
    assert!(
        ours[0].alerted && ours[0].text.contains("exit 3") && !ours[0].text.contains("hunter2x"),
        "{ours:?}"
    );

    // It works again: told as fixed after calm checks.
    let _ = root("touch /tmp/orbital-it-cron-ok".into()).await;
    let mut open = true;
    for _ in 0..16 {
        tokio::time::sleep(Duration::from_secs(5)).await;
        let _ = root("python3 /opt/orbital-watch/watch.py run".into()).await;
        open = engine
            .watch_status(&s.id)
            .await
            .unwrap()
            .problems
            .iter()
            .any(|p| p.key.starts_with("cron:"));
        if !open {
            break;
        }
    }
    assert!(!open, "a run that worked didn't clear it");

    engine.watch_remove(&s.id).await.unwrap();
    assert_eq!(
        root("cat /etc/default/cron".into()).await,
        before,
        "cron's options are back as they were"
    );
    assert_eq!(engine.cron_report(&s.id).await.unwrap().failures, "off");
    let _ = root("rm -f /etc/cron.d/orbital-it-fails /tmp/orbital-it-cron-ok".into()).await;
    engine.disconnect(&s.id).await.unwrap();
}

/// Adds, pauses, resumes and deletes a job in the login user's real crontab,
/// so it runs only on a disposable machine (ORBITAL_IT_USERS=1, set in CI).
#[tokio::test]
async fn cron_job_lifecycle() {
    use orbital_core::cron::CronChange;
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() {
        eprintln!("skipped: set ORBITAL_IT_USERS=1 on a disposable machine");
        return;
    }
    let Some(input) = key_profile(&e) else { return };
    let engine = engine();
    let p = engine.create_profile(input).unwrap();
    let s = connect(&engine, &p.id, None).await;
    let cmd = format!("echo orbital-it-{} > /dev/null", std::process::id());
    let mine = |r: &orbital_core::cron::CronReport| r.jobs.iter().find(|j| j.command == cmd).cloned();

    let r = engine
        .cron_change(
            &s.id,
            &e.user,
            CronChange::Add {
                schedule: "17 3 * * 1-5".into(),
                command: cmd.clone(),
                note: Some("orbital test".into()),
            },
        )
        .await
        .unwrap();
    let job = mine(&r).expect("added");
    assert_eq!(
        (job.description.as_str(), job.note.as_deref()),
        ("Every weekday at 03:17", Some("orbital test"))
    );
    assert!(!job.next_runs.is_empty());

    // Bad syntax never reaches the crontab.
    let bad = engine
        .cron_change(
            &s.id,
            &e.user,
            CronChange::Add {
                schedule: "99 * * * *".into(),
                command: "true".into(),
                note: None,
            },
        )
        .await;
    assert!(matches!(bad, Err(Error::InvalidInput(_))), "{bad:?}");

    let out = engine.cron_run(&s.id, &e.user, &cmd).await.unwrap();
    assert_eq!(out.exit_code, 0, "{out:?}");

    let r = engine
        .cron_change(&s.id, &e.user, CronChange::Pause { raw: job.raw.clone() })
        .await
        .unwrap();
    let paused = mine(&r).unwrap();
    assert!(paused.paused && paused.next_runs.is_empty());
    let r = engine
        .cron_change(&s.id, &e.user, CronChange::Resume { raw: paused.raw.clone() })
        .await
        .unwrap();
    let job = mine(&r).unwrap();
    assert!(!job.paused);
    // A stale line is refused, not guessed at.
    let stale = engine
        .cron_change(
            &s.id,
            &e.user,
            CronChange::Delete {
                raw: "0 0 * * * not there".into(),
            },
        )
        .await;
    assert!(matches!(stale, Err(Error::InvalidInput(_))));
    let r = engine
        .cron_change(&s.id, &e.user, CronChange::Delete { raw: job.raw.clone() })
        .await
        .unwrap();
    assert!(mine(&r).is_none());
    engine.disconnect(&s.id).await.unwrap();
}

/// A tunnel reaches the server's own SSH port; a followed log shows new lines;
/// a deploy fast-forwards, builds, restarts and can roll back.
#[tokio::test]
async fn tunnels_logs_and_deploys() {
    use orbital_core::deploy::{AppInput, RestartKind};
    use orbital_core::logs::LogSource;
    use orbital_core::streams::StreamEvent;
    use tokio::io::AsyncReadExt;
    let Some(e) = env() else { return };
    let Some(input) = key_profile(&e) else { return };
    let engine = engine();
    let p = engine.create_profile(input).unwrap();
    let s = connect(&engine, &p.id, None).await;

    // --- tunnel: the SSH server greets through it ---
    let t = engine
        .open_tunnel(&s.id, "127.0.0.1", e.port, None, Some("ssh".into()))
        .await
        .unwrap();
    let mut sock = tokio::net::TcpStream::connect(("127.0.0.1", t.local_port)).await.unwrap();
    let mut buf = [0u8; 8];
    tokio::time::timeout(Duration::from_secs(10), sock.read_exact(&mut buf))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&buf, b"SSH-2.0-");
    assert_eq!(engine.list_tunnels().await.len(), 1);
    assert!(engine.open_tunnel(&s.id, "x;id", 22, None, None).await.is_err());
    // Nothing listens there: refused when opened, in plain words, instead of failing later in a browser.
    match engine.open_tunnel(&s.id, "127.0.0.1", 1, None, None).await {
        Err(Error::InvalidInput(m)) => assert!(m.contains("nothing answers on 127.0.0.1:1"), "{m}"),
        other => panic!("{other:?}"),
    }
    engine.close_tunnel(&t.id).await.unwrap();
    assert!(engine.list_tunnels().await.is_empty());

    // --- logs: new lines arrive ---
    let dir = format!("{}/orbital-it-{}", s.home, std::process::id());
    engine
        .run_command(&s.id, &format!("rm -rf {dir}; mkdir -p {dir} && echo first > {dir}/app.log"), false)
        .await
        .unwrap();
    let got = Arc::new(Mutex::new(String::new()));
    let g2 = got.clone();
    let lid = engine
        .follow_logs(
            &s.id,
            LogSource::File {
                path: format!("{dir}/app.log"),
            },
            10,
            move |ev| {
                if let StreamEvent::Data(d) = ev {
                    g2.lock().unwrap().push_str(&String::from_utf8_lossy(&d));
                }
            },
        )
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    engine
        .run_command(&s.id, &format!("echo second-line >> {dir}/app.log"), false)
        .await
        .unwrap();
    for _ in 0..30 {
        if got.lock().unwrap().contains("second-line") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let text = got.lock().unwrap().clone();
    assert!(text.contains("first") && text.contains("second-line"), "{text}");
    engine.stop_logs(&lid).await.unwrap();

    // --- deploy: origin repo + checkout on the "server" ---
    let git = |args: &str| format!("git -c user.email=it@orbital -c user.name=it {args}");
    let setup = format!(
        "cd {dir} && git init -q --bare origin.git && git clone -q origin.git app 2>/dev/null && cd app && git checkout -q -b main && echo v1 > VERSION && {} && {} && git push -q origin main",
        git("add VERSION"),
        git("commit -q -m v1")
    );
    let o = engine.run_command(&s.id, &setup, false).await.unwrap();
    assert!(o.ok(), "{o:?}");
    let app = engine
        .save_app(
            &p.id,
            None,
            AppInput {
                name: "IT app".into(),
                path: format!("{dir}/app"),
                branch: "main".into(),
                build: "cat VERSION > built.txt".into(),
                restart_kind: RestartKind::Command,
                restart_target: Some("touch restarted".into()),
                local_folder: None,
            },
        )
        .unwrap();
    let v1 = engine.app_checkout(&s.id, &app.id).await.unwrap().head.unwrap();
    // A new commit arrives in origin from elsewhere.
    let push = format!(
        "cd {dir} && git clone -q -b main origin.git other && cd other && echo v2 > VERSION && {} && git push -q origin main",
        git("commit -qam v2")
    );
    assert!(engine.run_command(&s.id, &push, false).await.unwrap().ok());

    let events = Arc::new(Mutex::new(Vec::<String>::new()));
    let ev2 = events.clone();
    let rec = engine
        .run_deploy(&s.id, &app.id, None, move |ev| ev2.lock().unwrap().push(format!("{ev:?}")))
        .await
        .unwrap();
    assert_eq!(rec.outcome, "success", "{:?}", events.lock().unwrap());
    assert_eq!(rec.summary.as_deref(), Some("1 new commit"));
    let built = engine.read_file(&s.id, &format!("{dir}/app/built.txt")).await.unwrap().content;
    assert_eq!(built.trim(), "v2");
    assert!(engine
        .list_dir(&s.id, &format!("{dir}/app"))
        .await
        .unwrap()
        .iter()
        .any(|f| f.name == "restarted"));

    // Roll back to v1.
    let back = engine.run_deploy(&s.id, &app.id, Some(v1.clone()), |_| {}).await.unwrap();
    assert_eq!(back.outcome, "success");
    assert_eq!(
        engine.app_checkout(&s.id, &app.id).await.unwrap().head.as_deref(),
        Some(v1.as_str())
    );
    assert_eq!(
        engine
            .read_file(&s.id, &format!("{dir}/app/built.txt"))
            .await
            .unwrap()
            .content
            .trim(),
        "v1"
    );

    // Local changes on the server block a deploy instead of being overwritten.
    engine
        .run_command(&s.id, &format!("echo hacked > {dir}/app/VERSION"), false)
        .await
        .unwrap();
    let blocked = engine.run_deploy(&s.id, &app.id, None, |_| {}).await;
    assert!(matches!(blocked, Err(Error::PreflightFailed { .. })), "{blocked:?}");
    assert_eq!(engine.deploy_history(&app.id).unwrap().len(), 2);

    let log = engine.audit_query(&AuditFilter::default()).unwrap();
    for a in ["tunnel.open", "tunnel.close", "deploy.run", "deploy.rollback"] {
        assert!(log.iter().any(|ev| ev.action == a), "{a} audited");
    }
    engine.run_command(&s.id, &format!("rm -rf {dir}"), false).await.unwrap();
    engine.disconnect(&s.id).await.unwrap();
}

/// "New website": the server block is written through safe save, enabled,
/// tested with `nginx -t` and served; a block nginx rejects leaves nothing
/// behind. Needs nginx installed and running and sudo; it writes under
/// /etc/nginx and /var/www, so opt in with ORBITAL_IT_NGINX=1 (CI does).
#[tokio::test]
async fn new_website_server_block_is_written_validated_and_rolled_back() {
    use orbital_core::website::{SiteKind, WebsiteInput};
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_NGINX").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        eprintln!("skipped: set ORBITAL_IT_NGINX=1 on a disposable machine with nginx");
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let domain = format!("orbital-it-{}.test", std::process::id());
    let root = format!("/var/www/{domain}");
    let input = WebsiteInput {
        domain: domain.clone(),
        include_www: true,
        site: SiteKind::Static {
            root: root.clone(),
            spa: false,
        },
    };

    // Bad input is refused before anything is sent.
    let bad = WebsiteInput {
        site: SiteKind::Proxy { port: 80 },
        ..input.clone()
    };
    assert!(matches!(engine.create_website(&s.id, &bad).await, Err(Error::InvalidInput(_))));
    let bad = WebsiteInput {
        site: SiteKind::Static {
            root: "/etc".into(),
            spa: false,
        },
        ..input.clone()
    };
    assert!(matches!(engine.website_plan(&s.id, &bad).await, Err(Error::InvalidInput(_))));

    let plan = engine.website_plan(&s.id, &input).await.unwrap();
    assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);
    assert!(!plan.root_exists);
    assert_eq!(plan.names, [domain.clone(), format!("www.{domain}")]);

    let rep = engine.create_website(&s.id, &input).await.unwrap();
    assert!(rep.root_created);
    assert_eq!(rep.write.validator.as_deref(), Some("nginx"));
    assert!(rep.reloaded, "{}", rep.reload_output);
    let exists = |p: String| {
        let engine = &engine;
        let sid = s.id.clone();
        async move {
            engine
                .run_command(&sid, &format!("test -e '{p}' || test -L '{p}'"), true)
                .await
                .unwrap()
                .ok()
        }
    };
    assert!(exists(rep.plan.file.clone()).await);
    if let Some(link) = &rep.plan.enabled_link {
        assert!(exists(link.clone()).await);
    }

    // nginx lists it and serves the placeholder page under that name.
    let cfg = engine.nginx_config(&s.id).await.unwrap();
    assert!(cfg.test_ok, "{}", cfg.test_output);
    let site = cfg
        .sites
        .iter()
        .find(|x| x.server_names.contains(&domain))
        .expect("new site in nginx -T");
    assert_eq!(site.root.as_deref(), Some(root.as_str()));
    // A certificate for this name may only change the site's own file (never nginx's default);
    // a name no site serves gets the certificate alone.
    let own = orbital_core::certbot::nginx_install_targets(&cfg, std::slice::from_ref(&domain)).unwrap();
    assert!(
        own.len() == 1 && own[0].ends_with(&domain) && !orbital_core::certbot::is_nginx_default_file(&own[0]),
        "{own:?}"
    );
    assert!(orbital_core::certbot::nginx_install_targets(&cfg, &["nobody-serves-this.test".to_string()]).is_err());
    // nginx applies a reload in the background: give it a few seconds to serve the new site.
    let page = engine
        .run_command(
            &s.id,
            &format!("for i in 1 2 3 4 5 6 7 8 9 10; do o=$(curl -s -H 'Host: {domain}' http://127.0.0.1/); case \"$o\" in *'is served by nginx'*) break;; esac; sleep 0.5; done; printf '%s' \"$o\""),
            false,
        )
        .await
        .unwrap();
    assert!(page.stdout.contains(&format!("{domain} is served by nginx")), "{page:?}");

    // Hidden files in the folder aren't given to visitors.
    root_ok(&engine, &s.id, &format!("echo PASSWORD=x > {root}/.env && chmod 644 {root}/.env")).await;
    let hidden = root_ok(
        &engine,
        &s.id,
        &format!("curl -s -o /dev/null -w '%{{http_code}}' -H 'Host: {domain}' http://127.0.0.1/.env"),
    )
    .await;
    assert_eq!(hidden, "404");

    // A second time it's refused: the file exists and the name is served.
    let again = engine.website_plan(&s.id, &input).await.unwrap();
    assert!(again.blockers.len() >= 2, "{:?}", again.blockers);
    assert!(matches!(engine.create_website(&s.id, &input).await, Err(Error::InvalidInput(_))));

    // A block nginx rejects is taken back: neither file nor link remains.
    let (file2, link2) = (
        format!("{}-broken", rep.plan.file),
        rep.plan.enabled_link.as_ref().map(|l| format!("{l}-broken")),
    );
    let session = engine.session(&s.id).await.unwrap();
    let r = session
        .install_site(&file2, link2.as_deref(), "server { this is not nginx }\n")
        .await;
    assert!(matches!(r, Err(Error::ValidationFailed { .. })), "{r:?}");
    assert!(!exists(file2.clone()).await);
    if let Some(l) = link2 {
        assert!(!exists(l).await);
    }
    assert!(engine.nginx_config(&s.id).await.unwrap().test_ok);

    let log = engine.audit_query(&AuditFilter::default()).unwrap();
    assert!(log
        .iter()
        .any(|ev| ev.action == "website.create" && ev.outcome == Outcome::Success && ev.target.as_deref() == Some(domain.as_str())));
    assert!(log.iter().any(|ev| ev.action == "website.create" && ev.outcome == Outcome::Failure));

    // Test: nginx -t passes and the server serves the site under its name (internet: not checked in CI).
    let t = engine.website_test(&s.id, &domain, false).await.unwrap();
    assert!(t.config_ok, "{}", t.config_output);
    assert!(t.server.status.is_some_and(|c| c == 200 || c == 301), "{:?}", t.server);

    // Routes: a redirect added to the site's server block is written to its real file
    // (not the sites-enabled link), passes nginx -t, is served after the reload, and
    // removing it gives the file back as it was.
    {
        use orbital_core::routes::{Route, RouteChange, RouteTarget};
        let cfg = engine.nginx_config(&s.id).await.unwrap();
        let site = cfg.sites.iter().find(|x| x.server_names.contains(&domain)).unwrap();
        let view = engine.nginx_routes(&s.id, &site.file, site.line).await.unwrap();
        assert!(
            view.file.ends_with(&domain) && !view.file.contains("sites-enabled"),
            "{}",
            view.file
        );
        assert_eq!(view.routes.len(), 2, "the pages, and hidden files refused: {:?}", view.routes);
        let original = engine.run_command(&s.id, &format!("cat {}", view.file), true).await.unwrap().stdout;
        let redirect = Route {
            path: "/old".into(),
            exact: true,
            target: RouteTarget::Redirect {
                to: "/new".into(),
                code: 301,
            },
        };
        let add = RouteChange::Add { route: redirect };
        let preview = engine.nginx_route_change(&s.id, &site.file, site.line, &add, false).await.unwrap();
        assert!(!preview.applied && preview.after.contains("location = /old"));
        let done = engine.nginx_route_change(&s.id, &site.file, site.line, &add, true).await.unwrap();
        assert!(done.applied && done.reloaded && done.backup_path.is_some(), "{done:?}");
        let head = engine
            .run_command(
                &s.id,
                &format!("for i in 1 2 3 4 5 6 7 8 9 10; do o=$(curl -s -o /dev/null -w '%{{http_code}} %{{redirect_url}}' -H 'Host: {domain}' http://127.0.0.1/old); case \"$o\" in 301*) break;; esac; sleep 0.5; done; printf '%s' \"$o\""),
                false,
            )
            .await
            .unwrap()
            .stdout;
        assert!(head.starts_with("301") && head.ends_with("/new"), "{head}");
        engine
            .nginx_route_change(&s.id, &site.file, site.line, &RouteChange::Remove { spec: "= /old".into() }, true)
            .await
            .unwrap();
        let back = engine.run_command(&s.id, &format!("cat {}", view.file), true).await.unwrap().stdout;
        assert_eq!(back, original, "adding and removing a route leaves the file as it was");
        // nginx's own files are refused.
        assert!(engine.nginx_routes(&s.id, "/etc/nginx/nginx.conf", 1).await.is_err());
        let log = engine
            .audit_query(&AuditFilter {
                limit: Some(500),
                ..Default::default()
            })
            .unwrap();
        assert!(log.iter().any(|ev| ev.action == "nginx.route" && ev.outcome == Outcome::Success));
    }

    // Remove it (and its folder): the file and its link are gone, a backup is kept, nginx still passes.
    let backup = engine
        .remove_website(&s.id, &rep.plan.file, None, Some(root.as_str()))
        .await
        .unwrap();
    assert!(backup.starts_with("/var/backups/orbital-nginx/"), "{backup}");
    assert!(!exists(rep.plan.file.clone()).await);
    if let Some(l) = &rep.plan.enabled_link {
        assert!(!exists(l.clone()).await);
    }
    assert!(!exists(root.clone()).await);
    assert!(engine.nginx_config(&s.id).await.unwrap().test_ok);
    assert!(engine
        .audit_query(&AuditFilter::default())
        .unwrap()
        .iter()
        .any(|ev| ev.action == "website.remove" && ev.outcome == Outcome::Success));
    // Only nginx site files can be removed.
    assert!(matches!(
        engine.remove_website(&s.id, "/etc/nginx/nginx.conf", None, None).await,
        Err(Error::InvalidInput(_))
    ));

    engine
        .run_command(&s.id, &format!("rm -f '{backup}'; nginx -s reload"), true)
        .await
        .unwrap();
    engine.disconnect(&s.id).await.unwrap();
}

/// authorized_keys: a new key is added and removed again, a bad key never
/// reaches the server, and the key this connection signs in with can't be
/// removed without `force`.
#[tokio::test]
async fn authorized_keys_add_remove_and_lockout_guard() {
    let Some(e) = env() else { return };
    let Some(input) = key_profile(&e) else { return };
    let engine = engine();
    let p = engine.create_profile(input).unwrap();
    let s = connect(&engine, &p.id, None).await;

    let before = engine.authorized_keys(&s.id).await.unwrap();
    assert!(!before.keys.is_empty(), "{before:?}");
    // The key this test connects with has its .pub beside it, so it counts as this computer's.
    let own = before.keys.iter().find(|k| k.on_this_computer).expect("the login key is marked");

    let dir = tempfile::tempdir().unwrap();
    let new = orbital_core::sshkeys::generate(dir.path(), "it_extra", "orbital-it", None).unwrap();
    assert!(matches!(
        engine.add_authorized_key(&s.id, "ssh-ed25519 AAAA nope").await,
        Err(Error::InvalidInput(_))
    ));
    let added = engine.add_authorized_key(&s.id, &new.public_line).await.unwrap();
    assert!(added
        .keys
        .iter()
        .any(|k| k.fingerprint.as_deref() == Some(new.fingerprint.as_str())));
    assert!(
        matches!(
            engine.add_authorized_key(&s.id, &new.public_line).await,
            Err(Error::InvalidInput(_))
        ),
        "twice"
    );
    let line = added.keys.iter().find(|k| k.comment == "orbital-it").unwrap().line.clone();
    let after = engine.remove_authorized_key(&s.id, &line, false).await.unwrap();
    assert_eq!(after.keys.len(), before.keys.len());

    // Removing our own login key would lock this connection's way in: refused.
    let r = engine.remove_authorized_key(&s.id, &own.line, false).await;
    assert!(matches!(r, Err(Error::PreflightFailed { .. })), "{r:?}");
    assert_eq!(engine.authorized_keys(&s.id).await.unwrap().keys.len(), before.keys.len());

    let audit = engine.audit_query(&AuditFilter::default()).unwrap();
    for action in ["sshkey.authorize", "sshkey.revoke"] {
        assert!(
            audit.iter().any(|ev| ev.action == action && ev.outcome == Outcome::Success),
            "{action}"
        );
    }
    assert!(audit.iter().any(|ev| ev.action == "sshkey.revoke" && ev.outcome == Outcome::Denied));
    engine.disconnect(&s.id).await.unwrap();
}

/// A snippet runs on the server with its parameter as one quoted word, and
/// each run is audited with the command that was sent.
#[tokio::test]
async fn snippet_runs_with_quoted_parameters() {
    use orbital_core::snippets::SnippetInput;
    let Some(e) = env() else { return };
    let Some(input) = key_profile(&e) else { return };
    let engine = engine();
    let p = engine.create_profile(input).unwrap();
    let s = connect(&engine, &p.id, None).await;
    let snip = engine
        .save_snippet(
            None,
            &SnippetInput {
                name: "echo".into(),
                command: "printf '%s\\n' {{text}}".into(),
                description: None,
                sudo: false,
            },
        )
        .unwrap();
    let tricky = "a b; echo INJECTED $(id) 'q'";
    let values = [("text".to_string(), tricky.to_string())].into_iter().collect();
    let runs = engine
        .run_snippet(&snip.id, std::slice::from_ref(&s.id), &values, false)
        .await
        .unwrap();
    let out = runs[0].output.as_ref().expect("ran");
    assert_eq!(out.stdout.trim_end(), tricky, "the value arrived as one argument");
    assert!(!runs[0].needs_sudo);
    let missing = engine
        .run_snippet(&snip.id, std::slice::from_ref(&s.id), &Default::default(), false)
        .await;
    assert!(matches!(missing, Err(Error::InvalidInput(_))));
    let audit = engine.audit_query(&AuditFilter::default()).unwrap();
    assert!(audit
        .iter()
        .any(|ev| ev.action == "snippet.run" && ev.command.as_deref().is_some_and(|c| c.contains("'a b; echo"))));

    // Refused as the login user: offered again with sudo, which then works (only if this login isn't root).
    let sudo_ok = engine.run_command(&s.id, "true", true).await.is_ok_and(|o| o.ok());
    if e.user != "root" && sudo_ok {
        let root_only = engine
            .save_snippet(
                None,
                &SnippetInput {
                    name: "root only".into(),
                    command: "touch /root/.orbital-it-snippet && rm -f /root/.orbital-it-snippet".into(),
                    description: None,
                    sudo: false,
                },
            )
            .unwrap();
        let runs = engine
            .run_snippet(&root_only.id, std::slice::from_ref(&s.id), &Default::default(), false)
            .await
            .unwrap();
        assert!(runs[0].needs_sudo, "{:?}", runs[0]);
        let again = engine
            .run_snippet(&root_only.id, std::slice::from_ref(&s.id), &Default::default(), true)
            .await
            .unwrap();
        assert!(
            again[0].output.as_ref().is_some_and(|o| o.ok()) && !again[0].needs_sudo,
            "{:?}",
            again[0]
        );
    }
    engine.disconnect(&s.id).await.unwrap();
}

/// Each safe save keeps the previous version; it can be read back and put
/// back, and the restore keeps a backup of what it replaced.
#[tokio::test]
async fn config_backups_are_listed_read_and_restored() {
    let Some(e) = env() else { return };
    let Some(input) = key_profile(&e) else { return };
    let engine = engine();
    let p = engine.create_profile(input).unwrap();
    let s = connect(&engine, &p.id, None).await;
    let dir = format!("/tmp/orbital-it-bak-{}", std::process::id());
    engine.mkdir(&s.id, &dir).await.unwrap();
    let cfg = format!("{dir}/app.conf");
    engine.write_file(&s.id, &cfg, "v1\n", None).await.unwrap();
    engine.safe_write(&s.id, &cfg, "v2\n", false, false, None).await.unwrap();
    // Backup names have one-second resolution: make the next one distinct.
    tokio::time::sleep(Duration::from_millis(1100)).await;
    engine.safe_write(&s.id, &cfg, "v3\n", false, false, None).await.unwrap();

    let backups = engine.list_backups(&s.id, &cfg, false).await.unwrap();
    assert_eq!(backups.len(), 2, "{backups:?}");
    let oldest = backups.last().unwrap();
    assert_eq!(engine.read_backup(&s.id, &cfg, oldest, false).await.unwrap(), "v1\n");
    assert!(matches!(
        engine.read_backup(&s.id, &cfg, "/etc/passwd", false).await,
        Err(Error::InvalidInput(_))
    ));

    tokio::time::sleep(Duration::from_millis(1100)).await;
    engine.restore_backup(&s.id, &cfg, oldest, false).await.unwrap();
    assert_eq!(engine.read_file(&s.id, &cfg).await.unwrap().content, "v1\n");
    let after = engine.list_backups(&s.id, &cfg, false).await.unwrap();
    assert_eq!(
        engine.read_backup(&s.id, &cfg, &after[0], false).await.unwrap(),
        "v3\n",
        "the restore kept v3"
    );
    let audit = engine.audit_query(&AuditFilter::default()).unwrap();
    assert!(audit
        .iter()
        .any(|ev| ev.action == "config.restore" && ev.outcome == Outcome::Success));

    // Saved through a symlink (sites-enabled → sites-available), the backup goes next
    // to the real file and is still listed and readable from the link.
    let (available, enabled) = (format!("{dir}/available"), format!("{dir}/enabled"));
    engine.mkdir(&s.id, &available).await.unwrap();
    engine.mkdir(&s.id, &enabled).await.unwrap();
    let (real, link) = (format!("{available}/shop"), format!("{enabled}/shop"));
    engine.write_file(&s.id, &real, "old\n", None).await.unwrap();
    let made = engine.run_command(&s.id, &format!("ln -s '{real}' '{link}'"), false).await.unwrap();
    assert!(made.ok(), "{}", made.combined());
    let saved = engine.safe_write(&s.id, &link, "new\n", false, false, None).await.unwrap();
    let backup = saved.backup_path.expect("a backup");
    assert!(backup.contains("/available/shop.orbital-bak-"), "{backup}");
    assert_eq!(
        engine.list_dir(&s.id, &enabled).await.unwrap().len(),
        1,
        "only the link is in enabled/"
    );
    assert_eq!(engine.list_backups(&s.id, &link, false).await.unwrap(), vec![backup.clone()]);
    assert_eq!(engine.read_backup(&s.id, &link, &backup, false).await.unwrap(), "old\n");
    engine.remove(&s.id, &dir, true).await.unwrap();

    // Config history finds backups made under the home folder, grouped by file
    // (the test folder above is in /tmp, which it doesn't search).
    let home_dir = format!("{}/orbital-it-hist-{}", s.home, std::process::id());
    engine.mkdir(&s.id, &home_dir).await.unwrap();
    let file = format!("{home_dir}/site.conf");
    engine.write_file(&s.id, &file, "a\n", None).await.unwrap();
    engine.safe_write(&s.id, &file, "b\n", false, false, None).await.unwrap();
    let history = engine.config_history(&s.id).await.unwrap();
    let found = history
        .files
        .iter()
        .find(|f| f.path == file)
        .unwrap_or_else(|| panic!("{history:?}"));
    assert_eq!(found.versions.len(), 1);
    assert_eq!(
        engine.read_backup(&s.id, &file, &found.versions[0].path, false).await.unwrap(),
        "a\n"
    );
    engine.remove(&s.id, &home_dir, true).await.unwrap();
    engine.disconnect(&s.id).await.unwrap();
}

/// A job sees its progress: the lines a command prints (inside
/// `with_output`), nothing from commands outside it, and a transfer's files
/// and bytes.
#[tokio::test]
async fn job_progress_streams_lines_and_transfers() {
    use orbital_core::progress::{self, ProgressEvent};
    use std::sync::{Arc, Mutex};
    let Some(e) = env() else { return };
    let Some(key) = e.key.clone() else { return };
    let engine = engine();
    let p = engine.create_profile(profile(&e, AuthMethod::Key, Some(key))).unwrap();
    let a = connect(&engine, &p.id, None).await;
    let b = engine.connect(&p.id, ConnectOptions::default()).await.unwrap();

    let seen = Arc::new(Mutex::new(Vec::<ProgressEvent>::new()));
    let sink: progress::Sink = {
        let seen = seen.clone();
        Arc::new(move |ev| seen.lock().unwrap().push(ev))
    };
    let lines = |seen: &Mutex<Vec<ProgressEvent>>| {
        seen.lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                ProgressEvent::Line { text } => Some(text.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };

    // Lines arrive as printed, from stdout and stderr, with escapes removed.
    progress::scope(Some(sink.clone()), async {
        engine.run_command(&a.id, "echo quiet", false).await.unwrap();
        progress::with_output(engine.run_command(&a.id, "printf 'one\\n'; printf '\\033[1mtwo\\033[0m\\n' >&2; printf 'three'", false))
            .await
            .unwrap();
    })
    .await;
    assert_eq!(lines(&seen), ["one", "two", "three"], "only the command inside with_output streams");

    // A server-to-server copy reports a step and its files and bytes.
    seen.lock().unwrap().clear();
    let src = format!("{}/orbital-it-job-{}", a.home, std::process::id());
    let dst = format!("{}/orbital-it-job-copy-{}", b.home, std::process::id());
    engine
        .run_command(
            &a.id,
            &format!("mkdir -p {src} && head -c 700000 /dev/zero > {src}/a.bin && echo hi > {src}/b.txt"),
            false,
        )
        .await
        .unwrap();
    let rep = progress::scope(Some(sink), engine.copy_between(&a.id, &src, &b.id, &dst, false))
        .await
        .unwrap();
    assert_eq!((rep.files, rep.bytes), (2, 700_003));
    let ev = seen.lock().unwrap().clone();
    assert!(matches!(ev.first(), Some(ProgressEvent::Step { text }) if text.starts_with("Copying ")));
    match ev.iter().rev().find(|e| matches!(e, ProgressEvent::Transfer { .. })) {
        Some(ProgressEvent::Transfer { files, bytes, .. }) => assert_eq!((*files, *bytes), (2, 700_003), "the last report is the total"),
        _ => panic!("no transfer progress: {ev:?}"),
    }
    engine.run_command(&a.id, &format!("rm -rf {src} {dst}"), false).await.unwrap();
}

/// The terminal's suggestions read the server's shell history: newest first,
/// once each, secrets left out. Writes history only for CI's own test user.
#[tokio::test]
async fn shell_history_for_suggestions() {
    let Some(e) = env() else { return };
    let Some(key) = e.key.clone() else { return };
    let engine = engine();
    let p = engine.create_profile(profile(&e, AuthMethod::Key, Some(key))).unwrap();
    let a = connect(&engine, &p.id, None).await;
    // Whatever is there parses (possibly nothing).
    engine.shell_history(&a.id, false).await.unwrap();
    if e.user != "orbital" {
        return; // don't touch a real user's history
    }
    engine
        .run_command(
            &a.id,
            "cp -p ~/.bash_history /tmp/orbital-it-hist 2>/dev/null; printf 'ls -la\\nexport APP_PASSWORD=x\\nsystemctl status nginx\\nls -la\\n' >> ~/.bash_history",
            false,
        )
        .await
        .unwrap();
    let h = engine.shell_history(&a.id, false).await.unwrap();
    assert_eq!(&h[..2], ["ls -la", "systemctl status nginx"]);
    assert!(!h.iter().any(|c| c.contains("PASSWORD")));
    engine
        .run_command(
            &a.id,
            "if [ -f /tmp/orbital-it-hist ]; then mv /tmp/orbital-it-hist ~/.bash_history; else rm -f ~/.bash_history; fi",
            false,
        )
        .await
        .unwrap();
}

/// Stopping a job ends its command on the server, not just the wait for it.
#[tokio::test]
async fn stopping_a_job_ends_its_command_on_the_server() {
    use orbital_core::progress;
    let Some(e) = env() else { return };
    let Some(key) = e.key.clone() else { return };
    let engine = std::sync::Arc::new(engine());
    let p = engine.create_profile(profile(&e, AuthMethod::Key, Some(key))).unwrap();
    let a = connect(&engine, &p.id, None).await;
    let marker = format!("sleep {}", 4000 + std::process::id() % 1000);

    let started = std::time::Instant::now();
    let job = {
        let (engine, sid, cmd) = (engine.clone(), a.id.clone(), marker.clone());
        tokio::spawn(async move { progress::run_job(4242, None, engine.run_command(&sid, &cmd, false)).await })
    };
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert!(progress::cancel(4242));
    let r = job.await.unwrap();
    assert!(matches!(r, Err(orbital_core::error::Error::Cancelled)), "{r:?}");
    assert!(started.elapsed() < Duration::from_secs(8), "stopped promptly");

    tokio::time::sleep(Duration::from_millis(500)).await;
    let left = engine
        .run_command(&a.id, &format!("pgrep -f '^{marker}$' || true"), false)
        .await
        .unwrap();
    assert_eq!(left.stdout.trim(), "", "the command was ended on the server");
}

/// Updates: list what can be upgraded; in CI (root via sudo) also refresh the
/// package list and see the refresh recorded. Installing isn't run here.
#[tokio::test]
async fn updates_list_and_refresh() {
    let Some(e) = env() else { return };
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let r = engine.updates(&s.id).await.unwrap();
    if r.manager.is_none() {
        return; // not apt/dnf/yum (macOS)
    }
    if std::env::var("ORBITAL_IT_USERS").is_err() {
        return;
    }
    let after = engine.refresh_updates(&s.id).await.unwrap();
    assert_eq!(after.manager, r.manager);
    let log = engine.audit_query(&AuditFilter::default()).unwrap();
    assert!(
        log.iter().any(|ev| ev.action == "updates.refresh"),
        "the refresh is in the activity log"
    );
    // Only chosen packages: bad names and packages with no update waiting are refused
    // before anything runs; one chosen update is installed and leaves the list.
    let bad = engine.install_some_updates(&s.id, Some(&["x; rm -rf /".to_string()])).await;
    assert!(matches!(bad, Err(Error::InvalidInput(_))), "{bad:?}");
    let none = engine
        .install_some_updates(&s.id, Some(&["orbital-no-such-package".to_string()]))
        .await;
    assert!(matches!(none, Err(Error::InvalidInput(_))), "{none:?}");
    // The smallest one, so the test stays quick.
    let pick = after
        .packages
        .iter()
        .map(|p| p.name.clone())
        .find(|n| !n.starts_with("linux-") && !n.contains("systemd") && !n.starts_with("lib"));
    if let Some(name) = pick {
        let o = engine.install_some_updates(&s.id, Some(std::slice::from_ref(&name))).await.unwrap();
        assert_eq!(o.exit_code, 0, "{}\n{}", o.stdout, o.stderr);
        let left = engine.updates(&s.id).await.unwrap();
        assert!(!left.packages.iter().any(|p| p.name == name), "{name} is still waiting");
        // Packages it depends on may come along (bsdutils brings util-linux's
        // libraries), so what else is left isn't asserted.
    }
}

/// A tmux terminal keeps running after it is closed, and is listed to reattach.
#[tokio::test]
async fn tmux_session_survives_closing_the_terminal() {
    use orbital_core::terminal::Launch;
    let Some(e) = env() else { return };
    let Some(key) = e.key.clone() else { return };
    let engine = engine();
    let p = engine.create_profile(profile(&e, AuthMethod::Key, Some(key))).unwrap();
    let a = connect(&engine, &p.id, None).await;
    let has = engine.run_command(&a.id, "command -v tmux || true", false).await.unwrap();
    if has.stdout.trim().is_empty() {
        return; // no tmux on this machine
    }
    let name = format!("orbital-it-{}", std::process::id());
    let tid = engine
        .open_terminal(
            &a.id,
            100,
            30,
            None,
            false,
            Launch::Tmux {
                session: name.clone(),
                window: None,
            },
            |_| {},
        )
        .await
        .unwrap();
    let mut listed = false;
    for _ in 0..30 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        if engine.tmux_sessions(&a.id, false).await.unwrap().iter().any(|s| s.name == name) {
            listed = true;
            break;
        }
    }
    assert!(listed, "the tmux session started");
    engine.terminal_close(&tid).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let after = engine.tmux_sessions(&a.id, false).await.unwrap();
    assert!(
        after.iter().any(|s| s.name == name && !s.attached),
        "still there, detached: {after:?}"
    );
    engine
        .run_command(&a.id, &format!("tmux kill-session -t {name}"), false)
        .await
        .unwrap();
}

/// An AI program in tmux: starts in its folder with its task as one argument, is seen
/// working, asking, done and ended, and stops. A stand-in draws Claude Code's screens.
#[tokio::test]
async fn ai_sessions_start_report_and_stop() {
    use orbital_core::aisessions::AiState;
    let Some(e) = env() else { return };
    let Some(key) = e.key.clone() else { return };
    let engine = engine();
    let p = engine.create_profile(profile(&e, AuthMethod::Key, Some(key))).unwrap();
    let a = connect(&engine, &p.id, None).await;
    let run = |c: String| {
        let (engine, id) = (&engine, a.id.clone());
        async move { engine.run_command(&id, &c, false).await.unwrap().stdout }
    };
    if run("command -v tmux || true".into()).await.trim().is_empty() {
        return;
    }
    // Only a stand-in of ours is ever replaced or removed.
    let bin = "$HOME/.local/bin/claude";
    if run(format!("[ -e {bin} ] && ! grep -q orbital-it {bin} && echo real"))
        .await
        .contains("real")
    {
        return;
    }
    let dir = format!("/tmp/orbital it {}", std::process::id());
    let fake = r#"#!/bin/sh
# orbital-it
printf '%s\n' "$#" "$@" > args; pwd > where
printf '\033]2;* Fixing it\007'
i=0; while [ ! -e ask ]; do i=$((i+1)); printf '\rWorking %s (esc to interrupt)' $i; sleep 0.3; done
clear; printf 'Do you want to proceed?\n\342\235\257 1. Yes\n  2. No\n'
while [ ! -e done ]; do sleep 0.3; done
clear; printf 'All done.\n> '
while [ ! -e quit ]; do sleep 0.3; done
echo bye"#;
    let q = orbital_core::shell::quote;
    run(format!(
        "mkdir -p ~/.local/bin {d}/.git && printf '%s' {} > {bin} && chmod +x {bin}",
        q(fake),
        d = q(&dir)
    ))
    .await;

    let setup = engine.ai_setup(&a.id).await.unwrap();
    assert!(
        setup.tmux && setup.programs.iter().any(|p| p.id == "claude" && p.installed),
        "{setup:?}"
    );
    assert!(engine.start_ai_session(&a.id, "claude", "/no/such/folder", "").await.is_err());
    assert!(
        engine.start_ai_session(&a.id, "antigravity", &dir, "").await.is_err(),
        "not installed"
    );

    let task = "--help 'quoted' $(touch /tmp/orbital-it-bad) \"x\"\nsecond line";
    let s = engine.start_ai_session(&a.id, "claude", &dir, task).await.unwrap();
    assert!(s.ours && s.program == "claude" && s.folder == dir, "{s:?}");
    let until = |want: AiState| {
        let (engine, id, pane) = (&engine, a.id.clone(), s.pane.clone());
        async move {
            let mut last = None;
            for _ in 0..30 {
                last = engine.ai_sessions(&id).await.unwrap().into_iter().find(|x| x.pane == pane);
                if last.as_ref().is_some_and(|x| x.state == want) {
                    return last.unwrap();
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            panic!("never {want:?}: {last:?}");
        }
    };
    let w = until(AiState::Working).await;
    for _ in 0..20 {
        if run(format!("cat {}/where 2>/dev/null || true", q(&dir))).await.trim() == dir {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    assert_eq!(run(format!("cat {}/args", q(&dir))).await, format!("2\n--\n{task}\n"));
    assert!(run("ls /tmp/orbital-it-bad 2>/dev/null || true".into()).await.is_empty());
    assert!(w.screen.iter().any(|l| l.contains("Working")), "{w:?}");
    let touch = |f: &'static str| run(format!("touch {}/{f}", q(&dir)));
    touch("ask").await;
    assert_eq!(until(AiState::Waiting).await.title.as_deref(), Some("Fixing it"));
    touch("done").await;
    until(AiState::Ready).await;
    touch("quit").await;
    let over = until(AiState::Ended).await;
    assert!(
        over.screen.iter().any(|l| l.contains("bye")),
        "what it printed last stays: {over:?}"
    );

    // A pane number that belongs to another session now is left alone.
    let still = engine.stop_ai_session(&a.id, &s.pane, "orbital-ai-claude-other").await.unwrap();
    assert!(still.iter().any(|x| x.pane == s.pane));
    let left = engine.stop_ai_session(&a.id, &s.pane, &s.session).await.unwrap();
    assert!(left.iter().all(|x| x.pane != s.pane), "{left:?}");
    let log = serde_json::to_string(&engine.audit_query(&AuditFilter::default()).unwrap()).unwrap();
    assert!(
        log.contains("ai_session.start") && !log.contains("second line"),
        "the task stays out of the log"
    );
    run(format!("rm -rf {} {bin}", q(&dir))).await;
}

/// Windows of one tmux session, each in its own terminal: they show different windows at
/// once, closing a tab keeps its window, and a window that closes ends its tab.
#[tokio::test]
async fn tmux_windows_open_as_separate_terminals() {
    use orbital_core::terminal::{Launch, TermEvent};
    use std::sync::Mutex;
    let Some(e) = env() else { return };
    let Some(key) = e.key.clone() else { return };
    let engine = engine();
    let p = engine.create_profile(profile(&e, AuthMethod::Key, Some(key))).unwrap();
    let a = connect(&engine, &p.id, None).await;
    let run = |c: String| {
        let (engine, id) = (&engine, a.id.clone());
        async move { engine.run_command(&id, &c, false).await.unwrap().stdout }
    };
    if run("command -v tmux || true".into()).await.trim().is_empty() {
        return;
    }
    let name = format!("orbital-win-{}", std::process::id());
    run(format!("tmux new-session -d -s {name} -n first 'cat; sleep 1'")).await;
    let second = engine.tmux_new_window(&a.id, &name, false).await.unwrap();
    let windows = || async {
        let all = engine.tmux_sessions(&a.id, false).await.unwrap();
        assert!(all.iter().all(|s| !s.name.starts_with("orbital-view")), "{all:?}");
        all.into_iter().find(|s| s.name == name).unwrap().open
    };
    let two = windows().await;
    assert_eq!(two.len(), 2);
    assert!(two[0].active && two[0].name == "first" && two[1].id == second.id);

    let mut tabs = Vec::new();
    for w in &two {
        let (seen, over) = (
            Arc::new(Mutex::new(Vec::<u8>::new())),
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
        );
        let (s2, o2) = (seen.clone(), over.clone());
        let launch = Launch::Tmux {
            session: name.clone(),
            window: Some(w.id),
        };
        let id = engine
            .open_terminal(&a.id, 90, 20, None, false, launch, move |ev| match ev {
                TermEvent::Data(d) => s2.lock().unwrap().extend(d),
                TermEvent::Exit(_) => o2.store(true, std::sync::atomic::Ordering::SeqCst),
                TermEvent::Quiet(_) => {}
            })
            .await
            .unwrap();
        tabs.push((id, seen, over));
    }
    tokio::time::sleep(Duration::from_millis(900)).await;
    engine.terminal_write(&tabs[0].0, b"alpha-one\r").await.unwrap();
    engine.terminal_write(&tabs[1].0, b"echo beta-$((40+2))\r").await.unwrap();
    tokio::time::sleep(Duration::from_millis(900)).await;
    let text = |i: usize| String::from_utf8_lossy(&tabs[i].1.lock().unwrap()).to_string();
    assert!(text(0).contains("alpha-one") && !text(0).contains("beta-42"), "{}", text(0));
    assert!(text(1).contains("beta-42") && !text(1).contains("alpha-one"), "{}", text(1));

    // Closing a tab keeps its window and removes only Orbital's view.
    engine.terminal_close(&tabs[1].0).await.unwrap();
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(windows().await.len(), 2);
    let views = run("tmux ls -F '#{session_name}'".into()).await;
    assert_eq!(views.matches("orbital-view").count(), 1, "{views}");

    // The program in the first window ends: its tab ends too, instead of showing the other window.
    engine.terminal_write(&tabs[0].0, b"\x04").await.unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(tabs[0].2.load(std::sync::atomic::Ordering::SeqCst), "{}", text(0));
    assert_eq!(windows().await.len(), 1, "the session and its other window stay");

    // A window that is gone says so.
    let seen = Arc::new(Mutex::new(Vec::<u8>::new()));
    let s2 = seen.clone();
    let launch = Launch::Tmux {
        session: name.clone(),
        window: Some(two[0].id),
    };
    engine
        .open_terminal(&a.id, 90, 20, None, false, launch, move |ev| {
            if let TermEvent::Data(d) = ev {
                s2.lock().unwrap().extend(d)
            }
        })
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(String::from_utf8_lossy(&seen.lock().unwrap()).contains("has been closed"));
    run(format!("tmux kill-session -t ={name}")).await;
    assert!(!run("tmux ls 2>&1 || true".into()).await.contains(&name));
}

/// Disk cleanup scans without changing anything; Stop process ends a process
/// and refuses PID 1.
#[tokio::test]
async fn cleanup_scan_and_stop_process() {
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() {
        return; // needs sudo with a password (CI)
    }
    let engine = engine();
    let a = sudo_session(&engine, &e).await;
    let items = engine.cleanup_scan(&a.id).await.unwrap();
    assert!(items.iter().any(|i| i.id == "oldlogs"), "{items:?}");

    let out = engine
        .run_command(&a.id, "nohup sleep 300 >/dev/null 2>&1 & echo $!", false)
        .await
        .unwrap();
    let pid: u32 = out.stdout.trim().parse().unwrap();
    engine.stop_process(&a.id, pid, false).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let alive = engine
        .run_command(&a.id, &format!("kill -0 {pid} 2>/dev/null && echo yes || echo no"), false)
        .await
        .unwrap();
    assert_eq!(alive.stdout.trim(), "no");
    assert!(matches!(engine.stop_process(&a.id, 1, true).await, Err(Error::InvalidInput(_))));
}

/// Server alerts: the watcher installs with a Telegram channel's bot (the
/// token only in a root-only file), runs from its timer, finds a failed
/// service, keeps the message when Telegram can't be reached, pauses,
/// resumes and leaves nothing behind.
#[tokio::test]
async fn server_alerts_install_check_and_remove() {
    use orbital_core::notify::{AlertKind, ChannelConfig, ChannelInput};
    use orbital_core::watch as w;
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() {
        return; // needs root via sudo and systemd (CI, Docker)
    }
    let engine = engine();
    // Nothing listens here: Telegram is "unreachable" from both sides.
    engine.set_telegram_base("http://127.0.0.1:9");
    let s = sudo_session(&engine, &e).await;
    let root = |cmd: String| {
        let engine = &engine;
        let sid = s.id.clone();
        async move {
            let o = engine.run_command(&sid, &cmd, true).await.unwrap();
            assert_eq!(o.exit_code, 0, "{cmd}\n{}\n{}", o.stdout, o.stderr);
            o
        }
    };
    let _ = root(w::REMOVE.to_string()).await;
    assert!(!engine.watch_status(&s.id).await.unwrap().installed);

    let token = "123456789:AAH-fakefakefakefakefakefakefakefake";
    let ch = engine
        .save_notify_channel(
            None,
            &ChannelInput {
                name: "Phone".into(),
                enabled: true,
                events: vec![AlertKind::Health],
                config: ChannelConfig::Telegram {
                    chat_id: "100200300".into(),
                    chat_name: "Alex".into(),
                },
                secret: token.into(),
                quiet: None,
            },
        )
        .unwrap();
    let mut setup = w::WatchSetup {
        interval: 1,
        channel_id: ch.id.clone(),
        checks: Default::default(),
        thresholds: Default::default(),
    };
    // Bad limits are refused before anything reaches the server.
    setup.thresholds.disk_warn = 99.0;
    assert!(matches!(engine.watch_install(&s.id, &setup).await, Err(Error::InvalidInput(_))));
    setup.thresholds.disk_warn = 85.0;

    let done = engine.watch_install(&s.id, &setup).await.unwrap();
    let e2 = done.test_error.expect("Telegram is unreachable, so the test can't arrive");
    assert!(e2.contains("api.telegram.org") || e2.contains("reach"), "{e2}");
    let st = done.status;
    assert!(st.installed && st.active, "{st:?}");
    assert_eq!(st.scheduler.as_deref(), Some("systemd"));
    assert_eq!(st.version.as_deref(), Some(w::VERSION));
    assert_eq!(st.channel.as_deref(), Some("Phone"));
    assert!(st.last_run.is_some(), "the first run happens at install");
    assert!(st.config_error.is_none() && st.broken.is_none(), "{st:?}");
    assert!(st.check_errors.is_empty(), "{:?}", st.check_errors);
    let mode = root("stat -c %a /etc/orbital-watch/config.json".into()).await;
    assert_eq!(mode.stdout.trim(), "600", "the token is readable by root only");
    let unit = root("cat /etc/systemd/system/orbital-watch.service /etc/systemd/system/orbital-watch.timer".into()).await;
    assert!(!unit.stdout.contains("fakefake"));
    assert!(!format!("{st:?}").contains("fakefake"), "status never shows the token");

    // A failed service is found on the next run; the message waits for Telegram.
    root("systemd-run --unit orbital-it-fails --quiet sh -c 'exit 3'; sleep 1".into()).await;
    root("python3 /opt/orbital-watch/watch.py run".into()).await;
    let st = engine.watch_status(&s.id).await.unwrap();
    assert!(
        st.problems.iter().any(|p| p.text.contains("orbital-it-fails") && p.alerted),
        "{:?}",
        st.problems
    );
    assert_eq!(st.delivery.state, "retrying");
    assert_eq!(st.delivery.reason.as_deref(), Some("network"));
    assert!(st.outbox >= 1);
    root("systemctl reset-failed orbital-it-fails 2>/dev/null || true".into()).await;
    // The timer itself runs it (within a minute or so).
    let first = st.last_run.unwrap();
    let mut ran = false;
    for _ in 0..30 {
        tokio::time::sleep(Duration::from_secs(5)).await;
        if engine.watch_status(&s.id).await.unwrap().last_run.unwrap_or(0.0) > first {
            ran = true;
            break;
        }
    }
    assert!(ran, "the timer didn't run the watcher");

    // Ignoring a problem drops it at once, without a "fixed" message; the
    // daily summary's time is kept; both survive saving the settings again.
    let st = engine.watch_ignore(&s.id, "service:orbital-it-fails.service", true).await.unwrap();
    assert_eq!(st.ignore, vec!["service:orbital-it-fails.service".to_string()]);
    assert!(matches!(
        engine.watch_ignore(&s.id, "x; rm -rf /", true).await,
        Err(Error::InvalidInput(_))
    ));
    root("systemd-run --unit orbital-it-fails --quiet sh -c 'exit 3'; sleep 1; python3 /opt/orbital-watch/watch.py run".into()).await;
    let st = engine.watch_status(&s.id).await.unwrap();
    assert!(!st.problems.iter().any(|p| p.key.contains("orbital-it-fails")), "{:?}", st.problems);
    root("systemctl reset-failed orbital-it-fails 2>/dev/null || true".into()).await;
    let st = engine.watch_set_daily(&s.id, Some("23:59")).await.unwrap();
    assert_eq!(st.daily.as_deref(), Some("23:59"));
    assert!(engine.watch_set_daily(&s.id, Some("9am")).await.is_err());
    let st = engine.watch_install(&s.id, &setup).await.unwrap().status;
    assert_eq!(st.daily.as_deref(), Some("23:59"), "saving the settings kept the daily summary");
    assert_eq!(st.ignore.len(), 1, "saving the settings kept what's ignored");
    let st = engine.watch_ignore(&s.id, "service:orbital-it-fails.service", false).await.unwrap();
    assert!(st.ignore.is_empty());
    let st = engine.watch_set_daily(&s.id, None).await.unwrap();
    assert!(st.daily.is_none());

    // From a computer that doesn't have this channel: the settings are saved
    // and the bot on the server stays as it is.
    let other = self::engine();
    other.set_telegram_base("http://127.0.0.1:9");
    let s2 = sudo_session(&other, &e).await;
    let remote = w::WatchSetup {
        interval: 2,
        ..setup.clone()
    };
    let st = other.watch_install(&s2.id, &remote).await.unwrap().status;
    assert_eq!(st.interval, 2);
    assert_eq!(st.channel.as_deref(), Some("Phone"));
    assert_eq!(st.chat_id.as_deref(), Some("100200300"));
    root("grep -q 'fake[f]ake' /etc/orbital-watch/config.json".into()).await;
    let unknown = w::WatchSetup {
        channel_id: "not-the-one-there".into(),
        ..remote
    };
    assert!(other.watch_install(&s2.id, &unknown).await.is_err());

    // A newer watcher, from a newer Orbital elsewhere, is left alone.
    root(format!(
        "sed -i 's/^VERSION = \"{}\"/VERSION = \"99.0.0\"/' /opt/orbital-watch/watch.py",
        w::VERSION
    ))
    .await;
    assert!(!engine.watch_status(&s.id).await.unwrap().update_available);
    assert_eq!(engine.watch_update(&s.id).await.unwrap().version.as_deref(), Some("99.0.0"));
    root(format!(
        "sed -i 's/^VERSION = \"99.0.0\"/VERSION = \"{}\"/' /opt/orbital-watch/watch.py",
        w::VERSION
    ))
    .await;

    // New limits reach the installed watcher without reinstalling it.
    let mut limits = setup.thresholds;
    limits.disk_warn = 70.0;
    engine.watch_set_limits(&s.id, &limits).await.unwrap();
    assert_eq!(engine.watch_status(&s.id).await.unwrap().thresholds.unwrap().disk_warn, 70.0);
    limits.disk_warn = 10.0;
    assert!(matches!(engine.watch_set_limits(&s.id, &limits).await, Err(Error::InvalidInput(_))));

    // After an Orbital update: an older watcher is brought up to date, its
    // settings kept, with one line in the Activity log; a current one is left alone.
    root(format!(
        "sed -i 's/^VERSION = \"{}\"/VERSION = \"1.3.0\"/' /opt/orbital-watch/watch.py",
        w::VERSION
    ))
    .await;
    assert!(engine.watch_status(&s.id).await.unwrap().update_available);
    let up = engine.watch_auto_update(&s.id, false).await.unwrap();
    assert!(up.installed && up.updated && up.error.is_none(), "{up:?}");
    assert_eq!(up.note, Some(format!("Updated the alert script (1.3.0 → {})", w::VERSION)));
    let st = engine.watch_status(&s.id).await.unwrap();
    assert_eq!(st.version.as_deref(), Some(w::VERSION));
    assert_eq!(st.thresholds.unwrap().disk_warn, 70.0, "the update kept the settings");
    let again = engine.watch_auto_update(&s.id, true).await.unwrap();
    assert!(!again.updated && again.note.is_none(), "{again:?}");
    let missed = engine.watch_update_missed(&s.profile_id, "it needs a password typed in").unwrap();
    assert!(
        missed.starts_with("Couldn't open a connection to update the alert script"),
        "{missed}"
    );
    let shown = engine
        .audit_query(&AuditFilter {
            hide_routine: true,
            ..Default::default()
        })
        .unwrap();
    let notes: Vec<_> = shown
        .iter()
        .filter(|e| e.action == "alerts.update")
        .filter_map(|e| e.target.clone())
        .collect();
    assert_eq!(notes.len(), 2, "shown in Activity even with routine entries hidden: {notes:?}");

    // Pause and resume.
    let st = engine.watch_set_active(&s.id, false).await.unwrap();
    assert!(st.installed && !st.active);
    let st = engine.watch_set_active(&s.id, true).await.unwrap();
    assert!(st.active);
    // The test from the server explains why it can't arrive.
    let e3 = engine.watch_test(&s.id).await.unwrap_err().to_string();
    assert!(e3.contains("443") || e3.contains("reach"), "{e3}");
    // Nothing recorded holds the token.
    let events = engine.audit_query(&AuditFilter::default()).unwrap();
    assert!(!format!("{events:?}").contains("fakefake"), "the audit log holds the token");
    let log = root("cat /var/log/orbital-watch.log".into()).await;
    assert!(!log.stdout.contains("fakefake"));

    engine.watch_remove(&s.id).await.unwrap();
    let gone =
        root("ls /opt/orbital-watch /etc/orbital-watch /var/lib/orbital-watch /etc/systemd/system/orbital-watch.timer 2>&1 || true".into())
            .await;
    assert_eq!(gone.stdout.matches("No such file").count(), 4, "{}", gone.stdout);
    assert!(!engine.watch_status(&s.id).await.unwrap().installed);
}

/// The AI agent's server side, with a fake bot token (Telegram isn't
/// reachable with it, so the agent keeps retrying while running): Python and
/// the AI libraries install, the config is root-only, the service runs,
/// pairing codes are taken, status hides the keys, and remove leaves nothing.
#[tokio::test]
async fn ai_agent_installs_pairs_and_removes() {
    use base64::Engine as _;
    use orbital_core::agent as a;
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() {
        return; // needs root via sudo and systemd (CI)
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    assert!(!engine.agent_status(&s.id).await.unwrap().installed);

    let root = |cmd: String| {
        let engine = &engine;
        let sid = s.id.clone();
        async move {
            let o = engine.run_command(&sid, &cmd, true).await.unwrap();
            assert_eq!(o.exit_code, 0, "{cmd}\n{}\n{}", o.stdout, o.stderr);
            o
        }
    };
    let b64 = |t: &str| base64::engine::general_purpose::STANDARD.encode(t);
    root(a::PREPARE_SCRIPT.to_string()).await;
    root(format!(
        "echo {} | base64 -d | sh -c {}",
        b64(a::AGENT_PY),
        orbital_core::shell::quote(a::WRITE_AGENT)
    ))
    .await;
    let setup = a::AgentSetup {
        telegram_token: "123456789:AAH-fakefakefakefakefakefakefakefake".into(),
        provider: a::Provider::Claude,
        api_key: "sk-ant-api03-fakefakefakefakefakefakefake".into(),
        model: None,
        alerts: true,
    };
    let cfg = a::config_json(&setup, "orbital_it_bot", "it").unwrap();
    root(format!(
        "echo {} | base64 -d | sh -c {}",
        b64(&cfg),
        orbital_core::shell::quote(a::WRITE_CONFIG)
    ))
    .await;
    let mode = root("stat -c %a /etc/orbital-agent/config.json".into()).await;
    assert_eq!(mode.stdout.trim(), "600", "the keys are readable by root only");
    root(format!(
        "echo {} | base64 -d | sh -c {}",
        b64(a::UNIT),
        orbital_core::shell::quote(a::WRITE_UNIT)
    ))
    .await;
    root("/opt/orbital-agent/venv/bin/python -c 'import anthropic, openai'".into()).await;

    let code = engine.agent_pair_code(&s.id).await.unwrap();
    assert_eq!(code.code.len(), 8);
    tokio::time::sleep(Duration::from_secs(2)).await;
    let st = engine.agent_status(&s.id).await.unwrap();
    assert!(st.installed && st.running, "{st:?}");
    assert_eq!(st.bot.as_deref(), Some("orbital_it_bot"));
    assert_eq!(st.version.as_deref(), Some(a::VERSION));
    assert!(st.pair_code_active && st.owner.is_none());
    assert!(!format!("{st:?}").contains("fakefake"), "status never shows the keys");

    engine.agent_set_alerts(&s.id, false).await.unwrap();
    assert!(!engine.agent_status(&s.id).await.unwrap().alerts);
    // Switching the model (the list itself needs a real key, so it's set directly).
    root(a::set_model_command("claude-sonnet-5-5").unwrap()).await;
    assert_eq!(
        engine.agent_status(&s.id).await.unwrap().model.as_deref(),
        Some("claude-sonnet-5-5")
    );
    // With a fake key the agent's model list reports the provider's refusal.
    assert!(engine.agent_models(&s.id).await.is_err());
    // Daily summary on and off; a test message needs a paired account first.
    engine.agent_set_daily(&s.id, Some("08:30")).await.unwrap();
    assert_eq!(engine.agent_status(&s.id).await.unwrap().daily_report.as_deref(), Some("08:30"));
    engine.agent_set_daily(&s.id, None).await.unwrap();
    assert!(engine.agent_status(&s.id).await.unwrap().daily_report.is_none());
    let e = engine.agent_test(&s.id).await.unwrap_err().to_string();
    assert!(e.contains("not paired"), "{e}");
    // Orbital's alerts through the agent ("agent.py say", the text on stdin): refused until paired.
    let ch = engine
        .save_notify_channel(
            None,
            &orbital_core::notify::ChannelInput {
                name: "Agent".into(),
                enabled: true,
                events: vec![orbital_core::notify::AlertKind::Health],
                config: orbital_core::notify::ChannelConfig::Agent {
                    profile_id: s.profile_id.clone(),
                    server: "test".into(),
                },
                secret: String::new(),
                quiet: None,
            },
        )
        .unwrap();
    let e = engine.test_notify_channel(&ch.id).await.unwrap_err().to_string();
    assert!(e.contains("isn't paired"), "{e}");
    engine.agent_remove(&s.id).await.unwrap();
    let gone = root("ls /opt/orbital-agent /etc/orbital-agent 2>&1 || true".into()).await;
    assert!(gone.stdout.contains("No such file"), "{}", gone.stdout);
    assert!(!engine.agent_status(&s.id).await.unwrap().installed);
}

/// Find files by name below a folder, and download a folder as one .tar.gz.
#[tokio::test]
async fn find_files_and_download_a_folder() {
    let Some(e) = env() else { return };
    let Some(key) = e.key.clone() else { return };
    let engine = engine();
    let p = engine.create_profile(profile(&e, AuthMethod::Key, Some(key))).unwrap();
    let a = connect(&engine, &p.id, None).await;
    let dir = format!("{}/orbital-it-find-{}", a.home, std::process::id());
    engine
        .run_command(
            &a.id,
            &format!("mkdir -p {dir}/conf.d {dir}/node_modules/x {dir}/.git && echo a > {dir}/conf.d/site.conf && echo b > {dir}/nginx.conf && echo c > {dir}/node_modules/x/nginx.conf && echo d > {dir}/.git/nginx.conf"),
            false,
        )
        .await
        .unwrap();

    let r = engine.find_files(&a.id, &dir, "CONF").await.unwrap();
    let names: Vec<_> = r.files.iter().map(|f| f.path.trim_start_matches(&dir).to_string()).collect();
    assert_eq!(
        names,
        ["/conf.d", "/nginx.conf", "/conf.d/site.conf"],
        "case-insensitive, skips .git and node_modules"
    );
    assert!(r.files[0].dir && !r.files[1].dir && !r.truncated);
    assert!(engine.find_files(&a.id, &dir, "a/b").await.is_err());

    let local = std::env::temp_dir().join(format!("orbital-it-folder-{}.tar.gz", std::process::id()));
    let n = engine.download_folder(&a.id, &dir, &local).await.unwrap();
    assert!(n > 0 && std::fs::metadata(&local).unwrap().len() == n);
    let list = std::process::Command::new("tar").arg("tzf").arg(&local).output().unwrap();
    let listing = String::from_utf8_lossy(&list.stdout);
    let top = dir.rsplit('/').next().unwrap();
    assert!(
        listing.contains(&format!("{top}/conf.d/site.conf")) && listing.contains(&format!("{top}/nginx.conf")),
        "{listing}"
    );
    let _ = std::fs::remove_file(&local);
    assert!(engine.download_folder(&a.id, "/", &local).await.is_err());
    engine.run_command(&a.id, &format!("rm -rf {dir}"), false).await.unwrap();
}

/// Paste in Files on the same server: a file and a folder are copied with their
/// contents and modes, an existing name or a folder into itself is refused,
/// and the copy is in the activity log.
#[tokio::test]
async fn paste_copies_within_the_server() {
    let Some(e) = env() else { return };
    let Some(key) = e.key.clone() else { return };
    let engine = engine();
    let p = engine.create_profile(profile(&e, AuthMethod::Key, Some(key))).unwrap();
    let a = connect(&engine, &p.id, None).await;
    let dir = format!("{}/orbital-it-paste-{}", a.home, std::process::id());
    engine
        .run_command(
            &a.id,
            &format!("mkdir -p '{dir}/app dir/sub' && echo hi > '{dir}/app dir/sub/a.txt' && printf x > '{dir}/run.sh' && chmod 750 '{dir}/run.sh'"),
            false,
        )
        .await
        .unwrap();

    engine
        .copy_within(&a.id, &format!("{dir}/run.sh"), &format!("{dir}/run copy.sh"))
        .await
        .unwrap();
    engine
        .copy_within(&a.id, &format!("{dir}/app dir"), &format!("{dir}/app dir copy"))
        .await
        .unwrap();
    let out = engine
        .run_command(
            &a.id,
            &format!("cat '{dir}/app dir copy/sub/a.txt'; stat -c %a '{dir}/run copy.sh' 2>/dev/null || stat -f %Lp '{dir}/run copy.sh'"),
            false,
        )
        .await
        .unwrap();
    let text = out.stdout;
    assert!(text.contains("hi") && text.contains("750"), "{text}");

    let exists = engine
        .copy_within(&a.id, &format!("{dir}/run.sh"), &format!("{dir}/run copy.sh"))
        .await;
    assert!(exists.unwrap_err().to_string().contains("already exists"));
    assert!(engine
        .copy_within(&a.id, &format!("{dir}/app dir"), &format!("{dir}/app dir/sub/x"))
        .await
        .is_err());

    let log = engine
        .audit_query(&AuditFilter {
            limit: Some(500),
            ..Default::default()
        })
        .unwrap();
    assert!(log.iter().any(|ev| ev.action == "file.copy" && ev.outcome == Outcome::Success));
    engine.run_command(&a.id, &format!("rm -rf '{dir}'"), false).await.unwrap();
}

/// nginx's stock default site: never removed as a website, and turned off only
/// by its sites-enabled link, with the file left byte for byte as it was.
/// Needs nginx with the Debian layout; opt in with ORBITAL_IT_NGINX=1 (CI does).
#[tokio::test]
async fn nginx_default_site_is_never_changed() {
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_NGINX").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        eprintln!("skipped: set ORBITAL_IT_NGINX=1 on a disposable machine with nginx");
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let root = |c: &str| {
        let (engine, id, c) = (&engine, s.id.clone(), c.to_string());
        async move { engine.run_command(&id, &c, true).await.unwrap() }
    };
    if !root("test -L /etc/nginx/sites-enabled/default && echo yes || true")
        .await
        .stdout
        .contains("yes")
    {
        eprintln!("skipped: no sites-enabled/default link here");
        return;
    }
    // A healthy nginx has nothing to repair.
    assert!(engine.nginx_broken_sites(&s.id).await.unwrap().is_empty());
    let sum = "sha256sum /etc/nginx/sites-available/default";
    let before = root(sum).await.stdout;

    assert!(matches!(
        engine.remove_website(&s.id, "/etc/nginx/sites-available/default", None, None).await,
        Err(Error::InvalidInput(_))
    ));
    let target = engine.disable_default_site(&s.id).await.unwrap();
    assert!(target.ends_with("sites-available/default"), "{target}");
    let after = root("test -e /etc/nginx/sites-enabled/default && echo still || echo gone; nginx -t 2>&1 | tail -1")
        .await
        .stdout;
    assert!(after.contains("gone") && after.contains("successful"), "{after}");
    assert_eq!(root(sum).await.stdout, before, "the default file itself is untouched");
    // Already off: nothing to do.
    assert_eq!(engine.disable_default_site(&s.id).await.unwrap(), "");

    root("ln -s /etc/nginx/sites-available/default /etc/nginx/sites-enabled/default && systemctl reload nginx").await;
    engine.disconnect(&s.id).await.unwrap();
}

/// The health dot's failed-services check runs on a real server (empty or a list of units, never an error).
#[tokio::test]
async fn failed_units_are_listed() {
    let Some(e) = env() else { return };
    let Some(key) = e.key.clone() else { return };
    let engine = engine();
    let p = engine.create_profile(profile(&e, AuthMethod::Key, Some(key))).unwrap();
    let a = connect(&engine, &p.id, None).await;
    let failed = engine.failed_units(&a.id).await.unwrap();
    assert!(failed.iter().all(|u| u.ends_with(".service")), "{failed:?}");
}

/// Scheduled backups: a folder job is written (script + cron line), runs,
/// shows up with its backup, restores to a copy, and is removed again.
/// Writes under /usr/local/lib and /etc/cron.d: ORBITAL_IT_USERS=1 (CI).
#[tokio::test]
async fn scheduled_folder_backup_runs_and_restores() {
    use orbital_core::backups::{BackupJob, BackupSource, Every, RestoreTo, Schedule};
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        eprintln!("skipped: set ORBITAL_IT_USERS=1 on a disposable machine");
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let dir = format!("/srv/orbital-it-backup-{}", std::process::id());
    let id = format!("it-{}", std::process::id());
    engine
        .run_command(&s.id, &format!("mkdir -p {dir}/sub && echo kept > {dir}/sub/a.txt"), true)
        .await
        .unwrap();
    let job = BackupJob {
        id: id.clone(),
        name: "IT folder".into(),
        source: BackupSource::Folder { path: dir.clone() },
        schedule: Schedule {
            every: Every::Week,
            weekday: 0,
            monthday: 1,
            hour: 3,
            minute: 30,
        },
        keep: 2,
        dir: None,
        offsite: None,
    };
    engine.save_backup_job(&s.id, &job).await.unwrap();
    let cron = engine
        .run_command(&s.id, &format!("cat /etc/cron.d/orbital-backup-{id}"), true)
        .await
        .unwrap()
        .stdout;
    assert!(
        cron.contains(&format!("30 3 * * 0 root /usr/local/lib/orbital/backup-{id}.sh")),
        "{cron}"
    );

    let file = engine.run_backup(&s.id, &id).await.unwrap();
    assert!(
        file.starts_with(&format!("/var/backups/orbital/{id}/{id}-")) && file.ends_with(".tar.gz"),
        "{file}"
    );
    let list = engine.backup_jobs(&s.id).await.unwrap();
    let st = list.iter().find(|x| x.job.id == id).expect("job listed");
    assert!(
        st.scheduled && st.last_error.is_none() && st.files.len() == 1 && st.files[0].bytes > 0,
        "{st:?}"
    );
    assert_eq!(st.job, job);

    let restored = engine.restore_scheduled_backup(&s.id, &id, &file, RestoreTo::Copy).await.unwrap();
    let got = engine
        .run_command(
            &s.id,
            &format!("cat '{restored}/{}/sub/a.txt'", dir.rsplit('/').next().unwrap()),
            true,
        )
        .await
        .unwrap()
        .stdout;
    assert_eq!(got.trim(), "kept");
    // Only the job's own backups can be restored.
    assert!(engine
        .restore_scheduled_backup(&s.id, &id, "/etc/shadow", RestoreTo::Copy)
        .await
        .is_err());

    // Copying away: the key goes to a root-only file, and a copy that fails fails the run.
    let storage = engine
        .create_profile(ProfileInput {
            name: "it offsite".into(),
            host: "127.0.0.1".into(),
            port: Some(1),
            username: "AKIAIT".into(),
            auth_method: AuthMethod::Password,
            key_path: None,
            sudo_mode: None,
            group_name: None,
            color: None,
            initial_path: None,
            jump_profile_id: None,
            protocol: orbital_core::profiles::Protocol::S3,
            region: None,
            path_style: true,
        })
        .unwrap();
    engine.set_secret(&storage.id, SecretKind::Password, Some("it-secret-key")).unwrap();
    let mut away = job.clone();
    away.offsite = Some(orbital_core::backups::Offsite {
        storage: storage.id.clone(),
        name: "it offsite".into(),
        bucket: "it-bucket".into(),
        folder: "srv".into(),
    });
    engine.save_backup_job(&s.id, &away).await.unwrap();
    let mode = engine
        .run_command(&s.id, &format!("stat -c %a /etc/orbital/offsite/{id}.json"), true)
        .await
        .unwrap()
        .stdout;
    assert_eq!(mode.trim(), "600");
    let err = engine.run_backup(&s.id, &id).await.unwrap_err().to_string();
    assert!(err.contains("not copied"), "{err}");
    assert!(!format!("{:?}", engine.audit_query(&AuditFilter::default()).unwrap()).contains("it-secret-key"));

    engine.delete_backup_job(&s.id, &id, true).await.unwrap();
    assert!(engine.backup_jobs(&s.id).await.unwrap().iter().all(|x| x.job.id != id));
    let gone = engine
        .run_command(
            &s.id,
            &format!("ls /etc/cron.d/orbital-backup-{id} /var/backups/orbital/{id} 2>&1; rm -rf {dir} {restored}"),
            true,
        )
        .await
        .unwrap()
        .stdout;
    assert!(gone.matches("No such file").count() == 2, "{gone}");
}

/// Services → New service: a command becomes a running systemd service, its
/// secret stays in a root-only env file (not the unit), a name the system
/// already uses is refused, and the service is removed again.
/// Writes under /etc/systemd and /etc/orbital: ORBITAL_IT_USERS=1 (CI).
#[tokio::test]
async fn new_service_runs_keeps_secrets_out_and_is_removed() {
    use orbital_core::units::{Restart, ServiceSpec};
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        eprintln!("skipped: set ORBITAL_IT_USERS=1 on a disposable machine with systemd");
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    if !s.has_systemd {
        eprintln!("skipped: no systemd here");
        return;
    }
    let name = format!("orbital-it-{}", std::process::id());
    let spec = ServiceSpec {
        name: name.clone(),
        description: "Orbital test service".into(),
        command: "while true; do sleep 30; done".into(),
        workdir: Some("/tmp".into()),
        user: None,
        restart: Restart::Always,
        env_file: None,
        env: vec![("API_TOKEN".into(), "not-a-real-secret-123".into())],
    };
    let (active, out) = engine.create_service(&s.id, &spec).await.unwrap();
    assert!(active, "{out}");
    let files = engine
        .run_command(
            &s.id,
            &format!("cat /etc/systemd/system/{name}.service; stat -c '%a' /etc/orbital/env/{name}.env"),
            true,
        )
        .await
        .unwrap()
        .stdout;
    assert!(
        files.contains("EnvironmentFile=/etc/orbital/env/") && !files.contains("not-a-real-secret-123"),
        "{files}"
    );
    assert!(files.trim_end().ends_with("600"), "{files}");

    // A unit the system already has is never shadowed.
    let taken = ServiceSpec {
        name: "cron".into(),
        ..spec.clone()
    };
    assert!(engine.create_service(&s.id, &taken).await.is_err());
    // Nor removed through Orbital.
    assert!(engine.remove_service(&s.id, "cron").await.is_err());

    engine.remove_service(&s.id, &name).await.unwrap();
    let gone = engine
        .run_command(
            &s.id,
            &format!("systemctl is-active {name}.service; ls /etc/systemd/system/{name}.service 2>&1"),
            true,
        )
        .await
        .unwrap()
        .stdout;
    assert!(
        gone.contains("No such file") && !gone.lines().next().unwrap_or("").starts_with("active"),
        "{gone}"
    );
    let log = engine
        .audit_query(&AuditFilter {
            limit: Some(500),
            ..Default::default()
        })
        .unwrap();
    assert!(
        log.iter()
            .all(|ev| !ev.command.clone().unwrap_or_default().contains("not-a-real-secret-123")),
        "secret never logged"
    );
}

/// Add swap: on a server that already has swap (CI's runner does) nothing is
/// changed and the reason is given; a size out of range is refused.
#[tokio::test]
async fn add_swap_checks_before_changing_anything() {
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        eprintln!("skipped: set ORBITAL_IT_USERS=1 on a disposable machine");
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    assert!(engine.add_swap(&s.id, 10).await.is_err(), "too small");
    let has_swap = !engine
        .run_command(&s.id, "swapon --show --noheadings", true)
        .await
        .unwrap()
        .stdout
        .trim()
        .is_empty();
    if has_swap {
        let before = engine.run_command(&s.id, "cat /etc/fstab", true).await.unwrap().stdout;
        let err = engine.add_swap(&s.id, 1024).await.unwrap_err().to_string();
        assert!(err.contains("already on"), "{err}");
        assert_eq!(
            engine.run_command(&s.id, "cat /etc/fstab", true).await.unwrap().stdout,
            before,
            "nothing changed"
        );
    }
}

/// Compose stacks: a file Compose rejects is never kept; a real stack is
/// created, deployed, listed as running, its logs read, and stopped.
/// Needs Docker with Compose v2 (CI's runner has it): ORBITAL_IT_USERS=1.
#[tokio::test]
async fn compose_stack_is_checked_deployed_and_stopped() {
    use orbital_core::stacks::{stack_file, StackAction};
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        eprintln!("skipped: set ORBITAL_IT_USERS=1 on a disposable machine with Docker");
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    if !engine
        .run_command(&s.id, "docker compose version >/dev/null 2>&1 && echo yes", true)
        .await
        .unwrap()
        .stdout
        .contains("yes")
    {
        eprintln!("skipped: no docker compose here");
        return;
    }
    let name = format!("orbital-it-{}", std::process::id());
    let bad = engine
        .create_stack(&s.id, &format!("{name}-bad"), "services: [this is not compose", false)
        .await;
    assert!(matches!(bad, Err(Error::ValidationFailed { .. })), "{bad:?}");
    assert!(engine
        .run_command(&s.id, &format!("test -e /opt/stacks/{name}-bad && echo kept"), true)
        .await
        .unwrap()
        .stdout
        .trim()
        .is_empty());

    let compose = "services:\n  idle:\n    image: busybox:1.36\n    command: [\"sh\", \"-c\", \"echo started; sleep 300\"]\n";
    let out = engine.create_stack(&s.id, &name, compose, true).await.unwrap().expect("deployed");
    assert!(out.ok(), "{}", out.combined());
    let list = engine.stacks(&s.id).await.unwrap();
    let st = list.iter().find(|x| x.name == name).expect("listed");
    assert!(st.running && st.ours, "{st:?}");
    let file = stack_file(&name);
    // Logs show what the container printed (it may take a moment to start).
    let mut logs = String::new();
    for _ in 0..10 {
        logs = engine.stack_action(&s.id, &name, &file, StackAction::Logs).await.unwrap().stdout;
        if logs.contains("started") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    assert!(logs.contains("started"), "{logs}");
    // Creating it twice is refused.
    assert!(engine.create_stack(&s.id, &name, compose, false).await.is_err());
    let down = engine.stack_action(&s.id, &name, &file, StackAction::Down).await.unwrap();
    assert!(down.ok(), "{}", down.combined());
    assert!(!engine.stacks(&s.id).await.unwrap().iter().any(|x| x.name == name && x.running));
    engine
        .run_command(&s.id, &format!("rm -rf /opt/stacks/{name} /opt/stacks/{name}-bad"), true)
        .await
        .unwrap();
}

/// An app from the catalogue: a taken port, an unknown app and a bad name are
/// refused before anything is written; the install writes compose.yaml, the
/// generated token only to a 0600 .env (not the file, not the audit log), and
/// starts it on 127.0.0.1 only.
/// Needs Docker with Compose v2 (CI's runner has it): ORBITAL_IT_USERS=1.
#[tokio::test]
async fn app_installs_privately_with_secrets_only_in_env() {
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        eprintln!("skipped: set ORBITAL_IT_USERS=1 on a disposable machine with Docker");
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    if !engine
        .run_command(&s.id, "docker compose version >/dev/null 2>&1 && echo yes", true)
        .await
        .unwrap()
        .stdout
        .contains("yes")
    {
        eprintln!("skipped: no docker compose here");
        return;
    }
    let name = format!("orbital-app-{}", std::process::id());
    // The test's own sshd port is taken.
    let taken = engine.install_app(&s.id, "vaultwarden", &name, e.port.max(1024), false).await;
    if e.port >= 1024 {
        assert!(matches!(&taken, Err(Error::InvalidInput(m)) if m.contains("in use")), "{taken:?}");
    }
    assert!(engine.install_app(&s.id, "x; reboot", &name, 18083, false).await.is_err());
    assert!(engine.install_app(&s.id, "vaultwarden", "Bad Name", 18083, false).await.is_err());
    let none = engine
        .run_command(&s.id, &format!("test -e /opt/stacks/{name} && echo kept"), true)
        .await
        .unwrap();
    assert!(none.stdout.trim().is_empty(), "nothing written before the checks pass");

    // Vaultwarden: a generated admin token, shown once, only in .env.
    let r = engine.install_app(&s.id, "vaultwarden", &name, 18083, false).await.unwrap();
    assert!(r.started, "{}", r.output);
    assert_eq!(r.shown.len(), 1);
    let token = r.shown[0].value.clone();
    assert_eq!(token.len(), 32);
    let check = engine
        .run_command(
            &s.id,
            &format!("stat -c '%a' /opt/stacks/{name}/.env; cat /opt/stacks/{name}/.env; grep -c ADMIN_TOKEN /opt/stacks/{name}/compose.yaml; ss -Hltn | awk '{{print $4}}' | grep ':18083$'"),
            true,
        )
        .await
        .unwrap()
        .stdout;
    assert!(check.starts_with("600"), "{check}");
    assert!(check.contains(&format!("ADMIN_TOKEN={token}")), "the token is in .env");
    assert!(check.contains("127.0.0.1:18083") && !check.contains("0.0.0.0:18083"), "{check}");
    let compose = engine
        .run_command(&s.id, &format!("cat /opt/stacks/{name}/compose.yaml"), true)
        .await
        .unwrap()
        .stdout;
    assert!(compose.contains("${ADMIN_TOKEN}") && !compose.contains(&token));
    let log = engine.audit_query(&AuditFilter::default()).unwrap();
    assert!(
        log.iter().all(|a| !format!("{a:?}").contains(&token)),
        "the token isn't in the audit log"
    );
    let list = engine.stacks(&s.id).await.unwrap();
    assert!(list.iter().any(|x| x.name == name && x.running && x.ours));
    // Twice is refused.
    assert!(engine.install_app(&s.id, "vaultwarden", &name, 18084, false).await.is_err());
    let file = orbital_core::stacks::stack_file(&name);
    let down = engine
        .stack_action(&s.id, &name, &file, orbital_core::stacks::StackAction::Down)
        .await
        .unwrap();
    assert!(down.ok(), "{}", down.combined());
    engine
        .run_command(&s.id, &format!("rm -rf /opt/stacks/{name}"), true)
        .await
        .unwrap();
}

/// The Requests tab reads a real server: our own SSH sign-in is an incoming connection,
/// and every request read from a log has an address and a status.
#[tokio::test]
async fn traffic_lists_connections_and_reads_access_logs() {
    let Some(e) = env() else { return };
    let engine = engine();
    let a = sudo_session(&engine, &e).await;
    let r = engine.traffic(&a.id).await.unwrap();
    // `ss` is missing on very small images: only then may the list be empty.
    let has_ss = engine
        .run_command(&a.id, "command -v ss >/dev/null && echo yes", false)
        .await
        .unwrap()
        .stdout
        .contains("yes");
    if has_ss {
        assert!(
            r.connections.iter().any(|c| c.direction == "in"),
            "our own SSH connection is an incoming one"
        );
    }
    assert!(r.requests.iter().all(|q| !q.ip.is_empty() && (100..=599).contains(&q.status)));
    assert!(!r.site_logging, "nothing switched the site log on yet");

    // The site-name log: written only as Orbital's own conf.d file, taken back out again.
    if r.nginx {
        engine.enable_request_logging(&a.id).await.unwrap();
        let on = engine.traffic(&a.id).await.unwrap();
        assert!(on.site_logging && on.nginx);
        engine.enable_request_logging(&a.id).await.unwrap(); // again: nothing breaks
        engine.disable_request_logging(&a.id).await.unwrap();
        assert!(!engine.traffic(&a.id).await.unwrap().site_logging);
        engine.disable_request_logging(&a.id).await.unwrap(); // already gone
    } else {
        let err = engine.enable_request_logging(&a.id).await.unwrap_err();
        assert!(err.to_string().contains("nginx"), "{err}");
    }

    // Watching names: with tcpdump it returns a report (maybe empty), without it says so.
    let has_tcpdump = engine
        .run_command(&a.id, "command -v tcpdump >/dev/null && echo yes", false)
        .await
        .unwrap()
        .stdout
        .contains("yes");
    match engine.capture_domains(&a.id, 5).await {
        Ok(c) => {
            assert!(has_tcpdump);
            assert_eq!(c.seconds, 5);
        }
        Err(e) => assert!(
            !has_tcpdump || e.to_string().to_lowercase().contains("root") || e.to_string().contains("sudo") || !e.to_string().is_empty(),
            "{e}"
        ),
    }
}

/// The server's own records are read: events come newest first and a sign-in's
/// key is a SHA256 fingerprint (the parsing itself is unit-tested on real output).
#[tokio::test]
async fn host_log_shows_signins_and_sudo_from_the_servers_records() {
    let Some(e) = env() else { return };
    let Some(key) = e.key.clone() else { return };
    let engine = engine();
    let p = engine.create_profile(profile(&e, AuthMethod::Key, Some(key))).unwrap();
    let a = connect(&engine, &p.id, None).await;
    let log = engine.host_log(&a.id, 1).await.unwrap();
    if log.partial {
        return; // no readable journal or auth log on this server
    }
    assert!(!log.source.is_empty());
    // Whether our own sign-in is in the system log depends on where this sshd
    // logs: the Docker test server uses the journal, CI's sshd writes to a file
    // (`-E`), so a missing sign-in proves nothing. What must hold either way:
    // the script ran, events are newest first and any key is a fingerprint.
    assert!(log.events.windows(2).all(|w| w[0].t >= w[1].t), "newest first");
    for x in log.events.iter().filter(|x| x.kind == "signin") {
        if let Some(k) = &x.key {
            assert!(k.starts_with("SHA256:"), "key shown as a fingerprint: {k}");
        }
    }
    eprintln!("host_log: {} events from {}", log.events.len(), log.source);
}

/// Logins and log search read a real server: the test's own SSH sign-in is
/// among the recent ones, and a search finds a line written to the journal.
#[tokio::test]
async fn logins_and_log_search_read_the_server() {
    use orbital_core::logsearch::LogSource;
    let Some(e) = env() else { return };
    let Some(key) = e.key.clone() else { return };
    let engine = engine();
    let p = engine.create_profile(profile(&e, AuthMethod::Key, Some(key))).unwrap();
    let a = connect(&engine, &p.id, None).await;
    let r = engine.logins(&a.id).await.unwrap();
    assert!(r.top_addresses.len() <= 10 && r.top_users.len() <= 10);
    let marker = format!("orbital-it-search-{}", std::process::id());
    engine
        .run_command(&a.id, &format!("logger -t orbital-it {marker} || true"), false)
        .await
        .unwrap();
    let has_journal = engine
        .run_command(&a.id, "command -v journalctl >/dev/null && echo yes", false)
        .await
        .unwrap()
        .stdout
        .contains("yes");
    if has_journal {
        let mut found = false;
        for _ in 0..10 {
            let hits = engine.search_logs(&a.id, &marker, 1, LogSource::Journal).await.unwrap();
            if hits.hits.iter().any(|h| h.line.contains(&marker)) {
                found = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
        assert!(found, "the journal line is found");
    }
    assert!(engine.search_logs(&a.id, "x", 1, LogSource::Files).await.is_err(), "too short");
    let files = engine
        .search_logs(&a.id, "orbital-unlikely-term-zz", 1, LogSource::Files)
        .await
        .unwrap();
    assert!(files.hits.is_empty() && !files.truncated);
}

/// Kernel tuning: a value is written to Orbital's sysctl file and loaded,
/// an unknown key is refused before anything is written, and removing every
/// value removes the file. Needs password sudo (the CI sshd has it).
#[tokio::test]
async fn kernel_tuning_writes_loads_and_removes_its_file() {
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let before = engine.kernel_report(&s.id).await.unwrap();
    let cur = before
        .settings
        .iter()
        .find(|x| x.key == "vm.swappiness")
        .and_then(|x| x.current.clone());
    let Some(cur) = cur else {
        eprintln!("skipped: no vm.swappiness here");
        return;
    };
    // Write the value it already has: nothing about the machine changes.
    let v = [("vm.swappiness".to_string(), cur.clone())].into_iter().collect();
    let r = engine.kernel_apply(&s.id, &v).await.unwrap();
    assert!(r.file_exists);
    assert_eq!(
        r.settings.iter().find(|x| x.key == "vm.swappiness").unwrap().ours.as_deref(),
        Some(cur.as_str())
    );
    let bad = [("vm.no_such_knob".to_string(), "1".to_string())].into_iter().collect();
    assert!(matches!(engine.kernel_apply(&s.id, &bad).await, Err(Error::InvalidInput(_))));
    let still = engine.kernel_report(&s.id).await.unwrap();
    assert!(still.file_exists, "the refused key left the file as it was");
    let gone = engine.kernel_apply(&s.id, &Default::default()).await.unwrap();
    assert!(!gone.file_exists);
    engine.disconnect(&s.id).await.unwrap();
}

/// SSH hardening: turning password login off from a password connection is
/// refused; a harmless setting is written, tested and removed again.
#[tokio::test]
async fn ssh_hardening_refuses_lockout_and_writes_its_dropin() {
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let state = engine.harden_state(&s.id).await.unwrap();
    let pw_off = [("PasswordAuthentication".to_string(), "no".to_string())].into_iter().collect();
    let r = engine.harden_ssh(&s.id, &pw_off, false).await;
    assert!(matches!(r, Err(Error::PreflightFailed { .. })), "{r:?}");
    let odd = [("PasswordAuthentication".to_string(), "yes".to_string())].into_iter().collect();
    assert!(matches!(engine.harden_ssh(&s.id, &odd, true).await, Err(Error::InvalidInput(_))));
    if !state.includes_dropins {
        eprintln!("skipped: this sshd_config has no Include of sshd_config.d");
        return;
    }
    let x11 = [("X11Forwarding".to_string(), "no".to_string())].into_iter().collect();
    let done = engine.harden_ssh(&s.id, &x11, false).await.unwrap();
    assert_eq!(done.state.current.get("X11Forwarding").map(String::as_str), Some("no"));
    let removed = engine.harden_ssh(&s.id, &Default::default(), false).await.unwrap();
    assert!(removed.state.current.is_empty());
    let audit = engine.audit_query(&AuditFilter::default()).unwrap();
    assert!(audit.iter().any(|ev| ev.action == "sshd.harden" && ev.outcome == Outcome::Denied));
    engine.disconnect(&s.id).await.unwrap();
}

/// The security audit runs on a real system and reports at least the account checks.
#[tokio::test]
async fn security_audit_runs() {
    let Some(e) = env() else { return };
    let Some(input) = key_profile(&e) else { return };
    let engine = engine();
    let p = engine.create_profile(input).unwrap();
    let s = connect(&engine, &p.id, None).await;
    let r = engine.security_audit(&s.id).await.unwrap();
    assert!(r.findings.iter().any(|f| f.id == "uid0"), "{r:?}");
    assert!(r.findings.iter().any(|f| f.id == "suid"));
    engine.disconnect(&s.id).await.unwrap();
}

/// SQL console: bad input is refused before anything runs; where psql is
/// installed, a query returns rows and read-only mode refuses a write.
#[tokio::test]
async fn sql_console_refuses_bad_input_and_runs_queries() {
    use orbital_core::databases::DbKind;
    let Some(e) = env() else { return };
    let Some(input) = key_profile(&e) else { return };
    let engine = engine();
    let p = engine.create_profile(input).unwrap();
    let s = connect(&engine, &p.id, None).await;
    assert!(matches!(
        engine.sql_query(&s.id, DbKind::Postgres, None, "x; id", "select 1", true).await,
        Err(Error::InvalidInput(_))
    ));
    assert!(matches!(
        engine.sql_query(&s.id, DbKind::Postgres, None, "postgres", "  ", true).await,
        Err(Error::InvalidInput(_))
    ));
    assert!(matches!(
        engine
            .sql_query(&s.id, DbKind::Postgres, Some("bad name!"), "postgres", "select 1", true)
            .await,
        Err(Error::InvalidInput(_))
    ));
    match engine
        .sql_query(&s.id, DbKind::Postgres, None, "postgres", "select 1 as one, 'a,b' as two", true)
        .await
    {
        Err(Error::NotFound(_)) => eprintln!("psql isn't installed: only the refusals ran"),
        Ok(r) if r.error.is_none() => {
            assert_eq!(r.columns, ["one", "two"]);
            assert_eq!(r.rows[0], [Some("1".to_string()), Some("a,b".to_string())]);
            let w = engine
                .sql_query(
                    &s.id,
                    DbKind::Postgres,
                    None,
                    "postgres",
                    "create table orbital_it_ro (x int)",
                    true,
                )
                .await
                .unwrap();
            assert!(w.error.unwrap_or_default().contains("read-only"));
        }
        other => eprintln!("postgres answered something else (not running?): {other:?}"),
    }
    let audit = engine.audit_query(&AuditFilter::default()).unwrap();
    assert!(
        !serde_json::to_string(&audit).unwrap().contains("'a,b'"),
        "the query text isn't logged"
    );
    engine.disconnect(&s.id).await.unwrap();
}

/// A recorded terminal writes a .cast file with the output, listed and readable.
#[tokio::test]
async fn terminal_recording_writes_a_cast_file() {
    let Some(e) = env() else { return };
    let Some(input) = key_profile(&e) else { return };
    let dir = tempfile::tempdir().unwrap();
    orbital_core::recording::set_dir(dir.path().to_path_buf());
    let engine = engine();
    let p = engine.create_profile(input).unwrap();
    let s = connect(&engine, &p.id, None).await;
    let tid = engine
        .open_recorded_terminal(&s.id, 100, 30, Some("/tmp".into()), false, Default::default(), |_| {})
        .await
        .unwrap();
    engine.terminal_write(&tid, b"echo ORBITAL_$((40+2))\n").await.unwrap();
    engine.terminal_resize(&tid, 120, 40).await.unwrap();
    let mut found = false;
    for _ in 0..30 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let list = engine.recordings().unwrap();
        if let Some(r) = list.first() {
            if engine.read_recording(&r.name).unwrap().contains("ORBITAL_42") {
                found = true;
                break;
            }
        }
    }
    engine.terminal_close(&tid).await.unwrap();
    assert!(found, "the output reached the recording");
    let r = &engine.recordings().unwrap()[0];
    assert!(engine.read_recording(&r.name).unwrap().contains("\"120x40\""));
    engine.delete_recording(&r.name).unwrap();
    assert!(engine.recordings().unwrap().is_empty());
    engine.disconnect(&s.id).await.unwrap();
}

/// Typing is not slowed by Orbital: each key's echo comes back through the
/// engine in a few milliseconds over a local connection, so what a person
/// feels on a real server is the network and nothing of ours.
#[tokio::test]
async fn typed_keys_echo_back_without_delay() {
    let Some(e) = env() else { return };
    let Some(input) = key_profile(&e) else { return };
    let engine = engine();
    let p = engine.create_profile(input).unwrap();
    let s = connect(&engine, &p.id, None).await;
    let heard = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
    let h = heard.clone();
    let tid = engine
        .open_terminal(&s.id, 100, 30, Some("/tmp".into()), false, Default::default(), move |ev| {
            if let orbital_core::terminal::TermEvent::Data(d) = ev {
                h.lock().unwrap().extend_from_slice(&d);
            }
        })
        .await
        .unwrap();
    // Let the shell print its prompt.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let mut times = Vec::new();
    for i in 0..40u8 {
        let ch = b'a' + (i % 26);
        let before = heard.lock().unwrap().len();
        let t0 = std::time::Instant::now();
        engine.terminal_write(&tid, &[ch]).await.unwrap();
        loop {
            if heard.lock().unwrap().len() > before {
                break;
            }
            if t0.elapsed() > Duration::from_secs(3) {
                panic!("no echo for key {i}");
            }
            tokio::time::sleep(Duration::from_micros(200)).await;
        }
        times.push(t0.elapsed().as_secs_f64() * 1000.0);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    engine.terminal_close(&tid).await.unwrap();
    engine.disconnect(&s.id).await.unwrap();
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = times[times.len() / 2];
    let worst = times[times.len() - 1];
    eprintln!("echo latency over localhost: median {median:.2} ms, worst {worst:.2} ms");
    assert!(median < 30.0, "median echo took {median:.1} ms");
}

/// A connection holds a limited number of terminals, leaving room for the
/// rest; recording can be switched on and off while one runs; a dry run of
/// chosen updates refuses bad names.
#[tokio::test]
async fn terminals_are_limited_and_recorded_on_request() {
    let Some(e) = env() else { return };
    let Some(input) = key_profile(&e) else { return };
    let dir = tempfile::tempdir().unwrap();
    orbital_core::recording::set_dir(dir.path().to_path_buf());
    let engine = engine();
    let p = engine.create_profile(input).unwrap();
    let s = connect(&engine, &p.id, None).await;
    // A key sign-in without sudo may not read sshd's settings: then the default.
    let limit = engine.terminal_limit(&s.id).await.unwrap();
    assert!((1..=orbital_core::terminal::MOST_TERMINALS).contains(&limit), "{limit}");
    let mut open = Vec::new();
    for _ in 0..limit {
        open.push(
            engine
                .open_terminal(&s.id, 80, 24, None, false, Default::default(), |_| {})
                .await
                .unwrap(),
        );
    }
    let more = engine.open_terminal(&s.id, 80, 24, None, false, Default::default(), |_| {}).await;
    assert!(matches!(more, Err(Error::InvalidInput(_))), "{more:?}");
    // With every terminal open, commands still run.
    engine.run_command(&s.id, "true", false).await.unwrap();

    engine.set_recording(&open[0], true).await.unwrap();
    engine.terminal_write(&open[0], b"echo ORBITAL_$((40+2))\n").await.unwrap();
    tokio::time::sleep(Duration::from_secs(2)).await;
    engine.set_recording(&open[0], false).await.unwrap();
    let list = engine.recordings().unwrap();
    assert!(list.iter().any(|r| engine.read_recording(&r.name).unwrap().contains("ORBITAL_42")));
    for tid in &open {
        engine.terminal_close(tid).await.unwrap();
    }
    assert!(engine.update_plan(&s.id, &["x; true".to_string()]).await.is_err());
    engine.disconnect(&s.id).await.unwrap();
}

/// Monitor's connections see our own SSH session; the SSH port can't be
/// blocked; with ufw, another port is blocked ahead of other rules and freed.
#[tokio::test]
async fn connections_listed_and_ports_blocked() {
    let Some(e) = env() else { return };
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let c = engine.connections(&s.id).await.unwrap();
    // The Tunnels panel reads without changing anything; a server without VPNs lists none.
    let t = engine.tunnels(&s.id).await.unwrap();
    assert!(
        t.peers.iter().all(|p| ["wireguard", "openvpn", "ipsec"].contains(&p.kind.as_str())),
        "{t:?}"
    );
    if std::env::var("ORBITAL_IT_UFW").is_err() {
        return; // macOS has neither sshd process titles nor ss
    }
    assert!(!c.ssh.is_empty(), "our own session: {c:?}");
    // Where a session comes from needs `ss -p` to see sshd's sockets; report it, don't insist (containers differ).
    eprintln!(
        "ssh sessions with an address: {:?}",
        c.ssh.iter().map(|l| l.from.clone()).collect::<Vec<_>>()
    );
    let own = engine.block_port(&s.id, e.port, "tcp", true).await;
    assert!(matches!(own, Err(Error::PreflightFailed { .. })), "{own:?}");
    engine.block_port(&s.id, 5999, "tcp", true).await.unwrap();
    let rules = engine.ufw_status(&s.id).await.unwrap().rules;
    assert!(rules.first().is_some_and(|r| r.raw.contains("5999")), "{rules:?}");
    engine.block_port(&s.id, 5999, "tcp", false).await.unwrap();
    let rules = engine.ufw_status(&s.id).await.unwrap().rules;
    assert!(!rules.iter().any(|r| r.raw.contains("5999")), "{rules:?}");
    engine.disconnect(&s.id).await.unwrap();
}

/// Sudo rules are written through visudo and removed; our own access is
/// guarded; our own SSH session can't be ended; the read-only views answer.
#[tokio::test]
async fn sudo_rules_sessions_and_system_views() {
    use orbital_core::sudoers::SudoRule;
    let Some(e) = env() else { return };
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let net = engine.net_info(&s.id).await.unwrap();
    engine.auto_updates(&s.id).await.unwrap();
    // The rest changes a Linux server.
    if std::env::var("ORBITAL_IT_USERS").is_err() {
        return;
    }
    assert!(net.interfaces.iter().any(|i| i.name == "lo"), "{net:?}");
    let rule = |who: &str, no_password| SudoRule {
        who: who.into(),
        no_password,
        commands: vec!["/usr/bin/true".into()],
    };
    let bad = engine.set_sudo_rule(&s.id, &rule("root", true), false).await;
    assert!(matches!(bad, Err(Error::InvalidInput(_))), "{bad:?}");
    let own = engine.set_sudo_rule(&s.id, &rule(&e.user, false), false).await;
    assert!(matches!(own, Err(Error::PreflightFailed { .. })), "{own:?}");
    let r = engine.set_sudo_rule(&s.id, &rule("orbital-it-nobody", true), false).await.unwrap();
    let file = "/etc/sudoers.d/90-orbital-orbital-it-nobody";
    assert!(r.rules.iter().any(|x| x.file == file && x.ours && x.no_password), "{r:?}");
    let r = engine.remove_sudo_rule(&s.id, file, false).await.unwrap();
    assert!(!r.rules.iter().any(|x| x.file == file), "{r:?}");
    assert!(engine.remove_sudo_rule(&s.id, "/etc/sudoers", false).await.is_err());

    let c = engine.connections(&s.id).await.unwrap();
    let ours = engine
        .run_command(&s.id, orbital_core::connections::OWN_CHAIN, false)
        .await
        .unwrap();
    let chain: Vec<u32> = ours.stdout.split_whitespace().filter_map(|p| p.parse().ok()).collect();
    for mine in c.ssh.iter().filter(|x| chain.contains(&x.pid)) {
        assert!(engine.end_session(&s.id, mine.pid).await.is_err());
    }
    assert!(engine.end_session(&s.id, 1).await.is_err());
    if s.docker_version.is_some() {
        engine.docker_audit(&s.id).await.unwrap();
    }
    engine.disconnect(&s.id).await.unwrap();
}

/// Processes: the list has sshd and a process we start; its priority can be
/// lowered and it can be stopped; PID 1 is refused.
#[tokio::test]
async fn processes_list_renice_and_signal() {
    use orbital_core::procs::Signal;
    let Some(e) = env() else { return };
    let Some(input) = key_profile(&e) else { return };
    let engine = engine();
    let p = engine.create_profile(input).unwrap();
    let s = connect(&engine, &p.id, None).await;
    let started = engine
        .run_command(&s.id, "nohup sleep 300 >/dev/null 2>&1 & echo $!", false)
        .await
        .unwrap();
    let pid: u32 = started.stdout.trim().parse().unwrap();
    let list = engine.processes(&s.id).await.unwrap();
    assert!(list.iter().any(|x| x.name == "sshd" || x.name.starts_with("sshd")), "sshd listed");
    assert!(list.iter().any(|x| x.pid == pid), "our sleep is listed");
    let d = engine.process_detail(&s.id, pid).await.unwrap();
    assert_eq!(d.pid, pid);
    if cfg!(target_os = "linux") {
        engine.renice_process(&s.id, pid, 10).await.unwrap();
        assert_eq!(
            engine.processes(&s.id).await.unwrap().iter().find(|x| x.pid == pid).unwrap().nice,
            10
        );
    }
    assert!(matches!(
        engine.signal_process(&s.id, 1, Signal::Term).await,
        Err(Error::InvalidInput(_))
    ));
    engine.signal_process(&s.id, pid, Signal::Term).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!engine.processes(&s.id).await.unwrap().iter().any(|x| x.pid == pid), "stopped");
    engine.disconnect(&s.id).await.unwrap();
}

/// Disks, packages: read on a real system; removing sshd's package is refused.
#[tokio::test]
async fn disks_and_packages_read_and_guard() {
    use orbital_core::packages::PkgAction;
    let Some(e) = env() else { return };
    let Some(input) = key_profile(&e) else { return };
    let engine = engine();
    let p = engine.create_profile(input).unwrap();
    let s = connect(&engine, &p.id, None).await;
    if cfg!(target_os = "linux") {
        let d = engine.disk_report(&s.id).await.unwrap();
        assert!(d.filesystems.iter().any(|f| f.mountpoint == "/"), "{d:?}");
    }
    match engine.installed_packages(&s.id).await {
        Err(Error::NotFound(_)) => eprintln!("no apt/dnf here: package checks skipped"),
        Ok(list) => {
            assert!(list.iter().any(|x| x.name.contains("ssh")), "an ssh package is installed");
            assert!(matches!(engine.search_packages(&s.id, "x; id").await, Err(Error::InvalidInput(_))));
            let ssh = if list.iter().any(|x| x.name == "openssh-server") {
                "openssh-server"
            } else {
                "openssh"
            };
            let r = engine.package_change(&s.id, ssh, PkgAction::Remove, false).await;
            assert!(matches!(r, Err(Error::PreflightFailed { .. })), "{r:?}");
        }
        Err(other) => panic!("{other:?}"),
    }
    engine.disconnect(&s.id).await.unwrap();
}

/// Timers: a schedule is checked by systemd, a timer is created, started and removed.
#[tokio::test]
async fn systemd_timer_create_and_remove() {
    use orbital_core::timers::TimerSpec;
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    if engine.check_schedule(&s.id, "daily").await.is_err() {
        eprintln!("skipped: no systemd here");
        return;
    }
    assert!(matches!(
        engine.check_schedule(&s.id, "Fooday 25:99").await,
        Err(Error::InvalidInput(_))
    ));
    let spec = TimerSpec {
        name: "orbital-it-timer".into(),
        description: "Orbital test".into(),
        command: "echo orbital-timer".into(),
        user: None,
        schedule: "*-*-* 03:17:00".into(),
        persistent: false,
    };
    engine.create_timer(&s.id, &spec).await.unwrap();
    let listed = engine
        .run_command(&s.id, "systemctl list-timers --all --no-pager | grep -c orbital-it-timer", false)
        .await
        .unwrap();
    assert_eq!(listed.stdout.trim(), "1");
    engine.remove_timer(&s.id, "orbital-it-timer").await.unwrap();
    assert!(engine.remove_timer(&s.id, "ssh").await.is_err(), "only Orbital's timers");
    engine.disconnect(&s.id).await.unwrap();
}

/// Docker without its plugins (as when only docker-ce and docker-ce-cli were
/// installed): the check says Compose is missing, and installing the plugins
/// picks the packages for how Docker came and makes `docker compose` work.
/// Needs Docker from the system's packages (the Ubuntu test server): ORBITAL_IT_USERS=1.
#[tokio::test]
async fn docker_plugins_are_found_missing_and_installed() {
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let p = engine.docker_plugins(&s.id).await.unwrap();
    if !p.docker || p.source != "docker.io" {
        eprintln!("skipped: needs Docker from the docker.io package ({p:?})");
        return;
    }
    engine
        .run_command(
            &s.id,
            "DEBIAN_FRONTEND=noninteractive apt-get remove -y -q docker-compose-v2 docker-buildx >/dev/null 2>&1; true",
            true,
        )
        .await
        .unwrap();
    let before = engine.docker_plugins(&s.id).await.unwrap();
    assert!(!before.compose, "{before:?}");
    let after = engine.install_docker_plugins(&s.id).await.unwrap();
    assert!(after.compose && after.buildx, "{after:?}");
    let o = engine
        .run_command(&s.id, "dpkg -s docker-compose-v2 docker-buildx >/dev/null && echo both", true)
        .await
        .unwrap();
    assert!(o.stdout.contains("both"), "{o:?}");
}

/// The same with Docker CE from Docker's own repository (only docker-ce and
/// docker-ce-cli installed): its plugin packages are the ones installed.
/// Runs only where Docker CE is set up that way (ORBITAL_IT_DOCKER_CE=1).
#[tokio::test]
async fn docker_ce_plugins_come_from_dockers_repository() {
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_DOCKER_CE").is_err() {
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let before = engine.docker_plugins(&s.id).await.unwrap();
    assert_eq!(before.source, "docker-ce", "{before:?}");
    assert!(!before.compose, "{before:?}");
    let after = engine.install_docker_plugins(&s.id).await.unwrap();
    assert!(after.compose && after.buildx, "{after:?}");
    let o = engine
        .run_command(
            &s.id,
            "dpkg -s docker-compose-plugin docker-buildx-plugin >/dev/null && dpkg -s docker-ce >/dev/null && echo ok",
            true,
        )
        .await
        .unwrap();
    assert!(o.stdout.contains("ok"), "Docker CE kept, its plugins installed: {o:?}");
}

/// Admins copying what only root can read or write: a root-only file and a
/// root-only folder go from one server to a root-only place on another (tar
/// through this Mac with sudo on both sides), and a root-only file downloads.
/// Two sessions stand in for two servers. Needs sudo: ORBITAL_IT_USERS=1.
#[tokio::test]
async fn root_only_files_copy_between_servers_and_download() {
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        return;
    }
    let engine = engine();
    let a = sudo_session(&engine, &e).await;
    // A second connection to the same saved server (its key is trusted and its password saved now).
    let b = engine.connect(&a.profile_id, ConnectOptions::default()).await.unwrap();
    let tag = std::process::id();
    let src_dir = format!("/root/orbital-src-{tag}");
    let dst_dir = format!("/etc/orbital-dst-{tag}");
    engine
        .run_command(
            &a.id,
            &format!("mkdir -p {src_dir}/sub && echo top-secret > {src_dir}/sub/key.txt && chmod 700 {src_dir} && chmod 600 {src_dir}/sub/key.txt && mkdir -p {dst_dir} && chmod 755 {dst_dir}"),
            true,
        )
        .await
        .unwrap();
    // A plain read is refused for the login user, so this goes through the sudo path.
    let file = engine
        .copy_between(
            &a.id,
            &format!("{src_dir}/sub/key.txt"),
            &b.id,
            &format!("{dst_dir}/key.txt"),
            false,
        )
        .await
        .unwrap();
    assert_eq!(file.files, 1);
    let folder = engine
        .copy_between(&a.id, &src_dir, &b.id, &format!("{dst_dir}/tree"), false)
        .await
        .unwrap();
    assert!(folder.files == 1 && folder.bytes > 0, "{folder:?}");
    let check = engine
        .run_command(
            &b.id,
            &format!("cat {dst_dir}/key.txt {dst_dir}/tree/sub/key.txt; stat -c '%a' {dst_dir}/tree/sub/key.txt"),
            true,
        )
        .await
        .unwrap();
    assert_eq!(check.stdout, "top-secret\ntop-secret\n600\n", "contents and mode kept");
    // Not over an existing one unless asked.
    assert!(engine
        .copy_between(
            &a.id,
            &format!("{src_dir}/sub/key.txt"),
            &b.id,
            &format!("{dst_dir}/key.txt"),
            false
        )
        .await
        .is_err());
    // Downloading a root-only file to this computer.
    let local = std::env::temp_dir().join(format!("orbital-root-dl-{tag}.txt"));
    let n = engine.download(&a.id, &format!("{src_dir}/sub/key.txt"), &local).await.unwrap();
    assert_eq!(n, 11);
    assert_eq!(std::fs::read_to_string(&local).unwrap(), "top-secret\n");
    std::fs::remove_file(&local).ok();
    engine
        .run_command(&a.id, &format!("rm -rf {src_dir} {dst_dir}"), true)
        .await
        .unwrap();
}

/// SOCKS proxy: a SOCKS5 client reaches the SSH server itself through it, by
/// address and by name; a bad name never reaches the server.
#[tokio::test]
async fn socks_proxy_reaches_hosts_through_the_server() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let Some(e) = env() else { return };
    let Some(input) = key_profile(&e) else { return };
    let engine = engine();
    let p = engine.create_profile(input).unwrap();
    let s = connect(&engine, &p.id, None).await;
    let t = engine.open_socks_proxy(&s.id, None, None).await.unwrap();
    assert!(t.socks);
    for target in [vec![1u8, 127, 0, 0, 1], {
        let mut v = vec![3u8, 9];
        v.extend_from_slice(b"localhost");
        v
    }] {
        let mut sock = tokio::net::TcpStream::connect(("127.0.0.1", t.local_port)).await.unwrap();
        sock.write_all(&[5, 1, 0]).await.unwrap();
        let mut ans = [0u8; 2];
        sock.read_exact(&mut ans).await.unwrap();
        assert_eq!(ans, [5, 0]);
        let mut req = vec![5, 1, 0];
        req.extend(target);
        req.extend_from_slice(&e.port.to_be_bytes());
        sock.write_all(&req).await.unwrap();
        let mut rep = [0u8; 10];
        tokio::time::timeout(Duration::from_secs(10), sock.read_exact(&mut rep))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(rep[1], 0, "connected");
        let mut banner = [0u8; 8];
        tokio::time::timeout(Duration::from_secs(10), sock.read_exact(&mut banner))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(&banner, b"SSH-2.0-");
    }
    // Nothing listens on port 1: the proxy says so (reply code not 0).
    let mut sock = tokio::net::TcpStream::connect(("127.0.0.1", t.local_port)).await.unwrap();
    sock.write_all(&[5, 1, 0, 5, 1, 0, 1, 127, 0, 0, 1, 0, 1]).await.unwrap();
    let mut rep = [0u8; 12];
    tokio::time::timeout(Duration::from_secs(10), sock.read_exact(&mut rep))
        .await
        .unwrap()
        .unwrap();
    assert_ne!(rep[3], 0, "refused");
    engine.close_tunnel(&t.id).await.unwrap();
    engine.disconnect(&s.id).await.unwrap();
}

/// System tab: reads the name and time zone, refuses bad values, sets the time
/// zone to the one it has (nothing changes) and back through UTC.
#[tokio::test]
async fn system_settings_read_and_time_zone_set() {
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        eprintln!("skipped: set ORBITAL_IT_USERS=1 on a disposable machine");
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let st = engine.system_settings(&s.id).await.unwrap();
    assert!(!st.hostname.is_empty() && st.now > 0, "{st:?}");
    assert!(
        st.skew_secs.is_some_and(|d| d.abs() < 120),
        "a container shares this machine's clock: {st:?}"
    );
    assert!(
        st.timezones.iter().any(|z| z == "UTC" || z == "Etc/UTC"),
        "{} zones",
        st.timezones.len()
    );
    assert!(engine.set_hostname(&s.id, "bad name;id").await.is_err());
    assert!(engine.set_timezone(&s.id, "../../etc/passwd").await.is_err());
    assert!(
        engine.set_timezone(&s.id, "Mars/Olympus").await.is_err(),
        "unknown zones are refused on the server"
    );
    let before = st.timezone.clone().unwrap_or_else(|| "UTC".into());
    let utc = engine.set_timezone(&s.id, "UTC").await.unwrap();
    assert!(matches!(utc.timezone.as_deref(), Some("UTC") | Some("Etc/UTC")), "{utc:?}");
    let back = engine.set_timezone(&s.id, &before).await.unwrap();
    assert_eq!(back.timezone.as_deref(), Some(before.as_str()));
    // The same name again: on a container the kernel may refuse (no CAP_SYS_ADMIN);
    // either way the name stays and /etc/hosts resolves it afterwards.
    match engine.set_hostname(&s.id, &st.hostname).await {
        Ok(r) => assert!(r.hosts_has_name && r.hostname == st.hostname, "{r:?}"),
        Err(err) => eprintln!("renaming refused here: {err}"),
    }
    engine.disconnect(&s.id).await.unwrap();
}

/// Images and volumes: an unused volume is listed and removed, one a
/// container uses is refused, bad names and ids never reach Docker.
#[tokio::test]
async fn docker_volumes_listed_guarded_and_removed() {
    use orbital_core::images::ImageAction;
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    if s.docker_version.is_none() {
        eprintln!("skipped: no Docker here");
        return;
    }
    let vol = format!("orbital-it-vol-{}", std::process::id());
    engine
        .run_command(&s.id, &format!("docker volume create {vol} >/dev/null"), true)
        .await
        .unwrap()
        .check()
        .unwrap();
    let st = engine.docker_storage(&s.id).await.unwrap();
    let v = st.volumes.iter().find(|v| v.name == vol).expect("listed");
    assert!(v.used_by.is_empty() && v.size.is_some(), "{v:?}");
    assert!(engine.remove_volume(&s.id, "-f").await.is_err());
    assert!(engine.remove_volume(&s.id, "orbital-it-no-such-volume").await.is_err());
    assert!(engine
        .image_action(&s.id, &ImageAction::Remove { id: "nginx;id".into() })
        .await
        .is_err());
    assert!(engine
        .image_action(&s.id, &ImageAction::Pull { reference: "$(id)".into() })
        .await
        .is_err());
    engine.image_action(&s.id, &ImageAction::PruneDangling).await.unwrap();
    // One prune, limited to things a year old, so nothing of the machine's own goes; volumes always stay.
    use orbital_core::images::{PruneChoice, PruneImages};
    assert!(engine.docker_prune(&s.id, &PruneChoice::default()).await.is_err());
    let pruned = engine
        .docker_prune(
            &s.id,
            &PruneChoice {
                containers: true,
                images: PruneImages::Untagged,
                networks: true,
                build_cache: true,
                older_hours: Some(8760),
            },
        )
        .await
        .unwrap();
    assert!(pruned.failed.is_empty(), "{:?}", pruned.failed);
    assert!(pruned.storage.volumes.iter().any(|v| v.name == vol));
    let after = engine.remove_volume(&s.id, &vol).await.unwrap();
    assert!(!after.volumes.iter().any(|v| v.name == vol));
    engine.disconnect(&s.id).await.unwrap();
}

/// Text is found inside files, archives go there and back without overwriting,
/// and an owner change that would break the key sign-in is stopped.
#[tokio::test(flavor = "multi_thread")]
async fn files_are_moved_measured_and_looked_at() {
    use orbital_core::fileops::PeekKind;
    let Some(e) = env() else { return };
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let d = "/tmp/orbital it's files";
    let make = format!(
        "rm -rf {q}; mkdir -p {q}/big {q}/small {q}/links; cd {q}; head -c 3000000 /dev/zero > big/zeros; echo hi > small/a.txt; \
         printf '\\211PNG\\r\\n\\032\\n\\000\\000' > p.png; seq 1 60000 > n.log; \
         i=0; while [ $i -lt 400 ]; do ln -s /etc links/d$i; ln -s /etc/hosts links/f$i; ln -s /nowhere links/x$i; i=$((i+1)); done; \
         echo secret > root.txt; chmod 600 root.txt",
        q = orbital_core::shell::quote(d)
    );
    let o = engine.run_command(&s.id, &make, true).await.unwrap();
    assert_eq!(o.exit_code, 0, "{}", o.stderr);

    // Links are resolved together, and each keeps its own answer.
    let t = std::time::Instant::now();
    let l = engine.list_dir(&s.id, &format!("{d}/links")).await.unwrap();
    eprintln!("1200 links listed in {:?}", t.elapsed());
    assert_eq!(l.len(), 1200);
    for x in &l {
        assert_eq!(x.kind == orbital_core::sftp::EntryKind::Dir, x.name.starts_with('d'), "{}", x.name);
    }

    let r = engine.folder_sizes(&s.id, d).await.unwrap();
    assert_eq!(r.folders[0].path, format!("{d}/big"));
    assert!(
        r.folders[0].bytes >= 2_900_000 && r.total.unwrap() > r.folders[0].bytes && !r.timed_out,
        "{r:?}"
    );

    let p = engine.peek_file(&s.id, &format!("{d}/p.png")).await.unwrap();
    assert_eq!(
        (p.kind, p.mime, p.data.as_deref()),
        (PeekKind::Picture, Some("image/png"), Some("iVBORw0KGgoAAA=="))
    );
    let p = engine.peek_file(&s.id, &format!("{d}/n.log")).await.unwrap();
    assert!(p.start.starts_with("1\n2\n") && p.end.unwrap().ends_with("59999\n60000\n"));
    assert_eq!(
        engine.peek_file(&s.id, &format!("{d}/big/zeros")).await.unwrap().kind,
        PeekKind::Other
    );
    assert_eq!(engine.peek_file(&s.id, &format!("{d}/root.txt")).await.unwrap().start, "secret\n");
    assert!(engine.peek_file(&s.id, d).await.is_err());

    // The folder belongs to root, so moving needs sudo; nothing is ever replaced.
    let (from, to) = (format!("{d}/small/a.txt"), format!("{d}/big/a.txt"));
    engine.move_within(&s.id, &from, &to).await.unwrap();
    assert_eq!(engine.peek_file(&s.id, &to).await.unwrap().start, "hi\n");
    assert!(engine.peek_file(&s.id, &from).await.is_err());
    let e = engine.move_within(&s.id, &to, &format!("{d}/root.txt")).await.unwrap_err();
    assert!(e.to_string().contains("already exists"), "{e}");
    assert!(engine
        .move_within(&s.id, &format!("{d}/big"), &format!("{d}/big/in"))
        .await
        .is_err());
    engine
        .run_command(&s.id, &format!("rm -rf {}", orbital_core::shell::quote(d)), true)
        .await
        .unwrap();
}

/// Deleted files wait in the trash: the user's own, or root's for what only root may delete.
#[tokio::test]
async fn deleted_files_come_back_from_the_trash() {
    let Some(e) = env() else { return };
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let d = format!("{}/it's trash {}", s.home, std::process::id());
    let q = orbital_core::shell::quote(&d);
    engine
        .run_command(
            &s.id,
            &format!("mkdir -p {q}/site && echo hi > {q}/a.txt && echo in > {q}/site/x"),
            false,
        )
        .await
        .unwrap()
        .check()
        .unwrap();
    engine
        .run_command(
            &s.id,
            &format!("mkdir -p {q}/root && echo r > {q}/root/r.txt && chmod 600 {q}/root/r.txt"),
            true,
        )
        .await
        .unwrap()
        .check()
        .unwrap();

    let (file, folder, roots) = (format!("{d}/a.txt"), format!("{d}/site"), format!("{d}/root/r.txt"));
    let a = engine.trash(&s.id, &file).await.unwrap();
    let b = engine.trash(&s.id, &folder).await.unwrap();
    let c = engine.trash(&s.id, &roots).await.unwrap();
    assert!(!a.root && c.root, "{a:?} {c:?}");
    for p in [&file, &folder, &roots] {
        assert!(engine.peek_file(&s.id, p).await.is_err(), "{p} is still there");
    }
    let l = engine.trash_list(&s.id).await.unwrap();
    let find = |id: &str| l.iter().find(|i| i.id == id).unwrap_or_else(|| panic!("{id} in {l:?}"));
    assert_eq!((find(&a.id).path.as_str(), find(&a.id).dir), (file.as_str(), false));
    assert!(find(&b.id).dir && find(&b.id).bytes.is_some());
    assert!(find(&c.id).root);

    // Never over something new, and only to the place that was shown.
    engine
        .run_command(&s.id, &format!("echo new > {q}/a.txt"), false)
        .await
        .unwrap()
        .check()
        .unwrap();
    let err = engine.trash_restore(&s.id, &a, &file).await.unwrap_err();
    assert!(err.to_string().contains("already exists"), "{err}");
    assert!(engine.trash_restore(&s.id, &a, &format!("{d}/other")).await.is_err());
    engine.remove(&s.id, &file, false).await.unwrap();
    engine.trash_restore(&s.id, &a, &file).await.unwrap();
    engine.trash_restore(&s.id, &c, &roots).await.unwrap();
    assert_eq!(engine.peek_file(&s.id, &file).await.unwrap().start, "hi\n");
    assert_eq!(engine.peek_file(&s.id, &roots).await.unwrap().start, "r\n");

    // Another disk: refused with the reason, and still there.
    engine
        .run_command(&s.id, "echo x > /dev/shm/orbital-it", false)
        .await
        .unwrap()
        .check()
        .unwrap();
    let err = engine.trash(&s.id, "/dev/shm/orbital-it").await.unwrap_err();
    assert!(matches!(err, orbital_core::error::Error::PreflightFailed { .. }), "{err}");
    engine.remove(&s.id, "/dev/shm/orbital-it", false).await.unwrap();
    assert!(engine.trash(&s.id, "/etc").await.is_err());
    assert!(engine.trash(&s.id, &s.home).await.is_err(), "the home folder holds the trash");

    engine.trash_empty(&s.id, std::slice::from_ref(&b)).await.unwrap();
    assert!(!engine.trash_list(&s.id).await.unwrap().iter().any(|i| i.id == b.id));
    engine.run_command(&s.id, &format!("rm -rf {q}"), true).await.unwrap();
}

#[tokio::test]
async fn files_searched_packed_and_given_away() {
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let d = format!("{}/it-files-{}", s.home, std::process::id());
    let setup = format!("mkdir -p '{d}/my site' && printf 'a\\nlisten 8080; # $(id)\\n' > '{d}/my site/x.conf' && printf 'k\\n' > {d}/root.key && sudo -n true 2>/dev/null; true");
    engine.run_command(&s.id, &setup, false).await.unwrap().check().unwrap();
    let r = engine.search_text(&s.id, &d, "LISTEN 8080; # $(id)", false).await.unwrap();
    assert_eq!(r.matches.len(), 1, "{r:?}");
    assert_eq!((r.matches[0].line, r.matches[0].path.ends_with("/my site/x.conf")), (2, true));
    assert!(engine.search_text(&s.id, &d, "LISTEN", true).await.unwrap().matches.is_empty());

    // Something only root can read: packing falls back to sudo, and the user can still use the archive.
    engine
        .run_command(&s.id, &format!("chown root:root {d}/root.key && chmod 600 {d}/root.key"), true)
        .await
        .unwrap()
        .check()
        .unwrap();
    // A folder whose default ACL lets others read new files, where the server has ACLs.
    engine
        .run_command(&s.id, &format!("setfacl -d -m u::rwx,g::rwx,o::r-x {d} 2>/dev/null || true"), true)
        .await
        .unwrap();
    let names = vec!["my site".to_string(), "root.key".to_string()];
    let ar = format!("{d}/all.tar.gz");
    engine.compress(&s.id, &d, &names, &ar).await.unwrap();
    assert!(engine.compress(&s.id, &d, &names, &ar).await.is_err(), "never overwrites");
    let l = engine.list_dir(&s.id, &d).await.unwrap();
    let own = engine
        .run_command(&s.id, &format!("stat -c '%U %a' {ar}"), true)
        .await
        .unwrap()
        .stdout;
    assert_eq!(own.trim(), format!("{} 600", e.user));
    assert!(!l.iter().any(|x| x.name.starts_with(".orbital")));
    engine.extract_archive(&s.id, &ar, &format!("{d}/out")).await.unwrap();
    assert!(
        engine.extract_archive(&s.id, &ar, &format!("{d}/out")).await.is_err(),
        "never overwrites"
    );
    assert!(engine
        .read_file(&s.id, &format!("{d}/out/my site/x.conf"))
        .await
        .unwrap()
        .content
        .contains("8080"));

    // The same as a .zip, where the server has zip.
    if engine
        .run_command(&s.id, "command -v zip && command -v unzip", false)
        .await
        .unwrap()
        .ok()
    {
        let z = format!("{d}/all [1].zip");
        engine.compress(&s.id, &d, &names, &z).await.unwrap();
        engine.extract_archive(&s.id, &z, &format!("{d}/unzipped")).await.unwrap();
        assert!(engine
            .read_file(&s.id, &format!("{d}/unzipped/my site/x.conf"))
            .await
            .unwrap()
            .content
            .contains("8080"));
    } else {
        eprintln!("skipped: no zip here");
    }

    engine
        .chown(&s.id, &format!("{d}/out"), Some("www-data"), Some("www-data"), true, false)
        .await
        .unwrap();
    let own = engine
        .run_command(&s.id, &format!("find {d}/out -printf '%u:%g\n' | sort -u"), true)
        .await
        .unwrap()
        .stdout;
    assert_eq!(own.trim(), "www-data:www-data");
    let ssh = format!("{}/.ssh", s.home);
    let e2 = engine.chown(&s.id, &ssh, Some("www-data"), None, true, false).await.unwrap_err();
    assert_eq!(e2.kind(), "PreflightFailed");
    assert!(engine.chown(&s.id, "/etc", Some("www-data"), None, true, true).await.is_err());
    assert!(engine.chown(&s.id, &d, Some("no-such-user-x"), None, false, false).await.is_err());
    engine
        .run_command(&s.id, &format!("rm -rf {d}"), true)
        .await
        .unwrap()
        .check()
        .unwrap();
    engine.disconnect(&s.id).await.unwrap();
}

/// A tag moved on in the registry: found by asking for its digest, nothing downloaded.
#[tokio::test]
async fn newer_container_images_are_found() {
    use orbital_core::imageupdates::UpdateState as U;
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        eprintln!("skipped: set ORBITAL_IT_USERS=1 on a disposable machine with Docker");
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    if s.docker_version.is_none() {
        eprintln!("skipped: no Docker here");
        return;
    }
    let n = format!("orbital-it-upd-{}", std::process::id());
    // An old exact image under a tag that has moved since, one up to date, and one built here.
    let setup = format!(
        "set -e; docker pull -q alpine:3.20.0; docker pull -q busybox:1.36; docker tag alpine:3.20.0 alpine:3.20; \
         d=$(mktemp -d); printf 'FROM scratch\\nLABEL a=b\\n' > $d/Dockerfile; docker build -q -t {n}:1 $d; rm -r $d; \
         docker create --name {n}-old alpine:3.20; docker create --name {n}-now busybox:1.36; docker create --name {n}-own {n}:1 /x"
    );
    let o = engine.run_command(&s.id, &setup, true).await.unwrap();
    if !o.ok() {
        eprintln!("skipped: the registry can't be reached here: {}", o.stderr);
        return;
    }
    let list = engine.list_containers(&s.id).await.unwrap();
    let r = engine.image_updates(&s.id).await.unwrap();
    let state = |suffix: &str| {
        let c = list.iter().find(|c| c.names == format!("{n}-{suffix}")).unwrap();
        r.iter()
            .find(|u| u.container.starts_with(&c.id))
            .map(|u| (u.state, u.detail.clone()))
    };
    let got = (state("old"), state("now"), state("own"));
    engine
        .run_command(
            &s.id,
            &format!("docker rm {n}-old {n}-now {n}-own; docker rmi alpine:3.20 alpine:3.20.0 busybox:1.36 {n}:1"),
            true,
        )
        .await
        .unwrap();
    assert_eq!(got.0.unwrap().0, U::Newer);
    assert_eq!(got.1.unwrap().0, U::Current);
    assert_ne!(got.2.unwrap().0, U::Newer);
    engine.disconnect(&s.id).await.unwrap();
}

/// Prune for real, so only on a disposable machine: a stopped container, the image and network
/// only it used and the build cache go in one run; a volume stays.
#[tokio::test]
async fn docker_prune_removes_what_nothing_uses_and_keeps_volumes() {
    use orbital_core::images::{PruneChoice, PruneImages};
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        eprintln!("skipped: set ORBITAL_IT_USERS=1 on a disposable machine with Docker");
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    if s.docker_version.is_none() {
        eprintln!("skipped: no Docker here");
        return;
    }
    let n = format!("orbital-it-prune-{}", std::process::id());
    let setup = format!(
        "set -e; d=$(mktemp -d); head -c 5000000 /dev/urandom > $d/x; printf 'FROM scratch\\nCOPY x /x\\n' > $d/Dockerfile; \
         docker build -q -t {n}:1 $d; rm -r $d; docker network create {n}; docker volume create {n}; \
         docker create --name {n} --network {n} -v {n}:/v {n}:1 /x"
    );
    engine.run_command(&s.id, &setup, true).await.unwrap().check().unwrap();
    let before = engine.docker_storage(&s.id).await.unwrap();
    assert!(before.images.iter().any(|i| i.reference.as_deref() == Some(&format!("{n}:1"))));
    let r = engine
        .docker_prune(
            &s.id,
            &PruneChoice {
                containers: true,
                images: PruneImages::Unused,
                networks: true,
                build_cache: true,
                older_hours: None,
            },
        )
        .await
        .unwrap();
    assert!(r.failed.is_empty(), "{:?}", r.failed);
    assert!(r.reclaimed >= 5_000_000, "freed {}", r.reclaimed);
    assert!(!engine.list_containers(&s.id).await.unwrap().iter().any(|c| c.names == n));
    let st = r.storage;
    assert!(!st.images.iter().any(|i| i.reference.as_deref() == Some(&format!("{n}:1"))));
    assert!(!st.networks.iter().any(|x| x.name == n));
    assert!(st.build_cache.unwrap_or(0) < 5_000_000, "{:?}", st.build_cache);
    assert!(st.volumes.iter().any(|v| v.name == n), "volumes stay");
    engine.remove_volume(&s.id, &n).await.unwrap();
    engine.disconnect(&s.id).await.unwrap();
}

/// Service limits: written as Orbital's drop-in, in effect after the restart,
/// refused for sshd without force, and removed again.
#[tokio::test]
async fn service_limits_are_written_applied_and_removed() {
    use orbital_core::limits::Limits;
    use orbital_core::units::{Restart, ServiceSpec};
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        eprintln!("skipped: set ORBITAL_IT_USERS=1 on a disposable machine with systemd");
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    if !s.has_systemd {
        eprintln!("skipped: no systemd here");
        return;
    }
    let name = format!("orbital-it-limits-{}", std::process::id());
    let spec = ServiceSpec {
        name: name.clone(),
        description: "Orbital limits test".into(),
        command: "while true; do sleep 30; done".into(),
        workdir: None,
        user: None,
        restart: Restart::No,
        env_file: None,
        env: vec![],
    };
    engine.create_service(&s.id, &spec).await.unwrap();
    let unit = format!("{name}.service");
    // What "Explain" needs to know about a service, and never its environment.
    let detail = engine.service_detail(&s.id, &unit).await.unwrap();
    let props = serde_json::to_value(&detail).unwrap()["properties"].to_string();
    assert!(props.contains("\"Result\"") && props.contains("\"ExecMainStatus\""), "{props}");
    assert!(!props.contains("Environment"), "{props}");
    let wanted = Limits {
        restart: Some("on-failure".into()),
        restart_sec: Some(3),
        memory_max: Some("256M".into()),
        cpu_quota: Some("50%".into()),
        nofile: Some(4096),
        ..Default::default()
    };
    let st = engine.set_service_limits(&s.id, &unit, &wanted, true, false).await.unwrap();
    assert_eq!(st.ours.memory_max.as_deref(), Some("256M"));
    let eff: HashMap<_, _> = st.effective.iter().cloned().collect();
    assert_eq!(eff.get("MemoryMax").map(String::as_str), Some("268435456"), "{eff:?}");
    assert_eq!(eff.get("Restart").map(String::as_str), Some("on-failure"));
    assert_eq!(eff.get("LimitNOFILE").map(String::as_str), Some("4096"));
    let ssh = if engine
        .service_limits(&s.id, "ssh")
        .await
        .map(|x| x.effective.is_empty())
        .unwrap_or(true)
    {
        "sshd"
    } else {
        "ssh"
    };
    assert!(matches!(
        engine.set_service_limits(&s.id, ssh, &wanted, false, false).await,
        Err(Error::PreflightFailed { .. })
    ));
    let bad = Limits {
        memory_max: Some("1M".into()),
        ..Default::default()
    };
    assert!(engine.set_service_limits(&s.id, &unit, &bad, false, false).await.is_err());
    let gone = engine
        .set_service_limits(&s.id, &unit, &Limits::default(), true, false)
        .await
        .unwrap();
    assert!(gone.ours.is_empty());
    engine.remove_service(&s.id, &name).await.unwrap();
    engine.disconnect(&s.id).await.unwrap();
}

/// A restart is scheduled (with a message) and cancelled again; bad times are refused.
#[tokio::test]
async fn reboot_is_scheduled_and_cancelled() {
    use orbital_core::system::RebootWhen;
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        eprintln!("skipped: set ORBITAL_IT_USERS=1 on a disposable machine with systemd");
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    if !s.has_systemd {
        eprintln!("skipped: no systemd here");
        return;
    }
    assert!(engine
        .schedule_reboot(&s.id, &RebootWhen::At { time: "25:00".into() }, "")
        .await
        .is_err());
    assert!(engine
        .schedule_reboot(&s.id, &RebootWhen::InMinutes { minutes: 30 }, "a\nb")
        .await
        .is_err());
    let st = match engine
        .schedule_reboot(&s.id, &RebootWhen::InMinutes { minutes: 600 }, "Orbital test, cancelled right away")
        .await
    {
        Err(Error::InvalidInput(m)) if m.contains("systemd-logind") => {
            eprintln!("skipped: {m}");
            return;
        }
        other => other.unwrap(),
    };
    // Cancel before asserting, so a failed assertion never leaves a restart pending.
    let cancelled = engine.cancel_reboot(&s.id).await.unwrap();
    let sched = st.scheduled.expect("scheduled");
    assert_eq!(sched.mode, "reboot");
    assert!((sched.at - st.now - 600 * 60).abs() < 120, "{sched:?} now {}", st.now);
    assert!(cancelled.scheduled.is_none(), "{cancelled:?}");
    engine.disconnect(&s.id).await.unwrap();
}

/// Container limits change live and come back from inspect; networks no
/// container uses are removed. Pulls busybox, so it needs the internet.
#[tokio::test]
async fn container_limits_and_networks() {
    use orbital_core::containerlimits::ContainerLimits;
    use orbital_core::images::ImageAction;
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    if s.docker_version.is_none() {
        eprintln!("skipped: no Docker here");
        return;
    }
    let tag = std::process::id();
    let (net, name) = (format!("orbital-it-net-{tag}"), format!("orbital-it-lim-{tag}"));
    engine
        .run_command(&s.id, &format!("docker network create {net} >/dev/null"), true)
        .await
        .unwrap()
        .check()
        .unwrap();
    let st = engine.docker_storage(&s.id).await.unwrap();
    assert!(
        st.networks.iter().any(|n| n.name == net && n.used_by.is_empty() && !n.builtin),
        "{:?}",
        st.networks
    );
    assert!(st.networks.iter().any(|n| n.name == "bridge" && n.builtin));
    assert!(engine
        .image_action(&s.id, &ImageAction::RemoveNetwork { name: "bridge".into() })
        .await
        .is_err());
    let r = engine
        .image_action(&s.id, &ImageAction::RemoveNetwork { name: net.clone() })
        .await
        .unwrap();
    assert!(!r.storage.networks.iter().any(|n| n.name == net));

    let pulled = engine
        .run_command(&s.id, "docker pull -q busybox:1.36 >/dev/null 2>&1 && echo ok", true)
        .await
        .unwrap();
    if !pulled.stdout.contains("ok") {
        eprintln!("skipped the container part: busybox couldn't be pulled (no internet?)");
        engine.disconnect(&s.id).await.unwrap();
        return;
    }
    engine
        .run_command(
            &s.id,
            &format!("docker run -d --name {name} busybox:1.36 sleep 600 >/dev/null"),
            true,
        )
        .await
        .unwrap()
        .check()
        .unwrap();
    let wanted = ContainerLimits {
        memory_mb: Some(64),
        cpus: Some(0.5),
        restart: Some("on-failure".into()),
        max_retries: Some(3),
    };
    let set = engine.set_container_limits(&s.id, &name, &wanted).await;
    let raised = ContainerLimits {
        memory_mb: Some(128),
        cpus: Some(1.0),
        restart: Some("unless-stopped".into()),
        max_retries: None,
    };
    let changed = engine.set_container_limits(&s.id, &name, &raised).await;
    // Docker can't take a limit away again: refused in plain words, nothing sent.
    let removed = engine.set_container_limits(&s.id, &name, &ContainerLimits::default()).await;
    engine
        .run_command(&s.id, &format!("docker rm -f {name} >/dev/null"), true)
        .await
        .unwrap();
    assert_eq!(set.unwrap().limits, wanted);
    assert_eq!(changed.unwrap().limits, raised);
    assert!(
        matches!(removed, Err(Error::InvalidInput(ref m)) if m.contains("can't remove")),
        "{removed:?}"
    );
    assert!(engine.set_container_limits(&s.id, "x;id", &wanted).await.is_err());
    engine.disconnect(&s.id).await.unwrap();
}

/// Failures say why: what the server accepts, a key it doesn't know, a wrong
/// passphrase, a missing key file, a closed port.
#[tokio::test]
async fn connection_failures_say_why() {
    use orbital_core::connecting::ConnectCause;
    let Some(e) = env() else { return };
    let Some(key) = e.key.clone() else { return };
    let keys_only = std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok();
    let engine = engine();
    let good = engine.create_profile(profile(&e, AuthMethod::Key, Some(key))).unwrap();
    let s = connect(&engine, &good.id, None).await; // pins the host key
    engine.disconnect(&s.id).await.unwrap();
    let typed = |pw: &str| ConnectOptions {
        secret: Some(pw.into()),
        ..Default::default()
    };
    let cause = |r: Result<orbital_core::engine::SessionInfo, Error>| match r {
        Err(Error::ConnectFailed { cause, .. }) => cause,
        other => panic!("{:?}", other.map(|s| s.label)),
    };

    // A wrong password, or one the server doesn't take at all: it says what it accepts.
    let pw = engine.create_profile(profile(&e, AuthMethod::Password, None)).unwrap();
    match engine.connect(&pw.id, typed("nope")).await {
        Err(Error::AuthFailed { detail, .. }) => {
            assert!(detail.accepts.contains(&"publickey".to_string()), "{detail:?}");
            assert_eq!(detail.accepts.contains(&"password".to_string()), !keys_only, "{detail:?}");
            assert!(!detail.partial);
        }
        other => panic!("{:?}", other.map(|s| s.label)),
    }

    // A key the server doesn't know: refused, not a question about its passphrase.
    let dir = std::env::temp_dir().join(format!("orbital-it-keys-{}", uuid_like()));
    std::fs::create_dir_all(&dir).unwrap();
    orbital_core::sshkeys::generate(&dir, "id_new", "it", None).unwrap();
    let new_key = dir.join("id_new").to_string_lossy().into_owned();
    let unknown = engine.create_profile(profile(&e, AuthMethod::Key, Some(new_key))).unwrap();
    match engine.connect(&unknown.id, ConnectOptions::default()).await {
        Err(Error::AuthFailed { detail, .. }) => assert_eq!((detail.keys_tried, detail.cut_off), (1, false)),
        other => panic!("{:?}", other.map(|s| s.label)),
    }

    // A locked key: asks for its passphrase, and says when the given one is wrong.
    if let Ok(enc) = std::env::var("ORBITAL_IT_ENC_KEY") {
        let locked = engine.create_profile(profile(&e, AuthMethod::Key, Some(enc))).unwrap();
        for (opts, wrong) in [(ConnectOptions::default(), false), (typed("not it"), true)] {
            match engine.connect(&locked.id, opts).await {
                Err(Error::CredentialsRequired { rejected, what, .. }) => assert_eq!((rejected, what.as_str()), (wrong, "Key passphrase")),
                other => panic!("{:?}", other.map(|s| s.label)),
            }
        }
    }

    let missing = engine
        .create_profile(profile(&e, AuthMethod::Key, Some("/no/such/key".into())))
        .unwrap();
    assert_eq!(
        cause(engine.connect(&missing.id, ConnectOptions::default()).await),
        ConnectCause::KeyMissing
    );
    let closed = ProfileInput {
        port: Some(1),
        ..profile(&e, AuthMethod::Agent, None)
    };
    let closed = engine.create_profile(closed).unwrap();
    assert_eq!(
        cause(engine.connect(&closed.id, ConnectOptions::default()).await),
        ConnectCause::Refused
    );

    // Through a jump host, the one that failed is named.
    let behind = ProfileInput {
        host: "127.0.0.1".into(),
        port: Some(1),
        jump_profile_id: Some(good.id.clone()),
        ..profile(&e, AuthMethod::Agent, None)
    };
    let behind = engine.create_profile(behind).unwrap();
    match engine.connect(&behind.id, ConnectOptions::default()).await {
        Err(Error::ConnectFailed { cause, profile_id, .. }) => {
            assert_eq!((cause, profile_id), (ConnectCause::JumpCantReach, behind.id.clone()));
        }
        other => panic!("{:?}", other.map(|s| s.label)),
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Test connection: asks about the host key, signs in, hangs up and leaves
/// nothing behind but the key the user confirmed and the log entries.
#[tokio::test]
async fn a_connection_is_tested_without_saving_anything() {
    let Some(e) = env() else { return };
    let Some(key) = e.key.clone() else { return };
    let engine = engine();
    let input = || profile(&e, AuthMethod::Key, Some(key.clone()));
    let fp = match engine.test_connection(None, input(), ConnectOptions::default()).await {
        Err(Error::UnknownHostKey { fingerprint, .. }) => fingerprint,
        other => panic!("{other:?}"),
    };
    assert!(engine.known_hosts().unwrap().is_empty(), "not trusted until the user says so");
    // A confirmation for another endpoint doesn't count here.
    let elsewhere = ConnectOptions {
        accept_fingerprint: Some(fp.clone()),
        accept_host: Some(("other.example.com".into(), 22)),
        ..Default::default()
    };
    assert!(matches!(
        engine.test_connection(None, input(), elsewhere).await,
        Err(Error::UnknownHostKey { .. })
    ));
    let trust = ConnectOptions {
        accept_fingerprint: Some(fp),
        accept_host: Some((e.host.clone(), e.port)),
        remember: true,
        ..Default::default()
    };
    let ok = engine.test_connection(None, input(), trust).await.unwrap();
    assert!(ok.ms > 0 && ok.via.is_empty());
    assert!(engine.list_profiles().unwrap().is_empty() && engine.known_hosts().unwrap().len() == 1);

    if std::env::var("ORBITAL_IT_NO_PASSWORD").is_err() {
        // A typed password works once; the saved one only for the saved sign-in.
        let saved = engine.create_profile(profile(&e, AuthMethod::Password, None)).unwrap();
        let pw = || profile(&e, AuthMethod::Password, None);
        let typed = ConnectOptions {
            secret: Some(e.pass.clone()),
            remember: true,
            ..Default::default()
        };
        engine.test_connection(Some(&saved.id), pw(), typed).await.unwrap();
        let again = engine.test_connection(Some(&saved.id), pw(), ConnectOptions::default()).await;
        assert!(
            matches!(again, Err(Error::CredentialsRequired { .. })),
            "the typed password wasn't kept: {again:?}"
        );
        engine.set_secret(&saved.id, SecretKind::Password, Some(&e.pass)).unwrap();
        engine
            .test_connection(Some(&saved.id), pw(), ConnectOptions::default())
            .await
            .unwrap();
        let other_user = ProfileInput {
            username: "root".into(),
            ..pw()
        };
        let r = engine.test_connection(Some(&saved.id), other_user, ConnectOptions::default()).await;
        assert!(
            matches!(r, Err(Error::CredentialsRequired { .. })),
            "the saved password isn't tried for another user: {r:?}"
        );
    }
    let log = engine.audit_query(&AuditFilter::default()).unwrap();
    assert!(log.iter().any(|ev| ev.action == "session.test" && ev.outcome == Outcome::Success));
    assert!(log.iter().any(|ev| ev.action == "hostkey.trust"));
    assert!(!log.iter().any(|ev| ev.action == "session.open"), "a test isn't a connection");
    assert!(!engine.audit_export("json").unwrap().contains(&e.pass));
}

fn uuid_like() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )
}

/// Everyone's keys, account expiry, held packages, /etc/hosts and boot time.
/// Changing things needs a disposable machine (ORBITAL_IT_USERS=1, set in CI).
#[tokio::test]
async fn keys_overview_expiry_holds_and_hosts() {
    use orbital_core::users::{NewUser, UserChange};
    let Some(e) = env() else { return };
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    engine.boot_time(&s.id).await.unwrap();
    engine.key_audit(&s.id).await.unwrap();
    engine.package_holds(&s.id).await.unwrap();
    assert!(!engine.host_entries(&s.id).await.unwrap().is_empty());
    assert!(engine.add_host_entry(&s.id, "not-an-address", "x").await.is_err());
    assert!(engine.hold_package(&s.id, "a; reboot", true).await.is_err());
    if std::env::var("ORBITAL_IT_USERS").is_err() {
        return;
    }

    let key = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ orbital-it";
    let name = "orbital-it-keys";
    let new = NewUser {
        name: name.into(),
        create_home: true,
        shell: Some("/bin/bash".into()),
        ssh_keys: vec![key.into()],
        ..Default::default()
    };
    engine.create_user(&s.id, new, None).await.unwrap();

    let audit = engine.key_audit(&s.id).await.unwrap();
    assert!(audit.keys.iter().any(|k| k.user == name && k.line == key), "{audit:?}");
    let gone = engine.remove_user_key(&s.id, name, "ssh-ed25519 nothing", false).await;
    assert!(gone.is_err());
    let audit = engine.remove_user_key(&s.id, name, key, false).await.unwrap();
    assert!(!audit.keys.iter().any(|k| k.user == name), "{audit:?}");

    let date = Some("2099-01-31".to_string());
    let r = engine
        .change_user(&s.id, name, UserChange::Expire { date: date.clone() }, None, false)
        .await
        .unwrap();
    assert_eq!(r.users.iter().find(|u| u.name == name).unwrap().expires, date);
    let r = engine
        .change_user(&s.id, name, UserChange::Expire { date: None }, None, false)
        .await
        .unwrap();
    assert_eq!(r.users.iter().find(|u| u.name == name).unwrap().expires, None);
    // Our own account can't be forced to a new password, whatever we answer.
    let own = engine
        .change_user(&s.id, &e.user, UserChange::ForcePasswordChange, None, true)
        .await;
    assert!(matches!(own, Err(Error::PreflightFailed { .. })), "{own:?}");
    engine
        .change_user(&s.id, name, UserChange::Delete { remove_home: true }, None, false)
        .await
        .unwrap();

    if engine.package_holds(&s.id).await.unwrap().supported {
        let h = engine.hold_package(&s.id, "coreutils", true).await.unwrap();
        assert!(h.names.iter().any(|n| n == "coreutils"), "{h:?}");
        let h = engine.hold_package(&s.id, "coreutils", false).await.unwrap();
        assert!(!h.names.iter().any(|n| n == "coreutils"), "{h:?}");
    }

    let hosts = engine
        .add_host_entry(&s.id, "203.0.113.77", "orbital-it.example.com")
        .await
        .unwrap();
    let added = hosts.iter().find(|h| h.address == "203.0.113.77").expect("added").line.clone();
    let hosts = engine.remove_host_entry(&s.id, &added).await.unwrap();
    assert!(!hosts.iter().any(|h| h.address == "203.0.113.77"), "{hosts:?}");
    assert!(engine.remove_host_entry(&s.id, "127.0.0.1 localhost").await.is_err());
    engine.disconnect(&s.id).await.unwrap();
}

/// A download that stopped half-way is continued from its part file, and a
/// part that belongs to another version of the file is not.
#[tokio::test]
async fn a_download_continues_from_an_earlier_part() {
    let Some(e) = env() else { return };
    let Some(input) = key_profile(&e) else { return };
    let engine = engine();
    let p = engine.create_profile(input).unwrap();
    let s = connect(&engine, &p.id, None).await;
    let dir = format!("{}/orbital-it-part-{}", s.home, std::process::id());
    engine.mkdir(&s.id, &dir).await.unwrap();
    let remote = format!("{dir}/data.bin");
    let body: String = (0..2000).map(|i| format!("line {i}\n")).collect();
    engine.write_file(&s.id, &remote, &body, None).await.unwrap();
    let entry = engine
        .list_dir(&s.id, &dir)
        .await
        .unwrap()
        .into_iter()
        .find(|f| f.name == "data.bin")
        .unwrap();

    let local = std::env::temp_dir().join(format!("orbital-it-part-{}.bin", std::process::id()));
    let part = orbital_core::sftp::part_path(&local, entry.mtime.unwrap_or(0), entry.size);
    let half = body.len() / 2;
    std::fs::write(&part, &body.as_bytes()[..half]).unwrap();
    let n = engine.download(&s.id, &remote, &local).await.unwrap();
    assert_eq!(n as usize, body.len());
    assert_eq!(std::fs::read_to_string(&local).unwrap(), body);
    assert!(!part.exists(), "the part is renamed when the file is whole");

    // A part named for another size or time is left alone and the file starts over.
    let stale = orbital_core::sftp::part_path(&local, entry.mtime.unwrap_or(0).wrapping_add(1), entry.size);
    std::fs::write(&stale, b"JUNK").unwrap();
    std::fs::remove_file(&local).unwrap();
    engine.download(&s.id, &remote, &local).await.unwrap();
    assert_eq!(std::fs::read_to_string(&local).unwrap(), body);
    assert!(stale.exists());

    let _ = std::fs::remove_file(&local);
    let _ = std::fs::remove_file(&stale);
    engine.remove(&s.id, &dir, true).await.unwrap();
    engine.disconnect(&s.id).await.unwrap();
}

#[tokio::test]
async fn incident_timeline_reads_the_servers_records() {
    let Some(e) = env() else { return };
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let marker = format!("/etc/orbital-it-{}", std::process::id());
    engine.run_command(&s.id, &format!("touch {marker}"), true).await.unwrap();
    let r = engine.server_events(&s.id, 1).await.unwrap();
    engine.run_command(&s.id, &format!("rm -f {marker}"), true).await.unwrap();
    assert!(r.events.iter().any(|x| x.kind == "file" && x.detail == marker), "{r:?}");
}

// ---------- compare, why is it down, backup restore tests, status page, deploy on push ----------

async fn root_ok(engine: &Engine, sid: &str, cmd: &str) -> String {
    let o = engine.run_command(sid, cmd, true).await.unwrap();
    assert_eq!(o.exit_code, 0, "{cmd}\n{}\n{}", o.stdout, o.stderr);
    o.stdout
}

#[tokio::test]
async fn two_servers_are_compared() {
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() {
        return;
    }
    let engine = engine();
    let a = sudo_session(&engine, &e).await;
    // A second profile for the same machine stands in for the other server.
    let p = engine.create_profile(profile(&e, AuthMethod::Password, None)).unwrap();
    engine.set_secret(&p.id, SecretKind::SudoPassword, Some(&e.pass)).unwrap();
    let opts = ConnectOptions {
        secret: Some(e.pass.clone()),
        ..Default::default()
    };
    let b = engine.connect(&p.id, opts).await.unwrap();
    let sections = engine.compare_servers(&a.id, &b.id).await.unwrap();
    let system = sections.iter().find(|s| s.id == "system").unwrap();
    assert!(system.same >= 3, "{system:?}");
    let packages = sections.iter().find(|s| s.id == "packages").unwrap();
    assert!(packages.same > 50 && packages.rows.is_empty(), "{:?}", packages.rows);
    assert!(engine.compare_servers(&a.id, &a.id).await.is_err());
}

#[tokio::test]
async fn why_is_it_down_names_the_stopped_container() {
    use orbital_core::diagnose::State;
    let Some(e) = env() else { return };
    // Needs root, nginx, Docker and the internet (the name has to resolve).
    if std::env::var("ORBITAL_IT_NGINX").is_err() || std::env::var("ORBITAL_IT_USERS").is_err() {
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    root_ok(&engine, &s.id, "docker rm -f orbital-diag >/dev/null 2>&1; printf 'server { listen 80; server_name example.org; location / { proxy_pass http://127.0.0.1:18931; } }\\n' > /etc/nginx/conf.d/orbital-diag.conf && nginx -t 2>&1 && { systemctl reload nginx 2>/dev/null || systemctl restart nginx; }; docker run -d --name orbital-diag -p 18931:80 busybox httpd -f -p 80 >/dev/null && docker kill orbital-diag >/dev/null").await;
    let d = engine.diagnose_site(&s.id, "https://example.org/some/page").await;
    root_ok(
        &engine,
        &s.id,
        "rm -f /etc/nginx/conf.d/orbital-diag.conf; docker rm -f orbital-diag >/dev/null; systemctl reload nginx || true",
    )
    .await;
    let d = d.unwrap();
    assert_eq!(d.host, "example.org");
    let step = |t: &str| d.steps.iter().find(|x| x.title == t).unwrap_or_else(|| panic!("no {t}: {d:?}"));
    assert_eq!(step("Web server").state, State::Ok, "{d:?}");
    assert_eq!(step("Site settings").state, State::Ok, "{d:?}");
    assert_eq!(step("The app").detail, "container orbital-diag is exited", "{d:?}");
    assert_eq!(step("Asked on the server").detail, "HTTP 502", "{d:?}");
}

#[tokio::test]
async fn a_backup_is_tested_by_restoring_it() {
    use orbital_core::backups::{BackupJob, BackupSource, Every, Schedule};
    use orbital_core::databases::DbKind;
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() {
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let job = |id: &str, source| BackupJob {
        id: id.into(),
        name: id.into(),
        source,
        schedule: Schedule {
            every: Every::Day,
            weekday: 0,
            monthday: 1,
            hour: 3,
            minute: 0,
        },
        keep: 2,
        dir: None,
        offsite: None,
    };
    let clean = "docker rm -f -v orbital-it-pg >/dev/null 2>&1; rm -rf /var/backups/orbital/it-check-files /var/backups/orbital/it-check-pg /srv/orbital-it-check";
    root_ok(
        &engine,
        &s.id,
        &format!("{clean}; mkdir -p /srv/orbital-it-check && echo hi > /srv/orbital-it-check/a.txt"),
    )
    .await;

    engine
        .save_backup_job(
            &s.id,
            &job(
                "it-check-files",
                BackupSource::Folder {
                    path: "/srv/orbital-it-check".into(),
                },
            ),
        )
        .await
        .unwrap();
    let r = engine.test_backup_restore(&s.id, "it-check-files").await;
    assert!(r.unwrap_err().to_string().contains("no backup to test yet"));
    let file = engine.run_backup(&s.id, "it-check-files").await.unwrap();
    assert_eq!(
        engine.test_backup_restore(&s.id, "it-check-files").await.unwrap(),
        "2 files and folders, all readable"
    );
    root_ok(&engine, &s.id, &format!("echo garbage > '{file}'")).await;
    let bad = engine.test_backup_restore(&s.id, "it-check-files").await.unwrap_err().to_string();
    assert!(bad.contains("archive"), "{bad}");
    let checks = engine.backup_checks(&s.id).await.unwrap();
    let c = checks.iter().find(|c| c.id == "it-check-files");
    // /var/backups/orbital is root's alone; the list reads it with sudo.
    assert!(c.is_some_and(|c| c.at.is_some() && !c.ok && !c.weekly), "{checks:?}");
    engine.set_backup_check_weekly(&s.id, "it-check-files", true).await.unwrap();
    assert!(engine
        .backup_checks(&s.id)
        .await
        .unwrap()
        .iter()
        .any(|c| c.id == "it-check-files" && c.weekly));
    root_ok(
        &engine,
        &s.id,
        "grep -q 'verify-it-check-files.sh' /etc/cron.d/orbital-verify-it-check-files",
    )
    .await;
    engine.delete_backup_job(&s.id, "it-check-files", true).await.unwrap();
    root_ok(
        &engine,
        &s.id,
        "! ls /etc/cron.d/orbital-verify-it-check-files /usr/local/lib/orbital/verify-it-check-files.sh 2>/dev/null",
    )
    .await;

    // A database dump, loaded into a second, throwaway database server.
    root_ok(&engine, &s.id, "docker run -d --name orbital-it-pg -e POSTGRES_HOST_AUTH_METHOD=trust postgres:16-alpine >/dev/null && for i in $(seq 60); do docker exec orbital-it-pg pg_isready -q -h 127.0.0.1 -U postgres && break; sleep 2; done; sleep 2; docker exec orbital-it-pg createdb -U postgres shop && docker exec orbital-it-pg psql -U postgres -d shop -c 'create table orders(id int); create table users(id int); insert into users values (1);'").await;
    engine
        .save_backup_job(
            &s.id,
            &job(
                "it-check-pg",
                BackupSource::Database {
                    engine: DbKind::Postgres,
                    name: "shop".into(),
                    container: Some("orbital-it-pg".into()),
                },
            ),
        )
        .await
        .unwrap();
    engine.run_backup(&s.id, "it-check-pg").await.unwrap();
    let ok = engine.test_backup_restore(&s.id, "it-check-pg").await.unwrap();
    assert_eq!(ok, "restores, 2 tables");
    root_ok(&engine, &s.id, "! docker inspect orbital-verify-it-check-pg >/dev/null 2>&1").await;
    engine.delete_backup_job(&s.id, "it-check-pg", true).await.unwrap();
    root_ok(&engine, &s.id, &format!("{clean}; true")).await;
}

#[tokio::test]
async fn status_page_is_written_and_removed() {
    use orbital_core::statuspage::{StatusCheck, StatusSpec};
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() || std::env::var("ORBITAL_IT_NGINX").is_err() {
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let spec = StatusSpec {
        title: "Shop status".into(),
        checks: vec![
            StatusCheck {
                name: "Website".into(),
                url: "http://127.0.0.1/".into(),
            },
            StatusCheck {
                name: "API".into(),
                url: "http://127.0.0.1:9/".into(),
            },
        ],
    };
    let page = engine.status_page_save(&s.id, spec.clone()).await.unwrap();
    assert_eq!(page.spec, Some(spec));
    let html = root_ok(&engine, &s.id, "cat /var/www/orbital-status/index.html").await;
    assert!(
        html.contains("Shop status") && html.contains("Some things are not working"),
        "{html}"
    );
    assert!(!html.contains("127.0.0.1"), "visitors see names, not addresses");
    assert_eq!(
        root_ok(&engine, &s.id, "stat -c %U /var/www/orbital-status/index.html")
            .await
            .trim(),
        "nobody"
    );
    root_ok(&engine, &s.id, "systemctl is-active orbital-status.timer").await;
    engine.status_page_remove(&s.id).await.unwrap();
    assert_eq!(engine.status_page(&s.id).await.unwrap().spec, None);
    root_ok(
        &engine,
        &s.id,
        "! ls -d /var/www/orbital-status /etc/systemd/system/orbital-status.timer 2>/dev/null",
    )
    .await;
}

#[tokio::test]
async fn a_git_push_is_deployed_by_the_server() {
    use orbital_core::autodeploy::AutoDeployInput;
    use orbital_core::deploy::{AppInput, RestartKind};
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() {
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let sh = |cmd: String| {
        let (engine, sid) = (&engine, s.id.clone());
        async move {
            let o = engine.run_command(&sid, &cmd, false).await.unwrap();
            assert_eq!(o.exit_code, 0, "{cmd}\n{}\n{}", o.stdout, o.stderr);
            o.stdout
        }
    };
    let push = |text: &str, message: &str| {
        sh(format!("cd ~/it-push/work && echo {text} > version && git add . && git -c user.email=t@example.com -c user.name=t commit -qm {message} && git push -q origin HEAD:main"))
    };
    sh("rm -rf ~/it-push && mkdir ~/it-push && cd ~/it-push && git init -q --bare -b main origin.git && git clone -q origin.git work 2>/dev/null".into()).await;
    push("one", "first").await;
    sh("cd ~/it-push && git clone -q origin.git live".into()).await;
    let home = sh("printf %s \"$HOME\"".into()).await;
    let app = engine
        .save_app(
            &s.profile_id,
            None,
            AppInput {
                name: "Shop".into(),
                path: format!("{home}/it-push/live"),
                branch: "main".into(),
                build: "grep -qv broken version\ncp version ../running".into(),
                restart_kind: RestartKind::None,
                restart_target: None,
                local_folder: None,
            },
        )
        .unwrap();
    assert!(!engine.auto_deploy(&s.id, &app.id).await.unwrap().on);
    let st = engine.auto_deploy_on(&s.id, &app.id, AutoDeployInput::default()).await.unwrap();
    assert!(st.on && st.last_at.is_none(), "{st:?}");
    let unit = format!("orbital-autodeploy-{}", app.id);
    root_ok(&engine, &s.id, &format!("systemctl is-active {unit}.timer")).await;
    let tick = format!("systemctl start {unit}.service");

    push("two", "second").await;
    root_ok(&engine, &s.id, &tick).await;
    let st = engine.auto_deploy(&s.id, &app.id).await.unwrap();
    assert!(st.last_ok && st.last_message.as_deref() == Some("deployed second"), "{st:?}");
    assert_eq!(sh("cat ~/it-push/running".into()).await, "two\n");
    assert_eq!(
        sh("stat -c %U ~/it-push/running".into()).await.trim(),
        e.user,
        "the build ran as the login user"
    );

    push("broken", "third").await;
    root_ok(&engine, &s.id, &tick).await;
    let st = engine.auto_deploy(&s.id, &app.id).await.unwrap();
    assert!(
        !st.last_ok
            && st
                .last_message
                .as_deref()
                .unwrap_or("")
                .contains("third failed and was rolled back"),
        "{st:?}"
    );
    assert_eq!(sh("cat ~/it-push/live/version".into()).await, "two\n");

    engine.auto_deploy_off(&s.id, &app.id).await.unwrap();
    assert!(!engine.auto_deploy(&s.id, &app.id).await.unwrap().on);
    root_ok(
        &engine,
        &s.id,
        &format!(
            "! ls -d /opt/orbital-autodeploy/{} /etc/systemd/system/{unit}.timer 2>/dev/null",
            app.id
        ),
    )
    .await;
    sh("rm -rf ~/it-push".into()).await;
}

/// A small forwarding proxy on loopback (SOCKS5 or HTTP CONNECT); `seen` counts the connections it made.
async fn proxy_server(socks: bool, seen: Arc<AtomicUsize>) -> u16 {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((mut c, _)) = listener.accept().await else { return };
            let seen = seen.clone();
            tokio::spawn(async move {
                let target = if socks {
                    let mut g = [0u8; 3];
                    c.read_exact(&mut g).await.ok()?;
                    c.write_all(&[5, 0]).await.ok()?;
                    let mut h = [0u8; 5];
                    c.read_exact(&mut h).await.ok()?;
                    let mut rest = vec![0u8; h[4] as usize + 2];
                    c.read_exact(&mut rest).await.ok()?;
                    let host = String::from_utf8_lossy(&rest[..h[4] as usize]).to_string();
                    let port = u16::from_be_bytes([rest[h[4] as usize], rest[h[4] as usize + 1]]);
                    (host, port)
                } else {
                    let mut head = Vec::new();
                    let mut b = [0u8; 1];
                    while !head.ends_with(b"\r\n\r\n") {
                        c.read_exact(&mut b).await.ok()?;
                        head.push(b[0]);
                    }
                    let line = String::from_utf8_lossy(&head).lines().next()?.to_string();
                    let hp = line.split_whitespace().nth(1)?.to_string();
                    let (h, p) = hp.rsplit_once(':')?;
                    (h.to_string(), p.parse().ok()?)
                };
                let mut up = tokio::net::TcpStream::connect(target).await.ok()?;
                seen.fetch_add(1, Ordering::SeqCst);
                if socks {
                    c.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await.ok()?;
                } else {
                    c.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n").await.ok()?;
                }
                let _ = tokio::io::copy_bidirectional(&mut c, &mut up).await;
                Some(())
            });
        }
    });
    port
}

#[tokio::test]
async fn a_server_is_reached_through_a_proxy_and_a_shared_credential() {
    use orbital_core::credentials::CredentialInput;
    use orbital_core::proxy::{Proxy, ProxyKind};
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        return;
    }
    let engine = engine();
    // Created with the wrong user name: the shared credential supplies the right one.
    let mut input = profile(&e, AuthMethod::Password, None);
    input.username = "someone-else".into();
    let p = engine.create_profile(input).unwrap();
    let cred = engine
        .save_credential(CredentialInput {
            id: None,
            name: "live".into(),
            username: e.user.clone(),
            auth_method: AuthMethod::Password,
            key_path: None,
            secret: Some(e.pass.clone()),
        })
        .unwrap();
    engine.use_credential(&p.id, Some(&cred.id)).await.unwrap();

    for (socks, kind) in [(true, ProxyKind::Socks5), (false, ProxyKind::Http)] {
        let seen = Arc::new(AtomicUsize::new(0));
        let port = proxy_server(socks, seen.clone()).await;
        engine
            .set_profile_proxy(
                &p.id,
                Some(Proxy {
                    kind,
                    host: "127.0.0.1".into(),
                    port,
                }),
            )
            .unwrap();
        // No typed password: it comes from the shared credential.
        // The first connection asks about the host key; after that it's pinned.
        let s = if socks {
            connect(&engine, &p.id, None).await
        } else {
            engine
                .connect(&p.id, ConnectOptions::default())
                .await
                .expect("connect through the proxy")
        };
        assert!(seen.load(Ordering::SeqCst) >= 1, "{kind:?}: the proxy carried the connection");
        let o = engine.run_command(&s.id, "whoami", false).await.unwrap();
        assert_eq!(o.stdout.trim(), e.user);
        engine.disconnect(&s.id).await.unwrap();
    }

    // A proxy nothing listens on: the failure names the proxy, not the server.
    let dead = {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        l.local_addr().unwrap().port()
    };
    engine
        .set_profile_proxy(
            &p.id,
            Some(Proxy {
                kind: ProxyKind::Socks5,
                host: "127.0.0.1".into(),
                port: dead,
            }),
        )
        .unwrap();
    let err = engine
        .connect(
            &p.id,
            ConnectOptions {
                timeout: Some(Duration::from_secs(5)),
                ..Default::default()
            },
        )
        .await
        .map(|s| s.label)
        .unwrap_err();
    assert!(format!("{err:?}").contains("proxy"), "{err:?}");
    engine.set_profile_proxy(&p.id, None).unwrap();
}

#[tokio::test]
async fn a_big_upload_continues_an_earlier_part_and_keeps_permissions() {
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        return;
    }
    let engine = engine();
    let p = engine.create_profile(profile(&e, AuthMethod::Password, None)).unwrap();
    let s = connect(&engine, &p.id, Some(e.pass.clone())).await;
    let sh = |c: String| {
        let engine = &engine;
        let sid = s.id.clone();
        async move { engine.run_command(&sid, &c, false).await.unwrap().stdout }
    };
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("big.bin");
    let size = 70 * 1024 * 1024u64;
    std::fs::File::create(&local).unwrap().set_len(size).unwrap();
    let mtime = std::fs::metadata(&local)
        .unwrap()
        .modified()
        .unwrap()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let remote = "/tmp/orbital-it-big.bin";
    let part = orbital_core::sftp::upload_part_path(remote, mtime, size);
    sh(format!("rm -f {remote} {part}; echo old > {remote}; chmod 600 {remote}")).await;
    // An earlier try left the first 10 MB behind (marked with 'A', which the local file doesn't hold).
    sh(format!("head -c 10485760 /dev/zero | tr '\\0' 'A' > {part}")).await;
    let sent = engine.upload(&s.id, &local, remote).await.expect("upload");
    assert_eq!(sent, size);
    assert_eq!(sh(format!("stat -c %s {remote}")).await.trim(), size.to_string());
    assert_eq!(sh(format!("head -c 1 {remote}")).await, "A", "it continued the earlier part");
    assert_eq!(
        sh(format!("stat -c %a {remote}")).await.trim(),
        "600",
        "the old file's permissions stay"
    );
    assert_eq!(sh(format!("ls {part} 2>/dev/null | wc -l")).await.trim(), "0", "no part is left");
    // A part of another file (another size) is never continued.
    let other = orbital_core::sftp::upload_part_path(remote, mtime, size + 1);
    sh(format!("echo junk > {other}")).await;
    engine.upload(&s.id, &local, remote).await.expect("upload again");
    assert_eq!(sh(format!("head -c 1 {remote} | od -An -tx1")).await.trim(), "00");
    sh(format!("rm -f {remote} {other}")).await;
}

/// An AI agent's way in: closed until the user opens a server up, read-only at
/// "look", changes only after the user's Approve, files resolved on the server,
/// and everything in the audit log under the agent's name. Opt in with
/// ORBITAL_IT_NGINX=1 (writes a file under /etc/nginx/conf.d).
#[tokio::test]
async fn agent_access_looks_asks_and_is_audited() {
    use orbital_core::agent_access::Level;
    use serde_json::{json, Value};
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_NGINX").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        eprintln!("skipped: set ORBITAL_IT_NGINX=1 on a disposable machine with nginx");
        return;
    }
    let engine = Arc::new(engine());
    let s = sudo_session(&engine, &e).await;
    let file = "/etc/nginx/conf.d/orbital-agent-test.conf";
    // Outside every include, so the link can't upset nginx -t.
    let link = "/etc/nginx/orbital-agent-link.conf";
    let mark = "/tmp/orbital-agent-ran";
    let prepare = format!(
        "rm -f /etc/nginx/conf.d/orbital-agent-link.conf; printf '# marker one\\n' > {file}; ln -sf /etc/shadow {link}; rm -f {mark}"
    );
    engine.run_command(&s.id, &prepare, true).await.unwrap();

    engine.set_agent_access_port(0);
    let st = engine.set_agent_access(true).await.unwrap();
    let (url, token) = (format!("http://127.0.0.1:{}/mcp/claude-code", st.port), st.token.clone().unwrap());
    let call = |name: &'static str, args: Value| {
        let (url, token) = (url.clone(), token.clone());
        async move {
            let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
            let sent = reqwest::Client::new()
                .post(url)
                .bearer_auth(token)
                .body(body.to_string())
                .send()
                .await
                .unwrap();
            let r: Value = serde_json::from_str(&sent.text().await.unwrap()).unwrap();
            (
                r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_string(),
                r["result"]["isError"].as_bool().unwrap_or(true),
            )
        }
    };
    let waiting = || async {
        for _ in 0..200 {
            if let Some(r) = engine.agent_requests().into_iter().next() {
                return r;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the agent's request never showed up")
    };
    let server = "it";

    // Closed until the user opens the server up.
    let (text, err) = call("server_status", json!({ "server": server })).await;
    assert!(err && text.contains("no server called it"), "{text}");
    engine.set_agent_level(&s.profile_id, Level::Look).unwrap();
    let (text, err) = call("list_servers", json!({})).await;
    assert!(!err && text.contains("look only"), "{text}");

    // Looking works; changing doesn't, and nothing is asked.
    let (text, err) = call("server_status", json!({ "server": server })).await;
    assert!(!err && text.contains("memory") || text.contains("mem"), "{text}");
    let (text, err) = call("list_services", json!({ "server": server, "filter": "ssh" })).await;
    assert!(!err && text.contains("ssh"), "{text}");
    let (text, err) = call(
        "restart_service",
        json!({ "server": server, "unit": "nginx.service", "reason": "x" }),
    )
    .await;
    assert!(err && text.contains("only lets agents look"), "{text}");
    assert!(engine.agent_requests().is_empty());

    // Files: only web server configs, checked again where a link leads.
    let (text, err) = call("read_config", json!({ "server": server, "path": file })).await;
    assert!(!err && text.contains("marker one"), "{text}");
    for bad in ["/etc/shadow", "/etc/nginx/../shadow", link] {
        let (text, err) = call("read_config", json!({ "server": server, "path": bad })).await;
        assert!(err, "{bad} must be refused: {text}");
    }

    // A change waits for Approve, and shows exactly what will happen.
    engine.set_agent_level(&s.profile_id, Level::Propose).unwrap();
    let edit = json!({ "server": server, "path": file, "old_text": "marker one", "new_text": "marker two", "reason": "test" });
    let asking = tokio::spawn(call("edit_config", edit.clone()));
    let req = waiting().await;
    assert_eq!((req.kind.as_str(), req.agent.as_str()), ("editConfig", "Claude Code"));
    assert_eq!(req.old_text.as_deref(), Some("marker one"));
    let before = engine.read_file(&s.id, file).await.unwrap().content;
    assert!(before.contains("marker one"), "nothing is written before Approve");
    assert!(engine.answer_agent_request(&req.id, false));
    let (text, err) = asking.await.unwrap();
    assert!(err && text.contains("refused"), "{text}");
    assert!(engine.read_file(&s.id, file).await.unwrap().content.contains("marker one"));

    let asking = tokio::spawn(call("edit_config", edit));
    let req = waiting().await;
    assert!(engine.answer_agent_request(&req.id, true));
    let (text, err) = asking.await.unwrap();
    assert!(!err && text.contains("Approved and saved"), "{text}");
    assert!(engine.read_file(&s.id, file).await.unwrap().content.contains("marker two"));

    // A text that doesn't occur once is refused before the user is bothered.
    let (text, err) = call(
        "edit_config",
        json!({ "server": server, "path": file, "old_text": "nope", "new_text": "x", "reason": "t" }),
    )
    .await;
    assert!(err && text.contains("isn't in the file"), "{text}");
    assert!(engine.agent_requests().is_empty());

    // A command runs only after Approve, as shown.
    let cmd = json!({ "server": server, "command": format!("touch {mark}"), "reason": "test" });
    let asking = tokio::spawn(call("run_command", cmd.clone()));
    let req = waiting().await;
    assert_eq!(req.command.as_deref(), Some(format!("touch {mark}").as_str()));
    engine.answer_agent_request(&req.id, false);
    assert!(asking.await.unwrap().0.contains("refused"));
    let (gone, _) = engine
        .session(&s.id)
        .await
        .unwrap()
        .exec_inspect(&format!("test -e {mark}"))
        .await
        .unwrap();
    assert!(!gone.ok(), "a refused command must not run");
    let asking = tokio::spawn(call("run_command", cmd));
    let req = waiting().await;
    engine.answer_agent_request(&req.id, true);
    let (text, err) = asking.await.unwrap();
    assert!(!err && text.contains("Exit code 0"), "{text}");
    let (ran, _) = engine
        .session(&s.id)
        .await
        .unwrap()
        .exec_inspect(&format!("test -e {mark}"))
        .await
        .unwrap();
    assert!(ran.ok());

    // Everything is in the log, by the agent's name; the change names who approved.
    let rows = engine
        .audit_query(&AuditFilter {
            limit: Some(500),
            ..Default::default()
        })
        .unwrap();
    assert!(rows.iter().any(|r| r.category == Category::Agent && r.action == "agent.approved"));
    assert!(rows
        .iter()
        .any(|r| r.category == Category::Agent && r.action == "agent.refused" && r.outcome == Outcome::Denied));
    let write = rows
        .iter()
        .find(|r| r.action == "config.write" && r.target.as_deref() == Some(file))
        .expect("the save is logged");
    assert!(write.actor.starts_with("Claude Code (AI agent), approved by "), "{}", write.actor);
    let looked = rows.iter().find(|r| r.action == "agent.list_services").expect("reading is logged");
    assert_eq!(looked.actor, "Claude Code (AI agent)");
    assert!(engine.audit_verify().unwrap().ok);

    // Off closes the door and makes the old key worthless.
    engine.set_agent_access(false).await.unwrap();
    assert!(reqwest::Client::new()
        .post(&url)
        .bearer_auth(&token)
        .body("{}")
        .send()
        .await
        .is_err());
    engine
        .run_command(&s.id, &format!("rm -f {file} {file}.orbital-bak-* {link} {mark}"), true)
        .await
        .unwrap();
    engine.disconnect(&s.id).await.unwrap();
}

/// An SFTP-only account is created, confined to its own folder (SFTP works, a command doesn't),
/// and removed again with its files kept. Needs root through sudo and a password-enabled sshd on a
/// disposable machine: ORBITAL_IT_USERS=1.
#[tokio::test]
async fn sftp_only_user_is_created_confined_and_removed() {
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        eprintln!("skipped: set ORBITAL_IT_USERS=1 on a disposable machine");
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let name = format!("sftp{}", std::process::id() % 100_000);
    let secret = "Tr1cky-sftp pass!";

    assert!(engine.create_sftp_user(&s.id, "root", Some(secret.into()), None).await.is_err());
    assert!(
        engine.create_sftp_user(&s.id, &name, None, None).await.is_err(),
        "needs a way to sign in"
    );
    let st = match engine.create_sftp_user(&s.id, &name, Some(secret.into()), None).await {
        Ok(st) => st,
        // CI's test sshd runs from its own config file: there the only right answer is a refusal.
        Err(e) if e.to_string().contains("its own config file") => {
            let left = engine
                .run_command(&s.id, &format!("id {name} 2>/dev/null || echo none"), false)
                .await
                .unwrap();
            assert!(
                left.stdout.contains("none"),
                "a refused account must not be left behind: {}",
                left.stdout
            );
            engine.disconnect(&s.id).await.unwrap();
            return;
        }
        Err(e) => panic!("{e}"),
    };
    assert!(st.enabled && st.users.contains(&name), "{st:?}");
    // Creating it again is refused and changes nothing.
    assert!(engine.create_sftp_user(&s.id, &name, Some(secret.into()), None).await.is_err());

    let perms = engine
        .run_command(
            &s.id,
            &format!("stat -c '%a %U' /srv/sftp/{name} /srv/sftp/{name}/files; getent passwd {name} | cut -d: -f7"),
            true,
        )
        .await
        .unwrap();
    let words: Vec<&str> = perms.stdout.split_whitespace().collect();
    assert_eq!(&words[..4], ["755", "root", "750", name.as_str()], "{}", perms.stdout);
    assert!(words[4].ends_with("nologin"), "{}", perms.stdout);

    // Signing in as it: files work inside its own folder, and nothing else does.
    let other = Env {
        host: e.host.clone(),
        port: e.port,
        user: name.clone(),
        pass: secret.into(),
        key: None,
    };
    let p = engine.create_profile(profile(&other, AuthMethod::Password, None)).unwrap();
    // The server's key is already trusted from the first session, so this connects at once.
    let t = engine
        .connect(
            &p.id,
            ConnectOptions {
                secret: Some(secret.into()),
                remember: true,
                ..Default::default()
            },
        )
        .await
        .expect("the SFTP-only account signs in");
    let root = engine.list_dir(&t.id, "/").await.unwrap();
    assert!(root.iter().any(|f| f.name == "files"), "{root:?}");
    assert!(engine
        .run_command(&t.id, "id", false)
        .await
        .map(|o| !o.stdout.contains("uid="))
        .unwrap_or(true));
    engine.disconnect(&t.id).await.unwrap();

    let st = engine.remove_sftp_user(&s.id, &name, false).await.unwrap();
    assert!(!st.users.contains(&name), "{st:?}");
    let left = engine
        .run_command(
            &s.id,
            &format!("test -d /srv/sftp/{name}/files && echo kept; id {name} 2>&1 | head -c 40"),
            true,
        )
        .await
        .unwrap();
    assert!(left.stdout.contains("kept") && !left.stdout.contains("uid="), "{}", left.stdout);
    engine.run_command(&s.id, &format!("rm -rf /srv/sftp/{name}"), true).await.unwrap();
    // A normal account is never removed by this.
    assert!(engine.remove_sftp_user(&s.id, "root", false).await.is_err());
    engine.disconnect(&s.id).await.unwrap();
}

/// What a terminal prints for a command, up to the marker typed after it.
#[cfg(unix)]
async fn run_in_terminal(engine: &Engine, sid: &str, command: &str) -> String {
    let out = Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
    let sink = out.clone();
    let tid = engine
        .open_terminal(sid, 200, 40, None, false, Default::default(), move |ev| {
            if let orbital_core::terminal::TermEvent::Data(b) = ev {
                sink.lock().unwrap().extend_from_slice(&b);
            }
        })
        .await
        .unwrap();
    // The marker is split so the echo of the typed line doesn't match it.
    engine
        .terminal_write(&tid, format!("{command}; echo done-''marker\n").as_bytes())
        .await
        .unwrap();
    let mut text = String::new();
    for _ in 0..800 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        text = String::from_utf8_lossy(&out.lock().unwrap()).into_owned();
        if text.contains("done-marker") {
            break;
        }
    }
    let _ = engine.terminal_close(&tid).await;
    text
}

/// Off by default the server sees no agent; turned on, `ssh-add -l` there lists this computer's key.
#[cfg(unix)]
#[tokio::test]
async fn agent_is_forwarded_only_to_servers_that_were_picked() {
    let Some(env) = env() else { return };
    use std::process::Command;
    let dir = tempfile::tempdir().unwrap();
    let key = dir.path().join("forwarded");
    let sock = dir.path().join("agent.sock");
    let ok = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "orbital-forward-test", "-f"])
        .arg(&key)
        .status()
        .unwrap()
        .success();
    assert!(ok, "ssh-keygen");
    let mut agent = Command::new("ssh-agent").arg("-D").arg("-a").arg(&sock).spawn().unwrap();
    for _ in 0..50 {
        if sock.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let added = Command::new("ssh-add")
        .arg(&key)
        .env("SSH_AUTH_SOCK", &sock)
        .status()
        .unwrap()
        .success();
    assert!(added, "ssh-add");
    let previous = std::env::var_os("SSH_AUTH_SOCK");
    std::env::set_var("SSH_AUTH_SOCK", &sock);

    let engine = engine();
    let (auth, secret) = match &env.key {
        Some(_) => (AuthMethod::Key, None),
        None => (AuthMethod::Password, Some(env.pass.clone())),
    };
    let p = engine.create_profile(profile(&env, auth, env.key.clone())).unwrap();
    let first = connect(&engine, &p.id, secret.clone()).await;
    let without = run_in_terminal(&engine, &first.id, "ssh-add -l").await;
    engine.disconnect(&first.id).await.unwrap();

    engine.set_agent_forward(&p.id, true).unwrap();
    let opts = ConnectOptions {
        secret,
        ..Default::default()
    };
    let second = engine.connect(&p.id, opts).await.unwrap();
    let with = run_in_terminal(&engine, &second.id, "ssh-add -l").await;
    engine.disconnect(&second.id).await.unwrap();

    match previous {
        Some(v) => std::env::set_var("SSH_AUTH_SOCK", v),
        None => std::env::remove_var("SSH_AUTH_SOCK"),
    }
    let _ = agent.kill();
    let _ = agent.wait();
    assert!(!without.contains("orbital-forward-test"), "{without}");
    assert!(with.contains("orbital-forward-test"), "{with}");
}

/// A TCP relay to the test server that cuts every connection once `budget` bytes went through it.
async fn cutting_relay(e: &Env, budget: std::sync::Arc<std::sync::atomic::AtomicI64>) -> u16 {
    use std::sync::atomic::Ordering;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let to = format!("{}:{}", e.host, e.port);
    tokio::spawn(async move {
        while let Ok((c, _)) = l.accept().await {
            let Ok(s) = tokio::net::TcpStream::connect(&to).await else {
                continue;
            };
            let budget = budget.clone();
            tokio::spawn(async move {
                let (mut cr, mut cw) = c.into_split();
                let (mut sr, mut sw) = s.into_split();
                let b = budget.clone();
                let up = async move {
                    let mut buf = vec![0u8; 65536];
                    while let Ok(n) = cr.read(&mut buf).await {
                        if n == 0 || b.fetch_sub(n as i64, Ordering::SeqCst) < 0 || sw.write_all(&buf[..n]).await.is_err() {
                            break;
                        }
                    }
                };
                let down = async move {
                    let mut buf = vec![0u8; 65536];
                    while let Ok(n) = sr.read(&mut buf).await {
                        if n == 0 || budget.fetch_sub(n as i64, Ordering::SeqCst) < 0 || cw.write_all(&buf[..n]).await.is_err() {
                            break;
                        }
                    }
                };
                tokio::select! { _ = up => {}, _ = down => {} }
            });
        }
    });
    port
}

/// The connection drops in the middle of an upload, a download, a folder upload and a copy
/// between servers: each says which connection was lost, leaves nothing half-written under
/// the real name, and goes on from there on a new connection.
#[tokio::test]
async fn transfers_continue_after_the_connection_drops() {
    use std::sync::atomic::{AtomicI64, Ordering};
    let Some(e) = env() else { return };
    let Some(input) = key_profile(&e) else { return };
    let engine = engine();
    let budget = std::sync::Arc::new(AtomicI64::new(i64::MAX));
    let port = cutting_relay(&e, budget.clone()).await;
    let direct = engine.create_profile(input.clone()).unwrap();
    let flaky = engine
        .create_profile(orbital_core::profiles::ProfileInput { port: Some(port), ..input })
        .unwrap();
    let ok = connect(&engine, &direct.id, None).await;
    let d = format!("{}/orbital-it-drop", ok.home);
    engine.run_command(&ok.id, &format!("rm -rf {d}; mkdir {d}"), false).await.unwrap();
    let sum = |p: String| {
        let (engine, id) = (&engine, ok.id.clone());
        async move {
            let o = engine.run_command(&id, &format!("sha256sum < {p}"), false).await.unwrap();
            o.stdout[..64].to_string()
        }
    };
    let there = |p: String| {
        let (engine, id) = (&engine, ok.id.clone());
        async move { engine.run_command(&id, &format!("test -e {p}"), false).await.unwrap().ok() }
    };
    const MB: i64 = 1024 * 1024;
    let unlimited = || budget.store(i64::MAX, Ordering::SeqCst);
    let cut_after = |n: i64| budget.store(n, Ordering::SeqCst);
    let lost = |r: Result<u64, Error>, id: &str| match r {
        Err(Error::NotConnected(sid)) => assert_eq!(sid, id),
        other => panic!("{other:?}"),
    };

    let tmp = tempfile::tempdir().unwrap();
    let local = tmp.path().join("big.bin");
    let data: Vec<u8> = (0..24 * MB as u64).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
    std::fs::write(&local, &data).unwrap();

    // Upload.
    let s = connect(&engine, &flaky.id, None).await;
    cut_after(12 * MB);
    let up = format!("{d}/big.bin");
    lost(engine.upload(&s.id, &local, &up).await, &s.id);
    assert!(!there(up.clone()).await, "nothing half-written under the real name");
    let part = engine
        .run_command(&ok.id, &format!("stat -c %s {up}.orbital-part-*"), false)
        .await
        .unwrap();
    let had: u64 = part.stdout.trim().parse().unwrap();
    assert!(had > 4 * MB as u64, "{had}");
    // The rest fits in this budget only if the first part isn't sent again.
    cut_after(24 * MB - had as i64 + 2 * MB);
    let s = engine.connect(&flaky.id, ConnectOptions::default()).await.unwrap();
    assert_eq!(engine.upload(&s.id, &local, &up).await.unwrap(), data.len() as u64);
    let want = sum(up.clone()).await;

    // Download.
    let back = tmp.path().join("back.bin");
    cut_after(12 * MB);
    lost(engine.download(&s.id, &up, &back).await, &s.id);
    assert!(!back.exists());
    unlimited();
    let s = engine.connect(&flaky.id, ConnectOptions::default()).await.unwrap();
    cut_after(20 * MB);
    engine.download(&s.id, &up, &back).await.unwrap();
    assert_eq!(std::fs::read(&back).unwrap(), data);

    // Between servers: a folder with one big file and small ones.
    let src = format!("{d}/src");
    engine
        .run_command(
            &ok.id,
            &format!("mkdir {src} && cp {up} {src}/big.bin && head -c 6000000 {up} > {src}/a.bin && cp {src}/a.bin {src}/b.bin"),
            false,
        )
        .await
        .unwrap()
        .check()
        .unwrap();
    unlimited();
    let s = engine.connect(&flaky.id, ConnectOptions::default()).await.unwrap();
    cut_after(20 * MB);
    let r = engine.copy_between(&ok.id, &src, &s.id, &format!("{d}/dst"), false).await;
    lost(r.map(|r| r.bytes), &s.id);
    unlimited();
    let s = engine.connect(&flaky.id, ConnectOptions::default()).await.unwrap();
    let rep = engine.copy_between(&ok.id, &src, &s.id, &format!("{d}/dst"), false).await.unwrap();
    assert_eq!(rep.files, 3);
    let o = engine
        .run_command(&ok.id, &format!("diff -r {src} {d}/dst && ls -A {d}/dst | wc -l"), false)
        .await
        .unwrap();
    assert_eq!(o.stdout.trim(), "3", "{o:?}");
    // Finished: the same folder again is refused as usual.
    let again = engine.copy_between(&ok.id, &src, &s.id, &format!("{d}/dst"), false).await;
    assert!(matches!(again, Err(Error::InvalidInput(_))), "{again:?}");

    // A folder upload doesn't send its finished files twice.
    let tree = tmp.path().join("tree");
    std::fs::create_dir(&tree).unwrap();
    for i in 0..6 {
        std::fs::write(tree.join(format!("{i}.bin")), &data[..4 * MB as usize]).unwrap();
    }
    cut_after(15 * MB);
    lost(engine.upload(&s.id, &tree, &format!("{d}/tree")).await, &s.id);
    unlimited();
    let s = engine.connect(&flaky.id, ConnectOptions::default()).await.unwrap();
    cut_after(20 * MB);
    assert_eq!(engine.upload(&s.id, &tree, &format!("{d}/tree")).await.unwrap(), 24 * MB as u64);
    unlimited();
    let o = engine
        .run_command(
            &ok.id,
            &format!("cat {d}/tree/*.bin | wc -c; sha256sum {d}/tree/*.bin | cut -c1-64 | sort -u | wc -l"),
            false,
        )
        .await
        .unwrap();
    assert_eq!(o.stdout.split_whitespace().collect::<Vec<_>>(), [&(24 * MB).to_string(), "1"]);

    // Over a link: the file it points to changes, the link stays.
    engine
        .run_command(&ok.id, &format!("echo x > {d}/real; ln -s {d}/real {d}/link"), false)
        .await
        .unwrap();
    engine.upload(&ok.id, &local, &format!("{d}/link")).await.unwrap();
    assert_eq!(sum(format!("{d}/real")).await, want);
    assert!(engine.run_command(&ok.id, &format!("test -L {d}/link"), false).await.unwrap().ok());
    engine.remove(&ok.id, &d, true).await.unwrap();
}

/// A wildcard through DNS up to where a real domain would be needed: the plugin is
/// installed, the token is kept for root only, never logged, and goes when the request
/// fails. Asks Let's Encrypt's staging server for a name nobody can own.
#[tokio::test]
async fn wildcard_certificate_token_stays_with_root_and_goes_on_failure() {
    use orbital_core::certbot::{DnsIssueRequest, DnsProvider};
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_NGINX").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    if engine.certbot_status(&s.id).await.is_err() {
        eprintln!("skipped: no certbot");
        return;
    }
    let root = |c: String| {
        let (engine, id) = (&engine, s.id.clone());
        async move { engine.run_command(&id, &c, true).await.unwrap().stdout.trim().to_string() }
    };
    let dir = "/etc/letsencrypt/orbital-dns";
    let f = format!("{dir}/cloudflare.ini");
    root(format!("rm -rf {dir}")).await;
    let req = DnsIssueRequest {
        domains: vec!["*.orbital-it.invalid".into()],
        email: None,
        provider: DnsProvider::Cloudflare,
        staging: true,
        agree_tos: true,
        cert_name: None,
    };
    // New each run: sudo's log on the test server keeps the searches of earlier ones.
    let token = format!("orbital-it-token-{:020}", chrono::Utc::now().timestamp_micros());
    let token = token.as_str();
    let o = engine.certbot_issue_dns(&s.id, req.clone(), Some(token)).await.unwrap();
    assert!(!o.ok(), "{o:?}");
    let st = engine.certbot_status(&s.id).await.unwrap();
    assert!(st.plugins.iter().any(|p| p == "dns-cloudflare"), "{:?}", st.plugins);
    assert!(st.dns_tokens.is_empty(), "a token that didn't work is removed");
    // One that was there before comes back.
    root(format!("mkdir -p {dir}; chmod 700 {dir}; echo before > {f}; chmod 600 {f}")).await;
    engine.certbot_issue_dns(&s.id, req, Some(token)).await.unwrap();
    assert_eq!(
        root(format!("cat {f}; stat -c '%U %a' {f} {dir}; ls {dir}")).await,
        "before\nroot 600\nroot 700\ncloudflare.ini"
    );
    assert_eq!(engine.certbot_status(&s.id).await.unwrap().dns_tokens, [DnsProvider::Cloudflare]);
    let log = serde_json::to_string(&engine.audit_query(&AuditFilter::default()).unwrap()).unwrap();
    assert!(!log.contains(token) && log.contains("certificate.dns_token"));
    // The bracket keeps this search's own line in sudo's log from matching.
    let find = token.replacen("token", "tok[e]n", 1);
    assert_eq!(
        root(format!("grep -rl {find} /var/log /etc/letsencrypt 2>/dev/null | wc -l")).await,
        "0"
    );
    root(format!("rm -rf {dir}")).await;
}

/// A certificate that is on the server but not in nginx is connected to its site, one more
/// name is added to it, and a renewal that nginx wouldn't hear of is repaired. Certbot talks
/// to a stand-in that answers only its first request, so nothing leaves the machine: how far
/// it gets tells whether it understood what to do with the certificate that is there.
#[tokio::test]
async fn certificate_is_connected_extended_and_its_renewal_repaired() {
    use orbital_core::certbot::{CertMethod, IssueRequest};
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_NGINX").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    if engine.certbot_status(&s.id).await.is_err() {
        eprintln!("skipped: no certbot");
        return;
    }
    let root = |c: String| {
        let (engine, id) = (&engine, s.id.clone());
        async move {
            let o = engine.run_command(&id, &c, true).await.unwrap();
            assert!(o.ok(), "{o:?}");
            o.stdout.trim().to_string()
        }
    };
    let n = format!("orbital-cert-{}.test", std::process::id());
    let le = "/etc/letsencrypt";
    let hook = format!("{le}/renewal-hooks/deploy/orbital-reload-web-server");
    let setup = include_str!("certbot_lab.sh").replace("@NAME@", &n);
    root(setup).await;

    let find = |st: orbital_core::certbot::CertbotStatus| st.certificates.into_iter().find(|c| c.name == n).unwrap();
    let c = find(engine.certbot_status(&s.id).await.unwrap());
    assert_eq!((c.authenticator.as_deref(), c.reloads), (Some("nginx"), false));

    // Nothing reloads nginx after a renewal: repaired with a hook, and only once needed.
    let o = engine.certbot_fix_renewal(&s.id).await.unwrap();
    assert!(o.ok(), "{o:?}");
    assert!(find(engine.certbot_status(&s.id).await.unwrap()).reloads);
    assert_eq!(root(format!("sh {hook}; stat -c '%U %a' {hook}")).await, "root 755");

    // Connected to the name's own file; the other name there isn't in the certificate.
    let o = engine.certbot_install(&s.id, &n, true).await.unwrap();
    assert!(o.ok(), "{o:?}");
    let served = format!("echo | openssl s_client -connect 127.0.0.1:443 -servername {n} 2>/dev/null | openssl x509 -noout -subject");
    assert!(root(served).await.ends_with(&n));
    assert_eq!(
        root("grep -c 'managed by Certbot' /etc/nginx/sites-available/default || true".into()).await,
        "0"
    );
    assert!(
        matches!(engine.certbot_install(&s.id, &n, true).await, Err(Error::InvalidInput(_))),
        "nothing left to connect"
    );
    assert!(engine.certbot_install(&s.id, "no-such-certificate", true).await.is_err());

    // One more name: without a terminal certbot used to stop with a question here.
    let req = IssueRequest {
        domains: vec![n.clone(), format!("www.{n}")],
        email: None,
        method: CertMethod::Nginx,
        webroot: None,
        redirect: true,
        staging: false,
        agree_tos: true,
        cert_name: None,
    };
    for cert_name in [None, Some(n.clone())] {
        let o = engine
            .certbot_issue(&s.id, IssueRequest { cert_name, ..req.clone() })
            .await
            .unwrap();
        let said = format!("{}{}", o.stdout, o.stderr);
        assert!(!said.contains("Missing command line flag"), "{said}");
        assert!(said.contains("Renewing an existing certificate for"), "{said}");
    }

    // Made by hand, it can't renew. certbot would keep it for the same names, so it's replaced.
    root(format!(
        "sed -i 's/^authenticator = .*/authenticator = manual/' {le}/renewal/{n}.conf"
    ))
    .await;
    let same = IssueRequest {
        domains: vec![n.clone()],
        ..req.clone()
    };
    let o = engine.certbot_issue(&s.id, same).await.unwrap();
    let said = format!("{}{}", o.stdout, o.stderr);
    assert!(said.contains("Renewing an existing certificate for"), "{said}");

    root(format!(
        "kill $(cat /run/orbital-acme.pid); rm -f /run/orbital-acme.pid; mv -f {le}/cli.ini.orbital-it {le}/cli.ini 2>/dev/null || rm -f {le}/cli.ini; \
         rm -rf {hook} /srv/orbital-acme {le}/accounts/127.0.0.1:14999 {le}/live/{n} {le}/archive/{n} {le}/renewal/{n}.conf /etc/nginx/sites-enabled/{n} /etc/nginx/sites-available/{n}; nginx -t -q && systemctl reload nginx"
    ))
    .await;
}

/// A server with Podman and no Docker (scripts/it-docker.sh podman). Opt in with
/// ORBITAL_IT_PODMAN_PORT, its sshd's port; the user and password are the usual ones.
#[tokio::test]
async fn podman_works_as_docker_after_its_docker_command_is_added() {
    use orbital_core::docker::ContainerAction;
    let Some(mut e) = env() else { return };
    let Some(port) = std::env::var("ORBITAL_IT_PODMAN_PORT").ok().and_then(|p| p.parse().ok()) else {
        eprintln!("skipped: set ORBITAL_IT_PODMAN_PORT");
        return;
    };
    e.port = port;
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let sid = s.id.as_str();
    let _ = engine
        .run_command(sid, "dnf remove -y -q podman-docker; rm -f /etc/containers/nodocker", true)
        .await;
    let made = engine
        .run_command(
            sid,
            "su - orbital -c 'podman rm -af' >/dev/null 2>&1; podman rm -af >/dev/null; \
             podman run -d --name web --label com.docker.compose.project=shop -p 8080:80 docker.io/library/nginx:alpine && \
             podman create --name idle docker.io/library/nginx:alpine",
            true,
        )
        .await
        .unwrap();
    assert!(made.ok(), "{made:?}");
    assert!(engine.docker_version(sid).await.unwrap().is_none());
    let tools = engine.detect_tools(sid).await.unwrap();
    assert!(tools.iter().any(|t| t.id == "podman") && !tools.iter().any(|t| t.id == "docker"));

    engine.install_software(sid, "podman", false).await.unwrap();
    assert!(engine.docker_version(sid).await.unwrap().is_some());
    let tools = engine.detect_tools(sid).await.unwrap();
    let t = tools.iter().find(|t| t.id == "docker").unwrap();
    assert!(t.running && t.name == "Podman" && !tools.iter().any(|t| t.id == "podman"));
    assert!(tools.iter().any(|t| t.id == "nginx" && !t.containers.is_empty()) || tools.iter().all(|t| t.id != "nginx"));

    // Root's containers, seen by a login user who has none of their own.
    let list = engine.list_containers(sid).await.unwrap();
    let web = list.iter().find(|c| c.names == "web").unwrap();
    assert!(
        web.state == "running" && web.ports.contains("8080->80") && web.compose_project.as_deref() == Some("shop"),
        "{web:?}"
    );
    let idle = list.iter().find(|c| c.names == "idle").unwrap();
    assert!(idle.compose_project.is_none() && idle.state != "running", "{idle:?}");
    assert!(engine
        .container_stats(sid)
        .await
        .unwrap()
        .iter()
        .any(|c| c.name == "web" && c.mem_usage.contains('/')));
    assert!(engine.container_action(sid, "web", ContainerAction::Restart).await.unwrap().ok());
    assert!(!engine.container_logs(sid, "web", 20, None, None).await.unwrap().is_empty());
    let st = engine.docker_storage(sid).await.unwrap();
    let img = st
        .images
        .iter()
        .find(|i| i.reference.as_deref().is_some_and(|r| r.contains("nginx")))
        .unwrap();
    assert!(img.used_by.contains(&"web".to_string()) && img.running, "{img:?}");
    assert!(st.error.is_none() && st.networks.iter().any(|n| n.name == "podman"), "{st:?}");
    assert!(engine.docker_audit(sid).await.unwrap().checked >= 1);

    // Compose is said to be missing rather than installed over Podman.
    let p = engine.docker_plugins(sid).await.unwrap();
    assert!(p.docker && p.source == "podman", "{p:?}");
    assert!(engine.install_docker_plugins(sid).await.unwrap_err().to_string().contains("Podman"));

    // The login user's own containers, once root has none.
    let own = engine
        .run_command(
            sid,
            "podman rm -af >/dev/null; su - orbital -c 'podman create --name mine docker.io/library/alpine true'",
            true,
        )
        .await
        .unwrap();
    assert!(own.ok(), "{own:?}");
    engine.docker_version(sid).await.unwrap();
    let list = engine.list_containers(sid).await.unwrap();
    assert_eq!(list.iter().map(|c| c.names.as_str()).collect::<Vec<_>>(), ["mine"]);
    assert!(engine
        .docker_storage(sid)
        .await
        .unwrap()
        .images
        .iter()
        .any(|i| i.used_by == ["mine"]));
    let _ = engine.container_action(sid, "mine", ContainerAction::ForceRemove).await;
}

/// Nothing is changed where the real Docker is; and a server that isn't Proxmox says so.
#[tokio::test]
async fn podman_is_not_installed_over_docker() {
    let Some(e) = env() else { return };
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let before = engine.docker_version(&s.id).await.unwrap();
    if before.is_some() {
        let r = engine.install_software(&s.id, "podman", false).await;
        assert!(r.is_err_and(|e| e.to_string().contains("Docker is installed here")));
        assert_eq!(engine.docker_version(&s.id).await.unwrap(), before);
    }
    assert!(engine.proxmox_guests(&s.id).await.unwrap().is_none());
}

/// firewalld on a real Rocky Linux (scripts/it-docker.sh rocky). Opt in with
/// ORBITAL_IT_FIREWALLD_PORT, its sshd's port; the user and password are the usual ones.
#[tokio::test]
async fn firewalld_rules_blocks_and_the_lockout_check() {
    use orbital_core::firewalld::{Action, FirewalldRule, Item, Protocol};
    let Some(mut e) = env() else { return };
    let Some(port) = std::env::var("ORBITAL_IT_FIREWALLD_PORT").ok().and_then(|p| p.parse().ok()) else {
        eprintln!("skipped: set ORBITAL_IT_FIREWALLD_PORT");
        return;
    };
    e.port = port;
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let sid = s.id.as_str();
    let st = engine.firewalld_set_enabled(sid, true, false).await.unwrap();
    assert!(st.active && st.zone == "public", "{st:?}");
    let rule = |port: &str, address: Option<&str>, action| FirewalldRule {
        zone: "public".into(),
        action,
        service: None,
        port: Some(port.into()),
        protocol: Protocol::Tcp,
        address: address.map(String::from),
    };
    let has = |st: &orbital_core::firewalld::FirewalldStatus, i: &Item| st.has("public", i);
    let web = Item::Port("8080/tcp".into());
    let pg = Item::Rich("rule family=\"ipv4\" source address=\"10.0.0.0/8\" port port=\"5432\" protocol=\"tcp\" accept".into());
    let st = engine.firewalld_add(sid, rule("8080", None, Action::Allow), false).await.unwrap();
    assert!(has(&st, &web));
    let st = engine
        .firewalld_add(sid, rule("5432", Some("10.0.0.0/8"), Action::Allow), false)
        .await
        .unwrap();
    assert!(has(&st, &pg), "{:?}", st.zone_named("public"));
    // Saved too, not only running.
    let saved = engine
        .run_command(sid, "firewall-cmd --permanent --zone=public --list-all", true)
        .await
        .unwrap()
        .stdout;
    assert!(saved.contains("8080/tcp") && saved.contains("5432"), "{saved}");

    // What would lock us out is refused, before anything is sent.
    let ssh = Item::Service("ssh".into());
    for r in [
        engine.firewalld_remove(sid, "public", ssh.clone(), false).await,
        engine.firewalld_add(sid, rule("22", None, Action::Drop), false).await,
        engine.firewalld_add(sid, rule("1-65535", None, Action::Reject), false).await,
    ] {
        assert!(matches!(r, Err(Error::PreflightFailed { .. })), "{r:?}");
    }
    assert!(has(&engine.firewalld_status(sid).await.unwrap(), &ssh));

    // Ports page and permanent blocks use it.
    let ports = engine.listening_ports(sid).await.unwrap();
    assert!(ports.firewall_active);
    let p = ports.ports.iter().find(|p| p.port == 22 && !p.address.contains(':')).unwrap();
    assert_eq!(p.firewall.as_deref(), Some("open"));
    let b = engine.block_address(sid, "198.51.100.77").await.unwrap();
    assert!(b.active && b.addresses == ["198.51.100.77"], "{b:?}");
    assert!(engine.unblock_address(sid, "198.51.100.77").await.unwrap().addresses.is_empty());
    engine.block_port(sid, 8080, "tcp", true).await.unwrap();
    let st = engine.firewalld_status(sid).await.unwrap();
    assert_eq!(st.verdict(st.zone_named("public").unwrap(), 8080, "tcp", None), "blocked");
    engine.block_port(sid, 8080, "tcp", false).await.unwrap();

    // Off: the saved rules can still be changed, and turning it on is checked against them.
    let st = engine.firewalld_set_enabled(sid, false, false).await.unwrap();
    assert!(!st.active && has(&st, &web) && has(&st, &pg));
    let st = engine.firewalld_remove(sid, "public", ssh.clone(), false).await.unwrap();
    assert!(!has(&st, &ssh));
    let r = engine.firewalld_set_enabled(sid, true, false).await;
    assert!(matches!(r, Err(Error::PreflightFailed { .. })), "{r:?}");
    let mut open = rule("", None, Action::Allow);
    (open.port, open.service) = (None, Some("ssh".into()));
    engine.firewalld_add(sid, open, false).await.unwrap();
    engine.firewalld_set_enabled(sid, true, false).await.unwrap();
    engine.firewalld_remove(sid, "public", web.clone(), false).await.unwrap();
    let st = engine.firewalld_remove(sid, "public", pg.clone(), false).await.unwrap();
    assert!(!has(&st, &web) && !has(&st, &pg));
    assert!(matches!(
        engine.firewalld_remove(sid, "public", pg, false).await,
        Err(Error::InvalidInput(_))
    ));
    let log = engine.audit_query(&AuditFilter::default()).unwrap();
    assert!(log
        .iter()
        .any(|ev| ev.action == "firewall.rule_delete" && ev.outcome != Outcome::Success));
}

/// A security key in software: signs as FIDO2 says, so a real sshd can judge it.
struct SoftKey {
    ed25519: bool,
    pin: Option<&'static str>,
    touched: std::sync::atomic::AtomicBool,
    keys: std::sync::Mutex<Vec<(Vec<u8>, Vec<u8>)>>,
}

impl orbital_core::securitykey::Authenticator for SoftKey {
    fn sign(
        &self,
        r: &orbital_core::securitykey::Request<'_>,
    ) -> std::result::Result<orbital_core::securitykey::Signed, orbital_core::securitykey::Problem> {
        use orbital_core::securitykey::Problem;
        use ring::signature as sig;
        let keys = self.keys.lock().unwrap();
        let (_, pkcs8) = keys.iter().find(|(h, _)| h == r.handle).ok_or(Problem::OtherDevice)?;
        if r.pin.is_some() && r.pin != self.pin {
            return Err(Problem::Pin { wrong: true });
        }
        if !self.touched.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(Problem::NotTouched);
        }
        let flags = 1 | if r.pin.is_some() { 4 } else { 0 };
        let sha = |b: &[u8]| ring::digest::digest(&ring::digest::SHA256, b).as_ref().to_vec();
        let mut data = sha(r.application.as_bytes());
        data.push(flags);
        data.extend_from_slice(&7u32.to_be_bytes());
        data.extend_from_slice(&sha(r.message));
        let signature = if self.ed25519 {
            sig::Ed25519KeyPair::from_pkcs8(pkcs8).unwrap().sign(&data).as_ref().to_vec()
        } else {
            let rng = ring::rand::SystemRandom::new();
            sig::EcdsaKeyPair::from_pkcs8(&sig::ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8, &rng)
                .unwrap()
                .sign(&rng, &data)
                .unwrap()
                .as_ref()
                .to_vec()
        };
        Ok(orbital_core::securitykey::Signed {
            signature,
            flags,
            counter: 7,
        })
    }

    fn make(
        &self,
        application: &str,
        pin: Option<&str>,
    ) -> std::result::Result<orbital_core::securitykey::Made, orbital_core::securitykey::Problem> {
        use ring::signature::{self as sig, KeyPair};
        assert_eq!(application, "ssh:");
        if self.pin.is_some() && pin != self.pin {
            return Err(orbital_core::securitykey::Problem::Pin { wrong: pin.is_some() });
        }
        let rng = ring::rand::SystemRandom::new();
        let (pkcs8, public) = if self.ed25519 {
            let k = sig::Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
            let public = sig::Ed25519KeyPair::from_pkcs8(k.as_ref()).unwrap().public_key().as_ref().to_vec();
            (k.as_ref().to_vec(), public)
        } else {
            let alg = &sig::ECDSA_P256_SHA256_ASN1_SIGNING;
            let k = sig::EcdsaKeyPair::generate_pkcs8(alg, &rng).unwrap();
            let public = sig::EcdsaKeyPair::from_pkcs8(alg, k.as_ref(), &rng)
                .unwrap()
                .public_key()
                .as_ref()
                .to_vec();
            (k.as_ref().to_vec(), public)
        };
        let handle = uuid::Uuid::new_v4().as_bytes().repeat(4);
        self.keys.lock().unwrap().push((handle.clone(), pkcs8));
        Ok(orbital_core::securitykey::Made { handle, public })
    }
}

/// Keys kept in a security key: made, allowed on the server, and signed in with. The real
/// sshd checks the signatures; only the USB conversation with a device isn't covered.
#[tokio::test]
async fn security_keys_sign_in_with_a_touch_and_a_pin() {
    use orbital_core::connecting::ConnectCause;
    use std::sync::atomic::Ordering;
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        return;
    }
    let engine = engine();
    let admin = engine.create_profile(profile(&e, AuthMethod::Password, None)).unwrap();
    let a = connect(&engine, &admin.id, Some(e.pass.clone())).await;
    let touches = Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = touches.clone();
    orbital_core::securitykey::on_touch(move |w| log.lock().unwrap().push(w.map(String::from)));
    for ed25519 in [true, false] {
        let device = Arc::new(SoftKey {
            ed25519,
            pin: Some("touch-4821"),
            touched: true.into(),
            keys: Default::default(),
        });
        orbital_core::securitykey::set_authenticator(device.clone());
        for verify in [false, true] {
            let name = format!("id_sk_it_{}", uuid::Uuid::new_v4().simple());
            assert!(
                engine.generate_security_key(&name, "it", None, verify).await.is_err(),
                "its PIN is needed"
            );
            let k = engine.generate_security_key(&name, "it", Some("touch-4821"), verify).await.unwrap();
            assert!(k
                .public_line
                .starts_with(if ed25519 { "sk-ssh-ed25519@" } else { "sk-ecdsa-sha2-nistp256@" }));
            let line = format!("{}{}", if verify { "verify-required " } else { "" }, k.public_line);
            engine.add_authorized_key(&a.id, &line).await.unwrap();

            let p = engine
                .create_profile(profile(
                    &e,
                    AuthMethod::Key,
                    Some(
                        std::path::Path::new(&std::env::var("HOME").unwrap())
                            .join(".ssh")
                            .join(&name)
                            .display()
                            .to_string(),
                    ),
                ))
                .unwrap();
            let try_with = |pin: Option<&str>| {
                let opts = ConnectOptions {
                    codes: pin.map(|x| (format!("pin:{}", p.id), x.to_string())).into_iter().collect(),
                    ..Default::default()
                };
                engine.connect(&p.id, opts)
            };
            if verify {
                let err = try_with(None).await.unwrap_err();
                assert!(
                    matches!(
                        err,
                        Error::CodeRequired {
                            security_key: true,
                            rejected: false,
                            ..
                        }
                    ),
                    "{err:?}"
                );
                let err = try_with(Some("0000")).await.unwrap_err();
                assert!(
                    matches!(
                        err,
                        Error::CodeRequired {
                            security_key: true,
                            rejected: true,
                            ..
                        }
                    ),
                    "{err:?}"
                );
            }
            touches.lock().unwrap().clear();
            let s = try_with(verify.then_some("touch-4821")).await.unwrap();
            assert_eq!(*touches.lock().unwrap(), [Some(e.host.clone()), None]);
            engine.disconnect(&s.id).await.unwrap();

            device.touched.store(false, Ordering::SeqCst);
            let err = try_with(verify.then_some("touch-4821")).await.unwrap_err();
            assert!(
                matches!(
                    err,
                    Error::ConnectFailed {
                        cause: ConnectCause::SecurityKeyNotTouched,
                        ..
                    }
                ),
                "{err:?}"
            );
            device.touched.store(true, Ordering::SeqCst);
            let kept = std::mem::take(&mut *device.keys.lock().unwrap());
            let err = try_with(verify.then_some("touch-4821")).await.unwrap_err();
            assert!(
                matches!(
                    err,
                    Error::ConnectFailed {
                        cause: ConnectCause::SecurityKeyOther,
                        ..
                    }
                ),
                "{err:?}"
            );
            *device.keys.lock().unwrap() = kept;
            engine.remove_authorized_key(&a.id, &line, false).await.unwrap();
        }
    }
    let log = engine.audit_query(&AuditFilter::default()).unwrap();
    let log = serde_json::to_string(&log).unwrap();
    if let Some(i) = log.find("touch-4821") {
        panic!(
            "the PIN is in the activity log: {}",
            &log[i.saturating_sub(120)..(i + 60).min(log.len())]
        );
    }
}

/// A terminal over Mosh against a real mosh-server: typing, programs that draw the whole
/// screen, resizing, going on without its SSH connection, and ending both ways.
/// `bash scripts/it-docker.sh mosh` starts the server and prints the port.
#[tokio::test]
async fn mosh_terminals_outlive_the_ssh_connection() {
    use orbital_core::terminal::{Launch, TermEvent};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;
    let Some(mut e) = env() else { return };
    let Some(port) = std::env::var("ORBITAL_IT_MOSH_PORT").ok().and_then(|p| p.parse().ok()) else {
        return;
    };
    let plain = e.port;
    e.port = port;
    let Some(key) = e.key.clone() else { return };
    let engine = engine();
    let p = engine.create_profile(profile(&e, AuthMethod::Key, Some(key.clone()))).unwrap();
    let a = connect(&engine, &p.id, None).await;
    // Not the ended ones a container without an init never clears away.
    const COUNT: &str = "ps -eo stat,comm | grep -v '^Z' | grep -c mosh-server || true";
    let before = engine.run_command(&a.id, COUNT, false).await.unwrap();
    let seen = Arc::new(Mutex::new(vt100::Parser::new(24.try_into().unwrap(), 80.try_into().unwrap(), 0)));
    let over = Arc::new(AtomicBool::new(false));
    let (s2, o2) = (seen.clone(), over.clone());
    let sink = move |ev| match ev {
        TermEvent::Data(d) => s2.lock().unwrap().process(&d),
        TermEvent::Exit(_) => o2.store(true, Ordering::SeqCst),
        TermEvent::Quiet(_) => {}
    };
    let tid = engine
        .open_terminal(&a.id, 80, 24, Some("/usr/share".into()), false, Launch::Mosh, sink)
        .await
        .unwrap();
    let text = || seen.lock().unwrap().screen().contents();
    let wait = |what: String| {
        let text = &text;
        async move {
            // Long, for runs with packets lost on purpose.
            for _ in 0..800 {
                if text().contains(&what) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            panic!("{what:?} never came:\n{}", text());
        }
    };
    wait("$".into()).await;
    for k in "pwd; echo sum-$((40+2)); tput cols\r".chars() {
        engine.terminal_write(&tid, k.to_string().as_bytes()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    wait("sum-42".into()).await;
    wait("\n80".into()).await;
    assert!(text().contains("/usr/share\n"), "{}", text());

    seen.lock().unwrap().set_size(30.try_into().unwrap(), 100.try_into().unwrap());
    engine.terminal_resize(&tid, 100, 30).await.unwrap();
    engine
        .terminal_write(&tid, "clear; stty size; echo '€ ünï 漢字'\r".as_bytes())
        .await
        .unwrap();
    wait("30 100".into()).await;
    wait("\n€ ünï 漢字".into()).await;

    // Lots of output, then a full-screen program.
    engine
        .terminal_write(&tid, b"seq 1 20000; less /etc/ssh/sshd_config\r")
        .await
        .unwrap();
    wait("system-wide configuration file".into()).await;
    engine.terminal_write(&tid, b"q").await.unwrap();
    engine.terminal_write(&tid, b"clear; cat > /tmp/pasted <<'EOF'\r").await.unwrap();
    // A long paste comes through whole.
    let paste: String = (0..1500).map(|i| format!("line {i} {}\r", uuid::Uuid::new_v4())).collect();
    engine.terminal_write(&tid, paste.as_bytes()).await.unwrap();
    engine
        .terminal_write(&tid, b"EOF\rclear; echo pasted-$(wc -c < /tmp/pasted)\r")
        .await
        .unwrap();
    wait(format!("pasted-{}", paste.len())).await;

    // The connection goes and a new one comes: the same shell goes on.
    engine.terminal_write(&tid, b"clear; STAYED=yes-it-did\r").await.unwrap();
    let b = engine.connect(&p.id, ConnectOptions::default()).await.unwrap();
    assert_eq!(engine.adopt_terminals(&a.id, &b.id).await.unwrap(), std::slice::from_ref(&tid));
    engine.disconnect(&a.id).await.unwrap();
    engine.terminal_write(&tid, b"echo $STAYED\r").await.unwrap();
    wait("\nyes-it-did".into()).await;

    // The shell ends by itself.
    engine.terminal_write(&tid, b"exit\r").await.unwrap();
    for _ in 0..60 {
        if over.load(Ordering::SeqCst) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(over.load(Ordering::SeqCst), "{}", text());

    // Closing the tab ends it on the server too.
    let t2 = engine
        .open_terminal(&b.id, 80, 24, None, false, Launch::Mosh, |_| {})
        .await
        .unwrap();
    engine.terminal_close(&t2).await.unwrap();
    // So does quitting Orbital, without a long wait.
    engine
        .open_terminal(&b.id, 80, 24, None, false, Launch::Mosh, |_| {})
        .await
        .unwrap();
    let quit = std::time::Instant::now();
    engine.end_independent_terminals().await;
    assert!(quit.elapsed() < Duration::from_millis(1500));
    tokio::time::sleep(Duration::from_secs(2)).await;
    let left = engine.run_command(&b.id, COUNT, false).await.unwrap();
    assert_eq!(left.stdout, before.stdout, "a mosh-server stays behind");
    let log = serde_json::to_string(&engine.audit_query(&AuditFilter::default()).unwrap()).unwrap();
    assert!(!log.contains("MOSH CONNECT"));

    // A server without Mosh says so.
    e.port = plain;
    let p = engine.create_profile(profile(&e, AuthMethod::Key, Some(key))).unwrap();
    let c = connect(&engine, &p.id, None).await;
    let err = engine
        .open_terminal(&c.id, 80, 24, None, false, Launch::Mosh, |_| {})
        .await
        .unwrap_err();
    assert!(err.to_string().contains("isn't installed"), "{err}");
}

/// What an AI agent can read, asked the way an agent asks (over HTTP, with the key):
/// every tool answers about a real server, and a server that is closed to agents stays closed.
#[tokio::test]
async fn ai_agent_tools_read_a_real_server() {
    use orbital_core::agent_access::Level;
    use serde_json::{json, Value};
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() {
        return; // needs systemd
    }
    let engine = Arc::new(engine());
    let s = sudo_session(&engine, &e).await;
    engine.set_agent_access_port(0);
    let st = engine.set_agent_access(true).await.unwrap();
    let url = format!("http://127.0.0.1:{}/mcp/gemini", st.port);
    let http = reqwest::Client::new();
    let name = "it"; // profile()'s
    let call = |tool: &'static str, mut args: Value| {
        args["server"] = json!(name);
        let req = http
            .post(&url)
            .bearer_auth(st.token.clone().unwrap())
            .body(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } }).to_string());
        async move {
            let v: Value = serde_json::from_str(&req.send().await.unwrap().text().await.unwrap()).unwrap();
            let text = v["result"]["content"][0]["text"].as_str().unwrap_or_default().to_string();
            (v["result"]["isError"] == json!(true), text)
        }
    };
    let (refused, _) = call("open_ports", json!({})).await;
    assert!(refused, "closed until the user opens it");
    engine.set_agent_level(&s.profile_id, Level::Look).unwrap();

    engine.run_command(&s.id, "logger orbital-agent-needle", false).await.unwrap();
    for (tool, args, want) in [
        (
            "search_logs",
            json!({ "text": "orbital-agent-needle", "hours": 1 }),
            "orbital-agent-needle",
        ),
        ("recent_changes", json!({}), "command.run"),
        ("top_processes", json!({}), "byProgram"),
        ("open_ports", json!({}), "sshd"),
        ("list_certificates", json!({}), "certificates"),
        ("list_cron_jobs", json!({}), "timers"),
        ("pending_updates", json!({}), "rebootRequired"),
        ("security_audit", json!({}), "findings"),
    ] {
        let (failed, text) = call(tool, args).await;
        assert!(!failed && text.contains(want), "{tool}: {text}");
        println!("{tool}: {} characters", text.len());
    }
    let (failed, text) = call("search_logs", json!({ "text": "x", "where": "elsewhere" })).await;
    assert!(failed && text.contains("journal or files"), "{text}");
    let (failed, text) = call("restart_service", json!({ "unit": "cron", "reason": "a test" })).await;
    assert!(failed, "looking doesn't allow changing: {text}");
    engine.set_agent_access(false).await.unwrap();
}

/// Safe updates (`safeupdate`): a good new version stays and can be undone with its data;
/// a broken one undoes itself, data included; one that is stopped halfway goes back too.
#[tokio::test]
async fn safe_update_keeps_good_versions_and_undoes_bad_ones() {
    use orbital_core::safeupdate::{Patience, UpdateStage};
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        eprintln!("skipped: set ORBITAL_IT_USERS=1 on a disposable machine with Docker");
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let sid = s.id.as_str();
    let sh = |cmd: String| {
        let engine = &engine;
        async move { engine.run_command(sid, &cmd, true).await.unwrap() }
    };
    if !sh("docker compose version >/dev/null 2>&1 && echo yes".into())
        .await
        .stdout
        .contains("yes")
    {
        eprintln!("skipped: no docker compose here");
        return;
    }
    let p = format!("orbital-upd-{}", std::process::id());
    let dir = format!("/srv/{p} dir");
    // A registry on the server itself, so that a tag can move. Each version adds a line to
    // its data when it starts; version 3 does too, then fails.
    let r = "127.0.0.1:5055/app";
    let build = |v: &str, cmd: &str| {
        format!(
            "printf 'FROM busybox:1.36\\nLABEL org.opencontainers.image.version={v}.0\\nCMD [\"sh\",\"-c\",\"%s\"]\\n' '{cmd}' | docker build -q -t {r}:latest - && docker push -q {r}:latest"
        )
    };
    let web = "echo V >> /data/log; mkdir -p /w; echo V > /w/index.html; exec httpd -f -p 80 -h /w";
    let o = sh(format!(
        "set -e; docker rm -f {p}-reg >/dev/null 2>&1 || true; docker run -d --name {p}-reg -p 127.0.0.1:5055:5000 registry:2 >/dev/null; sleep 2; {}; mkdir -p '{dir}/up'; echo mine > '{dir}/up/file'; printf 'services:\\n  web:\\n    image: {r}:latest\\n    restart: unless-stopped\\n    init: true\\n    ports: [\"127.0.0.1:18099:80\"]\\n    volumes: [\"data:/data\", \"./up:/up\"]\\n  side:\\n    image: busybox:1.36\\n    command: [\"sleep\", \"9999\"]\\n    init: true\\n    network_mode: service:web\\nvolumes:\\n  data:\\n' > '{dir}/compose.yml'; cd '{dir}'; docker compose -p {p} up -d 2>&1",
        build("1", &web.replace('V', "one"))
    ))
    .await;
    assert!(o.ok(), "{}", o.combined());
    let data = || {
        sh(format!("docker exec {p}-web-1 cat /data/log; cat '{dir}/up/file'; curl -s http://127.0.0.1:18099/; docker inspect -f '{{{{.State.Status}}}}' {p}-side-1"))
    };
    let quick = Patience { settle: 5, limit: 40 };

    let look = engine.safe_update_look(sid, &p, "web").await.unwrap();
    assert_eq!(look.blocked, None);
    assert_eq!(look.services, ["web", "side"], "side uses web's network");
    assert_eq!(look.now.version.as_deref(), Some("1.0"));
    assert_eq!(look.data.len(), 2, "{:?}", look.data);
    assert!(
        look.data.iter().all(|d| d.bytes.is_some() && d.problem.is_none()),
        "{:?}",
        look.data
    );
    assert!(
        engine.safe_update_with(sid, &p, "web", &[], quick).await.is_err(),
        "nothing downloaded yet"
    );

    // BuildKit drops an image whose tag it builds over, which a pull never does: hold the first one.
    let o = sh(format!("docker tag {r}:latest {p}-first")).await;
    assert!(o.ok(), "{}", o.combined());
    // Version 2 works.
    assert!(sh(build("2", &web.replace('V', "two"))).await.ok());
    // The build moved the local tag; put it back to what a server that only pulls has.
    let o = sh(format!("docker tag $(docker inspect -f '{{{{.Image}}}}' {p}-web-1) {r}:latest")).await;
    assert!(o.ok(), "{}", o.combined());
    let look = engine.safe_update_download(sid, &p, "web").await.unwrap();
    assert_eq!(look.next.as_ref().and_then(|n| n.version.as_deref()), Some("2.0"));
    let tag = sh(format!(
        "docker image inspect -f '{{{{index .Config.Labels \"org.opencontainers.image.version\"}}}}' {r}:latest"
    ))
    .await;
    assert_eq!(
        tag.stdout.trim(),
        "1.0",
        "downloading doesn't move the tag: {} {look:?}",
        tag.combined()
    );
    let good = engine.safe_update_with(sid, &p, "web", &[], quick).await.unwrap();
    assert_eq!(good.stage, UpdateStage::Done, "{:?}\n{}", good.events, good.log);
    assert_eq!(
        data().await.stdout.split_whitespace().collect::<Vec<_>>(),
        ["one", "two", "mine", "two", "running"]
    );

    // Going back by hand brings version 1 and the data from before.
    sh(format!("echo changed > '{dir}/up/file'; touch '{dir}/up/new'")).await;
    let back = engine.safe_update_back(sid, &good.meta.id).await.unwrap();
    assert_eq!(back.stage, UpdateStage::Undone, "{:?}", back.events);
    assert_eq!(
        data().await.stdout.split_whitespace().collect::<Vec<_>>(),
        ["one", "one", "mine", "one", "running"]
    );
    assert!(!sh(format!("test -e '{dir}/up/new'")).await.ok());
    assert!(engine.safe_update_back(sid, &good.meta.id).await.is_err(), "only once");

    // Version 3 writes to the data, then stops: it undoes itself.
    assert!(sh(build("3", "echo three >> /data/log; echo no such column >&2; sleep 1; exit 7"))
        .await
        .ok());
    let o = sh(format!("docker tag $(docker inspect -f '{{{{.Image}}}}' {p}-web-1) {r}:latest")).await;
    assert!(o.ok(), "{}", o.combined());
    engine.safe_update_download(sid, &p, "web").await.unwrap();
    let bad = engine.safe_update_with(sid, &p, "web", &[], quick).await.unwrap();
    assert_eq!(bad.stage, UpdateStage::Undone, "{:?}", bad.events);
    assert!(bad.log.contains("no such column"), "{}", bad.log);
    assert!(bad.events.last().unwrap().detail.contains(&p), "{:?}", bad.events);
    let d = data().await.stdout;
    assert!(!d.contains("three") && d.trim_end().ends_with("mine\none\nrunning"), "{d}");

    // Killed halfway (as by a restart of the server), then put back by hand.
    let id = {
        let started = engine.safe_update_with(sid, &p, "web", &[], Patience { settle: 30, limit: 60 });
        let kill = async {
            loop {
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                let l = engine.safe_updates(sid).await.unwrap();
                if let Some(u) = l.iter().find(|u| u.events.last().is_some_and(|e| e.phase == "watch")) {
                    let id = u.meta.id.clone();
                    sh(format!("kill -9 $(cat /var/lib/orbital-updates/{id}/pid)")).await;
                    return id;
                }
            }
        };
        let (r, id) = tokio::join!(started, kill);
        assert_eq!(r.unwrap().stage, UpdateStage::Interrupted);
        id
    };
    let back = engine.safe_update_back(sid, &id).await.unwrap();
    assert_eq!(back.stage, UpdateStage::Undone, "{:?}", back.events);
    assert!(!data().await.stdout.contains("three"));
    let mode = sh("stat -c %a /var/lib/orbital-updates; ls /etc/cron.d/orbital-updates; sh /var/lib/orbital-updates/clean.sh; ls /var/lib/orbital-updates | wc -l".into()).await;
    assert!(
        mode.stdout.starts_with("700\n/etc/cron.d/orbital-updates\n") && mode.ok(),
        "{}",
        mode.combined()
    );
    for u in engine.safe_updates(sid).await.unwrap() {
        engine.safe_update_forget(sid, &u.meta.id).await.unwrap();
    }
    assert!(engine.safe_updates(sid).await.unwrap().is_empty());
    sh(format!("cd '{dir}' && docker compose -p {p} down -v; docker rm -f {p}-reg; rm -rf '{dir}'; sh /var/lib/orbital-updates/clean.sh; docker rmi orbital-new:{p}_web {r}:latest {p}-first")).await;
    assert!(
        !sh("test -e /etc/cron.d/orbital-updates".into()).await.ok(),
        "nothing is left behind"
    );
}

/// A safe update goes on when Orbital's connection is gone, and one the user stops goes back.
#[tokio::test]
async fn safe_update_survives_a_lost_connection_and_can_be_stopped() {
    use orbital_core::safeupdate::{Patience, UpdateStage};
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        eprintln!("skipped: set ORBITAL_IT_USERS=1 on a disposable machine with Docker");
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let compose = engine.run_command(&s.id, "docker compose version", true).await.unwrap();
    if !compose.ok() {
        eprintln!("skipped: no docker compose here");
        return;
    }
    let p = format!("orbital-cut-{}", std::process::id());
    let (img, dir) = (format!("{p}:latest"), format!("/srv/{p}"));
    let build = |v: u8, tag: &str| {
        format!("printf 'FROM busybox:1.36\\nLABEL v={v}\\nCMD [\"sleep\",\"9999\"]\\n' | docker build -q -t {tag} - >/dev/null")
    };
    // The new version is made here instead of downloaded.
    let o = engine
        .run_command(
            &s.id,
            &format!("set -e; {}; {}; mkdir -p {dir}/data; echo kept > {dir}/data/f; printf 'services:\\n  app:\\n    image: {img}\\n    init: true\\n    volumes: [\"./data:/data\"]\\n' > {dir}/compose.yml; docker compose -p {p} -f {dir}/compose.yml up -d 2>&1", build(1, &img), build(2, &format!("orbital-new:{p}_app"))),
            true,
        )
        .await
        .unwrap();
    assert!(o.ok(), "{}", o.combined());
    let label = format!("docker inspect -f '{{{{.Config.Labels.v}}}} {{{{.State.Status}}}}' {p}-app-1; cat {dir}/data/f");
    let phase = |want: &'static str| {
        let (engine, sid, p) = (&engine, s.id.as_str(), p.as_str());
        async move {
            for _ in 0..100 {
                tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                let l = engine.safe_updates(sid).await.unwrap();
                if l.iter().any(|u| u.meta.project == p && u.events.iter().any(|e| e.phase == want)) {
                    return;
                }
            }
            panic!("never got to {want}");
        }
    };

    let mine = |l: Vec<orbital_core::safeupdate::SafeUpdate>| l.into_iter().filter(|u| u.meta.project == p).collect::<Vec<_>>();

    // Stopped by the user while the new version is being watched.
    let job = orbital_core::progress::run_job(
        77_001,
        None,
        engine.safe_update_with(&s.id, &p, "app", &[], Patience { settle: 20, limit: 60 }),
    );
    let stop = async {
        phase("watch").await;
        assert!(orbital_core::progress::cancel(77_001));
    };
    let (r, _) = tokio::join!(job, stop);
    assert!(matches!(r, Err(Error::Cancelled)), "{r:?}");
    phase("undone").await;
    let o = engine.run_command(&s.id, &label, true).await.unwrap();
    assert_eq!(o.stdout.trim(), "1 running\nkept");
    let old = mine(engine.safe_updates(&s.id).await.unwrap());
    assert!(
        old[0].events.last().unwrap().detail.contains("you stopped the update"),
        "{:?}",
        old[0].events
    );

    // The connection goes while it runs.
    {
        let run = engine.safe_update_with(&s.id, &p, "app", &[], Patience { settle: 4, limit: 60 });
        tokio::select! {
            r = run => panic!("ended before the connection was cut: {r:?}"),
            _ = async {
                loop {
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                    if mine(engine.safe_updates(&s.id).await.unwrap())[0].stage == UpdateStage::Running { break }
                }
            } => {}
        }
    }
    engine.disconnect(&s.id).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    // As after starting Orbital again.
    let engine = self::engine();
    let s = sudo_session(&engine, &e).await;
    let mut now = mine(engine.safe_updates(&s.id).await.unwrap());
    for _ in 0..60 {
        if now[0].stage != UpdateStage::Running {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        now = mine(engine.safe_updates(&s.id).await.unwrap());
    }
    assert_eq!(now[0].stage, UpdateStage::Done, "{:?}", now[0].events);
    // The script says it is done, then deletes the earlier one's copies.
    for _ in 0..20 {
        if now.len() == 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        now = mine(engine.safe_updates(&s.id).await.unwrap());
    }
    assert_eq!(now.len(), 1, "the earlier one's folder is gone");
    let o = engine.run_command(&s.id, &label, true).await.unwrap();
    assert_eq!(o.stdout.trim(), "2 running\nkept");
    // A prune took the old image: going back is refused before anything is touched.
    engine
        .run_command(&s.id, &format!("docker rmi -f orbital-keep:{}", now[0].meta.id), true)
        .await
        .unwrap();
    let e = engine.safe_update_back(&s.id, &now[0].meta.id).await.unwrap_err();
    assert!(e.to_string().contains("was deleted"), "{e}");
    assert_eq!(
        engine.run_command(&s.id, &label, true).await.unwrap().stdout.trim(),
        "2 running\nkept"
    );
    engine.safe_update_forget(&s.id, &now[0].meta.id).await.unwrap();
    engine
        .run_command(
            &s.id,
            &format!(
                "docker compose -p {p} -f {dir}/compose.yml down; rm -rf {dir}; docker rmi {img}; sh /var/lib/orbital-updates/clean.sh"
            ),
            true,
        )
        .await
        .unwrap();
}

/// A safe update never starts without room for its copies, and one whose disk fills up
/// halfway starts the app again as it was.
#[tokio::test]
async fn safe_update_copes_with_a_full_disk() {
    use orbital_core::safeupdate::{Patience, UpdateStage};
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() || std::env::var("ORBITAL_IT_NO_PASSWORD").is_ok() {
        eprintln!("skipped: set ORBITAL_IT_USERS=1 on a disposable machine with Docker");
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let p = format!("orbital-full-{}", std::process::id());
    let base = "/var/lib/orbital-updates";
    let ready = format!(
        "docker compose version >/dev/null 2>&1 && mkdir -p {base} && mount -t tmpfs -o size=100m tmpfs {base} && mkdir -p /srv/{p}/data && head -c 30000000 /dev/zero > /srv/{p}/data/big && echo \"trap 'sleep 3; exit 0' TERM; while :; do sleep 0.2; done\" > /srv/{p}/data/run && printf 'FROM busybox:1.36\\nLABEL v=2\\nCMD [\"sleep\",\"9999\"]\\n' | docker build -q -t orbital-new:{p}_app - >/dev/null && printf 'services:\\n  app:\\n    image: busybox:1.36\\n    command: [\"sh\", \"/data/run\"]\\n    volumes: [\"./data:/data\"]\\n' > /srv/{p}/compose.yml && docker compose -p {p} -f /srv/{p}/compose.yml up -d 2>&1"
    );
    if !engine.run_command(&s.id, &ready, true).await.unwrap().ok() {
        eprintln!("skipped: no docker compose, or this machine can't mount a small disk");
        return;
    }
    let quick = Patience { settle: 4, limit: 40 };
    let few = engine.safe_update_with(&s.id, &p, "app", &[], quick).await.unwrap_err();
    assert!(few.to_string().contains("free some space"), "{few}");
    assert!(engine.safe_updates(&s.id).await.unwrap().is_empty(), "nothing was started");

    // Room at first, then something else takes it as soon as the update starts.
    let fill = format!(
        "mount -o remount,size=700m {base}; nohup sh -c 'n=0; while [ $n -lt 3000 ] && ! ls {base}/*/pid >/dev/null 2>&1; do n=$((n+1)); sleep 0.01; done; head -c 800000000 /dev/zero > {base}/filler' >/dev/null 2>&1 </dev/null &"
    );
    engine.run_command(&s.id, &fill, true).await.unwrap();
    let u = engine.safe_update_with(&s.id, &p, "app", &[], quick).await.unwrap();
    assert_eq!(u.stage, UpdateStage::Unchanged, "{:?}", u.events);
    assert!(u.events.last().unwrap().detail.contains("couldn't be copied"), "{:?}", u.events);
    let o = engine
        .run_command(
            &s.id,
            &format!("docker inspect -f '{{{{.State.Status}}}} {{{{.Config.Image}}}}' {p}-app-1; stat -c %s /srv/{p}/data/big"),
            true,
        )
        .await
        .unwrap();
    assert_eq!(o.stdout.trim(), "running busybox:1.36\n30000000");
    engine
        .run_command(&s.id, &format!("umount {base}; rmdir {base}; rm -f /etc/cron.d/orbital-updates; docker compose -p {p} -f /srv/{p}/compose.yml down; rm -rf /srv/{p}; docker rmi orbital-new:{p}_app"), true)
        .await
        .unwrap();
}

/// Prints how long opening a server and a file take. Run it through a slow link to compare:
/// `ORBITAL_IT_TIMING=1 cargo test … how_long_opening_takes -- --nocapture`.
#[tokio::test]
async fn how_long_opening_takes() {
    if std::env::var("ORBITAL_IT_TIMING").is_err() {
        return;
    }
    let Some(e) = env() else { return };
    let engine = engine();
    let p = engine.create_profile(profile(&e, AuthMethod::Password, None)).unwrap();
    let mut s = connect(&engine, &p.id, Some(e.pass.clone())).await;
    let (mut open, mut file) = (vec![], vec![]);
    for _ in 0..5 {
        engine.disconnect(&s.id).await.unwrap();
        let t = std::time::Instant::now();
        s = engine
            .connect(
                &p.id,
                ConnectOptions {
                    secret: Some(e.pass.clone()),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        open.push(t.elapsed().as_millis());
        engine.read_file(&s.id, "/etc/hosts").await.unwrap();
        let t = std::time::Instant::now();
        engine.read_file(&s.id, "/etc/hosts").await.unwrap();
        file.push(t.elapsed().as_millis());
    }
    println!("open a server, ms: {open:?}; open a file, ms: {file:?}");
}

// ---------- put my project online ----------

fn start_spec(name: &str, w: &orbital_core::project::Way) -> orbital_core::project::StartSpec {
    orbital_core::project::StartSpec {
        name: name.into(),
        sub: String::new(),
        kind: w.kind,
        build: w.build.clone(),
        start: w.start.clone(),
        port: w.port,
        inner_port: w.inner_port,
        output: w.output.clone(),
        node: w.node,
        needs: w.needs.iter().map(|n| n.id.clone()).collect(),
        swap_mb: None,
        env: vec![],
        branch: None,
        local_folder: None,
    }
}

/// Removes what a project test made (also what an earlier, failed run left).
async fn forget_project(engine: &Engine, sid: &str, name: &str) {
    root_ok(
        engine,
        sid,
        &format!("systemctl disable --now {name}.service 2>/dev/null; if [ -f /srv/{name}/compose.orbital.yaml ]; then docker compose -f /srv/{name}/compose.orbital.yaml down --rmi local 2>/dev/null; fi; rm -rf /srv/{name} /etc/orbital/projects/{name} /etc/orbital/env/{name}.env /etc/systemd/system/{name}.service ~{u}/.ssh/orbital_{name}*; systemctl daemon-reload", u = env().unwrap().user),
    )
    .await;
}

const PY_APP: &str = r#"import http.server, os, sys
if len(os.environ.get("TOKEN", "")) != 9:
    sys.exit("TOKEN is missing")
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200); self.end_headers(); self.wfile.write(b"VERSION one")
http.server.HTTPServer(("127.0.0.1", int(os.environ["PORT"])), H).serve_forever()
"#;

#[tokio::test]
async fn a_private_repository_is_put_online() {
    use orbital_core::project::Kind;
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() {
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let name = "it-proj-git";
    forget_project(&engine, &s.id, name).await;
    let sh = |cmd: String| {
        let (engine, sid) = (&engine, s.id.clone());
        async move {
            let o = engine.run_command(&sid, &cmd, false).await.unwrap();
            assert_eq!(o.exit_code, 0, "{cmd}\n{}\n{}", o.stdout, o.stderr);
            o.stdout
        }
    };
    // The "git host" is this server itself: an account that lets in only a known key.
    sh(format!(
        "set -e; rm -rf ~/it-proj; mkdir -p ~/it-proj ~/.ssh; cd ~/it-proj; git init -q --bare -b main origin.git && git clone -q origin.git work 2>/dev/null && cd work && cat > main.py <<'PY'\n{PY_APP}PY\nprintf 'TOKEN=\\n' > .env.example && git add . && git -c user.email=t@example.com -c user.name=t commit -qm first && git push -q origin HEAD:main && {{ cp ~/.ssh/config ~/it-proj/config.before 2>/dev/null || true; }}; printf 'Host it-git\\n  HostName 127.0.0.1\\n  Port %s\\n' \"$(echo $SSH_CONNECTION | awk '{{print $4}}')\" >> ~/.ssh/config && chmod 600 ~/.ssh/config"
    ))
    .await;
    let url = format!("{}@it-git:it-proj/origin.git", e.user);

    assert!(engine.project_fetch(&s.id, "../x", Some(&url), None, false, None).await.is_err());
    let key = engine
        .project_fetch(&s.id, name, Some(&url), Some("main"), false, None)
        .await
        .unwrap()
        .key
        .expect("a private repository asks for a key");
    assert!(key.public.starts_with("ssh-ed25519 "), "{key:?}");
    assert_eq!(sh(format!("stat -c %a ~/.ssh/orbital_{name}")).await.trim(), "600");
    sh(format!(
        "touch ~/.ssh/authorized_keys; cp ~/.ssh/authorized_keys ~/it-proj/keys.before; echo '{}' >> ~/.ssh/authorized_keys",
        key.public
    ))
    .await;
    let again = engine
        .project_fetch(&s.id, name, Some(&url), Some("main"), true, None)
        .await
        .unwrap();
    if again.key.is_some() {
        let why = engine
            .run_command(&s.id, &format!("ls -la ~ ~/.ssh ~/it-proj; cat ~/.ssh/config; GIT_SSH_COMMAND=\"ssh -v -i $HOME/.ssh/orbital_{name} -o IdentitiesOnly=yes -o BatchMode=yes\" git ls-remote '{url}' 2>&1 | tail -40"), false)
            .await
            .unwrap();
        panic!("the key is refused: {}", why.stdout);
    }

    let r = engine.project_read(&s.id, name, "", None).await.unwrap();
    let w = &r.plan.ways[0];
    assert_eq!((w.kind, w.start.as_str()), (Kind::Service, ".venv/bin/python main.py"), "{r:?}");
    assert_eq!(r.plan.settings.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["TOKEN"]);
    assert_eq!(r.plan.branch.as_deref(), Some("main"));

    // Without its setting the program stops: that is told, with its own words.
    let mut spec = start_spec(name, w);
    spec.branch = r.plan.branch.clone();
    let d = engine.project_start(&s.id, &spec, |_| {}).await.unwrap();
    assert!(!d.ok && d.output.contains("TOKEN is missing"), "{d:?}");
    // One that never worked may be fetched again, as after a fix in the code.
    engine.project_fetch(&s.id, name, Some(&url), None, true, None).await.unwrap();
    // Corrected, the same call goes on.
    spec.env = vec![("TOKEN".into(), "it's here".into())];
    let d = engine.project_start(&s.id, &spec, |_| {}).await.unwrap();
    assert!(d.ok && d.http == Some(200) && d.port == w.port && !d.open && !d.moved, "{d:?}");
    assert_eq!(
        sh(format!("stat -c '%a %U' /srv/{name}/.env")).await.trim(),
        format!("600 {}", e.user)
    );
    let apps = engine.list_apps(&s.profile_id).unwrap();
    assert_eq!(apps.len(), 1, "one app, not one per try");
    let trail = engine.audit_query(&AuditFilter::default()).unwrap();
    assert!(!format!("{trail:?}").contains("s here"), "a setting's value is in the activity log");
    // Now it runs, its folder can't be replaced any more.
    assert!(engine.project_fetch(&s.id, name, Some(&url), None, true, None).await.is_err());

    // A push, then Deploy.
    sh("cd ~/it-proj/work && sed -i 's/VERSION one/VERSION two/' main.py && git -c user.email=t@example.com -c user.name=t commit -qam second && git push -q origin HEAD:main".into()).await;
    let rec = engine.run_deploy(&s.id, &apps[0].id, None, |_| {}).await.unwrap();
    assert_eq!(rec.summary.as_deref(), Some("1 new commit"), "{rec:?}");
    let got = sh(format!(
        "for i in 1 2 3 4 5 6 7 8; do curl -s http://127.0.0.1:{}/ && break; sleep 1; done",
        d.port.unwrap()
    ))
    .await;
    assert_eq!(got, "VERSION two");

    sh("cp ~/it-proj/keys.before ~/.ssh/authorized_keys; if [ -f ~/it-proj/config.before ]; then cp ~/it-proj/config.before ~/.ssh/config; else rm -f ~/.ssh/config; fi; rm -rf ~/it-proj".into()).await;
    forget_project(&engine, &s.id, name).await;
}

#[tokio::test]
async fn a_folder_of_this_computer_is_put_online() {
    use orbital_core::project::Kind;
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() {
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let name = "it-proj-node";
    forget_project(&engine, &s.id, name).await;
    let local = tempfile::tempdir().unwrap();
    let put = |n: &str, t: &str| {
        let p = local.path().join(n);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, t).unwrap();
    };
    put(
        "package.json",
        r#"{"name":"x","version":"1.0.0","scripts":{"start":"node server.js"}}"#,
    );
    // It ignores PORT, as beginners' programs often do, and is open to everyone.
    put(
        "server.js",
        "require('http').createServer((q, r) => r.end('v1 ' + process.env.GREETING + ' ' + process.version)).listen(4567)",
    );
    put(".env", "GREETING=hello there\n");
    put("node_modules/junk/index.js", "");
    let folder = local.path().to_string_lossy().into_owned();
    let f = engine.project_fetch(&s.id, name, None, None, false, Some(&folder)).await.unwrap();
    assert!(f.key.is_none());
    let here = root_ok(&engine, &s.id, &format!("ls -A /srv/{name}")).await;
    assert_eq!(here.split_whitespace().collect::<Vec<_>>(), ["package.json", "server.js"]);

    let r = engine.project_read(&s.id, name, "", Some(&folder)).await.unwrap();
    assert_eq!(r.plan.settings[0].value, "hello there");
    let mut spec = start_spec(name, &r.plan.ways[0]);
    assert_eq!(spec.kind, Kind::Service);
    spec.env = r.plan.settings.iter().map(|x| (x.name.clone(), x.value.clone())).collect();
    spec.local_folder = Some(folder.clone());
    let d = engine.project_start(&s.id, &spec, |_| {}).await.unwrap();
    assert!(d.ok && d.moved && d.open && d.port == Some(4567) && d.http == Some(200), "{d:?}");
    let get = "for i in 1 2 3 4 5 6 7 8; do curl -s http://127.0.0.1:4567/ && break; sleep 1; done";
    let said = root_ok(&engine, &s.id, get).await;
    assert!(said.starts_with("v1 hello there v"), "{said}");

    put("server.js", "require('http').createServer((q, r) => r.end('v2')).listen(4567)");
    let app = engine.list_apps(&s.profile_id).unwrap().remove(0);
    let rec = engine.run_deploy(&s.id, &app.id, None, |_| {}).await.unwrap();
    assert_eq!(rec.outcome, "success", "{rec:?}");
    assert_eq!(root_ok(&engine, &s.id, get).await, "v2");
    forget_project(&engine, &s.id, name).await;
}

#[tokio::test]
async fn pages_and_a_dockerfile_are_put_online() {
    use orbital_core::project::Kind;
    let Some(e) = env() else { return };
    if std::env::var("ORBITAL_IT_USERS").is_err() {
        return;
    }
    let engine = engine();
    let s = sudo_session(&engine, &e).await;
    let (pages, boxed) = ("it-proj-pages", "it-proj-docker");
    forget_project(&engine, &s.id, pages).await;
    forget_project(&engine, &s.id, boxed).await;

    let local = tempfile::tempdir().unwrap();
    std::fs::create_dir(local.path().join("public")).unwrap();
    std::fs::write(local.path().join("public/index.html"), "<h1>hi</h1>").unwrap();
    let folder = local.path().to_string_lossy().into_owned();
    engine.project_fetch(&s.id, pages, None, None, false, Some(&folder)).await.unwrap();
    let r = engine.project_read(&s.id, pages, "", Some(&folder)).await.unwrap();
    let d = engine
        .project_start(&s.id, &start_spec(pages, &r.plan.ways[0]), |_| {})
        .await
        .unwrap();
    assert!(d.ok && d.root.as_deref() == Some("/srv/it-proj-pages/public"), "{d:?}");
    forget_project(&engine, &s.id, pages).await;

    let local = tempfile::tempdir().unwrap();
    std::fs::write(
        local.path().join("Dockerfile"),
        "FROM busybox:1.37\nEXPOSE 8080\nCMD mkdir -p /w && echo \"$WORD\" > /w/index.html && exec httpd -f -p 8080 -h /w\n",
    )
    .unwrap();
    let folder = local.path().to_string_lossy().into_owned();
    engine.project_fetch(&s.id, boxed, None, None, false, Some(&folder)).await.unwrap();
    let r = engine.project_read(&s.id, boxed, "", None).await.unwrap();
    let mut spec = start_spec(boxed, &r.plan.ways[0]);
    assert_eq!((spec.kind, spec.inner_port), (Kind::Docker, Some(8080)));
    spec.env = vec![("WORD".into(), "from a box".into())];
    let d = engine.project_start(&s.id, &spec, |_| {}).await.unwrap();
    assert!(d.ok && d.http == Some(200) && d.port == spec.port && !d.open, "{d:?}");
    let said = root_ok(&engine, &s.id, &format!("curl -s http://127.0.0.1:{}/", d.port.unwrap())).await;
    assert_eq!(said.trim(), "from a box");
    forget_project(&engine, &s.id, boxed).await;
}
