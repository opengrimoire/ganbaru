//! Invitation codes: issuing a code for a scope, redeeming one, the redemptions waiting for
//! approval, and approving or declining them.
//!
//! A code names no scope, so the issuing device keeps what it offers in the device-local
//! `collaboration_code_offers` table until the invitation that follows an approval reaches the
//! redeemer's mailbox, so a failed delivery is retried with the same invitation.
//! The redemption travels to the inviter's person mailbox, sealed to the card the code
//! carries, and only the device that issued the code takes it. Approving makes the redeemer a
//! contact and then issues an ordinary invitation through [`issue_invitation`], which checks
//! the invite capability, the anchor, and the grant again.

use super::commands::{capability_names, invitation_id_text, time_text};
use super::pass::{PassContext, deposit_to_address, sender_standing};
use super::scoped::{
    InvitationOffer, InvitingDevice, ScopeRequest, ScopeTarget, anchors_space, deliver_invitation,
    issue_invitation, parse_capabilities, require_capability,
};
use super::waiting::{self, WaitingEntry, WaitingLedger};
use super::{CollaborationError, CollaborationPass, emit_changed};
use crate::contacts::collaboration as records_store;
use crate::contacts::requests::{check_pinned_key, pinned_card};
use crate::contacts::store::{self as contact_store, ContactState, NewContact, TrustGrant};
use chrono::{DateTime, Utc};
use ganbaru_collaboration::limits::{MAX_INVITATION_LIFETIME_MS, MAX_TITLE_BYTES};
use ganbaru_collaboration::{
    CODE_ID_BYTES, CodeId, CodeRefusalReason, CodeState, CollaborationRecords, ContactAddress,
    INVITATION_ID_BYTES, InvitationCode, InvitationId, Redemption, SenderStanding, ShareableScopes,
    SignedInvitation, code_row, read_redemption, redemption_message, shows_name,
};
use ganbaru_contacts::{PersonKeyPair, PersonPublicKey, SignedCard, TrustKind};
use ganbaru_sync_contracts::mailbox::MailboxMessage;
use ganbaru_sync_contracts::{Capabilities, ScopeKind};
use ganbaru_sync_replica::service::SyncRuntime;
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};
use tauri::{AppHandle, Manager, Runtime, State};

/// How long every code is signed to last: an invitation's lifetime, the longest a code may last.
/// The expiry the person picks is kept on the issuing device and may end the code earlier.
const CODE_LIFETIME_MS: i64 = MAX_INVITATION_LIFETIME_MS;

/// A request to issue an invitation code for a scope.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateCodeRequest {
    scope: ScopeRequest,
    /// The scope's name as the redeemer sees it in the invitation that follows.
    title: String,
    capabilities: Vec<String>,
    access_ends_at: Option<String>,
    /// When the code stops being redeemable, at most an invitation's lifetime away; absent
    /// for that longest lifetime.
    #[serde(default)]
    expires_at: Option<String>,
}

/// A request to change the access an outstanding code offers. The access is kept on this
/// device, not in the code, so the code itself stays the same.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetCodeAccessRequest {
    code_id: String,
    capabilities: Vec<String>,
    /// The expiry that follows the new access when the code still has its level's default
    /// expiry; absent to keep the expiry. Kept within the code's signed expiry.
    #[serde(default)]
    expires_at: Option<String>,
}

/// A request to change when an unused code stops being redeemable. The expiry is kept on this
/// device within the longer one signed into the code, so the code itself stays the same.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetCodeExpiryRequest {
    code_id: String,
    /// As in [`CreateCodeRequest::expires_at`].
    #[serde(default)]
    expires_at: Option<String>,
}

/// An issued code: its id and the pasteable text to hand over.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IssuedCodeView {
    id: String,
    text: String,
    expires_at: Option<String>,
}

/// A pasted invitation code.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RedeemCodeRequest {
    text: String,
}

/// The inviter a redeemed code came from, as the redeemer sees it.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RedeemedCodeView {
    inviter_key: String,
    inviter_name: Option<String>,
    verification_code: String,
}

/// One redemption of a code this device issued, waiting for the person's decision, or approved
/// with its invitation not yet issued or not yet delivered.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PendingApprovalView {
    code_id: String,
    state: &'static str,
    redeemer_key: String,
    redeemer_name: Option<String>,
    verification_code: Option<String>,
    scope_kind: &'static str,
    root_key: String,
    title: String,
    /// The project the item belongs to on this device, when it is held here.
    project: Option<super::scoped::ScopeProjectView>,
    capabilities: Vec<&'static str>,
    access_ends_at: Option<String>,
    /// When the redemption arrived, `None` once it was approved.
    redeemed_at: Option<String>,
    /// The invitation an approval issued that has not reached the redeemer's mailbox, with
    /// its pasteable text; absent before the invitation is issued.
    #[serde(skip_serializing_if = "Option::is_none")]
    invitation: Option<UndeliveredInvitationView>,
}

/// An issued invitation still waiting for delivery, as the approvals list shows it.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UndeliveredInvitationView {
    id: String,
    expires_at: Option<String>,
    text: String,
}

/// A decision on one redemption.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CodeAnswerRequest {
    code_id: String,
    approve: bool,
}

/// The invitation an approval issued: whether it reached the redeemer's mailbox, and its
/// pasteable text when it did not.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeInvitationView {
    id: String,
    expires_at: Option<String>,
    delivered: bool,
    text: String,
}

/// A request naming the scope whose outstanding codes to list.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScopeCodesRequest {
    scope: ScopeRequest,
}

/// One outstanding code this device issued for a scope, as the issuing person sees it.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScopeCodeView {
    id: String,
    /// `issued` while it waits for a redemption, `redeemed` while the redemption waits for
    /// approval.
    state: &'static str,
    issued_at: String,
    /// When the code stops being redeemable, or, once redeemed, when its approval lapses.
    expires_at: String,
    /// The redeemer's card name once redeemed, when it is fit to show.
    redeemer_name: Option<String>,
    /// The access an approval grants, as this device keeps it.
    capabilities: Vec<&'static str>,
    /// The pasteable text while the code waits for a redemption, so its issuer can copy it
    /// again; absent once it was redeemed, when nobody else can use it.
    text: Option<String>,
}

/// A request to revoke one code.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RevokeCodeRequest {
    code_id: String,
}

/// What a code offers once its redemption is approved, as the issuing device keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CodeOffer {
    pub target: ScopeTarget,
    pub title: String,
    pub capabilities: Capabilities,
    pub access_end_ms: Option<i64>,
}

/// Parses a lowercase hex code id. Anything else is refused before any record is read.
pub(super) fn parse_code_id(text: &str) -> Result<CodeId, CollaborationError> {
    let invalid = || CollaborationError::InvalidRequest("the code id is malformed".into());
    if text.len() != CODE_ID_BYTES * 2
        || !text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(invalid());
    }
    let mut bytes = [0u8; CODE_ID_BYTES];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).map_err(|_| invalid())?;
    }
    Ok(CodeId::from_bytes(bytes))
}

/// The lowercase hex form of a code id.
pub(super) fn code_id_text(id: &CodeId) -> String {
    id.as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Refuses a title the invitation could not carry.
fn check_title(title: &str) -> Result<(), CollaborationError> {
    if title.trim().is_empty() || title.len() > MAX_TITLE_BYTES {
        return Err(CollaborationError::InvalidRequest(
            "the title is empty or too long".to_string(),
        ));
    }
    Ok(())
}

/// Keeps `offer` for the code `id`, which can be redeemed until `expires_at_ms` and approved
/// until `lapses_at_ms`.
pub(super) async fn save_offer(
    pool: &SqlitePool,
    id: &CodeId,
    offer: &CodeOffer,
    expires_at_ms: i64,
    lapses_at_ms: i64,
) -> Result<(), String> {
    sqlx::query(
        "INSERT INTO collaboration_code_offers
            (code_id, scope_kind, root_key, title, capabilities, access_end_ms, expires_at_ms,
             lapses_at_ms)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(id.as_bytes().as_slice())
    .bind(offer.target.kind.as_str())
    .bind(&offer.target.root_key)
    .bind(&offer.title)
    .bind(i64::from(offer.capabilities.bits()))
    .bind(offer.access_end_ms)
    .bind(expires_at_ms)
    .bind(lapses_at_ms)
    .execute(pool)
    .await
    .map_err(|error| format!("keep the code offer: {error}"))?;
    Ok(())
}

/// The offer kept for the code `id`, if it has not lapsed at `now_ms`. A row that no longer
/// parses is treated as absent.
pub(super) async fn load_offer(
    pool: &SqlitePool,
    id: &CodeId,
    now_ms: i64,
) -> Result<Option<CodeOffer>, String> {
    let row = sqlx::query(
        "SELECT scope_kind, root_key, title, capabilities, access_end_ms
         FROM collaboration_code_offers WHERE code_id = ? AND lapses_at_ms > ?",
    )
    .bind(id.as_bytes().as_slice())
    .bind(now_ms)
    .fetch_optional(pool)
    .await
    .map_err(|error| format!("read the code offer: {error}"))?;
    let Some(row) = row else { return Ok(None) };
    let kind: String = row.get("scope_kind");
    let bits: i64 = row.get("capabilities");
    let (Some(kind), Ok(bits)) = (ScopeKind::from_name(&kind), u32::try_from(bits)) else {
        return Ok(None);
    };
    Ok(Some(CodeOffer {
        target: ScopeTarget {
            kind,
            root_key: row.get("root_key"),
        },
        title: row.get("title"),
        capabilities: Capabilities::from_bits(bits),
        access_end_ms: row.get("access_end_ms"),
    }))
}

/// The expiry this device keeps for the code `id`, while its offer row is kept.
pub(super) async fn offer_expiry(pool: &SqlitePool, id: &CodeId) -> Result<Option<i64>, String> {
    sqlx::query_scalar("SELECT expires_at_ms FROM collaboration_code_offers WHERE code_id = ?")
        .bind(id.as_bytes().as_slice())
        .fetch_optional(pool)
        .await
        .map_err(|error| format!("read the code expiry: {error}"))
}

/// When a code whose kept expiry is `kept_ms` stops being redeemable: the kept expiry, never
/// past the `signed_ms` expiry signed into the code.
pub(super) fn code_deadline(kept_ms: i64, signed_ms: i64) -> i64 {
    kept_ms.min(signed_ms)
}

/// Whether the issued, unused code `record` with the kept expiry `kept_ms` still takes a
/// redemption at `now_ms`, judged by this device's clock when the redemption reaches it.
pub(super) fn code_redeemable(
    record: &ganbaru_collaboration::IssuedCode,
    kept_ms: i64,
    now_ms: i64,
) -> bool {
    matches!(record.state, CodeState::Issued)
        && now_ms < code_deadline(kept_ms, record.code.expires_at_ms)
}

/// Changes the kept expiry of the code `id` to `expires_at_ms`.
async fn store_offer_expiry(
    pool: &SqlitePool,
    id: &CodeId,
    expires_at_ms: i64,
) -> Result<(), CollaborationError> {
    sqlx::query("UPDATE collaboration_code_offers SET expires_at_ms = ? WHERE code_id = ?")
        .bind(expires_at_ms)
        .bind(id.as_bytes().as_slice())
        .execute(pool)
        .await
        .map_err(|error| CollaborationError::Failed(format!("change the code expiry: {error}")))?;
    Ok(())
}

/// The invitation the approval of code `id` issued, by id, while its offer row is kept.
pub(super) async fn offer_invitation(
    pool: &SqlitePool,
    id: &CodeId,
) -> Result<Option<InvitationId>, String> {
    let row = sqlx::query("SELECT invitation_id FROM collaboration_code_offers WHERE code_id = ?")
        .bind(id.as_bytes().as_slice())
        .fetch_optional(pool)
        .await
        .map_err(|error| format!("read the code offer: {error}"))?;
    let Some(bytes) = row.and_then(|row| row.get::<Option<Vec<u8>>, _>("invitation_id")) else {
        return Ok(None);
    };
    Ok(<[u8; INVITATION_ID_BYTES]>::try_from(bytes.as_slice())
        .ok()
        .map(InvitationId::from_bytes))
}

/// Records that the approval of code `id` issued `invitation`, and keeps the offer row until
/// the invitation expires so an undelivered invitation outlives the code's own lapse.
pub(super) async fn record_issued(
    pool: &SqlitePool,
    id: &CodeId,
    invitation: &SignedInvitation,
) -> Result<(), String> {
    sqlx::query(
        "UPDATE collaboration_code_offers
         SET invitation_id = ?, lapses_at_ms = max(lapses_at_ms, ?)
         WHERE code_id = ?",
    )
    .bind(invitation.invitation.id.as_bytes().as_slice())
    .bind(invitation.invitation.expires_at_ms)
    .bind(id.as_bytes().as_slice())
    .execute(pool)
    .await
    .map_err(|error| format!("record the issued invitation: {error}"))?;
    Ok(())
}

/// The invitation approving code `id` already issued, if it still waits for its invitee at
/// `now_ms`. An invitation recorded on the offer row is looked up by id. Without one, an open
/// invitation in the ledger to `redeemer` with exactly the offered title, capabilities, and
/// access end is taken and recorded, which covers an issue that was saved before the offer row
/// learned of it. An invitation that was accepted, withdrawn, or expired ends the offer.
async fn issued_invitation(
    pool: &SqlitePool,
    records: &CollaborationRecords,
    id: &CodeId,
    redeemer: &PersonPublicKey,
    offer: &CodeOffer,
    now_ms: i64,
) -> Result<Option<SignedInvitation>, CollaborationError> {
    if let Some(invitation_id) = offer_invitation(pool, id).await? {
        return match records.ledger.get(&invitation_id) {
            Some(record) if record.is_open(now_ms) => Ok(Some(record.invitation.clone())),
            _ => {
                drop_offer(pool, id, now_ms).await?;
                Err(CollaborationError::Refused(
                    "the invitation of this code was accepted, withdrawn, or expired".to_string(),
                ))
            }
        };
    }
    let found = records.ledger.records().find(|record| {
        let invitation = &record.invitation.invitation;
        record.is_open(now_ms)
            && invitation.invitee == *redeemer
            && invitation.title == offer.title
            && invitation.capabilities == offer.capabilities
            && invitation.access_end_ms == offer.access_end_ms
    });
    let Some(record) = found else {
        return Ok(None);
    };
    record_issued(pool, id, &record.invitation).await?;
    Ok(Some(record.invitation.clone()))
}

/// Forgets the offer of `id`, and every offer that lapsed by `now_ms`.
pub(super) async fn drop_offer(pool: &SqlitePool, id: &CodeId, now_ms: i64) -> Result<(), String> {
    sqlx::query("DELETE FROM collaboration_code_offers WHERE code_id = ? OR lapses_at_ms <= ?")
        .bind(id.as_bytes().as_slice())
        .bind(now_ms)
        .execute(pool)
        .await
        .map_err(|error| format!("forget the code offer: {error}"))?;
    Ok(())
}

/// The codes whose unlapsed offer at `now_ms` names `target`.
async fn scope_offer_ids(
    pool: &SqlitePool,
    target: &ScopeTarget,
    now_ms: i64,
) -> Result<Vec<CodeId>, String> {
    let rows = sqlx::query(
        "SELECT code_id FROM collaboration_code_offers
         WHERE scope_kind = ? AND root_key = ? AND lapses_at_ms > ?",
    )
    .bind(target.kind.as_str())
    .bind(&target.root_key)
    .bind(now_ms)
    .fetch_all(pool)
    .await
    .map_err(|error| format!("read the scope's code offers: {error}"))?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let bytes: Vec<u8> = row.get("code_id");
            <[u8; CODE_ID_BYTES]>::try_from(bytes.as_slice())
                .ok()
                .map(CodeId::from_bytes)
        })
        .collect())
}

/// The outstanding codes this device issued for `target` at `now_ms`: issued and unexpired,
/// or redeemed and still approvable. Codes issued on another device of the person are not
/// listed, because only the issuing device keeps what a code offers.
pub(super) async fn scope_codes(
    pool: &SqlitePool,
    target: &ScopeTarget,
    device_id: &str,
    now_ms: i64,
) -> Result<Vec<ScopeCodeView>, CollaborationError> {
    let ids = scope_offer_ids(pool, target, now_ms).await?;
    let records = records_store::load(pool).await?;
    let mut views = Vec::new();
    let mut ordered = Vec::new();
    for id in ids {
        if let Some(record) = records.codes.records().find(|record| record.code.id == id) {
            ordered.push((record.code.issued_at_ms, id));
        }
    }
    ordered.sort();
    for (_, id) in ordered {
        if !records.issued_code_here(&id, device_id) {
            continue;
        }
        let Some(record) = records.codes.records().find(|record| record.code.id == id) else {
            continue;
        };
        let Some(kept_ms) = offer_expiry(pool, &id).await? else {
            continue;
        };
        if !record.is_open(now_ms) {
            continue;
        }
        if matches!(record.state, CodeState::Issued) && !code_redeemable(record, kept_ms, now_ms) {
            continue;
        }
        let (state, ends_ms, redeemer_name) = match &record.state {
            CodeState::Issued => (
                "issued",
                code_deadline(kept_ms, record.code.expires_at_ms),
                None,
            ),
            CodeState::Redeemed {
                redeemer,
                redeemed_at_ms,
            } => {
                let name = &redeemer.card.display_name;
                (
                    "redeemed",
                    redeemed_at_ms.saturating_add(MAX_INVITATION_LIFETIME_MS),
                    shows_name(name).then(|| name.clone()),
                )
            }
            _ => continue,
        };
        let (Some(issued_at), Some(expires_at)) =
            (time_text(record.code.issued_at_ms), time_text(ends_ms))
        else {
            continue;
        };
        let Some(offer) = load_offer(pool, &id, now_ms).await? else {
            continue;
        };
        let text = matches!(record.state, CodeState::Issued).then(|| record.code.to_text());
        views.push(ScopeCodeView {
            id: code_id_text(&id),
            state,
            issued_at,
            expires_at,
            redeemer_name,
            capabilities: capability_names(offer.capabilities),
            text,
        });
    }
    Ok(views)
}

/// Revokes code `id`, which this device issued, while it waits for a redemption or for
/// approval, and forgets its offer. Returns the card of the redeemer that was waiting for
/// approval, who is told the code was revoked. A redemption that arrives later finds a revoked
/// code and is answered the same way. An approved code is not revoked here: the invitation it
/// led to is withdrawn from the scope's access view like any other.
pub(super) async fn revoke_code(
    pool: &SqlitePool,
    device_id: &str,
    id: &CodeId,
    now_ms: i64,
) -> Result<Option<SignedCard>, CollaborationError> {
    let mut records = records_store::load(pool).await?;
    if !records.issued_code_here(id, device_id) {
        return Err(CollaborationError::Refused(
            "the code is unknown or was issued on another device".to_string(),
        ));
    }
    let redeemer = records
        .codes
        .revoke(id)
        .map_err(|_| CollaborationError::Refused("the code is no longer outstanding".into()))?;
    save_code_state(pool, &records, id, device_id).await?;
    drop_offer(pool, id, now_ms).await?;
    Ok(redeemer)
}

/// Saves `records` and refuses unless the row of code `id` was written, so the effect the new
/// state stands for goes out only after a save that recorded it.
async fn save_code_state(
    pool: &SqlitePool,
    records: &CollaborationRecords,
    id: &CodeId,
    device_id: &str,
) -> Result<(), CollaborationError> {
    let record = records
        .codes
        .records()
        .find(|record| record.code.id == *id)
        .ok_or_else(|| CollaborationError::Failed("the code record disappeared".to_string()))?;
    let key = code_row(record, device_id).key;
    let written = records_store::save(pool, records).await?;
    if !written.contains(&key) {
        return Err(CollaborationError::Refused(
            "another device of this person answered the code first".to_string(),
        ));
    }
    Ok(())
}

/// Revokes in `records` every unused code this device issued whose kept expiry passed by
/// `now_ms` while its signed expiry has not, so it stops counting toward the open code limit.
/// The caller saves `records`.
async fn revoke_expired_codes(
    pool: &SqlitePool,
    records: &mut CollaborationRecords,
    device_id: &str,
    now_ms: i64,
) -> Result<(), CollaborationError> {
    let mut expired = Vec::new();
    for record in records.codes.records() {
        let id = record.code.id;
        if !matches!(record.state, CodeState::Issued)
            || !record.is_open(now_ms)
            || !records.issued_code_here(&id, device_id)
        {
            continue;
        }
        let Some(kept_ms) = offer_expiry(pool, &id).await? else {
            continue;
        };
        if !code_redeemable(record, kept_ms, now_ms) {
            expired.push(id);
        }
    }
    for id in expired {
        records
            .codes
            .revoke(&id)
            .map_err(|error| CollaborationError::Failed(error.to_string()))?;
    }
    Ok(())
}

/// Issues a code for `offer` carrying `own_card`, redeemable for `lifetime_ms`, after the same
/// checks an invitation gets: a mailbox on this device, the invite capability within the
/// caller's own access, and this device anchoring the space. The code is signed for the longest
/// lifetime and `lifetime_ms` is kept on this device, so its expiry can change without a new
/// code.
pub(super) async fn create_code(
    pool: &SqlitePool,
    person: &PersonKeyPair,
    own_card: &SignedCard,
    device_id: &str,
    offer: &CodeOffer,
    lifetime_ms: i64,
    now_ms: i64,
) -> Result<InvitationCode, CollaborationError> {
    super::mailbox::require(pool).await?;
    check_title(&offer.title)?;
    let own = person.public_key();
    let caller =
        require_capability(pool, &offer.target, &own, Capabilities::INVITE, now_ms).await?;
    if !caller.member.capabilities.grants(offer.capabilities) {
        return Err(CollaborationError::NotPermitted(
            "a code cannot offer more than this person's own access".to_string(),
        ));
    }
    if !anchors_space(pool, &caller.space).await? {
        return Err(CollaborationError::Refused(
            "codes for this scope are issued on the device that anchors it".to_string(),
        ));
    }
    let mut records = records_store::load(pool).await?;
    revoke_expired_codes(pool, &mut records, device_id, now_ms).await?;
    let code = records
        .codes
        .issue(own_card, person, CODE_LIFETIME_MS, now_ms)
        .map_err(|error| CollaborationError::Refused(error.to_string()))?;
    records.code_issuers.insert(code.id, device_id.to_string());
    // The offer comes first: a code whose records save fails leaves an offer that lapses, never
    // a code that cannot say what it offers.
    let expires_at_ms = code_deadline(now_ms.saturating_add(lifetime_ms), code.expires_at_ms);
    let lapses_at_ms = code
        .expires_at_ms
        .saturating_add(MAX_INVITATION_LIFETIME_MS);
    save_offer(pool, &code.id, offer, expires_at_ms, lapses_at_ms).await?;
    save_code_state(pool, &records, &code.id, device_id).await?;
    Ok(code)
}

/// A code expiry in RFC 3339 form, in Unix milliseconds.
fn parse_expiry_time(text: &str) -> Result<i64, CollaborationError> {
    DateTime::parse_from_rfc3339(text)
        .map(|time| time.timestamp_millis())
        .map_err(|_| CollaborationError::InvalidRequest("the code expiry is malformed".into()))
}

/// How long a code asked to expire at `expires_at` lasts from `now_ms`: the longest lifetime
/// when no expiry is named, refused when the expiry has passed or lies past that lifetime.
pub(super) fn code_lifetime(
    expires_at: Option<&str>,
    now_ms: i64,
) -> Result<i64, CollaborationError> {
    let Some(text) = expires_at else {
        return Ok(CODE_LIFETIME_MS);
    };
    let end = parse_expiry_time(text)?;
    let lifetime = end.saturating_sub(now_ms);
    if lifetime <= 0 {
        return Err(CollaborationError::InvalidRequest(
            "the code expiry has passed".to_string(),
        ));
    }
    if lifetime > CODE_LIFETIME_MS {
        return Err(CollaborationError::InvalidRequest(
            "a code expires within an invitation's lifetime".to_string(),
        ));
    }
    Ok(lifetime)
}

/// The record of code `id` when this device issued it and it is still outstanding at
/// `now_ms`, with the offer it keeps; refused otherwise. An unused code is outstanding until
/// its kept expiry.
async fn outstanding_code<'a>(
    pool: &SqlitePool,
    records: &'a CollaborationRecords,
    device_id: &str,
    id: &CodeId,
    now_ms: i64,
) -> Result<(&'a ganbaru_collaboration::IssuedCode, CodeOffer), CollaborationError> {
    let gone = || CollaborationError::Refused("the code is no longer outstanding".into());
    if !records.issued_code_here(id, device_id) {
        return Err(CollaborationError::Refused(
            "the code is unknown or was issued on another device".to_string(),
        ));
    }
    let record = records
        .codes
        .records()
        .find(|record| record.code.id == *id && record.is_open(now_ms))
        .ok_or_else(gone)?;
    let offer = load_offer(pool, id, now_ms).await?.ok_or_else(gone)?;
    let kept_ms = offer_expiry(pool, id).await?.ok_or_else(gone)?;
    if matches!(record.state, CodeState::Issued) && !code_redeemable(record, kept_ms, now_ms) {
        return Err(gone());
    }
    Ok((record, offer))
}

/// The expiry to keep for `record` when `expires_at_ms` is asked for: refused before the code
/// was issued, and held within the expiry signed into the code.
fn kept_expiry(
    record: &ganbaru_collaboration::IssuedCode,
    expires_at_ms: i64,
) -> Result<i64, CollaborationError> {
    if expires_at_ms <= record.code.issued_at_ms {
        return Err(CollaborationError::InvalidRequest(
            "a code expires after it was issued".to_string(),
        ));
    }
    Ok(code_deadline(expires_at_ms, record.code.expires_at_ms))
}

/// Changes the access the outstanding code `id` offers to `capabilities`, within the access
/// `own` holds and while `own` may still invite, and its kept expiry to `expires_at_ms` when
/// given, as when the code follows its level's default expiry. The code stays the same, since
/// both are kept on this device and checked again when a redemption arrives or is approved.
pub(super) async fn set_code_access(
    pool: &SqlitePool,
    own: &PersonPublicKey,
    device_id: &str,
    id: &CodeId,
    capabilities: Capabilities,
    expires_at_ms: Option<i64>,
    now_ms: i64,
) -> Result<(), CollaborationError> {
    let records = records_store::load(pool).await?;
    let (record, offer) = outstanding_code(pool, &records, device_id, id, now_ms).await?;
    let caller = require_capability(pool, &offer.target, own, Capabilities::INVITE, now_ms).await?;
    if !caller.member.capabilities.grants(capabilities) {
        return Err(CollaborationError::NotPermitted(
            "a code cannot offer more than this person's own access".to_string(),
        ));
    }
    let expiry = match expires_at_ms {
        Some(_) if !matches!(record.state, CodeState::Issued) => {
            return Err(CollaborationError::Refused(
                "someone already used the code, so its expiry no longer changes".to_string(),
            ));
        }
        Some(expires_at_ms) => Some(kept_expiry(record, expires_at_ms)?),
        None => None,
    };
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| CollaborationError::Failed(format!("begin the code change: {error}")))?;
    sqlx::query("UPDATE collaboration_code_offers SET capabilities = ? WHERE code_id = ?")
        .bind(i64::from(capabilities.bits()))
        .bind(id.as_bytes().as_slice())
        .execute(&mut *transaction)
        .await
        .map_err(|error| CollaborationError::Failed(format!("change the code offer: {error}")))?;
    if let Some(expiry) = expiry {
        sqlx::query("UPDATE collaboration_code_offers SET expires_at_ms = ? WHERE code_id = ?")
            .bind(expiry)
            .bind(id.as_bytes().as_slice())
            .execute(&mut *transaction)
            .await
            .map_err(|error| {
                CollaborationError::Failed(format!("change the code expiry: {error}"))
            })?;
    }
    transaction
        .commit()
        .await
        .map_err(|error| CollaborationError::Failed(format!("save the code change: {error}")))
}

/// Changes when the unused code `id` stops being redeemable to `expires_at_ms`, held within the
/// expiry signed into it. The code stays the same: the expiry is kept on this device and a
/// redemption that reaches it later is refused.
pub(super) async fn set_code_expiry(
    pool: &SqlitePool,
    device_id: &str,
    id: &CodeId,
    expires_at_ms: i64,
    now_ms: i64,
) -> Result<(), CollaborationError> {
    let records = records_store::load(pool).await?;
    let (record, _) = outstanding_code(pool, &records, device_id, id, now_ms).await?;
    if !matches!(record.state, CodeState::Issued) {
        return Err(CollaborationError::Refused(
            "someone already used the code, so its expiry no longer changes".to_string(),
        ));
    }
    store_offer_expiry(pool, id, kept_expiry(record, expires_at_ms)?).await
}

/// Makes the verified `card` an active contact unless it already is one, under the given
/// invitation trust and no message trust. A blocked person is refused, an existing contact
/// keeps the trust the person gave it, and a card whose encryption key differs from the pinned
/// one is refused.
pub(super) async fn adopt_card_contact(
    pool: &SqlitePool,
    card: &SignedCard,
    invite_trust: TrustKind,
    now: DateTime<Utc>,
) -> Result<(), CollaborationError> {
    let key = card.card.public_key;
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| CollaborationError::Failed(format!("begin the contact save: {error}")))?;
    let existing = contact_store::contact_by_key(&mut *transaction, &key.to_text()).await?;
    match existing
        .as_ref()
        .and_then(|row| ContactState::parse(&row.state))
    {
        Some(ContactState::Blocked) => {
            return Err(CollaborationError::Refused(
                "this person is blocked".to_string(),
            ));
        }
        Some(ContactState::Active) => {
            let pinned = pinned_card(&mut *transaction, &key).await?;
            check_pinned_key(card, pinned.as_ref()).map_err(CollaborationError::Refused)?;
            return Ok(());
        }
        _ => {}
    }
    let pinned = pinned_card(&mut *transaction, &key).await?;
    check_pinned_key(card, pinned.as_ref()).map_err(CollaborationError::Refused)?;
    let card_text = card.text();
    let stored = contact_store::upsert_active_contact(
        &mut *transaction,
        NewContact {
            public_key: &key.to_text(),
            display_name: &card.card.display_name,
            color: card.card.color,
            card: Some(&card_text),
        },
        &TrustGrant::new(invite_trust, now),
        &TrustGrant::new(TrustKind::NotAllowed, now),
        now,
    )
    .await?;
    if !stored {
        return Err(CollaborationError::Refused(
            "this person is blocked".to_string(),
        ));
    }
    transaction
        .commit()
        .await
        .map_err(|error| CollaborationError::Failed(format!("save the contact: {error}")))
}

/// A code redeemed on this device: what the person sees, and the trace that lists it as
/// waiting until the inviter answers.
pub(super) struct Redeemed {
    pub(super) view: RedeemedCodeView,
    pub(super) code_id: String,
    pub(super) waiting: WaitingEntry,
}

/// The typed refusal of a code the redeemer cannot use: past its expiry or their own.
fn redemption_refusal(error: ganbaru_collaboration::CollaborationError) -> CollaborationError {
    match error {
        ganbaru_collaboration::CollaborationError::Expired => {
            CollaborationError::CodeExpired(error.to_string())
        }
        ganbaru_collaboration::CollaborationError::NamesOwner => {
            CollaborationError::OwnCode(error.to_string())
        }
        other => CollaborationError::Refused(other.to_string()),
    }
}

/// Redeems the code `text` as `person` with `own_card`: the inviter becomes a contact allowed
/// one invitation, so the invitation that follows an approval is presented and its acceptance
/// can be sent, and the signed redemption goes to the mailbox the code's card names. A code in
/// `waiting`, which this device already redeemed, is refused before anything is sent.
pub(super) async fn redeem_code(
    pool: &SqlitePool,
    person: &PersonKeyPair,
    own_card: &SignedCard,
    text: &str,
    waiting: &WaitingLedger,
    now: DateTime<Utc>,
) -> Result<Redeemed, CollaborationError> {
    let now_ms = now.timestamp_millis();
    let code = InvitationCode::from_text(text.trim())
        .map_err(|error| CollaborationError::InvalidCode(error.to_string()))?;
    let code_id = code_id_text(&code.id);
    let redemption =
        Redemption::create(&code, own_card, person, now_ms).map_err(redemption_refusal)?;
    if waiting.holds(&code_id, now_ms) {
        return Err(CollaborationError::CodeAlreadyUsed(
            "this device already redeemed the code".to_string(),
        ));
    }
    let inviter = code.inviter();
    let address = ContactAddress::from_card(&code.inviter_card, &inviter, None)
        .map_err(|error| CollaborationError::Refused(error.to_string()))?;
    adopt_card_contact(pool, &code.inviter_card, TrustKind::Once, now).await?;
    let message = redemption_message(&redemption, now_ms)
        .map_err(|error| CollaborationError::Failed(error.to_string()))?;
    deposit_to_address(person, &address, &message)
        .await
        .map_err(CollaborationError::RelayUnavailable)?;
    let name = &code.inviter_card.card.display_name;
    let inviter_name = shows_name(name).then(|| name.clone());
    let records = records_store::load(pool).await?;
    Ok(Redeemed {
        waiting: waiting::entry_for(&records, &inviter, inviter_name.clone(), now_ms),
        view: RedeemedCodeView {
            inviter_key: inviter.to_text(),
            inviter_name,
            verification_code: code.inviter_card.verification_code(),
        },
        code_id,
    })
}

/// Why a redemption that reached this person at `received_at_ms` is answered with a refusal,
/// when it is: it presents the code's token and the code had expired by then, or it was revoked.
/// A code revoked when it stopped counting toward the open code limit is answered as expired.
async fn late_refusal_reason(
    pool: &SqlitePool,
    records: &CollaborationRecords,
    redemption: &Redemption,
    received_at_ms: i64,
) -> Result<Option<CodeRefusalReason>, String> {
    let Some(record) = records.codes.held_code(redemption) else {
        return Ok(None);
    };
    let revoked = match record.state {
        CodeState::Issued => false,
        CodeState::Revoked => true,
        _ => return Ok(None),
    };
    let signed_ms = record.code.expires_at_ms;
    // An offer row that is gone lapsed after the code expired, so the signed expiry stands in.
    let kept_ms = offer_expiry(pool, &record.code.id)
        .await?
        .unwrap_or(signed_ms);
    if received_at_ms >= code_deadline(kept_ms, signed_ms) {
        Ok(Some(CodeRefusalReason::Expired))
    } else if revoked {
        Ok(Some(CodeRefusalReason::Revoked))
    } else {
        Ok(None)
    }
}

/// Takes a redemption of a code this device issued, which reached this person at
/// `received_at_ms`, and holds it for the person's approval. The code's expiry is judged at
/// that time, so a redemption the relay stored in time counts even when this device polls it
/// later. A redemption of a code this device revoked, or that had expired by then, is answered
/// with a refusal saying which when it presents the code's token. A redemption from a blocked
/// sender, of a code issued elsewhere or with no kept offer, or one the code book refuses is
/// logged and dropped.
pub(super) async fn receive_redemption(
    context: &PassContext<'_>,
    message: &MailboxMessage,
    received_at_ms: i64,
) -> Result<bool, String> {
    let now_ms = context.now.timestamp_millis();
    let redemption = match read_redemption(message, now_ms) {
        Ok(redemption) if redemption.inviter == context.identity.public_key => redemption,
        Ok(_) => {
            eprintln!("collaboration: redemption names another inviter");
            return Ok(false);
        }
        Err(error) => {
            eprintln!("collaboration: redemption refused: {error}");
            return Ok(false);
        }
    };
    if sender_standing(context.pool, &message.sender).await? == SenderStanding::Blocked {
        return Ok(false);
    }
    let mut records = records_store::load(context.pool).await?;
    let id = redemption.code_id;
    if !records.issued_code_here(&id, context.device_id) {
        eprintln!("collaboration: the redeemed code was not issued on this device");
        return Ok(false);
    }
    if let Some(reason) =
        late_refusal_reason(context.pool, &records, &redemption, received_at_ms).await?
    {
        context.code_refusals.queue(
            id,
            &redemption.redeemer_card,
            refusal::RefusalCause::LateRedemption,
            reason,
        );
        return Ok(false);
    }
    if load_offer(context.pool, &id, now_ms).await?.is_none() {
        eprintln!("collaboration: the redeemed code has no offer on this device");
        return Ok(false);
    }
    let Some(kept_ms) = offer_expiry(context.pool, &id).await? else {
        eprintln!("collaboration: the redeemed code has no offer on this device");
        return Ok(false);
    };
    // The redeemer's clock is not trusted, so expiry is judged by when the relay stored the
    // redemption, which is never later than this device's clock and never past the signed
    // expiry.
    let expired = records
        .codes
        .records()
        .find(|record| record.code.id == id)
        .is_some_and(|record| {
            matches!(record.state, CodeState::Issued)
                && !code_redeemable(record, kept_ms, received_at_ms)
        });
    if expired {
        eprintln!("collaboration: the redeemed code expired");
        return Ok(false);
    }
    if let Err(error) = records.codes.redeem(&redemption, received_at_ms) {
        eprintln!("collaboration: redemption refused: {error}");
        return Ok(false);
    }
    match save_code_state(context.pool, &records, &id, context.device_id).await {
        Ok(()) => Ok(true),
        Err(CollaborationError::Refused(reason)) => {
            eprintln!("collaboration: {reason}");
            Ok(false)
        }
        Err(error) => Err(format!("{error:?}")),
    }
}

/// The redemptions of codes this device issued that wait for a decision, and the approved ones
/// whose invitation is not yet issued or not yet delivered, limited to scopes where the person may still invite.
pub(super) async fn pending_approvals(
    pool: &SqlitePool,
    own: &PersonPublicKey,
    device_id: &str,
    now_ms: i64,
) -> Result<Vec<PendingApprovalView>, CollaborationError> {
    let records = records_store::load(pool).await?;
    let mut views = Vec::new();
    for record in records.codes.records() {
        let id = record.code.id;
        if !records.issued_code_here(&id, device_id) {
            continue;
        }
        let (state, redeemer, card, redeemed_at_ms) = match &record.state {
            CodeState::Redeemed {
                redeemer,
                redeemed_at_ms,
            } if record.is_open(now_ms) => (
                "redeemed",
                redeemer.card.public_key,
                Some(redeemer.as_ref()),
                Some(*redeemed_at_ms),
            ),
            CodeState::Approved { redeemer } => ("approved", *redeemer, None, None),
            _ => continue,
        };
        let Some(offer) = load_offer(pool, &id, now_ms).await? else {
            continue;
        };
        let invitation = match offer_invitation(pool, &id).await? {
            None => None,
            Some(invitation_id) => match records.ledger.get(&invitation_id) {
                Some(issued) if issued.is_open(now_ms) => Some(UndeliveredInvitationView {
                    id: invitation_id_text(&invitation_id),
                    expires_at: time_text(issued.invitation.invitation.expires_at_ms),
                    text: issued.invitation.to_text(),
                }),
                _ => continue,
            },
        };
        if require_capability(pool, &offer.target, own, Capabilities::INVITE, now_ms)
            .await
            .is_err()
        {
            continue;
        }
        let access_ends_at = offer.access_end_ms.map(time_text);
        let Some(access_ends_at) = access_ends_at.map_or(Some(None), |text| text.map(Some)) else {
            continue;
        };
        let redeemer_name = match card {
            Some(card) => {
                let name = &card.card.display_name;
                shows_name(name).then(|| name.clone())
            }
            None => contact_store::known_person_name(pool, &redeemer).await?,
        };
        let project = super::scoped::scope_project(pool, offer.target.kind, &offer.target.root_key)
            .await
            .map_err(CollaborationError::Failed)?;
        views.push(PendingApprovalView {
            code_id: code_id_text(&id),
            state,
            redeemer_key: redeemer.to_text(),
            redeemer_name,
            verification_code: card.map(SignedCard::verification_code),
            scope_kind: offer.target.kind.as_str(),
            root_key: offer.target.root_key,
            title: offer.title,
            project,
            capabilities: capability_names(offer.capabilities),
            access_ends_at,
            redeemed_at: redeemed_at_ms.and_then(time_text),
            invitation,
        });
    }
    Ok(views)
}

/// What a decision on a redemption leaves to do.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum CodeDecision {
    /// The redemption was declined, or an approval was dismissed; nothing follows. Dismissing
    /// an approval whose invitation was issued leaves that invitation pending, to be withdrawn
    /// from the scope's access view like any other.
    Closed,
    /// The redemption is approved and saved: an invitation to `redeemer` under `offer` follows.
    Invite {
        redeemer: PersonPublicKey,
        offer: CodeOffer,
    },
    /// The approval already issued `invitation`, which still waits for its invitee: it is
    /// delivered again and never issued twice.
    Deliver { invitation: Box<SignedInvitation> },
}

/// Records the decision on the redemption of code `id`. Approving makes the redeemer a contact
/// that may not message or invite, then saves the approved state, and only a save that wrote it
/// leads to an invitation. An approved code is answered again with the invitation it already
/// issued, or with the same invitation to follow when the issue failed, so both a failed issue
/// and a failed delivery can be retried without a second admission.
pub(super) async fn decide(
    pool: &SqlitePool,
    own: &PersonPublicKey,
    device_id: &str,
    id: &CodeId,
    approve: bool,
    now: DateTime<Utc>,
) -> Result<CodeDecision, CollaborationError> {
    let now_ms = now.timestamp_millis();
    let offer = load_offer(pool, id, now_ms)
        .await?
        .ok_or_else(|| CollaborationError::Refused("no redemption waits on this code".into()))?;
    require_capability(pool, &offer.target, own, Capabilities::INVITE, now_ms).await?;
    let mut records = records_store::load(pool).await?;
    if !records.issued_code_here(id, device_id) {
        return Err(CollaborationError::Refused(
            "the code was issued on another device".to_string(),
        ));
    }
    let state = records
        .codes
        .records()
        .find(|record| record.code.id == *id)
        .map(|record| record.state.clone())
        .ok_or_else(|| CollaborationError::Refused("unknown code".to_string()))?;
    match (state, approve) {
        (CodeState::Redeemed { .. }, false) => {
            records
                .codes
                .decline(id)
                .map_err(|error| CollaborationError::Refused(error.to_string()))?;
            save_code_state(pool, &records, id, device_id).await?;
            drop_offer(pool, id, now_ms).await?;
            Ok(CodeDecision::Closed)
        }
        (CodeState::Redeemed { .. }, true) => {
            let card = records
                .codes
                .approve(id, now_ms)
                .map_err(|error| CollaborationError::Refused(error.to_string()))?;
            adopt_card_contact(pool, &card, TrustKind::NotAllowed, now).await?;
            save_code_state(pool, &records, id, device_id).await?;
            Ok(CodeDecision::Invite {
                redeemer: card.card.public_key,
                offer,
            })
        }
        (CodeState::Approved { redeemer }, true) => {
            match issued_invitation(pool, &records, id, &redeemer, &offer, now_ms).await? {
                Some(invitation) => Ok(CodeDecision::Deliver {
                    invitation: Box::new(invitation),
                }),
                None => Ok(CodeDecision::Invite { redeemer, offer }),
            }
        }
        (CodeState::Approved { .. }, false) => {
            drop_offer(pool, id, now_ms).await?;
            Ok(CodeDecision::Closed)
        }
        _ => Err(CollaborationError::Refused(
            "no redemption waits on this code".to_string(),
        )),
    }
}

/// The invitation an approval issued or found, and whether it reached the redeemer's mailbox.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct ApprovedInvitation {
    pub invitation: SignedInvitation,
    pub delivered: bool,
}

/// Decides on the redemption of code `id` and, for an approval, issues the invitation with
/// `issue` unless the approval already issued one, records it on the offer row before anything
/// leaves, and delivers it with `deliver`. The offer row, and with it the pasteable invitation,
/// is kept until a delivery succeeds; the mailbox pass retries it meanwhile.
#[allow(clippy::too_many_arguments)]
pub(super) async fn approve_redemption(
    pool: &SqlitePool,
    own: &PersonPublicKey,
    device_id: &str,
    id: &CodeId,
    approve: bool,
    now: DateTime<Utc>,
    issue: impl AsyncFnOnce(PersonPublicKey, CodeOffer) -> Result<SignedInvitation, CollaborationError>,
    deliver: impl AsyncFnOnce(&SignedInvitation) -> bool,
) -> Result<Option<ApprovedInvitation>, CollaborationError> {
    let now_ms = now.timestamp_millis();
    let invitation = match decide(pool, own, device_id, id, approve, now).await? {
        CodeDecision::Closed => return Ok(None),
        CodeDecision::Deliver { invitation } => *invitation,
        CodeDecision::Invite { redeemer, offer } => {
            let invitation = issue(redeemer, offer).await?;
            record_issued(pool, id, &invitation).await?;
            invitation
        }
    };
    let delivered = deliver(&invitation).await;
    if delivered {
        drop_offer(pool, id, now_ms).await?;
    }
    Ok(Some(ApprovedInvitation {
        invitation,
        delivered,
    }))
}

/// Delivers again every invitation an approval on this device issued that has not reached
/// its invitee, and forgets the offers whose invitation was delivered, accepted, withdrawn,
/// or expired. Returns whether any offer was forgotten.
pub(super) async fn redeliver_invitations(context: &PassContext<'_>) -> Result<bool, String> {
    let now_ms = context.now.timestamp_millis();
    let rows = sqlx::query(
        "SELECT code_id FROM collaboration_code_offers
         WHERE invitation_id IS NOT NULL AND lapses_at_ms > ?",
    )
    .bind(now_ms)
    .fetch_all(context.pool)
    .await
    .map_err(|error| format!("read the undelivered invitations: {error}"))?;
    if rows.is_empty() {
        return Ok(false);
    }
    let records = records_store::load(context.pool).await?;
    let mut changed = false;
    for row in rows {
        let bytes: Vec<u8> = row.get("code_id");
        let Ok(bytes) = <[u8; CODE_ID_BYTES]>::try_from(bytes.as_slice()) else {
            continue;
        };
        let id = CodeId::from_bytes(bytes);
        if !records.issued_code_here(&id, context.device_id) {
            continue;
        }
        let Some(invitation_id) = offer_invitation(context.pool, &id).await? else {
            continue;
        };
        let delivered = match records.ledger.get(&invitation_id) {
            Some(record) if record.is_open(now_ms) => {
                deliver_invitation(context.pool, context.key, &record.invitation, now_ms).await
            }
            _ => true,
        };
        if delivered {
            drop_offer(context.pool, &id, now_ms).await?;
            changed = true;
        }
    }
    Ok(changed)
}

/// This desktop as the inviter, built from the person key, the vault's sync device keys, and
/// the pairing identity, as the invitation command builds it.
async fn inviting_device<R: Runtime>(
    app: &AppHandle<R>,
    person: &PersonKeyPair,
    vault_id: &str,
    now_ms: i64,
) -> Result<(ganbaru_sync_contracts::DeviceKeyPair, InvitingParts), CollaborationError> {
    let (device, encryption_key) = crate::sync::accepting_device_keys(app, vault_id).await?;
    let (device_id, tls) = app
        .state::<crate::sync::lan::pairing::PairingManager>()
        .identity()?;
    let certificate = super::commands::desktop_certificate(
        person,
        device_id,
        &device,
        tls.certificate.as_ref(),
        encryption_key,
        now_ms,
    )?;
    let endpoints = crate::sync::lan::sync_listener_endpoints(app)?;
    Ok((
        device,
        InvitingParts {
            certificate,
            endpoints,
        },
    ))
}

/// The certificate and endpoints of [`InvitingDevice`], which borrows the device key.
struct InvitingParts {
    certificate: ganbaru_sync_contracts::SignedDeviceCertificate,
    endpoints: Vec<String>,
}

pub(super) fn own_device_id<R: Runtime>(app: &AppHandle<R>) -> Result<String, CollaborationError> {
    Ok(app
        .state::<crate::sync::lan::pairing::PairingManager>()
        .device_id()?)
}

pub(super) fn person_key(
    identity: &crate::contacts::identity::LocalIdentity,
) -> Result<&PersonKeyPair, CollaborationError> {
    identity
        .signing_key()
        .map_err(|error| CollaborationError::KeyUnavailable(error.into_message()))
}

pub(super) async fn load_identity<R: Runtime>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
) -> Result<crate::contacts::identity::LocalIdentity, CollaborationError> {
    crate::contacts::identity::load_identity(app, pool)
        .await?
        .ok_or_else(|| CollaborationError::KeyUnavailable("no person identity".to_string()))
}

async fn own_card<R: Runtime>(
    app: &AppHandle<R>,
    identity: &crate::contacts::identity::LocalIdentity,
) -> Result<SignedCard, CollaborationError> {
    crate::contacts::card::sign_local_card(app, identity)
        .await
        .map_err(|error| CollaborationError::Failed(error.into_message()))
}

/// Issues an invitation code for the scope. Only the desktop that polls the person mailbox and
/// anchors the space issues, since only it takes the redemption and issues the invitation.
#[tauri::command]
pub async fn collaboration_create_code<R: Runtime>(
    app: AppHandle<R>,
    request: CreateCodeRequest,
) -> Result<IssuedCodeView, CollaborationError> {
    let target = ScopeTarget::parse(&request.scope)?;
    let capabilities = parse_capabilities(&request.capabilities)?;
    let now_ms = Utc::now().timestamp_millis();
    let access_end_ms = super::scoped::parse_access_end(request.access_ends_at.as_deref(), now_ms)?;
    let pool = crate::contacts::contacts_pool(&app).await?;
    let identity = load_identity(&app, &pool).await?;
    let person = person_key(&identity)?;
    let card = own_card(&app, &identity).await?;
    let device_id = own_device_id(&app)?;
    let offer = CodeOffer {
        target,
        title: request.title,
        capabilities,
        access_end_ms,
    };
    let lifetime_ms = code_lifetime(request.expires_at.as_deref(), now_ms)?;
    let code = create_code(
        &pool,
        person,
        &card,
        &device_id,
        &offer,
        lifetime_ms,
        now_ms,
    )
    .await?;
    emit_changed(&app);
    Ok(IssuedCodeView {
        id: code_id_text(&code.id),
        text: code.to_text(),
        expires_at: time_text(code_deadline(
            now_ms.saturating_add(lifetime_ms),
            code.expires_at_ms,
        )),
    })
}

/// The outstanding codes this device issued for a scope, oldest first.
#[tauri::command]
pub async fn collaboration_scope_codes<R: Runtime>(
    app: AppHandle<R>,
    request: ScopeCodesRequest,
) -> Result<Vec<ScopeCodeView>, CollaborationError> {
    let target = ScopeTarget::parse(&request.scope)?;
    let pool = crate::contacts::contacts_pool(&app).await?;
    let device_id = own_device_id(&app)?;
    scope_codes(&pool, &target, &device_id, Utc::now().timestamp_millis()).await
}

/// Revokes an outstanding code this device issued, so it can no longer be redeemed or
/// approved.
#[tauri::command]
pub async fn collaboration_revoke_code<R: Runtime>(
    app: AppHandle<R>,
    pass: State<'_, CollaborationPass>,
    request: RevokeCodeRequest,
) -> Result<(), CollaborationError> {
    let id = parse_code_id(&request.code_id)?;
    let pool = crate::contacts::contacts_pool(&app).await?;
    let device_id = own_device_id(&app)?;
    let now_ms = Utc::now().timestamp_millis();
    revoke_and_answer(&pool, &pass, &device_id, &id, now_ms).await?;
    emit_changed(&app);
    Ok(())
}

/// [`revoke_code`], telling a redeemer who waited for approval. The next mailbox pass sends the
/// refusal, so the caller never waits on the redeemer's relay.
async fn revoke_and_answer(
    pool: &SqlitePool,
    pass: &CollaborationPass,
    device_id: &str,
    id: &CodeId,
    now_ms: i64,
) -> Result<(), CollaborationError> {
    if let Some(redeemer) = revoke_code(pool, device_id, id, now_ms).await? {
        pass.code_refusals.queue(
            *id,
            &redeemer,
            refusal::RefusalCause::Revoked,
            CodeRefusalReason::Revoked,
        );
        pass.wake();
    }
    Ok(())
}

/// Revokes every outstanding code this device issued for `target`.
#[cfg(desktop)]
pub(super) async fn revoke_scope_codes(
    pool: &SqlitePool,
    pass: &CollaborationPass,
    target: &ScopeTarget,
    device_id: &str,
    now_ms: i64,
) -> Result<(), CollaborationError> {
    for code in scope_codes(pool, target, device_id, now_ms).await? {
        let id = parse_code_id(&code.id)?;
        revoke_and_answer(pool, pass, device_id, &id, now_ms).await?;
    }
    Ok(())
}

/// Changes the access an outstanding code this device issued offers, and its expiry when the
/// request names one, keeping the code.
#[tauri::command]
pub async fn collaboration_set_code_access<R: Runtime>(
    app: AppHandle<R>,
    request: SetCodeAccessRequest,
) -> Result<(), CollaborationError> {
    let id = parse_code_id(&request.code_id)?;
    let capabilities = parse_capabilities(&request.capabilities)?;
    let expires_at_ms = request
        .expires_at
        .as_deref()
        .map(parse_expiry_time)
        .transpose()?;
    let pool = crate::contacts::contacts_pool(&app).await?;
    let identity = load_identity(&app, &pool).await?;
    let own = person_key(&identity)?.public_key();
    let device_id = own_device_id(&app)?;
    let now_ms = Utc::now().timestamp_millis();
    set_code_access(
        &pool,
        &own,
        &device_id,
        &id,
        capabilities,
        expires_at_ms,
        now_ms,
    )
    .await?;
    emit_changed(&app);
    Ok(())
}

/// Changes when an unused code this device issued stops working, keeping the code.
#[tauri::command]
pub async fn collaboration_set_code_expiry<R: Runtime>(
    app: AppHandle<R>,
    request: SetCodeExpiryRequest,
) -> Result<(), CollaborationError> {
    let id = parse_code_id(&request.code_id)?;
    let now_ms = Utc::now().timestamp_millis();
    let lifetime_ms = code_lifetime(request.expires_at.as_deref(), now_ms)?;
    let pool = crate::contacts::contacts_pool(&app).await?;
    let device_id = own_device_id(&app)?;
    set_code_expiry(
        &pool,
        &device_id,
        &id,
        now_ms.saturating_add(lifetime_ms),
        now_ms,
    )
    .await?;
    emit_changed(&app);
    Ok(())
}

/// Redeems a pasted invitation code and sends the redemption to its inviter's mailbox.
#[tauri::command]
pub async fn collaboration_redeem_code<R: Runtime>(
    app: AppHandle<R>,
    pass: State<'_, CollaborationPass>,
    request: RedeemCodeRequest,
) -> Result<RedeemedCodeView, CollaborationError> {
    let pool = crate::contacts::contacts_pool(&app).await?;
    let identity = load_identity(&app, &pool).await?;
    let person = person_key(&identity)?;
    let card = own_card(&app, &identity).await?;
    let now = Utc::now();
    let waiting = waiting::load(&app)?;
    let redeemed = redeem_code(&pool, person, &card, &request.text, &waiting, now).await?;
    let now_ms = now.timestamp_millis();
    let recorded = waiting::update(&app, now_ms, |ledger| {
        ledger.record(redeemed.code_id, redeemed.waiting, now_ms);
    });
    if let Err(error) = recorded {
        // The redemption is already on its way; only the trace that lists it as waiting is lost.
        eprintln!("collaboration: record the redeemed code: {error:?}");
    }
    pass.wake();
    emit_changed(&app);
    Ok(redeemed.view)
}

/// Redemptions of codes this device issued that wait for a decision.
#[tauri::command]
pub async fn collaboration_pending_approvals<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Vec<PendingApprovalView>, CollaborationError> {
    let pool = crate::contacts::contacts_pool(&app).await?;
    let identity = load_identity(&app, &pool).await?;
    let device_id = own_device_id(&app)?;
    pending_approvals(
        &pool,
        &identity.public_key,
        &device_id,
        Utc::now().timestamp_millis(),
    )
    .await
}

/// Approves or declines a redemption. An approval issues the invitation to the redeemer, or
/// takes the one an earlier approval issued, and sends it to their mailbox; a declined or
/// dismissed redemption returns nothing.
#[tauri::command]
pub async fn collaboration_approve<R: Runtime>(
    app: AppHandle<R>,
    request: CodeAnswerRequest,
) -> Result<Option<CodeInvitationView>, CollaborationError> {
    let id = parse_code_id(&request.code_id)?;
    let pool = crate::contacts::contacts_pool(&app).await?;
    let identity = load_identity(&app, &pool).await?;
    let person = person_key(&identity)?;
    let device_id = own_device_id(&app)?;
    let now = Utc::now();
    let now_ms = now.timestamp_millis();
    let issue = async |redeemer: PersonPublicKey, offer: CodeOffer| {
        let vault_id = crate::vault::active_vault_id(&app)?;
        let (device, parts) = inviting_device(&app, person, &vault_id, now_ms).await?;
        let invitation_offer = InvitationOffer {
            target: offer.target,
            invitee: redeemer,
            title: offer.title,
            capabilities: offer.capabilities,
            access_end_ms: offer.access_end_ms,
        };
        let inviter = InvitingDevice {
            person,
            device: &device,
            certificate: parts.certificate,
            endpoints: parts.endpoints,
        };
        issue_invitation(
            &pool,
            app.state::<SyncRuntime>().inner(),
            &vault_id,
            &invitation_offer,
            inviter,
            &ShareableScopes::released(),
            now_ms,
        )
        .await
    };
    let deliver = async |invitation: &SignedInvitation| {
        deliver_invitation(&pool, person, invitation, now_ms).await
    };
    let approved = approve_redemption(
        &pool,
        &person.public_key(),
        &device_id,
        &id,
        request.approve,
        now,
        issue,
        deliver,
    )
    .await;
    emit_changed(&app);
    app.state::<super::CollaborationPass>().wake();
    Ok(approved?.map(|approved| CodeInvitationView {
        id: invitation_id_text(&approved.invitation.invitation.id),
        expires_at: time_text(approved.invitation.invitation.expires_at_ms),
        delivered: approved.delivered,
        text: approved.invitation.to_text(),
    }))
}

pub(crate) mod refusal;
#[cfg(test)]
mod tests;
