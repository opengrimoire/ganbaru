//! SQLite access for contacts and contact requests.

use super::{ContactRequestView, ContactView};
use chrono::{DateTime, Duration, Utc};
use ganbaru_contacts::{
    CLOCK_TOLERANCE_DAYS, PersonPublicKey, STORED_TIME_FORMAT, TrustKind, is_stored_timestamp,
};
use ganbaru_sync::manifest::vault::contacts::CONTACT_ID_PREFIX;
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, Executor, FromRow, Sqlite, SqlitePool};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ContactState {
    Active,
    Blocked,
}

impl ContactState {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Blocked => "blocked",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "active" => Some(Self::Active),
            "blocked" => Some(Self::Blocked),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RequestDirection {
    Sent,
    Received,
}

impl RequestDirection {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Sent => "sent",
            Self::Received => "received",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "sent" => Some(Self::Sent),
            "received" => Some(Self::Received),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RequestState {
    Pending,
    Accepted,
    Declined,
    Expired,
}

impl RequestState {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Accepted => "accepted",
            Self::Declined => "declined",
            Self::Expired => "expired",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "accepted" => Some(Self::Accepted),
            "declined" => Some(Self::Declined),
            "expired" => Some(Self::Expired),
            _ => None,
        }
    }
}

/// A final state a pending request moves to. A closed request never returns to pending, so the
/// writers that close requests take only these targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClosedRequestState {
    Accepted,
    Declined,
    Expired,
}

impl ClosedRequestState {
    /// The stored state this closure writes.
    pub(crate) const fn state(self) -> RequestState {
        match self {
            Self::Accepted => RequestState::Accepted,
            Self::Declined => RequestState::Declined,
            Self::Expired => RequestState::Expired,
        }
    }
}

pub(crate) fn now() -> DateTime<Utc> {
    std::time::SystemTime::now().into()
}

pub(crate) fn format_time(time: DateTime<Utc>) -> String {
    time.format(STORED_TIME_FORMAT).to_string()
}

/// Refuses a row holding a time the frontend reader cannot parse, which would otherwise fail
/// the whole snapshot it arrives in.
fn require_stored_times(times: &[Option<&str>]) -> Result<(), String> {
    if times.iter().flatten().all(|time| is_stored_timestamp(time)) {
        Ok(())
    } else {
        Err("stored time is malformed".to_owned())
    }
}

pub(crate) fn encode_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A trust decision together with the expiry it implies when granted now.
#[derive(Clone, Debug)]
pub(crate) struct TrustGrant {
    pub kind: TrustKind,
    pub expires_at: Option<String>,
}

impl TrustGrant {
    pub(crate) fn new(kind: TrustKind, granted_at: DateTime<Utc>) -> Self {
        Self {
            kind,
            expires_at: kind.expires_at(granted_at).map(format_time),
        }
    }
}

fn parse_trust(value: &str) -> Result<TrustKind, String> {
    TrustKind::parse(value).ok_or_else(|| format!("unknown trust kind {value:?}"))
}

pub(crate) fn color_from_row(value: i64) -> u8 {
    u8::try_from(value)
        .ok()
        .filter(|color| *color <= 31)
        .unwrap_or(30)
}

/// The full name a stored card shares, `None` when the person shares none or the card does not
/// verify or belongs to another key. Cards replicate between enrolled devices, so the read checks
/// the card again instead of trusting the row.
pub(crate) fn card_full_name(card: Option<&str>, public_key: &str) -> Option<String> {
    let signed = ganbaru_contacts::decode_card_text(card?).ok()?;
    if signed.card.public_key.to_text() != public_key || signed.card.full_name.is_empty() {
        return None;
    }
    Some(signed.card.full_name)
}

#[derive(Debug, Clone, FromRow)]
pub(crate) struct ContactRow {
    pub id: String,
    pub public_key: String,
    pub display_name: String,
    pub color: i64,
    /// The person's signed card in text form, absent for a person blocked before any card arrived.
    pub card: Option<String>,
    pub state: String,
    pub invite_trust: String,
    pub invite_trust_expires_at: Option<String>,
    pub message_trust: String,
    pub message_trust_expires_at: Option<String>,
    pub accepted_at: Option<String>,
    pub blocked_at: Option<String>,
    pub revision: i64,
    pub created_at: String,
    pub updated_at: String,
}

impl ContactRow {
    pub(crate) fn view(self) -> Result<ContactView, String> {
        let state = ContactState::parse(&self.state)
            .ok_or_else(|| format!("unknown contact state {:?}", self.state))?;
        require_stored_times(&[
            self.invite_trust_expires_at.as_deref(),
            self.message_trust_expires_at.as_deref(),
            self.accepted_at.as_deref(),
            self.blocked_at.as_deref(),
            Some(&self.created_at),
            Some(&self.updated_at),
        ])?;
        let full_name = card_full_name(self.card.as_deref(), &self.public_key);
        Ok(ContactView {
            id: self.id,
            public_key: self.public_key,
            display_name: self.display_name,
            full_name,
            color: color_from_row(self.color),
            state,
            invite_trust: parse_trust(&self.invite_trust)?,
            invite_trust_expires_at: self.invite_trust_expires_at,
            message_trust: parse_trust(&self.message_trust)?,
            message_trust_expires_at: self.message_trust_expires_at,
            accepted_at: self.accepted_at,
            blocked_at: self.blocked_at,
            revision: self.revision,
            created_at: self.created_at,
            updated_at: self.updated_at,
        })
    }
}

#[derive(Debug, Clone, FromRow)]
pub(crate) struct RequestRow {
    pub id: String,
    pub direction: String,
    pub public_key: String,
    pub display_name: String,
    pub color: i64,
    /// The requester's or recipient's signed card in text form.
    pub card: String,
    pub endpoint_hint: String,
    pub coordinator_fingerprint: String,
    pub invite_trust: String,
    pub message_trust: String,
    pub state: String,
    pub expires_at: String,
    pub last_attempt_at: Option<String>,
    pub last_error_code: Option<String>,
    pub revision: i64,
    pub created_at: String,
    pub updated_at: String,
}

impl RequestRow {
    pub(crate) fn view(&self) -> Result<ContactRequestView, String> {
        let direction = RequestDirection::parse(&self.direction)
            .ok_or_else(|| format!("unknown request direction {:?}", self.direction))?;
        let state = RequestState::parse(&self.state)
            .ok_or_else(|| format!("unknown request state {:?}", self.state))?;
        let public_key = PersonPublicKey::from_text(&self.public_key)
            .map_err(|error| format!("stored public key is malformed: {error}"))?;
        require_stored_times(&[
            Some(&self.expires_at),
            self.last_attempt_at.as_deref(),
            Some(&self.created_at),
            Some(&self.updated_at),
        ])?;
        Ok(ContactRequestView {
            id: self.id.clone(),
            direction,
            public_key: self.public_key.clone(),
            contact_id: public_key.contact_id(),
            display_name: self.display_name.clone(),
            full_name: card_full_name(Some(&self.card), &self.public_key),
            color: color_from_row(self.color),
            verification_code: public_key.verification_code(),
            invite_trust: parse_trust(&self.invite_trust)?,
            message_trust: parse_trust(&self.message_trust)?,
            state,
            expires_at: self.expires_at.clone(),
            last_attempt_at: self.last_attempt_at.clone(),
            last_error_code: self.last_error_code.clone(),
            revision: self.revision,
            created_at: self.created_at.clone(),
            updated_at: self.updated_at.clone(),
        })
    }
}

const CONTACT_COLUMNS: &str = "id, public_key, display_name, color, card, state, invite_trust, \
    invite_trust_expires_at, message_trust, message_trust_expires_at, accepted_at, blocked_at, \
    revision, created_at, updated_at";

const REQUEST_COLUMNS: &str = "id, direction, public_key, display_name, color, card, \
    endpoint_hint, coordinator_fingerprint, invite_trust, message_trust, state, expires_at, \
    last_attempt_at, last_error_code, revision, created_at, updated_at";

fn db_error(context: &str, error: sqlx::Error) -> String {
    format!("{context}: {error}")
}

pub(crate) async fn list_contacts<'e, E>(executor: E) -> Result<Vec<ContactRow>, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {CONTACT_COLUMNS} FROM contacts WHERE state <> 'removed'
         ORDER BY state, lower(display_name), id"
    )))
    .fetch_all(executor)
    .await
    .map_err(|error| db_error("list contacts", error))
}

/// The active or blocked contact for a person. A removed row counts as no contact.
pub(crate) async fn contact_by_key<'e, E>(
    executor: E,
    public_key: &str,
) -> Result<Option<ContactRow>, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {CONTACT_COLUMNS} FROM contacts WHERE public_key = ? AND state <> 'removed'"
    )))
    .bind(public_key)
    .fetch_optional(executor)
    .await
    .map_err(|error| db_error("load contact", error))
}

/// The public keys of every person this vault blocks, whether or not they were ever a contact.
pub(crate) async fn blocked_keys<'e, E>(executor: E) -> Result<HashSet<String>, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    let keys: Vec<String> =
        sqlx::query_scalar("SELECT public_key FROM contacts WHERE state = 'blocked'")
            .fetch_all(executor)
            .await
            .map_err(|error| db_error("list blocked people", error))?;
    Ok(keys.into_iter().collect())
}

/// When this vault blocked each person it blocks, keyed by their public key. A row whose block
/// time does not parse counts as blocked since the earliest time, so it hides everything later.
pub(crate) async fn blocked_since<'e, E>(
    executor: E,
) -> Result<HashMap<String, DateTime<Utc>>, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT public_key, blocked_at FROM contacts WHERE state = 'blocked'")
            .fetch_all(executor)
            .await
            .map_err(|error| db_error("list blocked people", error))?;
    Ok(rows
        .into_iter()
        .map(|(key, blocked_at)| {
            let since = blocked_at
                .and_then(|text| DateTime::parse_from_rfc3339(&text).ok())
                .map_or(DateTime::<Utc>::MIN_UTC, |time| time.with_timezone(&Utc));
            (key, since)
        })
        .collect())
}

/// Number of colors in the shared palette (`PALETTE_SIZE` in `calendar/types.ts`).
const PALETTE_SIZE: i64 = 32;

/// Degrees in a full turn of the hue circle a member directory row publishes.
const FULL_TURN: i64 = 360;

/// The palette slot a published hue falls in, matching `personColor` in the interface.
fn palette_color_of_hue(hue: i64) -> u8 {
    let turn = hue.rem_euclid(FULL_TURN);
    u8::try_from(turn * PALETTE_SIZE / FULL_TURN).unwrap_or(0)
}

/// The name and palette color a person publishes in the member directory of a shared space
/// this vault holds, `None` when no space lists them. A person in several spaces is read from
/// one of them in a stable order.
pub(crate) async fn member_directory_entry<'e, E>(
    executor: E,
    person: &PersonPublicKey,
) -> Result<Option<(String, u8)>, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    let row: Option<(String, i64)> = sqlx::query_as(
        "SELECT name, hue FROM collaboration_space_members WHERE person_id = ?
         ORDER BY space_id LIMIT 1",
    )
    .bind(person.contact_id())
    .fetch_optional(executor)
    .await
    .map_err(|error| db_error("load member directory row", error))?;
    Ok(row.map(|(name, hue)| (name, palette_color_of_hue(hue))))
}

/// The name this vault knows a person by: the contact name when they are a contact, else the name
/// they publish in the member directory of a shared space this vault holds, so people met through
/// a shared space are named without being contacts. `None` when neither gives a name fit to show.
pub(crate) async fn known_person_name(
    pool: &SqlitePool,
    person: &PersonPublicKey,
) -> Result<Option<String>, String> {
    let contact = contact_by_key(pool, &person.to_text())
        .await?
        .map(|contact| contact.display_name)
        .filter(|name| ganbaru_collaboration::shows_name(name));
    if contact.is_some() {
        return Ok(contact);
    }
    Ok(member_directory_entry(pool, person)
        .await?
        .map(|(name, _)| name)
        .filter(|name| ganbaru_collaboration::shows_name(name)))
}

#[cfg(test)]
pub(crate) async fn contact_by_id<'e, E>(
    executor: E,
    id: &str,
) -> Result<Option<ContactRow>, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {CONTACT_COLUMNS} FROM contacts WHERE id = ?"
    )))
    .bind(id)
    .fetch_optional(executor)
    .await
    .map_err(|error| db_error("load contact", error))
}

/// The row id of the contact for a person, derived from the public key so every enrolled device
/// names the same person with the same row.
pub(crate) fn contact_id(public_key: &str) -> String {
    format!("{CONTACT_ID_PREFIX}{public_key}")
}

/// A person to store as a contact row.
pub(crate) struct NewContact<'a> {
    pub public_key: &'a str,
    pub display_name: &'a str,
    pub color: u8,
    /// The person's verified signed card in text form, when one is known.
    pub card: Option<&'a str>,
}

/// Creates or updates an active contact with the given trust grants. A blocked contact is left
/// unchanged, because only an explicit unblock may clear a block. A known card replaces the
/// stored one; callers check it against the pinned card first. Returns whether a row was written.
pub(crate) async fn upsert_active_contact<'e, E>(
    executor: E,
    contact: NewContact<'_>,
    invite: &TrustGrant,
    message: &TrustGrant,
    now: DateTime<Utc>,
) -> Result<bool, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    let time = format_time(now);
    let id = contact_id(contact.public_key);
    let result = sqlx::query(
        "INSERT INTO contacts (
            id, public_key, display_name, color, card, state, invite_trust,
            invite_trust_expires_at, message_trust, message_trust_expires_at, accepted_at,
            blocked_at, created_at, updated_at
         ) VALUES (?, ?, ?, ?, ?, 'active', ?, ?, ?, ?, ?, NULL, ?, ?)
         ON CONFLICT(public_key) DO UPDATE SET
            display_name = excluded.display_name,
            color = excluded.color,
            card = coalesce(excluded.card, contacts.card),
            state = 'active',
            invite_trust = excluded.invite_trust,
            invite_trust_expires_at = excluded.invite_trust_expires_at,
            message_trust = excluded.message_trust,
            message_trust_expires_at = excluded.message_trust_expires_at,
            accepted_at = excluded.accepted_at,
            updated_at = excluded.updated_at
         WHERE contacts.state <> 'blocked'",
    )
    .bind(id)
    .bind(contact.public_key)
    .bind(contact.display_name)
    .bind(i64::from(contact.color))
    .bind(contact.card)
    .bind(invite.kind.as_str())
    .bind(&invite.expires_at)
    .bind(message.kind.as_str())
    .bind(&message.expires_at)
    .bind(&time)
    .bind(&time)
    .bind(&time)
    .execute(executor)
    .await
    .map_err(|error| db_error("store contact", error))?;
    Ok(result.rows_affected() == 1)
}

/// Creates or converts a contact row into a blocked one with no trust.
pub(crate) async fn block_contact<'e, E>(
    executor: E,
    contact: NewContact<'_>,
    now: DateTime<Utc>,
) -> Result<(), String>
where
    E: Executor<'e, Database = Sqlite>,
{
    let time = format_time(now);
    let id = contact_id(contact.public_key);
    sqlx::query(
        "INSERT INTO contacts (
            id, public_key, display_name, color, card, state, invite_trust,
            invite_trust_expires_at, message_trust, message_trust_expires_at, accepted_at,
            blocked_at, created_at, updated_at
         ) VALUES (
            ?, ?, ?, ?, ?, 'blocked', 'not_allowed', NULL, 'not_allowed', NULL, NULL, ?, ?, ?
         )
         ON CONFLICT(public_key) DO UPDATE SET
            state = 'blocked',
            invite_trust = 'not_allowed',
            invite_trust_expires_at = NULL,
            message_trust = 'not_allowed',
            message_trust_expires_at = NULL,
            blocked_at = excluded.blocked_at,
            updated_at = excluded.updated_at",
    )
    .bind(id)
    .bind(contact.public_key)
    .bind(contact.display_name)
    .bind(i64::from(contact.color))
    .bind(contact.card)
    .bind(&time)
    .bind(&time)
    .bind(&time)
    .execute(executor)
    .await
    .map_err(|error| db_error("block contact", error))?;
    Ok(())
}

/// The card text stored for a person, whatever their standing. Removing a contact keeps the
/// card, so a later re-add is still checked against the key it pinned.
pub(crate) async fn stored_contact_card<'e, E>(
    executor: E,
    public_key: &str,
) -> Result<Option<String>, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    let card: Option<Option<String>> =
        sqlx::query_scalar("SELECT card FROM contacts WHERE public_key = ?")
            .bind(public_key)
            .fetch_optional(executor)
            .await
            .map_err(|error| db_error("load contact card", error))?;
    Ok(card.flatten())
}

/// Updates both trust scopes of an active contact. Returns false on a revision mismatch.
pub(crate) async fn update_contact_trust<'e, E>(
    executor: E,
    id: &str,
    expected_revision: i64,
    invite: TrustGrant,
    message: TrustGrant,
    now: DateTime<Utc>,
) -> Result<bool, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query(
        "UPDATE contacts
         SET invite_trust = ?, invite_trust_expires_at = ?, message_trust = ?,
             message_trust_expires_at = ?, updated_at = ?
         WHERE id = ? AND revision = ? AND state = 'active'",
    )
    .bind(invite.kind.as_str())
    .bind(&invite.expires_at)
    .bind(message.kind.as_str())
    .bind(&message.expires_at)
    .bind(format_time(now))
    .bind(id)
    .bind(expected_revision)
    .execute(executor)
    .await
    .map_err(|error| db_error("update contact trust", error))?;
    Ok(result.rows_affected() == 1)
}

/// Removes a contact in the given state by giving it the removed standing with no trust.
/// Returns false on a revision or state mismatch.
///
/// The row stays so a removal merges with concurrent edits on enrolled devices as a standing:
/// a concurrent block still wins, and a concurrent accept or trust change cannot revive the
/// contact. Readers treat a removed row as no contact.
pub(crate) async fn remove_contact<'e, E>(
    executor: E,
    id: &str,
    expected_revision: i64,
    state: ContactState,
    now: DateTime<Utc>,
) -> Result<bool, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query(
        "UPDATE contacts
         SET state = 'removed', invite_trust = 'not_allowed', invite_trust_expires_at = NULL,
             message_trust = 'not_allowed', message_trust_expires_at = NULL, accepted_at = NULL,
             blocked_at = NULL, updated_at = ?
         WHERE id = ? AND revision = ? AND state = ?",
    )
    .bind(format_time(now))
    .bind(id)
    .bind(expected_revision)
    .bind(state.as_str())
    .execute(executor)
    .await
    .map_err(|error| db_error("remove contact", error))?;
    Ok(result.rows_affected() == 1)
}

#[cfg(test)]
pub(crate) async fn list_requests<'e, E>(executor: E) -> Result<Vec<RequestRow>, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {REQUEST_COLUMNS} FROM contact_requests ORDER BY created_at DESC, id"
    )))
    .fetch_all(executor)
    .await
    .map_err(|error| db_error("list contact requests", error))
}

/// Pending requests in both directions, newest first, one per direction and person. Enrolled
/// devices can each store a pending row for the same person, so only the newest is listed.
/// Handled requests, pending ones past their deadline, and ones created past the clock tolerance
/// are never listed; the last would otherwise sort as newest and hide the person's real request.
pub(crate) async fn list_pending_requests<'e, E>(
    executor: E,
    now: DateTime<Utc>,
) -> Result<Vec<RequestRow>, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {REQUEST_COLUMNS} FROM (
            SELECT *, row_number() OVER (
                PARTITION BY direction, public_key ORDER BY created_at DESC, id
            ) AS newest
            FROM contact_requests
            WHERE state = 'pending' AND expires_at > ? AND created_at <= ?
         )
         WHERE newest = 1
         ORDER BY created_at DESC, id"
    )))
    .bind(format_time(now))
    .bind(latest_created_at(now))
    .fetch_all(executor)
    .await
    .map_err(|error| db_error("list contact requests", error))
}

pub(crate) async fn request_by_id<'e, E>(
    executor: E,
    id: &str,
) -> Result<Option<RequestRow>, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {REQUEST_COLUMNS} FROM contact_requests WHERE id = ?"
    )))
    .bind(id)
    .fetch_optional(executor)
    .await
    .map_err(|error| db_error("load contact request", error))
}

/// The card text and digest stored with a request.
pub(crate) async fn request_card<'e, E>(
    executor: E,
    id: &str,
) -> Result<Option<(String, String)>, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_as("SELECT card, card_digest FROM contact_requests WHERE id = ?")
        .bind(id)
        .fetch_optional(executor)
        .await
        .map_err(|error| db_error("load contact request card", error))
}

/// The newest unexpired pending request in one direction with a person. Enrolled devices may
/// each have stored one, so several rows can be pending at once.
pub(crate) async fn pending_request<'e, E>(
    executor: E,
    direction: RequestDirection,
    public_key: &str,
    now: DateTime<Utc>,
) -> Result<Option<RequestRow>, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {REQUEST_COLUMNS} FROM contact_requests
         WHERE direction = ? AND public_key = ? AND state = 'pending' AND expires_at > ?
         ORDER BY created_at DESC, id LIMIT 1"
    )))
    .bind(direction.as_str())
    .bind(public_key)
    .bind(format_time(now))
    .fetch_optional(executor)
    .await
    .map_err(|error| db_error("load pending contact request", error))
}

/// Unexpired pending requests in one direction, oldest first.
pub(crate) async fn pending_requests<'e, E>(
    executor: E,
    direction: RequestDirection,
    now: DateTime<Utc>,
) -> Result<Vec<RequestRow>, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {REQUEST_COLUMNS} FROM contact_requests
         WHERE direction = ? AND state = 'pending' AND expires_at > ?
         ORDER BY created_at, id"
    )))
    .bind(direction.as_str())
    .bind(format_time(now))
    .fetch_all(executor)
    .await
    .map_err(|error| db_error("list pending contact requests", error))
}

/// The most recent request row from a person in any state.
pub(crate) async fn latest_request_from<'e, E>(
    executor: E,
    public_key: &str,
) -> Result<Option<RequestRow>, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {REQUEST_COLUMNS} FROM contact_requests
         WHERE public_key = ? ORDER BY created_at DESC, id LIMIT 1"
    )))
    .bind(public_key)
    .fetch_optional(executor)
    .await
    .map_err(|error| db_error("load latest contact request", error))
}

/// The newest received request a person stored under the id they chose, in any state.
#[cfg(any(desktop, test))]
pub(crate) async fn received_request_by_peer<'e, E>(
    executor: E,
    public_key: &str,
    peer_request_id: &str,
) -> Result<Option<RequestRow>, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {REQUEST_COLUMNS} FROM contact_requests
         WHERE public_key = ? AND peer_request_id = ? AND direction = 'received'
         ORDER BY created_at DESC, id LIMIT 1"
    )))
    .bind(public_key)
    .bind(peer_request_id)
    .fetch_optional(executor)
    .await
    .map_err(|error| db_error("load received contact request", error))
}

/// A request row to insert.
pub(crate) struct NewRequest<'a> {
    pub id: &'a str,
    pub direction: RequestDirection,
    pub public_key: &'a str,
    /// The requester's id for a received request; `None` for a sent one.
    pub peer_request_id: Option<&'a str>,
    pub display_name: &'a str,
    pub color: u8,
    pub card: &'a str,
    pub card_digest: &'a str,
    pub endpoint_hint: &'a str,
    pub coordinator_fingerprint: &'a str,
    pub invite_trust: TrustKind,
    pub message_trust: TrustKind,
    pub expires_at: DateTime<Utc>,
}

pub(crate) async fn insert_request<'e, E>(
    executor: E,
    request: NewRequest<'_>,
    now: DateTime<Utc>,
) -> Result<(), String>
where
    E: Executor<'e, Database = Sqlite>,
{
    let time = format_time(now);
    sqlx::query(
        "INSERT INTO contact_requests (
            id, direction, public_key, peer_request_id, display_name, color, card, card_digest,
            endpoint_hint, coordinator_fingerprint, invite_trust, message_trust, state,
            expires_at, created_at, updated_at
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'pending', ?, ?, ?)",
    )
    .bind(request.id)
    .bind(request.direction.as_str())
    .bind(request.public_key)
    .bind(request.peer_request_id)
    .bind(request.display_name)
    .bind(i64::from(request.color))
    .bind(request.card)
    .bind(request.card_digest)
    .bind(request.endpoint_hint)
    .bind(request.coordinator_fingerprint)
    .bind(request.invite_trust.as_str())
    .bind(request.message_trust.as_str())
    .bind(format_time(request.expires_at))
    .bind(&time)
    .bind(&time)
    .execute(executor)
    .await
    .map_err(|error| db_error("store contact request", error))?;
    Ok(())
}

/// Removes pending rows in one direction from a person so a newer request can replace them.
#[cfg(any(desktop, test))]
pub(crate) async fn delete_pending<'e, E>(
    executor: E,
    direction: RequestDirection,
    public_key: &str,
) -> Result<(), String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "DELETE FROM contact_requests
         WHERE direction = ? AND public_key = ? AND state = 'pending'",
    )
    .bind(direction.as_str())
    .bind(public_key)
    .execute(executor)
    .await
    .map_err(|error| db_error("replace pending contact request", error))?;
    Ok(())
}

/// Removes the pending requests sent to a person other than `kept`, which replaces them.
pub(crate) async fn delete_other_pending_sent<'e, E>(
    executor: E,
    public_key: &str,
    kept: &str,
) -> Result<(), String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "DELETE FROM contact_requests
         WHERE direction = 'sent' AND public_key = ? AND state = 'pending' AND id <> ?",
    )
    .bind(public_key)
    .bind(kept)
    .execute(executor)
    .await
    .map_err(|error| db_error("replace pending contact requests", error))?;
    Ok(())
}

/// Removes the pending sent request `id`, which never reached its recipient.
#[cfg(any(desktop, test))]
pub(crate) async fn delete_pending_sent<'e, E>(executor: E, id: &str) -> Result<(), String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "DELETE FROM contact_requests
         WHERE id = ? AND direction = 'sent' AND state = 'pending'",
    )
    .bind(id)
    .execute(executor)
    .await
    .map_err(|error| db_error("remove an undelivered contact request", error))?;
    Ok(())
}

/// Replaces the trust the pending sent request `id` grants once accepted.
pub(crate) async fn set_sent_trust<'e, E>(
    executor: E,
    id: &str,
    invite_trust: TrustKind,
    message_trust: TrustKind,
    now: DateTime<Utc>,
) -> Result<(), String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "UPDATE contact_requests SET invite_trust = ?, message_trust = ?, updated_at = ?
         WHERE id = ? AND direction = 'sent' AND state = 'pending'",
    )
    .bind(invite_trust.as_str())
    .bind(message_trust.as_str())
    .bind(format_time(now))
    .bind(id)
    .execute(executor)
    .await
    .map_err(|error| db_error("update contact request trust", error))?;
    Ok(())
}

/// Moves every pending request in one direction from a person to a final state.
pub(crate) async fn close_pending_from<'e, E>(
    executor: E,
    direction: RequestDirection,
    public_key: &str,
    state: ClosedRequestState,
    now: DateTime<Utc>,
) -> Result<(), String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "UPDATE contact_requests
         SET state = ?, updated_at = ?
         WHERE direction = ? AND public_key = ? AND state = 'pending'",
    )
    .bind(state.state().as_str())
    .bind(format_time(now))
    .bind(direction.as_str())
    .bind(public_key)
    .execute(executor)
    .await
    .map_err(|error| db_error("close pending contact requests", error))?;
    Ok(())
}

/// Moves a request to a final state. With an expected revision, returns false on a mismatch.
pub(crate) async fn set_request_state<'e, E>(
    executor: E,
    id: &str,
    expected_revision: Option<i64>,
    state: ClosedRequestState,
    error_code: Option<&str>,
    now: DateTime<Utc>,
) -> Result<bool, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query(
        "UPDATE contact_requests
         SET state = ?, last_error_code = ?, updated_at = ?
         WHERE id = ? AND state = 'pending' AND (? IS NULL OR revision = ?)",
    )
    .bind(state.state().as_str())
    .bind(error_code)
    .bind(format_time(now))
    .bind(id)
    .bind(expected_revision)
    .bind(expected_revision)
    .execute(executor)
    .await
    .map_err(|error| db_error("update contact request", error))?;
    Ok(result.rows_affected() == 1)
}

#[cfg(any(desktop, test))]
pub(crate) async fn pending_received_count<'e, E>(executor: E) -> Result<i64, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_scalar(
        "SELECT count(*) FROM contact_requests
         WHERE direction = 'received' AND state = 'pending'",
    )
    .fetch_one(executor)
    .await
    .map_err(|error| db_error("count pending contact requests", error))
}

/// Whether the request row `r` comes from a person this person knows: an active contact, or
/// someone they sent a request that is still pending. Binds the current time once.
#[cfg(any(desktop, test))]
const FROM_KNOWN_PERSON: &str = "(
    EXISTS (
        SELECT 1 FROM contacts c WHERE c.public_key = r.public_key AND c.state = 'active'
    )
    OR EXISTS (
        SELECT 1 FROM contact_requests s
        WHERE s.direction = 'sent' AND s.public_key = r.public_key AND s.state = 'pending'
          AND s.expires_at > ?
    )
)";

/// Whether this person knows `public_key`, as [`FROM_KNOWN_PERSON`] defines it.
#[cfg(any(desktop, test))]
pub(crate) async fn is_known_person<'e, E>(
    executor: E,
    public_key: &str,
    now: DateTime<Utc>,
) -> Result<bool, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT {FROM_KNOWN_PERSON} FROM (SELECT ? AS public_key) r"
    )))
    .bind(format_time(now))
    .bind(public_key)
    .fetch_one(executor)
    .await
    .map_err(|error| db_error("read whether a person is known", error))
}

/// Records that the answer to the stored request `peer_request_id` of `public_key` is owed
/// through the requester's mailbox. It writes nothing when no such request is stored, or when
/// the requester is blocked.
#[cfg(any(desktop, test))]
pub(crate) async fn owe_mailbox_answer<'e, E>(
    executor: E,
    public_key: &str,
    peer_request_id: &str,
) -> Result<(), String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "INSERT OR IGNORE INTO contact_mailbox_answers (request_id)
         SELECT r.id FROM contact_requests r
         WHERE r.direction = 'received' AND r.public_key = ? AND r.peer_request_id = ?
           AND NOT EXISTS (
             SELECT 1 FROM contacts c WHERE c.public_key = r.public_key AND c.state = 'blocked'
           )",
    )
    .bind(public_key)
    .bind(peer_request_id)
    .execute(executor)
    .await
    .map_err(|error| db_error("record an owed contact answer", error))?;
    Ok(())
}

/// Deletes the owed answers that will never be sent: their request is gone, expired, or past
/// its deadline, or its requester is blocked. With no owed answer it writes nothing, so the
/// mailbox pass of a vault without contacts stays read-only.
#[cfg(any(desktop, test))]
pub(crate) async fn prune_mailbox_answers(
    pool: &SqlitePool,
    now: DateTime<Utc>,
) -> Result<(), String> {
    let any_owed: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM contact_mailbox_answers)")
        .fetch_one(pool)
        .await
        .map_err(|error| db_error("check owed contact answers", error))?;
    if !any_owed {
        return Ok(());
    }
    sqlx::query(
        "DELETE FROM contact_mailbox_answers
         WHERE NOT EXISTS (
            SELECT 1 FROM contact_requests r
            WHERE r.id = contact_mailbox_answers.request_id AND r.direction = 'received'
              AND r.state <> 'expired' AND r.expires_at > ?
              AND NOT EXISTS (
                SELECT 1 FROM contacts c
                WHERE c.public_key = r.public_key AND c.state = 'blocked'
              )
         )",
    )
    .bind(format_time(now))
    .execute(pool)
    .await
    .map_err(|error| db_error("prune owed contact answers", error))?;
    Ok(())
}

/// The row ids, requester-chosen ids, and attempt counts of owed answers whose request was
/// answered and whose next attempt is due, in the order they fell due.
#[cfg(any(desktop, test))]
pub(crate) async fn due_mailbox_answers<'e, E>(
    executor: E,
    now: DateTime<Utc>,
    limit: i64,
) -> Result<Vec<(String, String, i64)>, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_as(
        "SELECT a.request_id, r.peer_request_id, a.attempts
         FROM contact_mailbox_answers a
         JOIN contact_requests r ON r.id = a.request_id
         WHERE r.state IN ('accepted', 'declined') AND r.peer_request_id IS NOT NULL
           AND a.next_at_ms <= ?
         ORDER BY a.next_at_ms, a.request_id
         LIMIT ?",
    )
    .bind(now.timestamp_millis())
    .bind(limit)
    .fetch_all(executor)
    .await
    .map_err(|error| db_error("list due contact answers", error))
}

/// Schedules the next attempt of the owed answer to the request row `id` after one that failed.
#[cfg(any(desktop, test))]
pub(crate) async fn retry_mailbox_answer<'e, E>(
    executor: E,
    id: &str,
    next_at_ms: i64,
) -> Result<(), String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "UPDATE contact_mailbox_answers SET attempts = attempts + 1, next_at_ms = ?
         WHERE request_id = ?",
    )
    .bind(next_at_ms)
    .bind(id)
    .execute(executor)
    .await
    .map_err(|error| db_error("schedule a contact answer", error))?;
    Ok(())
}

/// Forgets the owed answer to the request row `id`.
#[cfg(any(desktop, test))]
pub(crate) async fn forget_mailbox_answer<'e, E>(executor: E, id: &str) -> Result<(), String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query("DELETE FROM contact_mailbox_answers WHERE request_id = ?")
        .bind(id)
        .execute(executor)
        .await
        .map_err(|error| db_error("forget a contact answer", error))?;
    Ok(())
}

/// How many pending received requests come from people this person knows.
#[cfg(any(desktop, test))]
pub(crate) async fn known_pending_received_count<'e, E>(
    executor: E,
    now: DateTime<Utc>,
) -> Result<i64, String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT count(*) FROM contact_requests r
         WHERE r.direction = 'received' AND r.state = 'pending' AND {FROM_KNOWN_PERSON}"
    )))
    .bind(format_time(now))
    .fetch_one(executor)
    .await
    .map_err(|error| db_error("count pending contact requests of known people", error))
}

/// Deletes pending received requests until at most `keep` remain: those of strangers first, and
/// the oldest first among each. A deleted request looks pending to its requester until it
/// expires on their side.
#[cfg(any(desktop, test))]
pub(crate) async fn delete_oldest_pending_received<'e, E>(
    executor: E,
    keep: i64,
    now: DateTime<Utc>,
) -> Result<(), String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(AssertSqlSafe(format!(
        "DELETE FROM contact_requests
         WHERE id IN (
            SELECT r.id FROM contact_requests r
            WHERE r.direction = 'received' AND r.state = 'pending'
            ORDER BY {FROM_KNOWN_PERSON} DESC, r.created_at DESC, r.id DESC
            LIMIT -1 OFFSET ?
         )"
    )))
    .bind(format_time(now))
    .bind(keep)
    .execute(executor)
    .await
    .map_err(|error| db_error("delete oldest contact requests", error))?;
    Ok(())
}

/// Deletes handled (accepted, declined, or expired) requests last changed before `cutoff`,
/// and the oldest handled requests beyond the newest `keep`. Requests changed at the same time
/// count the one stored last on this device as newer, because ids are random.
pub(crate) async fn prune_handled_requests<'e, E>(
    executor: E,
    cutoff: DateTime<Utc>,
    keep: i64,
) -> Result<(), String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "DELETE FROM contact_requests
         WHERE state <> 'pending' AND (
            updated_at < ?
            OR id IN (
                SELECT id FROM contact_requests
                WHERE state <> 'pending'
                ORDER BY updated_at DESC, created_at DESC, rowid DESC
                LIMIT -1 OFFSET ?
            )
         )",
    )
    .bind(format_time(cutoff))
    .bind(keep)
    .execute(executor)
    .await
    .map_err(|error| db_error("prune handled contact requests", error))?;
    Ok(())
}

/// Records a delivery or polling attempt on a sent request. Attempts are device-local and
/// leave the replicated columns untouched, so polling publishes nothing to enrolled devices. Only
/// a pending request records attempts: a late attempt result after a local close leaves the
/// closed row as it was.
pub(crate) async fn touch_request_attempt<'e, E>(
    executor: E,
    id: &str,
    now: DateTime<Utc>,
    error_code: Option<&str>,
) -> Result<(), String>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "UPDATE contact_requests
         SET last_attempt_at = ?, last_error_code = ?
         WHERE id = ? AND state = 'pending'",
    )
    .bind(format_time(now))
    .bind(error_code)
    .bind(id)
    .execute(executor)
    .await
    .map_err(|error| db_error("record contact request attempt", error))?;
    Ok(())
}

/// Expires every pending request whose deadline passed or whose creation time sits past the clock
/// tolerance, then every one [`close_unreadable_requests`] closes. Both clock rules judge the
/// local clock, so they run only where requests are received; a device that follows a coordinator
/// hides those rows when listing and leaves the row itself alone.
pub(crate) async fn expire_stale_requests(
    pool: &SqlitePool,
    now: DateTime<Utc>,
) -> Result<(), String> {
    // A write with nothing to change still takes the write lock and signals a commit, so a vault
    // with no pending request stays read-only on every poll.
    let any_pending: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM contact_requests WHERE state = 'pending')")
            .fetch_one(pool)
            .await
            .map_err(|error| db_error("check pending contact requests", error))?;
    if !any_pending {
        return Ok(());
    }
    let time = format_time(now);
    sqlx::query(
        "UPDATE contact_requests
         SET state = 'expired', updated_at = ?
         WHERE state = 'pending' AND (expires_at <= ? OR created_at > ?)",
    )
    .bind(&time)
    .bind(&time)
    .bind(latest_created_at(now))
    .execute(pool)
    .await
    .map_err(|error| db_error("expire stale contact requests", error))?;
    close_unreadable_requests(pool, now).await
}

/// Expires every pending request no reader can show. Admission refuses these rows, but a snapshot
/// copy skips admission, and no clock enters the decision, so every device runs this.
pub(crate) async fn close_unreadable_requests(
    pool: &SqlitePool,
    now: DateTime<Utc>,
) -> Result<(), String> {
    let time = format_time(now);
    let pending: Vec<RequestRow> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {REQUEST_COLUMNS} FROM contact_requests WHERE state = 'pending'"
    )))
    .fetch_all(pool)
    .await
    .map_err(|error| db_error("read pending contact requests", error))?;
    for row in pending.iter().filter(|row| row.view().is_err()) {
        sqlx::query(
            "UPDATE contact_requests
             SET state = 'expired', updated_at = ?
             WHERE id = ? AND state = 'pending'",
        )
        .bind(&time)
        .bind(&row.id)
        .execute(pool)
        .await
        .map_err(|error| db_error("expire unreadable contact request", error))?;
    }
    Ok(())
}

/// The newest creation time a request can honestly carry at `now`.
fn latest_created_at(now: DateTime<Utc>) -> String {
    format_time(now + Duration::days(CLOCK_TOLERANCE_DAYS))
}
