//! Signing in with an SSH certificate (`id-cert.pub` beside the key) against a real SSH server
//! (russh's) on this computer that trusts a CA and knows no keys.

use orbital_core::connecting::CertProblem;
use orbital_core::db::Database;
use orbital_core::engine::Engine;
use orbital_core::profiles::{AuthMethod, ProfileInput, SudoMode};
use orbital_core::secrets::MemoryStore;
use orbital_core::ssh::ConnectOptions;
use orbital_core::sshkeys;
use orbital_core::Error;
use russh::keys::ssh_key::certificate::{Builder, CertType};
use russh::keys::{Certificate, PrivateKey, PublicKey};
use russh::server::{Auth, Handler, Server as _};
use std::path::Path;
use std::sync::Arc;

#[derive(Clone)]
struct TrustsCa(PublicKey);

impl russh::server::Server for TrustsCa {
    type Handler = Self;
    fn new_client(&mut self, _: Option<std::net::SocketAddr>) -> Self {
        self.clone()
    }
}

impl Handler for TrustsCa {
    type Error = russh::Error;

    async fn auth_openssh_certificate(&mut self, user: &str, cert: &Certificate) -> Result<Auth, Self::Error> {
        let ours = cert.signature_key() == self.0.key_data() && cert.valid_principals().iter().any(|p| p == user);
        Ok(if ours { Auth::Accept } else { Auth::reject() })
    }
}

fn key(dir: &Path, name: &str) -> PrivateKey {
    sshkeys::generate(dir, name, name, None).unwrap();
    russh::keys::load_secret_key(dir.join(name), None).unwrap()
}

async fn server(dir: &Path, ca: &PrivateKey) -> u16 {
    let config = Arc::new(russh::server::Config {
        keys: vec![key(dir, "host")],
        auth_rejection_time: std::time::Duration::from_millis(10),
        auth_rejection_time_initial: Some(std::time::Duration::ZERO),
        ..Default::default()
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut server = TrustsCa(ca.public_key().clone());
    tokio::spawn(async move {
        let _ = server.run_on_socket(config, &listener).await;
    });
    port
}

fn sign(ca: &PrivateKey, user: &PrivateKey, principal: &str, from: i64, to: i64, file: &Path) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let mut b = Builder::new(vec![7; 16], user.public_key(), (now + from) as u64, (now + to) as u64).unwrap();
    b.cert_type(CertType::User).unwrap();
    b.key_id("test").unwrap();
    b.valid_principal(principal).unwrap();
    std::fs::write(file, b.sign(ca).unwrap().to_openssh().unwrap()).unwrap();
}

fn profile(port: u16, auth: AuthMethod, key_path: Option<String>) -> ProfileInput {
    ProfileInput {
        name: "cert".into(),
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

#[tokio::test]
async fn a_certificate_beside_the_key_signs_in_and_a_bad_one_is_named() {
    std::env::set_var("HOME", std::env::temp_dir());
    let engine = Engine::new(Arc::new(Database::in_memory().unwrap()), Arc::new(MemoryStore::default()));
    let dir = tempfile::tempdir().unwrap();
    let (ca, user, other) = (key(dir.path(), "ca"), key(dir.path(), "id"), key(dir.path(), "other"));
    let cert = dir.path().join("id-cert.pub");
    let port = server(dir.path(), &ca).await;
    let path = dir.path().join("id").to_string_lossy().into_owned();
    let p = engine.create_profile(profile(port, AuthMethod::Key, Some(path))).unwrap();

    let Err(Error::UnknownHostKey { fingerprint, .. }) = engine.connect(&p.id, ConnectOptions::default()).await else {
        panic!("expected the host key question");
    };
    let connect = || {
        engine.connect(
            &p.id,
            ConnectOptions {
                accept_fingerprint: Some(fingerprint.clone()),
                ..Default::default()
            },
        )
    };
    let hour = 3600;
    // No certificate, then one that can't be used, each with its reason.
    let refused = |r: Result<_, Error>| match r {
        Err(Error::AuthFailed { detail, .. }) => detail.certificate,
        Err(e) => panic!("expected a refused sign-in, got {e}"),
        Ok::<orbital_core::engine::SessionInfo, _>(_) => panic!("signed in"),
    };
    assert_eq!(refused(connect().await), None);
    sign(&ca, &user, "ann", -2 * hour, -hour, &cert);
    assert_eq!(refused(connect().await), Some(CertProblem::Expired));
    sign(&ca, &user, "ann", hour, 2 * hour, &cert);
    assert_eq!(refused(connect().await), Some(CertProblem::NotYet));
    sign(&ca, &other, "ann", -hour, hour, &cert);
    assert_eq!(refused(connect().await), Some(CertProblem::OtherKey));
    std::fs::write(&cert, "ssh-ed25519-cert-v01@openssh.com nonsense").unwrap();
    assert_eq!(refused(connect().await), Some(CertProblem::Unreadable));
    sign(&other, &user, "ann", -hour, hour, &cert);
    assert_eq!(refused(connect().await), Some(CertProblem::Refused));

    sign(&ca, &user, "ann", -hour, hour, &cert);
    let s = connect().await.unwrap();
    engine.disconnect(&s.id).await.unwrap();
}
