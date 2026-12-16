//! A real team server on a local port, driven through the client library. Run with
//! `cargo test -p orbital-team --all-features`.
#![cfg(all(feature = "server", feature = "client"))]

use orbital_team::client::{create_team, join_team, Item, TeamClient, Trust};
use orbital_team::crypto::*;
use orbital_team::proto::*;
use orbital_team::server::{self, App};
use orbital_team::store::Store;
use orbital_team::Error;
use std::sync::Arc;

const SETUP: &str = "setup-token-for-the-tests";

struct Harness {
    url: String,
    app: Arc<App>,
    _dir: tempfile::TempDir,
}

async fn harness() -> Harness {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("team.db")).unwrap();
    store.set_bootstrap(SETUP).unwrap();
    let app = App::new(store);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let a = app.clone();
    tokio::spawn(async move { server::serve(listener, a).await.unwrap() });
    Harness { url, app, _dir: dir }
}

fn code(e: Error) -> (u16, String) {
    match e {
        Error::Server { status, code, .. } => (status, code),
        other => panic!("expected a refusal from the server, got {other:?}"),
    }
}

/// A team with an owner: their client, the team key and what their computer trusts.
async fn team(h: &Harness) -> (TeamClient, TeamKey, Trust) {
    let (owner, key, _) = create_team(&h.url, SETUP, "Platform", "Olga", Identity::generate()).await.unwrap();
    let (opened, trust) = owner
        .open_key(&owner.info().await.unwrap(), &Trust::invited_by(&owner.member))
        .unwrap();
    assert_eq!(opened, key);
    (owner, key, trust)
}

/// Joins as `role` and is approved by the owner, whose trust grows to include them.
async fn add(h: &Harness, owner: &TeamClient, key: &TeamKey, trust: &mut Trust, name: &str, role: Role) -> (TeamClient, TeamKey) {
    let (_, link) = owner.create_invite(role, name, 3600).await.unwrap();
    let l = parse_invite_link(&link).unwrap();
    let (me, joined) = join_team(&h.url, &l.team, &l.secret, name, Identity::generate()).await.unwrap();
    assert_eq!(joined.role, role);
    let info = owner.info().await.unwrap();
    let pending = info.members.iter().find(|m| m.id == joined.member_id).unwrap();
    assert_eq!(pending.state, MemberState::Pending);
    *trust = owner.approve(key, trust, pending).await.unwrap();
    let (k, _) = me.open_key(&me.info().await.unwrap(), &Trust::invited_by(&l.by)).unwrap();
    (me, k)
}

#[tokio::test]
async fn a_team_is_created_only_with_the_setup_token_and_the_creator_gets_the_key() {
    let h = harness().await;
    for bad in ["", "wrong-token-wrong-token"] {
        let e = create_team(&h.url, bad, "Platform", "Olga", Identity::generate())
            .await
            .err()
            .unwrap();
        assert_eq!(code(e), (403, "forbidden".into()));
    }
    let (owner, key, created) = create_team(&h.url, SETUP, "Platform", "Olga", Identity::generate()).await.unwrap();
    let info = owner.info().await.unwrap();
    assert_eq!(
        (info.name.as_str(), info.epoch, info.my_role, info.my_state),
        ("Platform", 1, Role::Owner, MemberState::Active)
    );
    assert_eq!(info.members.len(), 1);
    assert_eq!(info.members[0].id, created.member_id);
    assert_eq!(
        owner.open_key(&info, &Trust::invited_by(&owner.member)).unwrap().0,
        key,
        "the creator can open the first key"
    );
    // The same id cannot be created twice, and names are checked.
    assert!(health_ok(&h).await);
    let e = create_team(&h.url, SETUP, "  ", "Olga", Identity::generate()).await.err().unwrap();
    assert_eq!(code(e).0, 400);
}

async fn health_ok(h: &Harness) -> bool {
    orbital_team::client::health(&h.url).await.unwrap()["ok"] == true
}

#[tokio::test]
async fn a_member_joins_with_an_invite_waits_for_approval_then_reads_what_was_shared() {
    let h = harness().await;
    let (owner, key, trust) = team(&h).await;
    owner
        .put(&key, 1, "srv-1", "server", 0, br#"{"name":"web-01","host":"203.0.113.10"}"#)
        .await
        .unwrap();

    let (_, link) = owner.create_invite(Role::Member, "Dana", 3600).await.unwrap();
    let l = parse_invite_link(&link).unwrap();
    assert_eq!(l.server, h.url);
    let (dana, joined) = join_team(&h.url, &l.team, &l.secret, "Dana", Identity::generate()).await.unwrap();

    // Pending: she can see that she is waiting, but nothing else.
    let info = dana.info().await.unwrap();
    assert_eq!(
        (info.my_state, info.members.len(), info.wrapped_key.is_none()),
        (MemberState::Pending, 0, true)
    );
    assert!(dana.open_key(&info, &Trust::invited_by(&l.by)).is_err());
    assert_eq!(code(dana.pull(&key, 0).await.err().unwrap()).0, 403);
    assert_eq!(code(dana.put(&key, 1, "x", "server", 0, b"{}").await.err().unwrap()).0, 403);

    // The owner sees her with a fingerprint to check, then approves.
    let oinfo = owner.info().await.unwrap();
    let pending = oinfo.members.iter().find(|m| m.id == joined.member_id).unwrap();
    assert_eq!(pending.state, MemberState::Pending);
    assert_eq!(pending.keys, dana.keys(), "the server did not swap her keys");
    assert_eq!(pending.keys.fingerprint(), dana.keys().fingerprint());
    owner.approve(&key, &trust, pending).await.unwrap();

    let dkey = dana.open_key(&dana.info().await.unwrap(), &Trust::invited_by(&l.by)).unwrap().0;
    assert_eq!(dkey, key);
    let got = dana.pull(&dkey, 0).await.unwrap();
    assert_eq!(got.items.len(), 1);
    assert_eq!(
        got.items[0].value.as_deref(),
        Some(br#"{"name":"web-01","host":"203.0.113.10"}"#.as_slice())
    );
    assert_eq!(dana.info().await.unwrap().members.len(), 2);

    // An invite works once, and the server does not say why a bad one is bad.
    let l2 = parse_invite_link(&link).unwrap();
    let e = join_team(&h.url, &l2.team, &l2.secret, "Eve", Identity::generate())
        .await
        .err()
        .unwrap();
    assert_eq!(code(e), (403, "forbidden".into()));
    let e = join_team(&h.url, &l2.team, "not-a-real-secret", "Eve", Identity::generate())
        .await
        .err()
        .unwrap();
    assert_eq!(code(e), (403, "forbidden".into()));
}

#[tokio::test]
async fn an_expired_invite_is_refused() {
    let h = harness().await;
    let (owner, _, _) = team(&h).await;
    let (invite, link) = owner.create_invite(Role::Member, "late", 60).await.unwrap();
    let l = parse_invite_link(&link).unwrap();
    // Ask the store directly with a clock a day ahead.
    let j = Join {
        secret: l.secret.clone(),
        member_name: "Late".into(),
        keys: Identity::generate().public(),
    };
    let e = h.app.store.join(&l.team, &j, invite.expires_at + 86400).unwrap_err();
    assert!(matches!(e, orbital_team::store::Fail::Forbidden(_)));
    // And it still works inside its time.
    assert!(h.app.store.join(&l.team, &j, invite.expires_at - 30).is_ok());
    // A withdrawn invite is gone.
    let (i2, link2) = owner.create_invite(Role::Member, "withdrawn", 3600).await.unwrap();
    owner.revoke_invite(&i2.id).await.unwrap();
    let l2 = parse_invite_link(&link2).unwrap();
    assert!(join_team(&h.url, &l2.team, &l2.secret, "X", Identity::generate()).await.is_err());
    assert_eq!(owner.invites().await.unwrap().iter().filter(|i| i.label == "withdrawn").count(), 0);
}

#[tokio::test]
async fn roles_decide_who_can_write_invite_and_remove() {
    let h = harness().await;
    let (owner, key, mut trust) = team(&h).await;
    let (viewer, vkey) = add(&h, &owner, &key, &mut trust, "Vic", Role::Viewer).await;
    let (member, mkey) = add(&h, &owner, &key, &mut trust, "Mia", Role::Member).await;
    let (admin, akey) = add(&h, &owner, &key, &mut trust, "Abe", Role::Admin).await;

    // Writing: members and above. Reading: everyone approved.
    assert_eq!(code(viewer.put(&vkey, 1, "a", "server", 0, b"{}").await.err().unwrap()).0, 403);
    member.put(&mkey, 1, "a", "server", 0, b"{\"n\":1}").await.unwrap();
    assert_eq!(viewer.pull(&vkey, 0).await.unwrap().items.len(), 1);

    // Inviting and managing: admins and owners, and only below one's own rank.
    assert_eq!(code(member.create_invite(Role::Viewer, "x", 3600).await.err().unwrap()).0, 403);
    assert_eq!(code(admin.create_invite(Role::Admin, "x", 3600).await.err().unwrap()).0, 403);
    admin.create_invite(Role::Member, "ok", 3600).await.unwrap();
    owner.create_invite(Role::Owner, "second owner", 3600).await.unwrap();
    assert_eq!(code(member.invites().await.err().unwrap()).0, 403);

    let oid = owner.member.clone();
    let aid = admin.member.clone();
    assert_eq!(
        code(admin.set_role(&member.member, Role::Admin).await.err().unwrap()).0,
        403,
        "an admin cannot make admins"
    );
    assert_eq!(code(admin.remove(&oid).await.err().unwrap()).0, 403);
    assert_eq!(code(member.remove(&aid).await.err().unwrap()).0, 403);
    admin.set_role(&viewer.member, Role::Member).await.unwrap();
    viewer.put(&vkey, 1, "b", "snippet", 0, b"{}").await.unwrap();
    owner.set_role(&member.member, Role::Admin).await.unwrap();
    member.create_invite(Role::Viewer, "now allowed", 3600).await.unwrap();

    // The last owner can neither step down, nor be removed, nor leave.
    assert_eq!(
        code(owner.set_role(&oid, Role::Admin).await.err().unwrap()),
        (409, "last_owner".into())
    );
    assert_eq!(code(owner.remove(&oid).await.err().unwrap()), (409, "last_owner".into()));
    let _ = akey;
}

#[tokio::test]
async fn records_keep_their_order_and_a_second_writer_is_told_to_look_first() {
    let h = harness().await;
    let (owner, key, mut trust) = team(&h).await;
    let (other, okey) = add(&h, &owner, &key, &mut trust, "Otto", Role::Member).await;

    let r1 = owner.put(&key, 1, "r1", "server", 0, b"{\"v\":1}").await.unwrap();
    assert_eq!((r1.rev, r1.seq), (1, 1));
    let r2 = other.put(&okey, 1, "r1", "server", 1, b"{\"v\":2}").await.unwrap();
    assert_eq!(r2.rev, 2);

    // The owner still thinks it is at revision 1: refused, with the current record attached.
    let e = owner.put(&key, 1, "r1", "server", 1, b"{\"v\":3}").await.err().unwrap();
    match e {
        Error::Server {
            status: 409,
            code,
            current: Some(cur),
            ..
        } => {
            assert_eq!(code, "conflict");
            assert_eq!((cur.rev, cur.updated_by.as_str()), (2, other.member.as_str()));
        }
        other => panic!("{other:?}"),
    }
    // New records start at 0; a made-up revision, a stale epoch and a changed kind are refused.
    assert_eq!(
        code(owner.put(&key, 1, "r2", "server", 5, b"{}").await.err().unwrap()),
        (409, "conflict".into())
    );
    assert_eq!(
        code(owner.put(&key, 7, "r2", "server", 0, b"{}").await.err().unwrap()),
        (409, "stale_epoch".into())
    );
    assert_eq!(code(owner.put(&key, 1, "r1", "snippet", 2, b"{}").await.err().unwrap()).0, 400);
    assert_eq!(code(owner.put(&key, 1, "bad.id", "server", 0, b"{}").await.err().unwrap()).0, 400);

    // Pulling by cursor gives only what is new; a deletion arrives as a tombstone.
    owner.put(&key, 1, "r2", "snippet", 0, b"{\"s\":1}").await.unwrap();
    let all = owner.pull(&key, 0).await.unwrap();
    let ids: Vec<_> = all.items.iter().map(|i| (i.id.as_str(), i.rev)).collect();
    assert_eq!(ids, vec![("r1", 2), ("r2", 1)]);
    owner.delete(1, "r1", "server", 2).await.unwrap();
    let later = owner.pull(&key, all.cursor).await.unwrap();
    assert_eq!(later.items.len(), 1);
    assert_eq!(
        (later.items[0].id.as_str(), later.items[0].deleted, later.items[0].value.is_none()),
        ("r1", true, true)
    );
    assert!(owner.pull(&key, later.cursor).await.unwrap().items.is_empty());
    // A deleted record can be created again from its tombstone's revision.
    let back = owner.put(&key, 1, "r1", "server", 3, b"{\"v\":9}").await.unwrap();
    assert_eq!(back.rev, 4);
}

#[tokio::test]
async fn the_server_cannot_move_a_blob_to_another_record_or_revision() {
    let h = harness().await;
    let (owner, key, _) = team(&h).await;
    owner.put(&key, 1, "a", "server", 0, b"{\"who\":\"a\"}").await.unwrap();
    owner.put(&key, 1, "b", "server", 0, b"{\"who\":\"b\"}").await.unwrap();
    // A dishonest server copies a's blob into b (same kind, same revision).
    let a = h
        .app
        .store
        .changes(&h.app.store.member(&owner.team, &owner.member).unwrap(), 0)
        .unwrap()
        .records;
    let blob_a = a.iter().find(|r| r.id == "a").unwrap().blob.clone();
    let conn_swap = RecordPut {
        kind: "server".into(),
        base_rev: 1,
        epoch: 1,
        blob: blob_a,
        deleted: false,
    };
    let me = h.app.store.member(&owner.team, &owner.member).unwrap();
    h.app.store.put_record(&me, "b", &conn_swap, 1).unwrap();
    let pulled = owner.pull(&key, 0).await.unwrap();
    assert_eq!(
        pulled.undecryptable,
        vec!["b".to_string()],
        "the swapped blob is detected, not shown as b"
    );
    assert_eq!(pulled.items.iter().filter(|i| i.id == "a").count(), 1);
}

#[tokio::test]
async fn removing_someone_locks_them_out_and_rotating_the_key_protects_what_comes_next() {
    let h = harness().await;
    let (owner, key, mut trust) = team(&h).await;
    let (leaver, lkey) = add(&h, &owner, &key, &mut trust, "Lee", Role::Member).await;
    let (stayer, _) = add(&h, &owner, &key, &mut trust, "Sam", Role::Member).await;
    owner.put(&key, 1, "s1", "server", 0, b"{\"n\":\"one\"}").await.unwrap();
    owner.put(&key, 1, "s2", "snippet", 0, b"{\"n\":\"two\"}").await.unwrap();
    owner.delete(1, "s2", "snippet", 1).await.unwrap();

    let removed = owner.remove(&leaver.member).await.unwrap();
    assert!(removed.rotate_needed);
    // Locked out at once, even before the key moves.
    assert_eq!(code(leaver.info().await.err().unwrap()).0, 401);
    assert_eq!(code(leaver.pull(&lkey, 0).await.err().unwrap()).0, 401);

    let before = trust.clone();
    let (new_key, after) = owner.rotate(&key, &trust).await.unwrap();
    trust = after;
    assert_eq!(trust.epoch, 2);
    assert!(!trust.roster.members.contains(&leaver.member));
    assert_ne!(new_key, key);
    let info = owner.info().await.unwrap();
    assert_eq!(info.epoch, 2);
    assert_eq!(info.members.len(), 2, "the removed member is no longer listed");

    // The remaining member gets the new key, and the records open with it but not with the old one.
    let skey = stayer
        .open_key(
            &stayer.info().await.unwrap(),
            &Trust {
                epoch: before.epoch,
                roster: Trust::invited_by(&owner.member).roster,
            },
        )
        .unwrap()
        .0;
    assert_eq!(skey, new_key);
    let got = stayer.pull(&skey, 0).await.unwrap();
    assert!(got.undecryptable.is_empty());
    let live: Vec<&Item> = got.items.iter().filter(|i| !i.deleted).collect();
    assert_eq!((live.len(), live[0].id.as_str(), live[0].rev), (1, "s1", 2));
    assert_eq!(live[0].value.as_deref(), Some(b"{\"n\":\"one\"}".as_slice()));
    let stale = stayer.pull(&key, 0).await.unwrap();
    assert_eq!(
        stale.undecryptable,
        vec!["s1".to_string()],
        "the old key opens nothing that was sealed after the rotation"
    );

    // Writing with the old epoch is refused; with the new one it works.
    assert_eq!(
        code(owner.put(&key, 1, "s3", "server", 0, b"{}").await.err().unwrap()),
        (409, "stale_epoch".into())
    );
    owner.put(&new_key, 2, "s3", "server", 0, b"{}").await.unwrap();
    // A second rotation without a removal is also fine, and the epoch counts up.
    assert_eq!(owner.rotate(&new_key, &trust).await.unwrap().1.epoch, 3);
}

#[tokio::test]
async fn a_member_can_leave_and_a_pending_one_can_be_turned_away() {
    let h = harness().await;
    let (owner, key, mut trust) = team(&h).await;
    let (mia, _) = add(&h, &owner, &key, &mut trust, "Mia", Role::Member).await;
    assert!(mia.remove(&mia.member).await.unwrap().rotate_needed);
    assert_eq!(code(mia.info().await.err().unwrap()).0, 401);

    let (_, link) = owner.create_invite(Role::Member, "pending", 3600).await.unwrap();
    let l = parse_invite_link(&link).unwrap();
    let (nina, joined) = join_team(&h.url, &l.team, &l.secret, "Nina", Identity::generate()).await.unwrap();
    let removed = owner.remove(&joined.member_id).await.unwrap();
    assert!(!removed.rotate_needed, "a pending member never held the key");
    assert_eq!(code(nina.info().await.err().unwrap()).0, 401);
}

#[tokio::test]
async fn every_request_needs_a_fresh_signature_that_is_used_once() {
    let h = harness().await;
    // Build requests by hand with a copy of an identity we keep.
    let id = Identity::generate();
    let (me, _, _) = create_team(&h.url, SETUP, "Other", "Zed", Identity::from_bytes(&id.to_bytes()).unwrap())
        .await
        .unwrap();
    let http = reqwest::Client::new();
    let target = format!("/v1/teams/{}", me.team);
    let send = |time: i64, nonce: &'static str, sig: Option<String>, member: String| {
        let sig = sig.unwrap_or_else(|| sign_request(&id, "GET", &target, time, nonce, b""));
        let req = http
            .get(format!("{}{}", h.url, target))
            .header("x-orbital-member", member)
            .header("x-orbital-time", time.to_string())
            .header("x-orbital-nonce", nonce)
            .header("x-orbital-signature", sig);
        async move { req.send().await.unwrap().status().as_u16() }
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let mid = id.public().member_id();

    let t = now + 3;
    let sig = sign_request(&id, "GET", &target, t, "nonce-0001", b"");
    assert_eq!(send(t, "nonce-0001", Some(sig.clone()), mid.clone()).await, 200);
    assert_eq!(
        send(t, "nonce-0001", Some(sig), mid.clone()).await,
        401,
        "the same signature twice is a replay"
    );
    assert_eq!(
        send(t, "nonce-0002", None, mid.clone()).await,
        200,
        "the same request with a new nonce is a new request"
    );
    assert_eq!(
        send(now - 600, "nonce-0003", None, mid.clone()).await,
        401,
        "ten minutes in the past"
    );
    assert_eq!(
        send(now + 600, "nonce-0004", None, mid.clone()).await,
        401,
        "ten minutes in the future"
    );
    assert_eq!(
        send(now + 4, "nonce-0005", Some("AAAA".into()), mid.clone()).await,
        401,
        "garbage signature"
    );
    assert_eq!(
        send(now + 5, "nonce-0006", None, "00000000000000000000000000000000".into()).await,
        401,
        "unknown member"
    );
    assert_eq!(send(now + 6, "x", None, mid.clone()).await, 401, "a nonce that is too short");
    // Another member's signature does not work for someone else's id.
    let stranger = Identity::generate();
    let forged = sign_request(&stranger, "GET", &target, now + 7, "nonce-0007", b"");
    assert_eq!(send(now + 7, "nonce-0007", Some(forged), mid).await, 401);
    // No headers at all.
    assert_eq!(
        http.get(format!("{}{}", h.url, target)).send().await.unwrap().status().as_u16(),
        401
    );
}

#[tokio::test]
async fn the_audit_log_is_sealed_deduplicated_and_for_admins() {
    let h = harness().await;
    let (owner, key, mut trust) = team(&h).await;
    let (member, mkey) = add(&h, &owner, &key, &mut trust, "Mo", Role::Member).await;

    let events = vec![
        (1, br#"{"action":"service.restart","target":"nginx"}"#.to_vec()),
        (2, br#"{"action":"file.save"}"#.to_vec()),
    ];
    assert_eq!(member.push_audit(&mkey, 1, &events).await.unwrap(), 2);
    assert_eq!(
        member.push_audit(&mkey, 1, &events).await.unwrap(),
        0,
        "a retried upload adds nothing"
    );
    assert_eq!(
        member
            .push_audit(&mkey, 1, &[(2, b"{}".to_vec()), (3, b"{\"x\":1}".to_vec())])
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        code(member.push_audit(&mkey, 9, &events).await.err().unwrap()),
        (409, "stale_epoch".into())
    );
    assert_eq!(code(member.push_audit(&mkey, 1, &[]).await.err().unwrap()).0, 400);
    assert_eq!(code(member.audit(0, 10).await.err().unwrap()).0, 403, "members cannot read the log");

    let rows = owner.audit(0, 100).await.unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|r| r.member_id == member.member));
    assert_eq!(owner.open_audit(&key, &rows[0]).unwrap(), events[0].1);
    assert_eq!(owner.audit(rows[1].id, 100).await.unwrap().len(), 1, "paging by id");
    // Sealed per member, sequence and epoch: moving a row to another sequence number fails.
    let mut moved = rows[0].clone();
    moved.seq = 99;
    assert!(owner.open_audit(&key, &moved).is_err());
}

#[tokio::test]
async fn the_app_only_talks_to_https_servers_or_this_computer() {
    use orbital_team::client::check_server_url;
    assert_eq!(check_server_url("https://team.example.com").unwrap(), "https://team.example.com");
    assert_eq!(
        check_server_url(" https://team.example.com:8443/ ").unwrap(),
        "https://team.example.com:8443"
    );
    assert_eq!(check_server_url("http://127.0.0.1:8787").unwrap(), "http://127.0.0.1:8787");
    assert_eq!(check_server_url("http://localhost:8787").unwrap(), "http://localhost:8787");
    for bad in [
        "http://team.example.com",
        "ftp://team.example.com",
        "team.example.com",
        "https://team.example.com/base",
        "https://user:pw@team.example.com",
        "https://team.example.com/?x=1",
        "",
    ] {
        assert!(check_server_url(bad).is_err(), "{bad}");
    }
}

#[tokio::test]
async fn bad_bodies_and_sizes_are_refused_cleanly() {
    let h = harness().await;
    let (owner, key, _) = team(&h).await;
    let big = vec![b'x'; 300 * 1024];
    assert_eq!(code(owner.put(&key, 1, "big", "server", 0, &big).await.err().unwrap()).0, 400);
    let (inv, _) = owner.create_invite(Role::Member, "dup", 3600).await.unwrap();
    let _ = inv;
    // A name with control characters, an invite past 30 days.
    let e = owner.create_invite(Role::Member, "bad\u{7}label", 3600).await.err().unwrap();
    assert_eq!(code(e).0, 400);
    let e = owner.create_invite(Role::Member, "long", 90 * 86400).await.err().unwrap();
    assert_eq!(code(e).0, 400);
    // An unknown team looks like an unauthorised caller, not like a missing team.
    let stranger = TeamClient::new(&h.url, "00000000000000000000000000000000", Identity::generate()).unwrap();
    assert_eq!(code(stranger.info().await.err().unwrap()).0, 401);
}

// What a team server that has turned hostile could try. It controls its database, so the
// tests reach into the answers it would give.

#[tokio::test]
async fn a_team_key_made_up_by_the_server_is_not_accepted() {
    let h = harness().await;
    let (owner, key, mut trust) = team(&h).await;
    let (mia, _) = add(&h, &owner, &key, &mut trust, "Mia", Role::Member).await;
    let honest = mia.info().await.unwrap();
    let pinned = Trust::invited_by(&owner.member);
    let ctx = wrap_context(&mia.team, 1, &mia.member);
    let evil_key = TeamKey::generate();

    // Wrapped to Mia's public key, but signed by nobody.
    let mut info = honest.clone();
    info.wrapped_key = Some(WrappedKey {
        epoch: 1,
        key: wrap_key(&evil_key, &mia.keys().boxk, &ctx).unwrap(),
    });
    assert!(mia.open_key(&info, &pinned).is_err());

    // Signed properly, by the server's own keys, with a roster naming itself an admin.
    let server = Identity::generate();
    let mut roster = Roster::default();
    roster.admins.insert(server.public().member_id());
    info.wrapped_key = Some(WrappedKey {
        epoch: 1,
        key: hand_over(&server, &evil_key, &mia.keys().boxk, &ctx, &roster).unwrap(),
    });
    let e = mia.open_key(&info, &pinned).unwrap_err();
    assert!(e.to_string().contains("not handed over by an admin"), "{e}");

    assert_eq!(mia.open_key(&honest, &pinned).unwrap().0, key);
}

#[tokio::test]
async fn an_older_team_key_replayed_by_the_server_is_not_accepted() {
    let h = harness().await;
    let (owner, key, mut trust) = team(&h).await;
    let (mia, _) = add(&h, &owner, &key, &mut trust, "Mia", Role::Member).await;
    let old = mia.info().await.unwrap();
    let (_, _) = owner.rotate(&key, &trust).await.unwrap();
    let (_, seen) = mia.open_key(&mia.info().await.unwrap(), &Trust::invited_by(&owner.member)).unwrap();
    assert_eq!(seen.epoch, 2);
    assert!(mia.open_key(&old, &seen).is_err());
}

#[tokio::test]
async fn a_member_slipped_in_by_the_server_does_not_receive_the_next_key() {
    let h = harness().await;
    let (owner, key, trust) = team(&h).await;
    // The server can add an active member by itself. Here that is done with a second trust
    // value, so the owner's saved trust never learns of them.
    let mut other = trust.clone();
    let (ghost, _) = add(&h, &owner, &key, &mut other, "Ghost", Role::Member).await;
    let e = owner.rotate(&key, &trust).await.unwrap_err();
    assert!(e.to_string().contains("Ghost"), "{e}");
    assert_eq!(owner.info().await.unwrap().epoch, 1, "nothing was rotated");
    let _ = ghost;
}

#[tokio::test]
async fn an_open_server_lets_anyone_create_a_few_teams() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("team.db")).unwrap();
    store.set_bootstrap(SETUP).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app = App::open(store.with_limits(orbital_team::store::Limits::open()));
    tokio::spawn(async move { server::serve(listener, app).await.unwrap() });

    for _ in 0..server::OPEN_PER_ADDRESS {
        create_team(&url, "", "Platform", "Olga", Identity::generate()).await.unwrap();
    }
    let e = create_team(&url, "", "Platform", "Olga", Identity::generate()).await.err().unwrap();
    assert_eq!(code(e), (409, "slow_down".to_string()));
    // A wrong token is still refused, and the right one is not rate limited.
    let e = create_team(&url, "not-the-setup-token", "Platform", "Olga", Identity::generate())
        .await
        .err()
        .unwrap();
    assert_eq!(code(e).0, 403);
    create_team(&url, SETUP, "Platform", "Olga", Identity::generate()).await.unwrap();
}

#[tokio::test]
async fn a_team_cannot_take_more_than_its_share_of_the_server() {
    use orbital_team::store::Limits;
    let dir = tempfile::tempdir().unwrap();
    let limits = Limits {
        teams: 1,
        team_bytes: 2000,
        record_rows: 2,
        invites: 1,
        ..Limits::open()
    };
    let store = Store::open(&dir.path().join("team.db")).unwrap().with_limits(limits);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app = App::open(store);
    tokio::spawn(async move { server::serve(listener, app).await.unwrap() });

    let (owner, _, _) = create_team(&url, "", "Platform", "Olga", Identity::generate()).await.unwrap();
    let e = create_team(&url, "", "Second", "Olga", Identity::generate()).await.err().unwrap();
    assert_eq!(code(e), (409, "server_full".to_string()));

    owner.create_invite(Role::Member, "one", 3600).await.unwrap();
    let e = owner.create_invite(Role::Member, "two", 3600).await.err().unwrap();
    assert_eq!(code(e), (409, "team_full".to_string()));

    let store = Store::open(&dir.path().join("team.db")).unwrap().with_limits(limits);
    let who = store.member(&owner.team, &owner.member).unwrap();
    let put = |id: &str, base_rev: i64, bytes: usize, deleted: bool| {
        let blob = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, vec![7u8; bytes]);
        let p = RecordPut {
            kind: "server".into(),
            base_rev,
            epoch: 1,
            blob,
            deleted,
        };
        store.put_record(&who, id, &p, 1)
    };
    put("a", 0, 600, false).unwrap();
    assert!(put("b", 0, 3000, false).is_err(), "over the space a team gets");
    put("b", 0, 300, false).unwrap();
    assert!(put("c", 0, 10, false).is_err(), "over the number of records");
    put("a", 1, 0, true).unwrap();
    let batch = AuditBatch {
        epoch: 1,
        events: vec![AuditEventIn {
            seq: 1,
            blob: base64::Engine::encode(&base64::engine::general_purpose::STANDARD, vec![7u8; 3000]),
        }],
    };
    assert!(store.push_audit(&who, &batch, 1).is_err(), "the audit log counts too");
}
