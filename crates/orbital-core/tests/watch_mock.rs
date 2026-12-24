//! Server alerts end to end: the real watcher (`watch.py`, run with python3
//! here) talks to a local stand-in for Telegram that answers the way the real
//! one does when the bot is blocked, the token revoked, the group upgraded,
//! the rate limit hit or the service down. No network needed.
#![cfg(unix)]

use orbital_core::watch::{parse_status, parse_test, WATCH_PY};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const TOKEN: &str = "123456789:AAH0abcdefghijklmnopqrstuvwxyz012345";

/// How the fake Telegram answers sendMessage right now.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Ok,
    Blocked,
    Revoked,
    Rate,
    Upgraded,
    Broken,
}

struct Fake {
    mode: Mode,
    /// chat_id and text of every sendMessage asked for.
    asked: Vec<(Value, String)>,
}

async fn telegram(fake: Arc<Mutex<Fake>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else { return };
            let fake = fake.clone();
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
                let body: Value = serde_json::from_slice(&buf[head_end + 4..]).unwrap_or(Value::Null);
                let path = head
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or_default()
                    .to_string();
                let (code, reply) = {
                    let mut f = fake.lock().unwrap();
                    if path != format!("/bot{TOKEN}/sendMessage") || f.mode == Mode::Revoked {
                        (401, json!({ "ok": false, "error_code": 401, "description": "Unauthorized" }))
                    } else {
                        f.asked
                            .push((body["chat_id"].clone(), body["text"].as_str().unwrap_or_default().to_string()));
                        match f.mode {
                            Mode::Ok => (200, json!({ "ok": true, "result": { "message_id": 7 } })),
                            Mode::Blocked => (
                                403,
                                json!({ "ok": false, "error_code": 403, "description": "Forbidden: bot was blocked by the user" }),
                            ),
                            Mode::Rate => (
                                429,
                                json!({ "ok": false, "error_code": 429, "description": "Too Many Requests: retry after 600", "parameters": { "retry_after": 600 } }),
                            ),
                            Mode::Upgraded if body["chat_id"] == json!("-42") => (
                                400,
                                json!({ "ok": false, "error_code": 400, "description": "Bad Request: group chat was upgraded to a supergroup chat", "parameters": { "migrate_to_chat_id": -1009988 } }),
                            ),
                            Mode::Upgraded => (200, json!({ "ok": true, "result": { "message_id": 8 } })),
                            Mode::Broken => (502, json!({ "ok": false, "error_code": 502, "description": "Bad Gateway" })),
                            Mode::Revoked => unreachable!(),
                        }
                    }
                };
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

struct Watch {
    dir: PathBuf,
}

impl Watch {
    fn new(name: &str, api: &str, chat: &str) -> Option<Watch> {
        if std::process::Command::new("python3").arg("--version").output().is_err() {
            eprintln!("python3 isn't installed here; skipped");
            return None;
        }
        let dir = std::env::temp_dir().join(format!("orbital-watch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("watch.py"), WATCH_PY).unwrap();
        // No checks: what goes out is what the test puts in the outbox.
        let off = json!({ "disk": false, "memory": false, "load": false, "services": false, "containers": false, "restart": false, "certificates": false, "backups": false, "configs": false, "logins": false, "weberrors": false, "cron": false });
        let cfg = json!({ "token": TOKEN, "chat_id": chat, "server": "web-1", "channel": "Phone", "api_base": api, "checks": off });
        std::fs::write(dir.join("config.json"), cfg.to_string()).unwrap();
        Some(Watch { dir })
    }

    fn cmd(&self, what: &str) -> std::process::Output {
        std::process::Command::new("python3")
            .arg(self.dir.join("watch.py"))
            .arg(what)
            .env("ORBITAL_WATCH_DIR", &self.dir)
            .output()
            .unwrap()
    }

    /// Puts messages in the outbox, as a run that found problems would, and
    /// lets the next run try at once.
    fn queue(&self, texts: &[&str]) {
        let path = self.dir.join("state.json");
        let mut s: Value = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(json!({}));
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs_f64();
        let mut outbox = s["outbox"].as_array().cloned().unwrap_or_default();
        outbox.extend(texts.iter().map(|t| json!({ "text": t, "at": now })));
        s["outbox"] = Value::Array(outbox);
        if s["delivery"]["next_try"].is_number() {
            s["delivery"]["next_try"] = json!(0);
        }
        s["saved_at"] = json!(now + 1000.0);
        std::fs::write(&path, s.to_string()).unwrap();
    }

    fn status(&self) -> orbital_core::watch::WatchStatus {
        let o = self.cmd("status");
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let out = format!("@@installed\n@@json {}", String::from_utf8_lossy(&o.stdout));
        parse_status(&out)
    }

    fn run(&self) {
        let o = self.cmd("run");
        assert!(
            o.status.success(),
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
    }

    fn file(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.join(name)).unwrap_or_default()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn asked(fake: &Arc<Mutex<Fake>>) -> usize {
    fake.lock().unwrap().asked.len()
}

fn set(fake: &Arc<Mutex<Fake>>, mode: Mode) {
    fake.lock().unwrap().mode = mode;
}

fn no_token(dir: &Path) {
    for f in ["watch.log", "state.json"] {
        let text = std::fs::read_to_string(dir.join(f)).unwrap_or_default();
        assert!(!text.contains("AAH0abcdef"), "{f} holds the token");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_blocked_bot_stops_sending_until_a_test_gets_through() {
    let fake = Arc::new(Mutex::new(Fake {
        mode: Mode::Ok,
        asked: vec![],
    }));
    let api = telegram(fake.clone()).await;
    let Some(w) = Watch::new("blocked", &api, "100200300") else {
        return;
    };

    // Sent, in order.
    w.queue(&["🔴 web-1 needs attention\n• Disk / is 97% full", "✅ web-1: fixed"]);
    let fk = fake.clone();
    let w = tokio::task::spawn_blocking(move || {
        w.run();
        let f = fk.lock().unwrap();
        assert_eq!(f.asked.len(), 2);
        assert_eq!(f.asked[0].0, json!("100200300"));
        assert!(f.asked[0].1.contains("Disk / is 97% full"));
        drop(f);
        let st = w.status();
        assert_eq!(st.delivery.state, "ok");
        assert_eq!(st.outbox, 0);
        assert!(st.last_sent.is_some());
        w
    })
    .await
    .unwrap();

    // The owner blocks the bot: one try, then nothing more is sent.
    set(&fake, Mode::Blocked);
    let fk = fake.clone();
    let w = tokio::task::spawn_blocking(move || {
        w.queue(&["a", "b"]);
        w.run();
        assert_eq!(asked(&fk), 3);
        let st = w.status();
        assert_eq!(st.delivery.state, "stopped");
        assert_eq!(st.delivery.reason.as_deref(), Some("blocked"));
        assert_eq!(st.outbox, 0);
        for _ in 0..3 {
            w.queue(&["c"]);
            w.run();
        }
        assert_eq!(asked(&fk), 3, "a blocked bot was tried again");
        // A test while it's still blocked says so, and it stays stopped.
        let o = w.cmd("test");
        let e = parse_test(&String::from_utf8_lossy(&o.stdout), &String::from_utf8_lossy(&o.stderr)).unwrap_err();
        assert!(e.to_string().contains("Unblock"), "{e}");
        assert_eq!(w.status().delivery.state, "stopped");
        w
    })
    .await
    .unwrap();

    // Unblocked: the test arrives and sending starts again; what waited isn't sent twice.
    set(&fake, Mode::Ok);
    let fk = fake.clone();
    tokio::task::spawn_blocking(move || {
        let o = w.cmd("test");
        assert!(
            parse_test(&String::from_utf8_lossy(&o.stdout), &String::from_utf8_lossy(&o.stderr)).unwrap(),
            "should say it resumed"
        );
        let n = asked(&fk);
        assert!(fk.lock().unwrap().asked[n - 1].1.contains("Test from Orbital"));
        let st = w.status();
        assert_eq!(st.delivery.state, "ok");
        assert_eq!(st.outbox, 0);
        w.run();
        assert_eq!(asked(&fk), n);
        w.queue(&["new problem"]);
        w.run();
        assert_eq!(asked(&fk), n + 1);
        let log = w.file("watch.log");
        assert!(log.contains("\"stopped\"") && log.contains("\"resumed\""), "{log}");
        no_token(&w.dir);
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn revoked_tokens_rate_limits_outages_and_upgraded_groups() {
    let fake = Arc::new(Mutex::new(Fake {
        mode: Mode::Revoked,
        asked: vec![],
    }));
    let api = telegram(fake.clone()).await;

    // A revoked token stops sending at once.
    let Some(w) = Watch::new("revoked", &api, "100200300") else {
        return;
    };
    let w = tokio::task::spawn_blocking(move || {
        w.queue(&["x"]);
        w.run();
        let st = w.status();
        assert_eq!(st.delivery.state, "stopped");
        assert_eq!(st.delivery.reason.as_deref(), Some("token"));
        assert!(st.delivery.words.unwrap().contains("BotFather"));
        no_token(&w.dir);
        w
    })
    .await
    .unwrap();
    drop(w);

    // Too many requests: it waits as long as Telegram says and keeps the message.
    set(&fake, Mode::Rate);
    let Some(w) = Watch::new("rate", &api, "100200300") else { return };
    let fk = fake.clone();
    tokio::task::spawn_blocking(move || {
        w.queue(&["r"]);
        w.run();
        let st = w.status();
        assert_eq!(st.delivery.state, "retrying");
        assert_eq!(st.delivery.reason.as_deref(), Some("rate"));
        assert!(st.delivery.next_try.unwrap() - st.now.unwrap() > 500.0);
        assert_eq!(st.outbox, 1);
        let n = asked(&fk);
        w.run();
        assert_eq!(asked(&fk), n, "tried again before Telegram's wait was over");
    })
    .await
    .unwrap();

    // Telegram down (502): kept for the next minute's run, then sent.
    set(&fake, Mode::Broken);
    let Some(w) = Watch::new("broken", &api, "100200300") else { return };
    let fk = fake.clone();
    let w = tokio::task::spawn_blocking(move || {
        w.queue(&["later"]);
        w.run();
        let st = w.status();
        assert_eq!(st.delivery.state, "retrying");
        assert_eq!(st.delivery.reason.as_deref(), Some("server"));
        assert_eq!(st.outbox, 1);
        let _ = fk;
        w
    })
    .await
    .unwrap();
    set(&fake, Mode::Ok);
    tokio::task::spawn_blocking(move || {
        w.queue(&[]); // the next minute: retry allowed
        w.run();
        let st = w.status();
        assert_eq!(st.delivery.state, "ok");
        assert_eq!(st.outbox, 0);
    })
    .await
    .unwrap();

    // A group upgraded to a supergroup: the new id is saved and used from then on.
    set(&fake, Mode::Upgraded);
    let Some(w) = Watch::new("upgraded", &api, "-42") else { return };
    let fk = fake.clone();
    tokio::task::spawn_blocking(move || {
        w.queue(&["m"]);
        w.run();
        let cfg: Value = serde_json::from_str(&w.file("config.json")).unwrap();
        assert_eq!(cfg["chat_id"], json!("-1009988"));
        let f = fk.lock().unwrap();
        let last = &f.asked[f.asked.len() - 1];
        assert_eq!(last.0, json!("-1009988"));
        drop(f);
        assert_eq!(w.status().outbox, 0);
        let mode = std::fs::metadata(w.dir.join("config.json")).unwrap();
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(mode.permissions().mode() & 0o777, 0o600);
    })
    .await
    .unwrap();

    // Nothing listening: a network failure, kept and retried later.
    let Some(w) = Watch::new("offline", "http://127.0.0.1:9", "100200300") else {
        return;
    };
    tokio::task::spawn_blocking(move || {
        w.queue(&["offline"]);
        w.run();
        let st = w.status();
        assert_eq!(st.delivery.state, "retrying");
        assert_eq!(st.delivery.reason.as_deref(), Some("network"));
        assert_eq!(st.outbox, 1);
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_damaged_config_is_reported_not_crashed_on() {
    let fake = Arc::new(Mutex::new(Fake {
        mode: Mode::Ok,
        asked: vec![],
    }));
    let api = telegram(fake.clone()).await;
    let Some(w) = Watch::new("damaged", &api, "1") else { return };
    tokio::task::spawn_blocking(move || {
        std::fs::write(w.dir.join("config.json"), "{not json").unwrap();
        let o = w.cmd("run");
        assert_eq!(o.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&o.stderr).contains("set the alerts up again"));
        let st = w.status();
        assert!(st.config_error.unwrap().contains("can't be read"));
        std::fs::write(w.dir.join("state.json"), "{half").unwrap();
        assert_eq!(w.status().delivery.state, "ok");
        assert!(w.dir.join("state.json.bad").exists());
    })
    .await
    .unwrap();
}
