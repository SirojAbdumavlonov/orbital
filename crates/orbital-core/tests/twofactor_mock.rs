//! Signing in to a server that asks for a one-time code, against a real SSH server (russh's) on
//! this computer: a password then a code, and a key then a code.

use orbital_core::db::Database;
use orbital_core::engine::Engine;
use orbital_core::profiles::{AuthMethod, ProfileInput, SudoMode};
use orbital_core::secrets::MemoryStore;
use orbital_core::ssh::ConnectOptions;
use orbital_core::sshkeys;
use orbital_core::Error;
use russh::server::{Auth, Handler, Response, Server as _};
use russh::{MethodKind, MethodSet};
use std::borrow::Cow;
use std::sync::Arc;

#[derive(Clone)]
struct Code;

impl russh::server::Server for Code {
    type Handler = Self;
    fn new_client(&mut self, _: Option<std::net::SocketAddr>) -> Self {
        self.clone()
    }
}

fn then_questions() -> Auth {
    Auth::Reject {
        proceed_with_methods: Some(MethodSet::from(&[MethodKind::KeyboardInteractive][..])),
        partial_success: true,
    }
}

impl Handler for Code {
    type Error = russh::Error;

    async fn auth_password(&mut self, _user: &str, password: &str) -> Result<Auth, Self::Error> {
        Ok(if password == "right" { then_questions() } else { Auth::reject() })
    }

    async fn auth_publickey(&mut self, _user: &str, _key: russh::server::VerifiedPublicKey<'_>) -> Result<Auth, Self::Error> {
        Ok(then_questions())
    }

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        _user: &str,
        _submethods: &str,
        response: Option<Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        let Some(mut response) = response else {
            return Ok(Auth::Partial {
                name: Cow::Borrowed(""),
                instructions: Cow::Borrowed(""),
                prompts: Cow::Owned(vec![(Cow::Borrowed("Verification code: "), true)]),
            });
        };
        let code = response.next().map(|b| String::from_utf8_lossy(&b).into_owned());
        Ok(if code.as_deref() == Some("totp-right") {
            Auth::Accept
        } else {
            Auth::reject()
        })
    }
}

async fn server() -> u16 {
    let dir = tempfile::tempdir().unwrap();
    sshkeys::generate(dir.path(), "host", "host", None).unwrap();
    let key = russh::keys::load_secret_key(dir.path().join("host"), None).unwrap();
    let config = Arc::new(russh::server::Config {
        keys: vec![key],
        auth_rejection_time: std::time::Duration::from_millis(10),
        auth_rejection_time_initial: Some(std::time::Duration::ZERO),
        ..Default::default()
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut server = Code;
        let _ = server.run_on_socket(config, &listener).await;
    });
    port
}

fn profile(port: u16, auth: AuthMethod, key_path: Option<String>) -> ProfileInput {
    ProfileInput {
        name: "2fa".into(),
        host: "127.0.0.1".into(),
        port: Some(port),
        username: "ann".into(),
        auth_method: auth,
        key_path,
        sudo_mode: Some(SudoMode::Auto),
        group_name: None,
        color: None,
        initial_path: None,
        jump_profile_id: None,
        protocol: Default::default(),
        region: None,
        path_style: false,
    }
}

/// Trusts the host key, then walks the sign-in: asked, refused, let in.
async fn asked_then_refused_then_in(engine: &Engine, pid: &str, secret: Option<String>) {
    let opts = |fp: &str, code: Option<&str>| ConnectOptions {
        secret: secret.clone(),
        accept_fingerprint: Some(fp.into()),
        codes: code.map(|c| (pid.to_string(), c.to_string())).into_iter().collect(),
        ..Default::default()
    };
    let first = engine
        .connect(
            pid,
            ConnectOptions {
                secret: secret.clone(),
                ..Default::default()
            },
        )
        .await;
    let Err(Error::UnknownHostKey { fingerprint: fp, .. }) = first else {
        panic!("expected the host key question");
    };
    match engine.connect(pid, opts(&fp, None)).await {
        Err(Error::CodeRequired { question, rejected, .. }) => {
            assert_eq!(question, "Verification code:");
            assert!(!rejected);
        }
        other => panic!("expected a code to be asked, got {:?}", other.map(|s| s.label)),
    }
    match engine.connect(pid, opts(&fp, Some("totp-wrong"))).await {
        Err(Error::CodeRequired { rejected, .. }) => assert!(rejected),
        other => panic!("expected the wrong code to be refused, got {:?}", other.map(|s| s.label)),
    }
    let session = engine.connect(pid, opts(&fp, Some("totp-right"))).await.unwrap();
    let audit = format!("{:?}", engine.audit_query(&Default::default()).unwrap());
    assert!(
        !audit.contains("totp-right") && !audit.contains("totp-wrong"),
        "a code reached the audit log"
    );
    engine.disconnect(&session.id).await.unwrap();
}

#[tokio::test]
async fn a_server_that_wants_a_code_after_the_password_or_the_key_is_signed_into() {
    std::env::set_var("HOME", std::env::temp_dir());
    let engine = Engine::new(Arc::new(Database::in_memory().unwrap()), Arc::new(MemoryStore::default()));

    let port = server().await;
    let p = engine.create_profile(profile(port, AuthMethod::Password, None)).unwrap();
    asked_then_refused_then_in(&engine, &p.id, Some("right".into())).await;

    let dir = tempfile::tempdir().unwrap();
    let key = dir.path().join("id");
    sshkeys::generate(dir.path(), "id", "client", None).unwrap();
    let port = server().await;
    let p = engine
        .create_profile(profile(port, AuthMethod::Key, Some(key.to_string_lossy().into_owned())))
        .unwrap();
    asked_then_refused_then_in(&engine, &p.id, None).await;
}
