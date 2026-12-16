//! The ownership transfer exchange over the person mailbox: the owner offers a shared space to
//! one active member, the candidate lists the offers it holds and accepts or declines, and the
//! owner keeps the accepted answer with the desktop and admin key that take the space.
//!
//! An offer is honored only from the person the space log names as owner, and only while it is
//! current. Ownership itself moves only when the anchor sequences the owner's admin grant to
//! the taking desktop and that desktop's take; nothing here changes the log.

use super::codes::{load_identity, own_device_id, person_key};
use super::commands::time_text;
use super::pass::{PassContext, deposit_for_contact, sender_standing};
use super::scoped::{ScopeRequest, ScopeTarget, parse_person_key, space_title, transfer_ownership};
use super::{CollaborationError, CollaborationPass, emit_changed};
use crate::contacts::store as contact_store;
use chrono::Utc;
use ganbaru_collaboration::limits::{MAX_TITLE_BYTES, MAX_TRANSFER_OFFER_LIFETIME_MS};
use ganbaru_collaboration::{
    GrantSource, MemberStatus, SenderStanding, TakingDevice, TransferAnswer, TransferOffer,
    TransferOfferId, members_of_space, read_transfer_answer, read_transfer_offer, scope_of_space,
    shows_name, transfer_answer_message, transfer_answer_offer, transfer_offer_message,
};
use ganbaru_contacts::{PersonKeyPair, PersonPublicKey};
use ganbaru_sync_contracts::ids::hex;
use ganbaru_sync_contracts::mailbox::MailboxMessage;
use ganbaru_sync_contracts::{AdminPublicKey, SpaceId};
use ganbaru_sync_replica::service::{
    MAX_TRANSFER_ENDPOINTS, TAKE_GRACE_MS, TransferProgress, TransferRequest,
};
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};
use tauri::{AppHandle, Runtime, State};

/// A request to offer ownership of a scope to one member.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OfferTransferRequest {
    scope: ScopeRequest,
    person_key: String,
}

/// A request answering one received offer.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnswerTransferRequest {
    offer_id: String,
    accept: bool,
}

/// A request withdrawing one sent offer.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WithdrawTransferRequest {
    offer_id: String,
}

/// One offer this device sent or holds, as the interface shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferOfferView {
    offer_id: String,
    /// `sent` by this person as owner, or `received` as the candidate.
    direction: &'static str,
    /// `open`, or `accepted` once the candidate answered yes.
    state: &'static str,
    space_id: String,
    /// The scope the space shares on this device, when its root is known here.
    scope_kind: Option<&'static str>,
    root_key: Option<String>,
    owner_key: String,
    candidate_key: String,
    /// The item's title as this vault holds it, cut to the invitation title bound; absent for
    /// a conversation or an item this vault does not hold.
    title: Option<String>,
    /// The project the item belongs to on this device, when it is held here.
    project: Option<super::scoped::ScopeProjectView>,
    /// The other person's contact name, when one is stored.
    other_name: Option<String>,
    offered_at: Option<String>,
    expires_at: Option<String>,
}

/// Which side of an offer this device holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    Sent,
    Received,
}

impl Direction {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Sent => "sent",
            Self::Received => "received",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "sent" => Some(Self::Sent),
            "received" => Some(Self::Received),
            _ => None,
        }
    }
}

/// One stored offer and where it stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StoredOffer {
    offer: TransferOffer,
    direction: Direction,
    owner: PersonPublicKey,
    /// The desktop that takes the space, once the candidate accepted.
    taking: Option<TakingDevice>,
}

/// A refusal from the collaboration crate, which only a malformed request or a failed random
/// source produces here.
fn engine_error(error: ganbaru_collaboration::CollaborationError) -> CollaborationError {
    CollaborationError::Failed(error.to_string())
}

/// `title` cut at a character boundary to the bound an invitation title has.
fn bounded_title(title: &str) -> String {
    let mut end = title.len().min(MAX_TITLE_BYTES);
    while !title.is_char_boundary(end) {
        end -= 1;
    }
    title[..end].to_string()
}

fn parse_offer_id(text: &str) -> Result<TransferOfferId, CollaborationError> {
    let invalid = || CollaborationError::InvalidRequest("the offer id is malformed".into());
    let mut bytes = [0u8; ganbaru_collaboration::TRANSFER_OFFER_ID_BYTES];
    if text.len() != bytes.len() * 2
        || !text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(invalid());
    }
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).map_err(|_| invalid())?;
    }
    Ok(TransferOfferId::from_bytes(bytes))
}

fn failed(context: &str) -> impl Fn(sqlx::Error) -> String + '_ {
    move |error| format!("{context}: {error}")
}

/// How long an accepted received offer outlives its expiry, so the sync service can still
/// report a take sealed just before it.
const ACCEPTED_RETENTION_MS: i64 = 2 * TAKE_GRACE_MS;

/// Deletes open offers that lapsed by `now_ms` and accepted received ones past their
/// retention. An accepted sent offer goes only once the sync service reports it completed or
/// lapsed, since only that request makes the anchor demote a desktop it promoted.
async fn prune(pool: &SqlitePool, now_ms: i64) -> Result<(), String> {
    sqlx::query(
        "DELETE FROM collaboration_transfer_offers
         WHERE (state = 'open' AND expires_at_ms <= ?)
            OR (state = 'accepted' AND direction = 'received' AND expires_at_ms <= ?)",
    )
    .bind(now_ms)
    .bind(now_ms.saturating_sub(ACCEPTED_RETENTION_MS))
    .execute(pool)
    .await
    .map_err(failed("prune transfer offers"))?;
    sqlx::query("DELETE FROM collaboration_declined_transfer_offers WHERE forget_at_ms <= ?")
        .bind(now_ms)
        .execute(pool)
        .await
        .map_err(failed("prune declined transfer offers"))?;
    Ok(())
}

/// Stores an offer received from the mailbox as the one open offer of its space, and returns
/// whether it did. The candidate holds at most one open offer per space, whatever the owner
/// sends: a newer offer replaces an open one, while an offer already held in any state, one
/// not newer than the offer held or declined for the space, and anything once an accepted
/// offer is being carried out are dropped, so a replay neither multiplies offers nor brings
/// back a declined or replaced one.
async fn save_received(pool: &SqlitePool, stored: &StoredOffer) -> Result<bool, String> {
    let space = stored.offer.space.as_bytes().as_slice();
    let mut transaction = pool
        .begin()
        .await
        .map_err(failed("save received transfer offer"))?;
    let superseded: bool = sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM collaboration_transfer_offers
             WHERE offer_id = ?
                OR (space_id = ? AND direction = 'received'
                    AND (state = 'accepted' OR offered_at_ms >= ?))
         ) OR EXISTS (
             SELECT 1 FROM collaboration_declined_transfer_offers
             WHERE space_id = ? AND offered_at_ms >= ?
         )",
    )
    .bind(stored.offer.id.as_bytes().as_slice())
    .bind(space)
    .bind(stored.offer.offered_at_ms)
    .bind(space)
    .bind(stored.offer.offered_at_ms)
    .fetch_one(&mut *transaction)
    .await
    .map_err(failed("read held transfer offers"))?;
    if superseded {
        return Ok(false);
    }
    sqlx::query(
        "DELETE FROM collaboration_transfer_offers
         WHERE space_id = ? AND direction = 'received' AND state = 'open'",
    )
    .bind(space)
    .execute(&mut *transaction)
    .await
    .map_err(failed("replace received transfer offers"))?;
    let inserted = insert(&mut transaction, stored).await?;
    transaction
        .commit()
        .await
        .map_err(failed("save received transfer offer"))?;
    Ok(inserted)
}

/// Forgets the received offer `id` the candidate declined and remembers the space's newest
/// declined offer until every offer made at or before it has expired.
async fn decline_received(pool: &SqlitePool, id: &TransferOfferId) -> Result<(), String> {
    let mut transaction = pool
        .begin()
        .await
        .map_err(failed("record the declined transfer offer"))?;
    sqlx::query(
        "INSERT INTO collaboration_declined_transfer_offers
            (space_id, offered_at_ms, forget_at_ms)
         SELECT space_id, offered_at_ms, offered_at_ms + ?
         FROM collaboration_transfer_offers
         WHERE offer_id = ? AND direction = 'received'
         ON CONFLICT (space_id) DO UPDATE SET
            offered_at_ms = excluded.offered_at_ms,
            forget_at_ms = excluded.forget_at_ms
         WHERE excluded.offered_at_ms > offered_at_ms",
    )
    .bind(MAX_TRANSFER_OFFER_LIFETIME_MS)
    .bind(id.as_bytes().as_slice())
    .execute(&mut *transaction)
    .await
    .map_err(failed("record the declined transfer offer"))?;
    sqlx::query("DELETE FROM collaboration_transfer_offers WHERE offer_id = ?")
        .bind(id.as_bytes().as_slice())
        .execute(&mut *transaction)
        .await
        .map_err(failed("delete transfer offer"))?;
    transaction
        .commit()
        .await
        .map_err(failed("record the declined transfer offer"))
}

/// Stores an offer this owner sent in place of every earlier one it sent for the space.
async fn save_sent(pool: &SqlitePool, stored: &StoredOffer) -> Result<(), String> {
    let mut transaction = pool.begin().await.map_err(failed("save transfer offer"))?;
    sqlx::query(
        "DELETE FROM collaboration_transfer_offers WHERE space_id = ? AND direction = 'sent'",
    )
    .bind(stored.offer.space.as_bytes().as_slice())
    .execute(&mut *transaction)
    .await
    .map_err(failed("replace transfer offers"))?;
    insert(&mut transaction, stored).await?;
    transaction
        .commit()
        .await
        .map_err(failed("save transfer offer"))
}

/// Inserts `stored` as an open offer unless its id is already held, and returns whether it did.
async fn insert(
    connection: &mut sqlx::SqliteConnection,
    stored: &StoredOffer,
) -> Result<bool, String> {
    Ok(sqlx::query(
        "INSERT OR IGNORE INTO collaboration_transfer_offers
            (offer_id, direction, space_id, owner_key, candidate_key, offered_at_ms,
             expires_at_ms, state)
         VALUES (?, ?, ?, ?, ?, ?, ?, 'open')",
    )
    .bind(stored.offer.id.as_bytes().as_slice())
    .bind(stored.direction.as_str())
    .bind(stored.offer.space.as_bytes().as_slice())
    .bind(stored.owner.as_bytes().as_slice())
    .bind(stored.offer.candidate.as_bytes().as_slice())
    .bind(stored.offer.offered_at_ms)
    .bind(stored.offer.expires_at_ms)
    .execute(connection)
    .await
    .map_err(failed("save transfer offer"))?
    .rows_affected()
        == 1)
}

fn key_column(row: &sqlx::sqlite::SqliteRow, column: &str) -> Result<[u8; 32], String> {
    <[u8; 32]>::try_from(row.get::<Vec<u8>, _>(column).as_slice())
        .map_err(|_| format!("stored offer {column} is malformed"))
}

/// The taking desktop's endpoints, an empty list when none were stored.
fn endpoints_column(row: &sqlx::sqlite::SqliteRow) -> Result<Vec<String>, String> {
    row.get::<Option<String>, _>("taking_endpoints")
        .map(|text| {
            serde_json::from_str::<Vec<String>>(&text)
                .map_err(|_| "stored offer endpoints are malformed".to_string())
        })
        .transpose()
        .map(Option::unwrap_or_default)
}

fn stored_from_row(row: &sqlx::sqlite::SqliteRow) -> Result<StoredOffer, String> {
    let malformed = |what: &str| format!("stored offer {what} is malformed");
    let id = <[u8; 16]>::try_from(row.get::<Vec<u8>, _>("offer_id").as_slice())
        .map_err(|_| malformed("id"))?;
    let space = SpaceId::from_slice(&row.get::<Vec<u8>, _>("space_id"))
        .ok_or_else(|| malformed("space"))?;
    let direction = Direction::parse(&row.get::<String, _>("direction"))
        .ok_or_else(|| malformed("direction"))?;
    let taking = match row.get::<Option<String>, _>("taking_device_id") {
        Some(device_id) => Some(TakingDevice {
            device_id,
            admin_key: AdminPublicKey::from_bytes(key_column(row, "taking_admin_key")?),
            endpoints: endpoints_column(row)?,
        }),
        None => None,
    };
    Ok(StoredOffer {
        offer: TransferOffer {
            id: TransferOfferId::from_bytes(id),
            space,
            candidate: PersonPublicKey::from_bytes(key_column(row, "candidate_key")?),
            offered_at_ms: row.get("offered_at_ms"),
            expires_at_ms: row.get("expires_at_ms"),
        },
        direction,
        owner: PersonPublicKey::from_bytes(key_column(row, "owner_key")?),
        taking,
    })
}

async fn load(
    pool: &SqlitePool,
    id: &TransferOfferId,
    direction: Direction,
    now_ms: i64,
) -> Result<Option<StoredOffer>, String> {
    let row = sqlx::query(
        "SELECT * FROM collaboration_transfer_offers
         WHERE offer_id = ? AND direction = ? AND expires_at_ms > ?",
    )
    .bind(id.as_bytes().as_slice())
    .bind(direction.as_str())
    .bind(now_ms)
    .fetch_optional(pool)
    .await
    .map_err(failed("read transfer offer"))?;
    row.as_ref().map(stored_from_row).transpose()
}

async fn remove(pool: &SqlitePool, id: &TransferOfferId) -> Result<(), String> {
    sqlx::query("DELETE FROM collaboration_transfer_offers WHERE offer_id = ?")
        .bind(id.as_bytes().as_slice())
        .execute(pool)
        .await
        .map_err(failed("delete transfer offer"))?;
    Ok(())
}

async fn mark_accepted(
    pool: &SqlitePool,
    id: &TransferOfferId,
    taking: &TakingDevice,
) -> Result<(), String> {
    let endpoints = serde_json::to_string(&taking.endpoints)
        .map_err(|error| format!("encode the taking endpoints: {error}"))?;
    sqlx::query(
        "UPDATE collaboration_transfer_offers
         SET state = 'accepted', taking_device_id = ?, taking_admin_key = ?,
             taking_endpoints = ?
         WHERE offer_id = ? AND state = 'open'",
    )
    .bind(&taking.device_id)
    .bind(taking.admin_key.as_bytes().as_slice())
    .bind(endpoints)
    .bind(id.as_bytes().as_slice())
    .execute(pool)
    .await
    .map_err(failed("record the transfer answer"))?;
    Ok(())
}

/// Checks the transfer through [`transfer_ownership`], stores a fresh offer that replaces an
/// earlier open one this owner sent for the space, and returns the message for the candidate.
/// Refuses while an accepted offer of the space is still being carried out, so the anchor
/// can still demote the desktop it promoted for it.
pub(super) async fn offer_transfer(
    pool: &SqlitePool,
    own: &PersonPublicKey,
    target: &ScopeTarget,
    candidate: &PersonPublicKey,
    now_ms: i64,
) -> Result<(TransferOffer, MailboxMessage), CollaborationError> {
    let space = transfer_ownership(pool, target, own, candidate, now_ms).await?;
    let in_progress: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM collaboration_transfer_offers
         WHERE space_id = ? AND direction = 'sent' AND state = 'accepted'",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_one(pool)
    .await
    .map_err(failed("read accepted transfer offers"))?;
    if in_progress > 0 {
        return Err(CollaborationError::Refused(
            "an accepted ownership transfer of this space is still in progress".to_string(),
        ));
    }
    let offer = TransferOffer::new(space, *candidate, MAX_TRANSFER_OFFER_LIFETIME_MS, now_ms)
        .map_err(engine_error)?;
    let message = transfer_offer_message(&offer, *own, now_ms).map_err(engine_error)?;
    prune(pool, now_ms).await?;
    save_sent(
        pool,
        &StoredOffer {
            offer: offer.clone(),
            direction: Direction::Sent,
            owner: *own,
            taking: None,
        },
    )
    .await?;
    Ok((offer, message))
}

/// Whether the space log names `owner` as the space's active owner and `candidate` as an
/// active member.
async fn log_confirms(
    pool: &SqlitePool,
    space: &SpaceId,
    owner: &PersonPublicKey,
    candidate: &PersonPublicKey,
    now_ms: i64,
) -> Result<bool, String> {
    let members = members_of_space(pool, space, now_ms)
        .await
        .map_err(|error| format!("read the space members: {error}"))?;
    let active = |person: &PersonPublicKey| {
        members
            .iter()
            .find(|member| member.person == *person && member.status == MemberStatus::Active)
    };
    Ok(
        active(owner).is_some_and(|member| member.source == GrantSource::Owner)
            && active(candidate).is_some_and(|member| member.source != GrantSource::Owner),
    )
}

/// Takes an offer from the mailbox. It is dropped unless it names this person, is current,
/// comes from someone this person has not blocked, and the space log names its sender as the
/// owner and this person as an active member.
pub(super) async fn receive_offer(
    context: &PassContext<'_>,
    message: &MailboxMessage,
) -> Result<bool, String> {
    let now_ms = context.now.timestamp_millis();
    let offer = match read_transfer_offer(message, &context.identity.public_key, now_ms) {
        Ok(offer) => offer,
        Err(error) => {
            eprintln!("collaboration: transfer offer refused: {error}");
            return Ok(false);
        }
    };
    if sender_standing(context.pool, &message.sender).await? == SenderStanding::Blocked {
        return Ok(false);
    }
    if !log_confirms(
        context.pool,
        &offer.space,
        &message.sender,
        &offer.candidate,
        now_ms,
    )
    .await?
    {
        eprintln!("collaboration: transfer offer refused: the sender does not own the space");
        return Ok(false);
    }
    prune(context.pool, now_ms).await?;
    save_received(
        context.pool,
        &StoredOffer {
            offer,
            direction: Direction::Received,
            owner: message.sender,
            taking: None,
        },
    )
    .await
}

/// Records the candidate's answer to an offer this owner sent: a decline forgets the offer and
/// an acceptance keeps the desktop and admin key that take the space. Answers to unknown,
/// lapsed, or already answered offers, and answers not from the candidate, are dropped.
pub(super) async fn receive_answer(
    context: &PassContext<'_>,
    message: &MailboxMessage,
) -> Result<bool, String> {
    let now_ms = context.now.timestamp_millis();
    let Ok(id) = transfer_answer_offer(message) else {
        return Ok(false);
    };
    let stored = load(context.pool, &id, Direction::Sent, now_ms).await?;
    let Some(stored) = stored.filter(|stored| stored.taking.is_none()) else {
        return Ok(false);
    };
    let answer = match read_transfer_answer(message, &stored.offer, now_ms) {
        Ok(answer) => answer,
        Err(error) => {
            eprintln!("collaboration: transfer answer refused: {error}");
            return Ok(false);
        }
    };
    match answer.accept {
        None => remove(context.pool, &id).await,
        Some(taking) => mark_accepted(context.pool, &id, &taking).await,
    }?;
    Ok(true)
}

/// A built answer to a received offer, sent before it is recorded so a failed delivery leaves
/// the offer open to answer again.
pub(super) struct PendingAnswer {
    /// The owner the answer goes to.
    pub owner: PersonPublicKey,
    pub answer: TransferAnswer,
    pub message: MailboxMessage,
}

/// Builds the answer to a received open offer: `taking` names the desktop and admin key that
/// take the space, or `None` declines.
pub(super) async fn answer_offer(
    pool: &SqlitePool,
    own: &PersonPublicKey,
    id: &TransferOfferId,
    taking: Option<TakingDevice>,
    now_ms: i64,
) -> Result<PendingAnswer, CollaborationError> {
    let stored = load(pool, id, Direction::Received, now_ms)
        .await?
        .filter(|stored| stored.taking.is_none() && stored.offer.candidate == *own)
        .ok_or_else(|| CollaborationError::Refused("no open offer has this id".to_string()))?;
    let answer = TransferAnswer {
        offer: stored.offer.id,
        space: stored.offer.space,
        accept: taking,
    };
    let message = transfer_answer_message(&answer, &stored.offer, now_ms).map_err(engine_error)?;
    Ok(PendingAnswer {
        owner: stored.owner,
        answer,
        message,
    })
}

/// Records a delivered answer: a decline forgets the offer and keeps the mailbox from bringing
/// it back, an acceptance keeps the taking desktop until the space log names the new owner.
pub(super) async fn record_answer(
    pool: &SqlitePool,
    answer: &TransferAnswer,
) -> Result<(), CollaborationError> {
    match &answer.accept {
        None => decline_received(pool, &answer.offer).await,
        Some(taking) => mark_accepted(pool, &answer.offer, taking).await,
    }?;
    Ok(())
}

/// Withdraws an open offer this device sent: the offer is forgotten, so a later answer to it
/// finds nothing and the space is never offered to the candidate's desktop. An accepted offer
/// is already being carried out and cannot be withdrawn.
pub(super) async fn withdraw_offer(
    pool: &SqlitePool,
    id: &TransferOfferId,
) -> Result<(), CollaborationError> {
    let removed = sqlx::query(
        "DELETE FROM collaboration_transfer_offers
         WHERE offer_id = ? AND direction = 'sent' AND state = 'open'",
    )
    .bind(id.as_bytes().as_slice())
    .execute(pool)
    .await
    .map_err(failed("withdraw transfer offer"))?
    .rows_affected();
    if removed == 0 {
        return Err(CollaborationError::Refused(
            "no open offer this device sent has this id".to_string(),
        ));
    }
    Ok(())
}

/// Every current offer this device sent or holds, newest first.
pub(super) async fn list_offers(
    pool: &SqlitePool,
    now_ms: i64,
) -> Result<Vec<TransferOfferView>, CollaborationError> {
    prune(pool, now_ms).await?;
    let rows = sqlx::query(
        "SELECT * FROM collaboration_transfer_offers ORDER BY offered_at_ms DESC, offer_id",
    )
    .fetch_all(pool)
    .await
    .map_err(failed("list transfer offers"))?;
    let mut views = Vec::with_capacity(rows.len());
    for row in &rows {
        let stored = stored_from_row(row)?;
        let other = match stored.direction {
            Direction::Sent => stored.offer.candidate,
            Direction::Received => stored.owner,
        };
        let scope = scope_of_space(pool, &stored.offer.space)
            .await
            .map_err(|error| CollaborationError::Failed(error.to_string()))?;
        let title = space_title(pool, &stored.offer.space)
            .await
            .map_err(CollaborationError::Failed)?
            .map(|title| bounded_title(&title));
        let project = match &scope {
            Some((kind, root_key)) => super::scoped::scope_project(pool, *kind, root_key)
                .await
                .map_err(CollaborationError::Failed)?,
            None => None,
        };
        let other_name = contact_store::contact_by_key(pool, &other.to_text())
            .await?
            .map(|contact| contact.display_name)
            .filter(|name| shows_name(name));
        views.push(TransferOfferView {
            offer_id: hex(stored.offer.id.as_bytes()),
            direction: stored.direction.as_str(),
            state: if stored.taking.is_some() {
                "accepted"
            } else {
                "open"
            },
            space_id: hex(stored.offer.space.as_bytes()),
            scope_kind: scope.as_ref().map(|(kind, _)| kind.as_str()),
            root_key: scope.map(|(_, root_key)| root_key),
            owner_key: stored.owner.to_text(),
            candidate_key: stored.offer.candidate.to_text(),
            title,
            project,
            other_name,
            offered_at: time_text(stored.offer.offered_at_ms),
            expires_at: time_text(stored.offer.expires_at_ms),
        });
    }
    Ok(views)
}

/// What the sync service carries out for one accepted offer: the owner's anchor offers the
/// space to the taking desktop, and the taking desktop takes it.
fn transfer_request(stored: &StoredOffer, taking: &TakingDevice) -> TransferRequest {
    match stored.direction {
        Direction::Sent => TransferRequest::Offer {
            candidate: stored.offer.candidate,
            device_id: taking.device_id.clone(),
            admin_key: taking.admin_key,
            endpoints: taking
                .endpoints
                .iter()
                .take(MAX_TRANSFER_ENDPOINTS)
                .cloned()
                .collect(),
            expires_at_ms: stored.offer.expires_at_ms,
        },
        Direction::Received => TransferRequest::Take {
            expires_at_ms: stored.offer.expires_at_ms,
        },
    }
}

/// Asks the sync service to carry out every accepted offer this device holds, and forgets each
/// one the service reports completed or lapsed. The service refuses on its own an offer that
/// expired or whose candidate was narrowed or removed, so a stored row never moves ownership by
/// itself. Returns whether an offer was forgotten.
pub(super) async fn carry_out_transfers(context: &PassContext<'_>) -> Result<bool, String> {
    let now_ms = context.now.timestamp_millis();
    prune(context.pool, now_ms).await?;
    let rows = sqlx::query(
        "SELECT * FROM collaboration_transfer_offers WHERE state = 'accepted' ORDER BY offer_id",
    )
    .fetch_all(context.pool)
    .await
    .map_err(failed("list accepted transfer offers"))?;
    let mut changed = false;
    for row in &rows {
        let stored = stored_from_row(row)?;
        let Some(taking) = &stored.taking else {
            continue;
        };
        let space = stored.offer.space;
        // The request goes first: a changed request drops the progress of an earlier one, so
        // the progress read next always belongs to this offer.
        if let Err(error) = context
            .runtime
            .request_transfer(space, transfer_request(&stored, taking))
        {
            eprintln!("collaboration: carry out an ownership transfer: {error}");
            continue;
        }
        if matches!(
            context.runtime.transfer_progress(space),
            Some(TransferProgress::Completed | TransferProgress::Lapsed)
        ) {
            remove(context.pool, &stored.offer.id).await?;
            context.runtime.end_transfer(space);
            changed = true;
        }
    }
    Ok(changed)
}

async fn deliver(
    pool: &SqlitePool,
    key: &PersonKeyPair,
    person: &PersonPublicKey,
    message: &MailboxMessage,
) -> Result<(), CollaborationError> {
    deposit_for_contact(pool, key, person, message)
        .await
        .map_err(CollaborationError::RelayUnavailable)
}

/// Offers ownership of the scope to one active member and sends the offer to their mailbox.
#[tauri::command]
pub async fn collaboration_transfer_ownership<R: Runtime>(
    app: AppHandle<R>,
    request: OfferTransferRequest,
) -> Result<(), CollaborationError> {
    let target = ScopeTarget::parse(&request.scope)?;
    let candidate = parse_person_key(&request.person_key)?;
    let pool = crate::contacts::contacts_pool(&app).await?;
    let identity = load_identity(&app, &pool).await?;
    let key = person_key(&identity)?;
    let now_ms = Utc::now().timestamp_millis();
    let (offer, message) =
        offer_transfer(&pool, &identity.public_key, &target, &candidate, now_ms).await?;
    if let Err(error) = deliver(&pool, key, &candidate, &message).await {
        remove(&pool, &offer.id).await?;
        return Err(error);
    }
    emit_changed(&app);
    Ok(())
}

/// The ownership offers this device sent or holds.
#[tauri::command]
pub async fn collaboration_transfer_offers<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Vec<TransferOfferView>, CollaborationError> {
    let pool = crate::contacts::contacts_pool(&app).await?;
    list_offers(&pool, Utc::now().timestamp_millis()).await
}

/// Accepts or declines a received offer and sends the answer to the owner. An acceptance names
/// this desktop and its admin key as the ones that take the space.
#[tauri::command]
pub async fn collaboration_answer_transfer<R: Runtime>(
    app: AppHandle<R>,
    pass: State<'_, CollaborationPass>,
    request: AnswerTransferRequest,
) -> Result<(), CollaborationError> {
    let id = parse_offer_id(&request.offer_id)?;
    let pool = crate::contacts::contacts_pool(&app).await?;
    let identity = load_identity(&app, &pool).await?;
    let key = person_key(&identity)?;
    let now_ms = Utc::now().timestamp_millis();
    let taking = if request.accept {
        let space = load(&pool, &id, Direction::Received, now_ms)
            .await?
            .map(|stored| stored.offer.space)
            .ok_or_else(|| CollaborationError::Refused("no open offer has this id".to_string()))?;
        let vault_id = crate::vault::active_vault_id(&app)?;
        let mut endpoints =
            crate::sync::lan::sync_listener_endpoints(&app).map_err(CollaborationError::Failed)?;
        endpoints.truncate(MAX_TRANSFER_ENDPOINTS);
        Some(TakingDevice {
            device_id: own_device_id(&app)?,
            admin_key: crate::sync::ensure_space_admin_key(&app, &vault_id, space)
                .await
                .map_err(CollaborationError::Failed)?,
            endpoints,
        })
    } else {
        None
    };
    let pending = answer_offer(&pool, &identity.public_key, &id, taking, now_ms).await?;
    deliver(&pool, key, &pending.owner, &pending.message).await?;
    record_answer(&pool, &pending.answer).await?;
    pass.wake();
    emit_changed(&app);
    Ok(())
}

/// Withdraws an open ownership offer this device sent.
#[tauri::command]
pub async fn collaboration_withdraw_transfer<R: Runtime>(
    app: AppHandle<R>,
    request: WithdrawTransferRequest,
) -> Result<(), CollaborationError> {
    let id = parse_offer_id(&request.offer_id)?;
    let pool = crate::contacts::contacts_pool(&app).await?;
    withdraw_offer(&pool, &id).await?;
    emit_changed(&app);
    Ok(())
}

#[cfg(test)]
mod tests;
