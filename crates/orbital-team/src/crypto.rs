//! Keys, sealing and signatures for teams. Nothing here touches the network or the disk.
//!
//! - `Identity`: a member's Ed25519 (signing) and X25519 (receiving) keys.
//! - `TeamKey`: the shared 256-bit key of one epoch; `seal`/`open` protect records with it.
//! - `wrap_key`/`unwrap_key`: hand a team key to one member (ephemeral X25519 + HKDF-SHA-256 +
//!   ChaCha20-Poly1305, bound to team, epoch and member through `context`).
//! - `sign_request`/`verify_request`: every call to the team server is signed.

use crate::{Error, Result};
use base64::{
    engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD as B64URL},
    Engine as _,
};
use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    ChaCha20Poly1305, Key, Nonce,
};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use hkdf::Hkdf;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::{Zeroize, ZeroizeOnDrop};

const NONCE: usize = 12;
const TAG: usize = 16;

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("this computer has no source of random numbers");
    b
}

fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p);
    }
    h.finalize().into()
}

fn aead_seal(key: &[u8; 32], aad: &[u8], plain: &[u8]) -> Vec<u8> {
    let nonce = random_bytes::<NONCE>();
    let cipher = ChaCha20Poly1305::new(Key::from_slice(key));
    let ct = cipher
        .encrypt(Nonce::from_slice(&nonce), Payload { msg: plain, aad })
        .expect("sealing cannot fail");
    [nonce.as_slice(), ct.as_slice()].concat()
}

fn aead_open(key: &[u8; 32], aad: &[u8], blob: &[u8]) -> Result<Vec<u8>> {
    if blob.len() < NONCE + TAG {
        return Err(Error::Crypto("the data is too short to be sealed data".into()));
    }
    let (nonce, ct) = blob.split_at(NONCE);
    ChaCha20Poly1305::new(Key::from_slice(key))
        .decrypt(Nonce::from_slice(nonce), Payload { msg: ct, aad })
        .map_err(|_| Error::Crypto("could not be decrypted: wrong key, or the data was changed".into()))
}

// ---------- public keys ----------

/// What the team knows about a member's keys. On the wire: `{"sign": "<b64>", "box": "<b64>"}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "WireKeys", into = "WireKeys")]
pub struct PublicKeys {
    pub sign: [u8; 32],
    pub boxk: [u8; 32],
}

#[derive(Serialize, Deserialize)]
struct WireKeys {
    sign: String,
    #[serde(rename = "box")]
    boxk: String,
}

fn key32(s: &str) -> std::result::Result<[u8; 32], String> {
    let v = B64.decode(s).map_err(|_| "a key is not valid base64".to_string())?;
    v.try_into().map_err(|_| "a key must be 32 bytes".to_string())
}

impl TryFrom<WireKeys> for PublicKeys {
    type Error = String;
    fn try_from(w: WireKeys) -> std::result::Result<Self, String> {
        let k = PublicKeys {
            sign: key32(&w.sign)?,
            boxk: key32(&w.boxk)?,
        };
        VerifyingKey::from_bytes(&k.sign).map_err(|_| "the signing key is not a valid point".to_string())?;
        Ok(k)
    }
}

impl From<PublicKeys> for WireKeys {
    fn from(k: PublicKeys) -> WireKeys {
        WireKeys {
            sign: B64.encode(k.sign),
            boxk: B64.encode(k.boxk),
        }
    }
}

impl PublicKeys {
    /// The member's id: 16 bytes of the hash of both keys, as hex.
    pub fn member_id(&self) -> String {
        hex::encode(&sha256(&[b"orbital-team-member-v1", &self.sign, &self.boxk])[..16])
    }

    /// Eight groups of four characters to read aloud ("7F3A-92C1-…"); 80 bits.
    /// Two people who see the same code have the same keys.
    pub fn fingerprint(&self) -> String {
        const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
        let h = sha256(&[b"orbital-team-fingerprint-v1", &self.sign, &self.boxk]);
        let (mut acc, mut bits, mut out) = (0u32, 0u32, String::new());
        for b in &h[..10] {
            acc = (acc << 8) | *b as u32;
            bits += 8;
            while bits >= 5 {
                bits -= 5;
                out.push(ALPHABET[((acc >> bits) & 31) as usize] as char);
            }
        }
        out.as_bytes()
            .chunks(4)
            .map(|c| std::str::from_utf8(c).unwrap())
            .collect::<Vec<_>>()
            .join("-")
    }
}

// ---------- identity ----------

/// A member's private keys. Keep the bytes in the vault; they never go to the server.
#[derive(ZeroizeOnDrop)]
pub struct Identity {
    sign: SigningKey,
    boxk: StaticSecret,
}

impl Identity {
    pub fn generate() -> Identity {
        Identity {
            sign: SigningKey::from_bytes(&random_bytes::<32>()),
            boxk: StaticSecret::from(random_bytes::<32>()),
        }
    }

    pub fn public(&self) -> PublicKeys {
        PublicKeys {
            sign: self.sign.verifying_key().to_bytes(),
            boxk: PublicKey::from(&self.boxk).to_bytes(),
        }
    }

    /// 64 bytes: the signing seed, then the X25519 secret.
    pub fn to_bytes(&self) -> Vec<u8> {
        [self.sign.to_bytes().as_slice(), self.boxk.to_bytes().as_slice()].concat()
    }

    pub fn from_bytes(b: &[u8]) -> Result<Identity> {
        if b.len() != 64 {
            return Err(Error::Crypto("a saved team identity must be 64 bytes".into()));
        }
        let sign: [u8; 32] = b[..32].try_into().unwrap();
        let boxk: [u8; 32] = b[32..].try_into().unwrap();
        Ok(Identity {
            sign: SigningKey::from_bytes(&sign),
            boxk: StaticSecret::from(boxk),
        })
    }
}

// ---------- the team key ----------

/// The key of one epoch.
#[derive(Clone, PartialEq, Eq, Zeroize, ZeroizeOnDrop)]
pub struct TeamKey([u8; 32]);

impl TeamKey {
    pub fn generate() -> TeamKey {
        TeamKey(random_bytes::<32>())
    }
    pub fn from_bytes(b: &[u8]) -> Result<TeamKey> {
        Ok(TeamKey(
            b.try_into().map_err(|_| Error::Crypto("a team key must be 32 bytes".into()))?,
        ))
    }
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl std::fmt::Debug for TeamKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TeamKey(…)")
    }
}

/// What a record's seal is bound to. The server can't move a blob to another record, kind,
/// revision or epoch without the seal failing.
pub fn record_aad(team: &str, id: &str, kind: &str, rev: i64, epoch: i64) -> Vec<u8> {
    format!("orbital-team-record-v1|{team}|{id}|{kind}|{rev}|{epoch}").into_bytes()
}

/// The same for audit events.
pub fn audit_aad(team: &str, member: &str, seq: i64, epoch: i64) -> Vec<u8> {
    format!("orbital-team-audit-v1|{team}|{member}|{seq}|{epoch}").into_bytes()
}

/// Seals `plain` (nonce in front) as base64 text.
pub fn seal(key: &TeamKey, aad: &[u8], plain: &[u8]) -> String {
    B64.encode(aead_seal(&key.0, aad, plain))
}

pub fn open(key: &TeamKey, aad: &[u8], blob_b64: &str) -> Result<Vec<u8>> {
    let blob = B64
        .decode(blob_b64)
        .map_err(|_| Error::Crypto("sealed data is not valid base64".into()))?;
    aead_open(&key.0, aad, &blob)
}

// ---------- handing the key to a member ----------

fn wrap_key_material(shared: &[u8; 32], eph: &[u8; 32], recipient: &[u8; 32], context: &str) -> Result<[u8; 32]> {
    let hk = Hkdf::<Sha256>::new(Some(&[eph.as_slice(), recipient.as_slice()].concat()), shared);
    let mut okm = [0u8; 32];
    hk.expand(format!("orbital-team-wrap-v1|{context}").as_bytes(), &mut okm)
        .map_err(|_| Error::Crypto("key derivation failed".into()))?;
    Ok(okm)
}

/// The context that binds a wrapped key to its team, epoch and member.
pub fn wrap_context(team: &str, epoch: i64, member: &str) -> String {
    format!("{team}|{epoch}|{member}")
}

/// Wraps `key` so only the owner of `recipient`'s X25519 key can open it. Base64 text.
pub fn wrap_key(key: &TeamKey, recipient: &[u8; 32], context: &str) -> Result<String> {
    let eph = StaticSecret::from(random_bytes::<32>());
    let eph_pub = PublicKey::from(&eph).to_bytes();
    let shared = eph.diffie_hellman(&PublicKey::from(*recipient));
    if !shared.was_contributory() {
        return Err(Error::Crypto("that public key is not usable".into()));
    }
    let k = wrap_key_material(shared.as_bytes(), &eph_pub, recipient, context)?;
    let sealed = aead_seal(&k, context.as_bytes(), &key.0);
    Ok(B64.encode([eph_pub.as_slice(), sealed.as_slice()].concat()))
}

pub fn unwrap_key(me: &Identity, wrapped_b64: &str, context: &str) -> Result<TeamKey> {
    let raw = B64
        .decode(wrapped_b64)
        .map_err(|_| Error::Crypto("a wrapped key is not valid base64".into()))?;
    if raw.len() < 32 + NONCE + TAG {
        return Err(Error::Crypto("a wrapped key is too short".into()));
    }
    let eph: [u8; 32] = raw[..32].try_into().unwrap();
    let shared = me.boxk.diffie_hellman(&PublicKey::from(eph));
    if !shared.was_contributory() {
        return Err(Error::Crypto("a wrapped key is not usable".into()));
    }
    let k = wrap_key_material(shared.as_bytes(), &eph, &me.public().boxk, context)?;
    TeamKey::from_bytes(&aead_open(&k, context.as_bytes(), &raw[32..])?)
}

// ---------- signed hand-offs ----------

/// Who the person handing over a key has verified: member ids (each is a hash of that
/// member's public keys), and which of them may hand out keys.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Roster {
    pub admins: std::collections::BTreeSet<String>,
    pub members: std::collections::BTreeSet<String>,
}

#[derive(Serialize, Deserialize)]
struct Handoff {
    by: PublicKeys,
    /// The wrapped key, as `wrap_key` made it.
    key: String,
    roster: Roster,
    sig: String,
}

fn handoff_message(context: &str, key: &str, roster: &Roster) -> Vec<u8> {
    let roster = serde_json_bytes(roster);
    format!("orbital-team-handoff-v1\n{context}\n{key}\n{}", hex::encode(sha256(&[&roster]))).into_bytes()
}

fn serde_json_bytes<T: Serialize>(v: &T) -> Vec<u8> {
    serde_json::to_vec(v).expect("serialises")
}

/// Wraps `key` for one member and signs the result together with the sender's roster.
/// Wrapping alone proves nothing: anyone who knows a public key can wrap to it.
pub fn hand_over(me: &Identity, key: &TeamKey, recipient: &[u8; 32], context: &str, roster: &Roster) -> Result<String> {
    let wrapped = wrap_key(key, recipient, context)?;
    let sig = B64.encode(me.sign.sign(&handoff_message(context, &wrapped, roster)).to_bytes());
    let h = Handoff {
        by: me.public(),
        key: wrapped,
        roster: roster.clone(),
        sig,
    };
    Ok(B64.encode(serde_json_bytes(&h)))
}

/// Opens a hand-off: the key, the id of the member who signed it, and their roster. The
/// caller decides whether that member is someone it trusts.
pub fn receive(me: &Identity, handoff_b64: &str, context: &str) -> Result<(TeamKey, String, Roster)> {
    let bad = || Error::Crypto("the team key did not arrive in a form that can be checked".into());
    let raw = B64.decode(handoff_b64).map_err(|_| bad())?;
    let h: Handoff = serde_json::from_slice(&raw).map_err(|_| bad())?;
    let sig = B64
        .decode(&h.sig)
        .ok()
        .and_then(|v| Signature::from_slice(&v).ok())
        .ok_or_else(bad)?;
    VerifyingKey::from_bytes(&h.by.sign)
        .map_err(|_| bad())?
        .verify(&handoff_message(context, &h.key, &h.roster), &sig)
        .map_err(|_| Error::Crypto("the signature on the team key does not match".into()))?;
    Ok((unwrap_key(me, &h.key, context)?, h.by.member_id(), h.roster))
}

// ---------- signed statements ----------

fn statement_message(message: &str) -> Vec<u8> {
    format!("orbital-team-statement-v1\n{message}").into_bytes()
}

/// A member's signature (base64) on something they say about themselves, such as which SSH
/// key is theirs. It can't be mistaken for a request or a key hand-off.
pub fn sign_statement(me: &Identity, message: &str) -> String {
    B64.encode(me.sign.sign(&statement_message(message)).to_bytes())
}

pub fn verify_statement(by: &PublicKeys, message: &str, signature_b64: &str) -> bool {
    let Some(sig) = B64.decode(signature_b64).ok().and_then(|v| Signature::from_slice(&v).ok()) else {
        return false;
    };
    VerifyingKey::from_bytes(&by.sign).is_ok_and(|k| k.verify(&statement_message(message), &sig).is_ok())
}

// ---------- signed requests ----------

fn request_message(method: &str, target: &str, time: i64, nonce: &str, body: &[u8]) -> Vec<u8> {
    format!(
        "orbital-team-request-v1\n{}\n{target}\n{time}\n{nonce}\n{}",
        method.to_ascii_uppercase(),
        hex::encode(sha256(&[body]))
    )
    .into_bytes()
}

/// A fresh value for every request. Signatures are deterministic, so without it two identical
/// requests in the same second would look like a replay.
pub fn new_nonce() -> String {
    hex::encode(random_bytes::<16>())
}

/// The signature (base64) to send with a request. `target` is the path with its query.
pub fn sign_request(me: &Identity, method: &str, target: &str, time: i64, nonce: &str, body: &[u8]) -> String {
    B64.encode(me.sign.sign(&request_message(method, target, time, nonce, body)).to_bytes())
}

pub fn verify_request(
    sign_pub: &[u8; 32],
    method: &str,
    target: &str,
    time: i64,
    nonce: &str,
    body: &[u8],
    signature_b64: &str,
) -> Result<()> {
    let sig = B64
        .decode(signature_b64)
        .ok()
        .and_then(|v| Signature::from_slice(&v).ok())
        .ok_or_else(|| Error::Crypto("the signature is malformed".into()))?;
    VerifyingKey::from_bytes(sign_pub)
        .map_err(|_| Error::Crypto("the member's signing key is not valid".into()))?
        .verify(&request_message(method, target, time, nonce, body), &sig)
        .map_err(|_| Error::Crypto("the signature does not match".into()))
}

/// A new team id: 16 random bytes as hex.
pub fn new_team_id() -> String {
    hex::encode(random_bytes::<16>())
}

// ---------- invites ----------

/// A new invite secret: 32 random bytes as URL-safe text. Only its hash goes to the server.
pub fn new_invite_secret() -> String {
    B64URL.encode(random_bytes::<32>())
}

pub fn invite_hash(secret: &str) -> String {
    hex::encode(sha256(&[b"orbital-team-invite-v1", secret.as_bytes()]))
}

/// `orbital://join?server=…&team=…&secret=…&by=…` for the invitee to open. `by` is the
/// inviter's member id: it reaches the invitee outside the team server, so it is what they
/// check the first team key against.
pub fn invite_link(server: &str, team: &str, secret: &str, by: &str) -> String {
    let enc = |s: &str| -> String {
        s.bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect()
    };
    format!(
        "orbital://join?server={}&team={}&secret={}&by={}",
        enc(server),
        enc(team),
        enc(secret),
        enc(by)
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InviteLink {
    pub server: String,
    pub team: String,
    pub secret: String,
    /// The inviter's member id.
    pub by: String,
}

pub fn parse_invite_link(link: &str) -> Result<InviteLink> {
    let bad = || Error::Invalid("this is not an Orbital team invite link".into());
    let query = link.trim().strip_prefix("orbital://join?").ok_or_else(bad)?;
    let (mut server, mut team, mut secret, mut by) = (None, None, None, None);
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').ok_or_else(bad)?;
        let v = decode_percent(v).ok_or_else(bad)?;
        match k {
            "server" => server = Some(v),
            "team" => team = Some(v),
            "secret" => secret = Some(v),
            "by" => by = Some(v),
            _ => {}
        }
    }
    match (server, team, secret, by) {
        (Some(server), Some(team), Some(secret), Some(by))
            if !server.is_empty()
                && !team.is_empty()
                && !secret.is_empty()
                && by.len() == 32
                && by.bytes().all(|b| b.is_ascii_hexdigit()) =>
        {
            Ok(InviteLink { server, team, secret, by })
        }
        _ => Err(bad()),
    }
}

fn decode_percent(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_identity_survives_saving_and_keeps_its_public_keys() {
        let a = Identity::generate();
        let b = Identity::from_bytes(&a.to_bytes()).unwrap();
        assert_eq!(a.public(), b.public());
        assert!(Identity::from_bytes(&[0u8; 10]).is_err());
        assert_ne!(Identity::generate().public(), a.public());
    }

    #[test]
    fn public_keys_travel_as_text_and_reject_nonsense() {
        let k = Identity::generate().public();
        let j = serde_json::to_string(&k).unwrap();
        assert!(j.contains("\"sign\"") && j.contains("\"box\""));
        assert_eq!(serde_json::from_str::<PublicKeys>(&j).unwrap(), k);
        assert!(
            serde_json::from_str::<PublicKeys>(r#"{"sign":"AAAA","box":"AAAA"}"#).is_err(),
            "wrong length"
        );
        assert!(
            serde_json::from_str::<PublicKeys>(r#"{"sign":"!!","box":"!!"}"#).is_err(),
            "not base64"
        );
    }

    #[test]
    fn ids_and_fingerprints_follow_the_keys() {
        let a = Identity::generate().public();
        let b = Identity::generate().public();
        assert_eq!(a.member_id(), a.member_id());
        assert_eq!(a.member_id().len(), 32);
        assert_ne!(a.member_id(), b.member_id());
        let fp = a.fingerprint();
        assert_eq!(fp.len(), 19, "{fp}");
        assert_eq!(fp.matches('-').count(), 3);
        assert!(fp.chars().all(|c| c == '-' || c.is_ascii_digit() || c.is_ascii_uppercase()));
        assert_ne!(fp, b.fingerprint());
        // Changing either half changes the code.
        let swapped = PublicKeys {
            sign: a.sign,
            boxk: b.boxk,
        };
        assert_ne!(swapped.fingerprint(), fp);
    }

    #[test]
    fn a_record_opens_only_with_the_same_key_and_binding() {
        let key = TeamKey::generate();
        let aad = record_aad("t1", "r1", "server", 3, 2);
        let blob = seal(&key, &aad, b"{\"name\":\"web-01\"}");
        assert_eq!(open(&key, &aad, &blob).unwrap(), b"{\"name\":\"web-01\"}");
        // Sealing twice gives different text (fresh nonce).
        assert_ne!(blob, seal(&key, &aad, b"{\"name\":\"web-01\"}"));
        // Another key, another record, kind, revision or epoch: all refused.
        assert!(open(&TeamKey::generate(), &aad, &blob).is_err());
        for other in [
            record_aad("t1", "r2", "server", 3, 2),
            record_aad("t1", "r1", "snippet", 3, 2),
            record_aad("t1", "r1", "server", 2, 2),
            record_aad("t1", "r1", "server", 3, 1),
            record_aad("t2", "r1", "server", 3, 2),
        ] {
            assert!(open(&key, &other, &blob).is_err());
        }
        // A changed blob is refused.
        let mut raw = B64.decode(&blob).unwrap();
        *raw.last_mut().unwrap() ^= 1;
        assert!(open(&key, &aad, &B64.encode(raw)).is_err());
        assert!(open(&key, &aad, "not base64!").is_err());
        assert!(open(&key, &aad, "AAAA").is_err(), "too short");
    }

    #[test]
    fn a_team_key_reaches_only_its_member_in_its_context() {
        let alice = Identity::generate();
        let bob = Identity::generate();
        let key = TeamKey::generate();
        let ctx = wrap_context("t1", 1, &alice.public().member_id());
        let wrapped = wrap_key(&key, &alice.public().boxk, &ctx).unwrap();
        assert_eq!(unwrap_key(&alice, &wrapped, &ctx).unwrap(), key);
        assert!(unwrap_key(&bob, &wrapped, &ctx).is_err(), "another member cannot open it");
        assert!(
            unwrap_key(&alice, &wrapped, &wrap_context("t1", 2, &alice.public().member_id())).is_err(),
            "not for another epoch"
        );
        assert!(
            unwrap_key(&alice, &wrapped, &wrap_context("t2", 1, &alice.public().member_id())).is_err(),
            "not for another team"
        );
        assert!(
            unwrap_key(&alice, &wrapped, &wrap_context("t1", 1, &bob.public().member_id())).is_err(),
            "not as another member"
        );
        assert!(unwrap_key(&alice, "AAAA", &ctx).is_err());
        // An all-zero public key (a low-order point) is refused instead of giving a known secret.
        assert!(wrap_key(&key, &[0u8; 32], &ctx).is_err());
    }

    #[test]
    fn signed_requests_check_every_part() {
        let me = Identity::generate();
        let other = Identity::generate();
        let pk = me.public().sign;
        let (t, b) = ("/v1/teams/t/records/r?x=1", b"{\"a\":1}".as_slice());
        let sig = sign_request(&me, "put", t, 1000, "n1", b);
        assert!(verify_request(&pk, "PUT", t, 1000, "n1", b, &sig).is_ok(), "method case is ignored");
        assert!(verify_request(&pk, "POST", t, 1000, "n1", b, &sig).is_err());
        assert!(verify_request(&pk, "PUT", "/v1/teams/t/records/r?x=2", 1000, "n1", b, &sig).is_err());
        assert!(verify_request(&pk, "PUT", t, 1001, "n1", b, &sig).is_err());
        assert!(
            verify_request(&pk, "PUT", t, 1000, "n2", b, &sig).is_err(),
            "the nonce is signed too"
        );
        assert!(verify_request(&pk, "PUT", t, 1000, "n1", b"{\"a\":2}", &sig).is_err());
        assert!(verify_request(&other.public().sign, "PUT", t, 1000, "n1", b, &sig).is_err());
        assert!(verify_request(&pk, "PUT", "/x", 1000, "n1", b"", "garbage").is_err());
        // Same request, different nonce: different signature, so a quick repeat is not a replay.
        assert_ne!(sig, sign_request(&me, "put", t, 1000, "n2", b));
        assert_ne!(new_nonce(), new_nonce());
    }

    #[test]
    fn a_hand_off_names_its_signer_and_breaks_if_anything_is_changed() {
        let (admin, member) = (Identity::generate(), Identity::generate());
        let key = TeamKey::generate();
        let mut roster = Roster::default();
        roster.admins.insert(admin.public().member_id());
        let h = hand_over(&admin, &key, &member.public().boxk, "t|1|m", &roster).unwrap();
        let (got, by, r) = receive(&member, &h, "t|1|m").unwrap();
        assert_eq!((got, by, &r), (key.clone(), admin.public().member_id(), &roster));
        assert!(receive(&member, &h, "t|2|m").is_err(), "bound to its epoch");
        let bare = wrap_key(&key, &member.public().boxk, "t|1|m").unwrap();
        assert!(receive(&member, &bare, "t|1|m").is_err(), "an unsigned wrap is not a hand-off");
        let mut json: serde_json::Value = serde_json::from_slice(&B64.decode(&h).unwrap()).unwrap();
        json["roster"]["admins"] = serde_json::json!(["someone-else"]);
        let edited = B64.encode(serde_json::to_vec(&json).unwrap());
        assert!(receive(&member, &edited, "t|1|m").is_err(), "the roster is signed too");
    }

    #[test]
    fn a_statement_is_only_good_from_its_signer_and_unchanged() {
        let (me, other) = (Identity::generate(), Identity::generate());
        let sig = sign_statement(&me, "my key is A");
        assert!(verify_statement(&me.public(), "my key is A", &sig));
        assert!(!verify_statement(&me.public(), "my key is B", &sig));
        assert!(!verify_statement(&other.public(), "my key is A", &sig));
        assert!(!verify_statement(&me.public(), "my key is A", "garbage"));
    }

    #[test]
    fn invite_links_round_trip_and_reject_other_text() {
        let secret = new_invite_secret();
        assert_eq!(secret.len(), 43);
        assert_eq!(invite_hash(&secret), invite_hash(&secret));
        assert_ne!(invite_hash(&secret), invite_hash(&new_invite_secret()));
        let link = invite_link(
            "https://team.example.com:8443/base",
            "abc123",
            &secret,
            "0123456789abcdef0123456789abcdef",
        );
        assert!(
            link.starts_with("orbital://join?server=https%3A%2F%2Fteam.example.com%3A8443%2Fbase&team=abc123&secret="),
            "{link}"
        );
        let p = parse_invite_link(&format!("  {link}\n")).unwrap();
        assert_eq!(
            p,
            InviteLink {
                server: "https://team.example.com:8443/base".into(),
                team: "abc123".into(),
                secret,
                by: "0123456789abcdef0123456789abcdef".into(),
            }
        );
        for bad in [
            "",
            "https://example.com",
            "orbital://join?server=x&team=y",
            "orbital://join?server=&team=y&secret=z",
            "orbital://join?server=%zz&team=y&secret=z",
            "orbital://join?nonsense",
        ] {
            assert!(parse_invite_link(bad).is_err(), "{bad}");
        }
    }
}
