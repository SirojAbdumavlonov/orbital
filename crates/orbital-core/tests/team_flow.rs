//! Two Orbitals and a real team server on a local port: create, invite, approve, share,
//! review, remove. No network beyond localhost.

use orbital_core::audit::AuditFilter;
use orbital_core::db::Database;
use orbital_core::engine::{Engine, ItemStatus};
use orbital_core::profiles::{AuthMethod, ProfileInput};
use orbital_core::secrets::{MemoryStore, SecretStore};
use orbital_core::snippets::SnippetInput;
use orbital_team::server::{serve, App};
use orbital_team::store::Store;
use std::sync::Arc;

const SETUP: &str = "setup-token-for-the-tests";

fn engine() -> (Engine, Arc<MemoryStore>) {
    let secrets = Arc::new(MemoryStore::default());
    (Engine::new(Arc::new(Database::in_memory().unwrap()), secrets.clone()), secrets)
}

fn profile(host: &str) -> ProfileInput {
    ProfileInput {
        name: "web-01".into(),
        host: host.into(),
        port: Some(22),
        username: "deploy".into(),
        auth_method: AuthMethod::Key,
        key_path: Some("/home/olga/.ssh/very-private-key".into()),
        sudo_mode: None,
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
async fn two_people_share_a_server_and_a_snippet() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("team.db")).unwrap();
    store.set_bootstrap(SETUP).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(serve(listener, App::new(store)));

    let (olga, _) = engine();
    let (dana, dana_secrets) = engine();

    let team = olga.team_create(&url, SETUP, "Platform", "Olga").await.unwrap();
    let id = team.id.clone();
    let link = olga.team_invite(&id, "member", "Dana").await.unwrap();

    // Dana joins and waits. She sees her own code and nothing else.
    assert_eq!(dana.team_join(&link, "Dana").await.unwrap().id, id);
    let waiting = dana.team_sync(&id).await.unwrap();
    assert!(waiting.pending && waiting.members.is_empty() && waiting.items.is_empty());

    // Olga approves only with the code that is really Dana's.
    let seen = olga.team_sync(&id).await.unwrap();
    let pending = seen.members.iter().find(|m| m.pending).unwrap().clone();
    assert_eq!(pending.fingerprint, waiting.my_fingerprint);
    assert!(!pending.verified);
    assert!(olga.team_approve(&id, &pending.id, "0000-0000-0000-0000").await.is_err());
    olga.team_approve(&id, &pending.id, &pending.fingerprint).await.unwrap();

    let joined = dana.team_sync(&id).await.unwrap();
    assert!(!joined.pending && joined.warnings.is_empty(), "{:?}", joined.warnings);
    assert_eq!(joined.name, "Platform");

    // Olga shares a server and a snippet. Dana sees them as new; nothing is on her computer yet.
    let server = olga.create_profile(profile("203.0.113.10")).unwrap();
    let snippet = olga
        .save_snippet(
            None,
            &SnippetInput {
                name: "Disk".into(),
                command: "df -h".into(),
                description: None,
                sudo: false,
            },
        )
        .unwrap();
    olga.team_share(&id, "server", &server.id).await.unwrap();
    olga.team_share(&id, "snippet", &snippet.id).await.unwrap();

    let view = dana.team_sync(&id).await.unwrap();
    assert_eq!(view.items.len(), 2);
    assert!(view.items.iter().all(|i| i.status == ItemStatus::New));
    assert!(dana.list_profiles().unwrap().is_empty());
    let s = view.items.iter().find(|i| i.kind == "server").unwrap();
    assert_eq!(s.detail, "deploy@203.0.113.10:22");
    assert_eq!(s.by.as_deref(), Some("Olga"));

    for i in &view.items {
        dana.team_accept(&id, &i.id, i.rev).unwrap();
    }
    let mine = dana.list_profiles().unwrap();
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].host, "203.0.113.10");
    assert_eq!(mine[0].auth_method, AuthMethod::Agent);
    assert_eq!(mine[0].key_path, None, "Olga's key path never travelled");
    assert!(dana
        .team_sync(&id)
        .await
        .unwrap()
        .items
        .iter()
        .all(|i| i.status == ItemStatus::Same));

    // Olga moves the server. Dana's copy does not change until she says so, and when it
    // does, the password she saved for the old address is gone.
    let password = format!("profile:{}:password", mine[0].id);
    dana_secrets.set(&password, "hunter2").unwrap();
    olga.update_profile(&server.id, profile("198.51.100.7")).unwrap();
    let edited = olga.team_sync(&id).await.unwrap();
    assert_eq!(edited.items.iter().find(|i| i.kind == "server").unwrap().status, ItemStatus::Edited);
    olga.team_share(&id, "server", &server.id).await.unwrap();

    let view = dana.team_sync(&id).await.unwrap();
    let changed = view.items.iter().find(|i| i.kind == "server").unwrap().clone();
    assert_eq!(changed.status, ItemStatus::Changed);
    assert_eq!(changed.local_detail.as_deref(), Some("deploy@203.0.113.10:22"));
    assert_eq!(dana.list_profiles().unwrap()[0].host, "203.0.113.10");
    assert!(
        dana.team_accept(&id, &changed.id, changed.rev - 1).is_err(),
        "not the revision she saw"
    );
    dana.team_accept(&id, &changed.id, changed.rev).unwrap();
    assert_eq!(dana.list_profiles().unwrap()[0].host, "198.51.100.7");
    assert!(!dana_secrets.exists(&password).unwrap());

    // Olga removes Dana: the key moves on and Dana is locked out.
    assert_eq!(olga.team_remove_member(&id, &pending.id).await.unwrap(), None);
    assert!(dana.team_sync(&id).await.is_err());
    let after = olga.team_sync(&id).await.unwrap();
    assert!(after.warnings.is_empty(), "{:?}", after.warnings);
    assert_eq!(after.members.len(), 1);
    assert!(
        after.items.iter().all(|i| i.status == ItemStatus::Same),
        "a new key is not a change to review"
    );

    // Forgetting the team leaves what was already accepted.
    dana.team_leave(&id, false).await.unwrap();
    assert!(dana.team_list().unwrap().is_empty());
    assert_eq!(dana.list_profiles().unwrap().len(), 1);
    assert!(!dana_secrets.exists(&format!("team:{id}")).unwrap());

    let log = orbital_core::audit::query(&olga.db, &AuditFilter::default()).unwrap();
    let text = serde_json::to_string(&log).unwrap();
    assert!(text.contains("team.approve") && text.contains("team.remove_member"));
    assert!(
        !text.contains(SETUP) && !text.contains("secret="),
        "no token or invite link in the log"
    );
}
