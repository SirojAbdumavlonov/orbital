//! What the app and the team server say to each other. Everything is JSON; binary values
//! are standard base64 text.

use crate::crypto::PublicKeys;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Viewer < Member < Admin < Owner; the order is what permissions compare.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Viewer,
    Member,
    Admin,
    Owner,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Viewer => "viewer",
            Role::Member => "member",
            Role::Admin => "admin",
            Role::Owner => "owner",
        }
    }
    pub fn parse(s: &str) -> Option<Role> {
        Some(match s {
            "viewer" => Role::Viewer,
            "member" => Role::Member,
            "admin" => Role::Admin,
            "owner" => Role::Owner,
            _ => return None,
        })
    }
}

/// May `actor` change a member whose role is `current` to `new`? (Either may be absent: a
/// removal has no new role, an invite has no current one.) Owners may do anything; admins only
/// deal with members and viewers.
pub fn may_manage(actor: Role, current: Option<Role>, new: Option<Role>) -> bool {
    if actor < Role::Admin {
        return false;
    }
    let below = |r: Role| actor == Role::Owner || r < actor;
    current.is_none_or(below) && new.is_none_or(below)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemberState {
    /// Joined with an invite, waiting for an admin to confirm the fingerprint.
    Pending,
    Active,
    Removed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberInfo {
    pub id: String,
    pub name: String,
    pub role: Role,
    pub state: MemberState,
    pub keys: PublicKeys,
    pub joined_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WrappedKey {
    pub epoch: i64,
    /// Base64 of what `crypto::wrap_key` made.
    pub key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamInfo {
    pub id: String,
    pub name: String,
    pub epoch: i64,
    pub created_at: i64,
    /// Who is asking.
    pub me: String,
    pub my_role: Role,
    pub my_state: MemberState,
    /// Everyone but the removed; empty for a pending member.
    pub members: Vec<MemberInfo>,
    /// The team key for the current epoch, wrapped for the asker; absent while pending.
    pub wrapped_key: Option<WrappedKey>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateTeam {
    /// 32 lowercase hex characters, chosen by the creator so the first wrapped key can be
    /// bound to it (`crypto::new_team_id`).
    pub id: String,
    pub name: String,
    pub member_name: String,
    pub keys: PublicKeys,
    /// The first team key (epoch 1), wrapped for the creator.
    pub wrapped_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedTeam {
    pub team_id: String,
    pub member_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewInvite {
    /// `crypto::invite_hash` of the secret that goes in the link.
    pub secret_hash: String,
    pub role: Role,
    pub label: String,
    /// Unix seconds.
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InviteInfo {
    pub id: String,
    pub role: Role,
    pub label: String,
    pub expires_at: i64,
    pub used: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Join {
    /// The secret from the invite link.
    pub secret: String,
    pub member_name: String,
    pub keys: PublicKeys,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Joined {
    pub member_id: String,
    pub role: Role,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Approve {
    pub epoch: i64,
    pub wrapped_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetRole {
    pub role: Role,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RotatedRecord {
    pub id: String,
    /// The revision it had; the server writes `base_rev + 1`.
    pub base_rev: i64,
    pub blob: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rotate {
    /// Must be the team's epoch plus one.
    pub epoch: i64,
    /// A wrapped key for every active member, by member id.
    pub wrapped_keys: BTreeMap<String, String>,
    /// Every live record, sealed again for the new epoch.
    pub records: Vec<RotatedRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordPut {
    pub kind: String,
    /// The revision this edit started from; 0 for a new record.
    pub base_rev: i64,
    pub epoch: i64,
    pub blob: String,
    #[serde(default)]
    pub deleted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub id: String,
    pub kind: String,
    pub rev: i64,
    pub epoch: i64,
    pub blob: String,
    pub deleted: bool,
    pub updated_by: String,
    pub updated_at: i64,
    /// Position in the team's change order; what `Changes.cursor` counts.
    pub seq: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Changes {
    pub records: Vec<Record>,
    /// Ask for changes after this next time.
    pub cursor: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEventIn {
    /// Counts up per member; a repeat is ignored, so uploads can be retried.
    pub seq: i64,
    pub blob: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditBatch {
    pub epoch: i64,
    pub events: Vec<AuditEventIn>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditAccepted {
    pub accepted: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditRow {
    /// Cursor: ask for rows after this id.
    pub id: i64,
    pub member_id: String,
    pub seq: i64,
    pub epoch: i64,
    pub blob: String,
    pub received_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditPage {
    pub rows: Vec<AuditRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Removed {
    /// True when the team key should be rotated now (someone who held it is gone).
    pub rotate_needed: bool,
}

/// The body of every refusal.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorBody {
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<Record>,
}

/// Record kinds the app knows today.
pub const KINDS: [&str; 2] = ["server", "snippet"];

/// A kind is a short lowercase word.
pub fn valid_kind(k: &str) -> bool {
    !k.is_empty() && k.len() <= 24 && k.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
}

/// Record ids are what the app generates (UUIDs): letters, digits, `-`, `_`, at most 64.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owners_manage_anyone_and_admins_only_those_below() {
        assert!(may_manage(Role::Owner, Some(Role::Owner), Some(Role::Admin)));
        assert!(may_manage(Role::Owner, None, Some(Role::Owner)));
        assert!(may_manage(Role::Admin, Some(Role::Member), Some(Role::Viewer)));
        assert!(may_manage(Role::Admin, Some(Role::Viewer), None));
        assert!(!may_manage(Role::Admin, Some(Role::Admin), None), "an admin cannot remove an admin");
        assert!(!may_manage(Role::Admin, Some(Role::Member), Some(Role::Admin)), "or make one");
        assert!(
            !may_manage(Role::Admin, Some(Role::Owner), Some(Role::Member)),
            "or demote an owner"
        );
        assert!(!may_manage(Role::Member, Some(Role::Viewer), None));
        assert!(!may_manage(Role::Viewer, None, Some(Role::Viewer)));
    }

    #[test]
    fn roles_order_and_round_trip() {
        assert!(Role::Viewer < Role::Member && Role::Member < Role::Admin && Role::Admin < Role::Owner);
        for r in [Role::Viewer, Role::Member, Role::Admin, Role::Owner] {
            assert_eq!(Role::parse(r.as_str()), Some(r));
            assert_eq!(serde_json::to_string(&r).unwrap(), format!("\"{}\"", r.as_str()));
        }
        assert_eq!(Role::parse("root"), None);
    }

    #[test]
    fn kinds_and_ids_are_plain_words() {
        assert!(valid_kind("server") && valid_kind("snippet") && valid_kind("ssh_key"));
        assert!(!valid_kind("") && !valid_kind("Server") && !valid_kind("a b") && !valid_kind(&"x".repeat(25)));
        assert!(valid_id("3f2a9c0e-1b7d-4c55-9a10-0d3b6f1e2a77") && valid_id("a_b-C9"));
        assert!(!valid_id("") && !valid_id("../x") && !valid_id("a/b") && !valid_id(&"a".repeat(65)));
    }
}
