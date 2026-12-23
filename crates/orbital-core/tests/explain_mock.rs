//! "Explain this" against a local stand-in for both AI providers: what is
//! sent and how, what comes back, and what the activity log keeps.

use orbital_core::agent::Provider;
use orbital_core::audit::{AuditFilter, Outcome};
use orbital_core::db::Database;
use orbital_core::engine::Engine;
use orbital_core::explain::{Bases, Subject, SubjectKind};
use orbital_core::secrets::MemoryStore;
use orbital_core::Error;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const CLAUDE_KEY: &str = "sk-ant-api03-abcdefghijklmnopqrstuvwxyz";
const OPENAI_KEY: &str = "sk-proj-abcdefghijklmnopqrstuvwxyz";

type Seen = Arc<Mutex<Vec<String>>>;

/// Answers each request with `reply(request)` = (status line and extra headers, body).
async fn serve(reply: impl Fn(&str) -> (String, String) + Send + Sync + 'static) -> (String, Seen) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let seen: Seen = Default::default();
    let log = seen.clone();
    let reply = Arc::new(reply);
    tokio::spawn(async move {
        while let Ok((mut s, _)) = l.accept().await {
            let (log, reply) = (log.clone(), reply.clone());
            tokio::spawn(async move {
                let mut data = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    data.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&data).to_string();
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let len = head
                            .lines()
                            .find_map(|l| {
                                l.to_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap())
                            })
                            .unwrap_or(0);
                        if body.len() >= len || n == 0 {
                            break;
                        }
                    } else if n == 0 {
                        break;
                    }
                }
                let req = String::from_utf8_lossy(&data).to_string();
                let (head, body) = reply(&req);
                log.lock().unwrap().push(req);
                let out = format!(
                    "HTTP/1.1 {head}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = s.write_all(out.as_bytes()).await;
            });
        }
    });
    (base, seen)
}

fn engine(base: &str) -> Engine {
    let e = Engine::new(Arc::new(Database::in_memory().unwrap()), Arc::new(MemoryStore::default()));
    e.set_ai_bases(Bases {
        claude: base.into(),
        openai: base.into(),
    });
    e
}

const CLAUDE_MODELS: &str = r#"{"data":[{"id":"claude-opus-5-5","display_name":"Claude Opus 5.5","created_at":"2026-10-01T00:00:00Z"},{"id":"claude-haiku-5-5","display_name":"Claude Haiku 5.5","created_at":"2026-09-01T00:00:00Z"}]}"#;

fn ok(body: &str) -> (String, String) {
    ("200 OK\r\ncontent-type: application/json".into(), body.into())
}

#[tokio::test]
async fn claude_gets_the_reviewed_text_and_the_log_keeps_none_of_it() {
    let (base, seen) = serve(|req| {
        if req.starts_with("GET /v1/models") {
            ok(CLAUDE_MODELS)
        } else {
            ok(r#"{"model":"claude-opus-5-5","stop_reason":"end_turn","content":[{"type":"thinking","thinking":""},{"type":"text","text":"The port is taken."}]}"#)
        }
    })
    .await;
    let e = engine(&base);
    assert!(e.ai_settings().unwrap().is_none());
    assert!(matches!(e.explain("hello").await, Err(Error::InvalidInput(_))), "needs a key");
    assert!(seen.lock().unwrap().is_empty());

    // A key for the other provider isn't sent to this one.
    assert!(e.save_ai_key(Provider::Claude, OPENAI_KEY, None).await.is_err());
    assert!(e.save_ai_key(Provider::Openai, CLAUDE_KEY, None).await.is_err());
    assert!(seen.lock().unwrap().is_empty());
    let s = e.save_ai_key(Provider::Claude, CLAUDE_KEY, None).await.unwrap();
    assert_eq!(s.model, "claude-opus-5-5");
    assert!(e.save_ai_key(Provider::Claude, CLAUDE_KEY, Some("claude-nope")).await.is_err());
    assert_eq!(e.ai_settings().unwrap().unwrap(), s, "a refused change keeps what was set");

    let p = e
        .explain_preview(&Subject {
            kind: SubjectKind::Service,
            name: "shop.service".into(),
            facts: vec![("State".into(), "failed".into())],
            log: "DB_PASSWORD=hunter2\nbind() failed from 203.0.113.7".into(),
        })
        .unwrap();
    assert_eq!(p.hidden, 2);
    let before = seen.lock().unwrap().len();
    let a = e.explain(&format!("{}token=added-later", p.text)).await.unwrap();
    assert_eq!((a.answer.as_str(), a.cut_short), ("The port is taken.", false));
    assert!(a.sent.ends_with("token=[hidden]"), "edits are cleaned too: {}", a.sent);

    let reqs = seen.lock().unwrap().clone();
    assert_eq!(reqs.len(), before + 1, "previewing sends nothing, asking sends once");
    let (head, body) = reqs.last().unwrap().split_once("\r\n\r\n").unwrap();
    let head = head.to_lowercase();
    assert!(head.starts_with("post /v1/messages "));
    for h in [
        format!("x-api-key: {CLAUDE_KEY}"),
        "anthropic-version: 2026-10-21".into(),
        "anthropic-beta: server-side-fallback-2026-07-01".into(),
        "content-type: application/json".into(),
    ] {
        assert!(head.contains(&h), "{h} in {head}");
    }
    let sent: serde_json::Value = serde_json::from_str(body).unwrap();
    assert_eq!(sent["messages"][0]["content"], a.sent, "what's reported is what was sent");
    for private in ["hunter2", "203.0.113.7", "added-later", "sk-ant"] {
        assert!(!body.contains(private), "{private}");
    }

    let dump = e.audit_export("json").unwrap();
    assert!(dump.contains("ai.explain") && dump.contains("ai.setup"));
    for private in ["hunter2", "shop.service", "port is taken", "sk-ant", "bind()"] {
        assert!(!dump.contains(private), "{private} in the activity log");
    }
    e.remove_ai_key().unwrap();
    assert!(e.ai_settings().unwrap().is_none());
    assert!(matches!(e.explain("hello").await, Err(Error::InvalidInput(_))));
}

#[tokio::test]
async fn openai_refusals_and_errors_are_explained() {
    let (base, seen) = serve(|req| {
        if req.starts_with("GET /v1/models") {
            return ok(r#"{"data":[{"id":"gpt-5","created":300},{"id":"whisper-1","created":400}]}"#);
        }
        if req.contains("please refuse") {
            return ok(r#"{"choices":[{"finish_reason":"stop","message":{"content":null,"refusal":"No"}}]}"#);
        }
        if req.contains("no credit") {
            return (
                "429 Too Many Requests".into(),
                r#"{"error":{"message":"You exceeded your current quota"}}"#.into(),
            );
        }
        ok(r#"{"model":"gpt-5","choices":[{"finish_reason":"length","message":{"content":"It ran out of"}}]}"#)
    })
    .await;
    let e = engine(&base);
    e.save_ai_key(Provider::Openai, OPENAI_KEY, None).await.unwrap();
    let a = e.explain("why").await.unwrap();
    assert!(a.cut_short && a.model == "gpt-5");
    let last = seen.lock().unwrap().last().unwrap().to_lowercase();
    assert!(last.starts_with("post /v1/chat/completions ") && last.contains(&format!("authorization: bearer {OPENAI_KEY}")));
    assert!(!last.contains("anthropic"));
    assert!(e.explain("please refuse").await.unwrap_err().to_string().contains("declined"));
    let quota = e.explain("no credit").await.unwrap_err().to_string();
    assert!(quota.contains("credit") && quota.contains("quota"), "{quota}");
    let failed = e.audit_query(&AuditFilter::default()).unwrap();
    assert_eq!(
        failed
            .iter()
            .filter(|x| x.action == "ai.explain" && x.outcome == Outcome::Failure)
            .count(),
        2
    );
}

#[tokio::test]
async fn the_key_never_follows_a_redirect() {
    let (other, elsewhere) = serve(|_| ok("{}")).await;
    let to = other.clone();
    let (base, _) = serve(move |_| (format!("307 Temporary Redirect\r\nlocation: {to}/v1/models"), String::new())).await;
    let e = engine(&base);
    for (p, k) in [(Provider::Claude, CLAUDE_KEY), (Provider::Openai, OPENAI_KEY)] {
        assert!(e.save_ai_key(p, k, None).await.unwrap_err().to_string().contains("redirect"));
    }
    assert!(elsewhere.lock().unwrap().is_empty(), "nothing reached the other address");
    assert!(e.ai_settings().unwrap().is_none(), "a key that couldn't be checked isn't saved");
}

/// A model on this computer: no key, no key's gate, and Ollama's own API with room for the logs.
#[tokio::test]
async fn a_local_model_answers_without_a_key() {
    const MODELS: &str = r#"{"object":"list","data":[{"id":"nomic-embed-text:latest","created":3},{"id":"qwen3:8b","created":2},{"id":"llama3.2:3b","created":1}]}"#;
    for ollama in [true, false] {
        let (base, seen) = serve(move |req| match req.split(' ').nth(1).unwrap_or_default() {
            "/v1/models" => ok(MODELS),
            "/api/version" if ollama => ok(r#"{"version":"0.12.0"}"#),
            "/api/chat" => {
                ok(r#"{"model":"qwen3:8b","message":{"role":"assistant","content":"The port is taken."},"done_reason":"stop","done":true}"#)
            }
            "/v1/chat/completions" => {
                ok(r#"{"model":"qwen3:8b","choices":[{"message":{"content":"The port is taken."},"finish_reason":"stop"}]}"#)
            }
            _ => ("404 Not Found".into(), "{}".into()),
        })
        .await;
        let e = engine("http://127.0.0.1:1");
        e.save_ai_key(Provider::Openai, OPENAI_KEY, None).await.unwrap_err();
        assert_eq!(e.local_ai_models(&base).await.unwrap().len(), 2, "embedding models can't answer");
        assert!(e.save_local_ai(&base, Some("nope")).await.is_err());
        assert!(e.ai_settings().unwrap().is_none());
        let s = e.save_local_ai(&format!("{base}/v1"), None).await.unwrap();
        assert_eq!((s.model.as_str(), s.address.as_deref()), ("qwen3:8b", Some(base.as_str())));
        assert_eq!(e.ai_settings().unwrap().unwrap(), s);
        assert_eq!(e.set_ai_model("llama3.2:3b").unwrap().address, s.address);
        let a = e.explain("nginx: bind() failed, password=hunter2").await.unwrap();
        assert_eq!(a.answer, "The port is taken.");
        let sent = seen.lock().unwrap().last().unwrap().clone();
        assert!(sent.contains("llama3.2:3b") && !sent.contains("hunter2"));
        assert!(!sent.to_lowercase().contains("authorization:"));
        assert_eq!(sent.starts_with("POST /api/chat"), ollama);
        assert_eq!(sent.contains("num_ctx"), ollama);
        e.remove_ai_key().unwrap();
        assert!(e.ai_settings().unwrap().is_none());
    }
    let e = engine("http://127.0.0.1:1");
    let err = e.save_local_ai("127.0.0.1:1", None).await.unwrap_err().to_string();
    assert!(err.contains("nothing answers at http://127.0.0.1:1"), "{err}");
}
