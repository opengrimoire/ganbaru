//! Contacts: the local person identity, signed contact cards, contacts with trust scopes,
//! blocked contacts, and contact requests exchanged over the LAN handoff transport or a relay
//! mailbox.
//!
//! The person's private key never enters the vault; it lives in native credential storage on
//! desktop and in an app-private file on Android. Everything else is vault SQLite state.

pub(crate) mod card;
pub(crate) mod collaboration;
pub(crate) mod identity;
#[cfg(any(desktop, test))]
pub(crate) mod mailbox;
pub(crate) mod requests;
pub(crate) mod store;
#[cfg(test)]
pub(crate) mod tests;

use crate::vault::handoff::protocol::QrMatrix;
use ganbaru_contacts::TrustKind;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use store::{ContactState, RequestDirection, RequestState};
use tauri::{AppHandle, Runtime};

/// Stable Contacts failure codes the frontend branches on.
#[derive(Debug, Serialize)]
#[serde(tag = "code", content = "message", rename_all = "snake_case")]
pub enum ContactsError {
    /// No identity exists yet and this device cannot create one.
    IdentityUnavailable(String),
    /// The identity exists but this device holds no copy of the private key.
    KeyUnavailable(String),
    /// The profile has no display name, so no card can be signed.
    ProfileIncomplete(String),
    /// The card text or QR payload did not decode or verify.
    InvalidCard(String),
    /// The recipient regenerated their card after this one was issued.
    CardRevoked(String),
    /// The recipient could not be reached through the hint in the card.
    RecipientUnreachable(String),
    /// The recipient's mailbox takes no more messages, or no more from this network, for now.
    #[cfg_attr(mobile, allow(dead_code))]
    MailboxFull(String),
    /// Only a mailbox reaches the recipient, and this person has none for the answer.
    #[cfg_attr(mobile, allow(dead_code))]
    OwnMailboxMissing(String),
    /// The row changed since the frontend last read it.
    RevisionConflict(String),
    Failed(String),
}

impl From<String> for ContactsError {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

impl ContactsError {
    /// The failure message without its code.
    pub(crate) fn into_message(self) -> String {
        match self {
            Self::IdentityUnavailable(message)
            | Self::KeyUnavailable(message)
            | Self::ProfileIncomplete(message)
            | Self::InvalidCard(message)
            | Self::CardRevoked(message)
            | Self::RecipientUnreachable(message)
            | Self::MailboxFull(message)
            | Self::OwnMailboxMissing(message)
            | Self::RevisionConflict(message)
            | Self::Failed(message) => message,
        }
    }
}

/// The local person as the frontend sees it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentityView {
    pub public_key: String,
    pub contact_id: String,
    pub card_revision: i64,
    pub private_key_available: bool,
}

/// A freshly signed local card.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardView {
    pub text: String,
    pub qr: QrMatrix,
    pub verification_code: String,
    pub display_name: String,
    pub color: u8,
    /// Empty when nobody can reach this person over the LAN right now.
    pub endpoint_hint: String,
    /// Whether the card names a relay mailbox, which takes requests while no LAN path answers.
    pub has_mailbox: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalCardView {
    pub identity: IdentityView,
    /// Absent while this device holds no private key copy.
    pub card: Option<CardView>,
}

/// A decoded card that has not been acted on.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedCardView {
    pub display_name: String,
    /// The full name the card shares, absent when the person shares none.
    pub full_name: Option<String>,
    pub color: u8,
    pub verification_code: String,
    pub public_key: String,
    pub contact_id: String,
    pub has_endpoint: bool,
    pub is_self: bool,
    pub existing_state: Option<ContactState>,
    pub pending_sent: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactView {
    pub id: String,
    pub public_key: String,
    pub display_name: String,
    /// The full name the contact's card shares, absent when they share none.
    pub full_name: Option<String>,
    pub color: u8,
    pub state: ContactState,
    pub invite_trust: TrustKind,
    pub invite_trust_expires_at: Option<String>,
    pub message_trust: TrustKind,
    pub message_trust_expires_at: Option<String>,
    pub accepted_at: Option<String>,
    pub blocked_at: Option<String>,
    pub revision: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactRequestView {
    pub id: String,
    pub direction: RequestDirection,
    pub public_key: String,
    pub contact_id: String,
    pub display_name: String,
    /// The full name the request's card shares, absent when the person shares none.
    pub full_name: Option<String>,
    pub color: u8,
    pub verification_code: String,
    pub invite_trust: TrustKind,
    pub message_trust: TrustKind,
    pub state: RequestState,
    pub expires_at: String,
    pub last_attempt_at: Option<String>,
    pub last_error_code: Option<String>,
    pub revision: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactsSnapshot {
    pub identity: Option<IdentityView>,
    pub contacts: Vec<ContactView>,
    pub requests: Vec<ContactRequestView>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendContactRequest {
    pub card_text: String,
    pub invite_trust: TrustKind,
    pub message_trust: TrustKind,
}

/// A contact request to a person this person shares a space with, by their person key.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendMemberContactRequest {
    pub public_key: String,
    pub invite_trust: TrustKind,
    pub message_trust: TrustKind,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptContactRequest {
    pub id: String,
    pub expected_revision: i64,
    pub invite_trust: TrustKind,
    pub message_trust: TrustKind,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowRevision {
    pub id: String,
    pub expected_revision: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockPersonRequest {
    pub public_key: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateTrustRequest {
    pub id: String,
    pub expected_revision: i64,
    pub invite_trust: TrustKind,
    pub message_trust: TrustKind,
}

pub(crate) async fn contacts_pool<R: Runtime>(app: &AppHandle<R>) -> Result<SqlitePool, String> {
    crate::db::connect_vault(app).await
}

/// Whether the active vault holds a person identity, so a card handed out earlier may name
/// this device. Only the identity row is read, never the keyring. A vault database that exists
/// but cannot be read counts as holding one, so requests keep arriving.
#[cfg(desktop)]
pub(crate) async fn person_identity_exists<R: Runtime>(app: &AppHandle<R>) -> bool {
    let Ok(database) = crate::vault::active_database_path(app) else {
        return false;
    };
    if !database.is_file() {
        return false;
    }
    match contacts_pool(app).await {
        Ok(pool) => identity::load_identity_row(&pool)
            .await
            .map_or(true, |row| row.is_some()),
        Err(_) => true,
    }
}

/// Starts the listener a contact card names before the card is signed, on a desktop that
/// coordinates its own devices. Without a LAN address the card stays unreachable, as before.
async fn ensure_card_endpoint<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(desktop)]
    if let Err(error) = crate::vault::handoff::ensure_desktop_coordinator(app).await {
        eprintln!("contact card delivery listener is unavailable: {error}");
    }
    #[cfg(not(desktop))]
    let _ = app;
}

/// Views of the rows that can be shown. A row can arrive through sync, so one that cannot be
/// read is skipped and logged and leaves the rest of the list usable.
fn request_views(rows: &[store::RequestRow]) -> Vec<ContactRequestView> {
    rows.iter()
        .filter_map(|row| {
            row.view()
                .inspect_err(|error| {
                    eprintln!("skipping unreadable contact request {:?}: {error}", row.id);
                })
                .ok()
        })
        .collect()
}

/// Views of the contacts that can be shown. A snapshot copy can hold a row no adapter checked,
/// so one that cannot be read is skipped and logged and leaves the rest of the list usable.
/// Authorization reads rows directly, so a skipped block still applies.
fn contact_views(rows: Vec<store::ContactRow>) -> Vec<ContactView> {
    rows.into_iter()
        .filter_map(|row| {
            let id = row.id.clone();
            row.view()
                .inspect_err(|error| eprintln!("skipping unreadable contact {id:?}: {error}"))
                .ok()
        })
        .collect()
}

async fn snapshot<R: Runtime>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
) -> Result<ContactsSnapshot, ContactsError> {
    let identity = identity::load_identity(app, pool)
        .await?
        .map(|identity| identity.view());
    let contacts = contact_views(store::list_contacts(pool).await?);
    let requests = request_views(&store::list_pending_requests(pool, store::now()).await?);
    Ok(ContactsSnapshot {
        identity,
        contacts,
        requests,
    })
}

#[tauri::command]
pub async fn contacts_list<R: Runtime>(
    app: AppHandle<R>,
) -> Result<ContactsSnapshot, ContactsError> {
    let pool = contacts_pool(&app).await?;
    snapshot(&app, &pool).await
}

#[tauri::command]
pub async fn contacts_local_card<R: Runtime>(
    app: AppHandle<R>,
) -> Result<LocalCardView, ContactsError> {
    ensure_card_endpoint(&app).await;
    let pool = contacts_pool(&app).await?;
    let identity = identity::ensure_identity(&app, &pool).await?;
    card::local_card_view(&app, &identity).await
}

#[tauri::command]
pub async fn contacts_regenerate_card<R: Runtime>(
    app: AppHandle<R>,
) -> Result<LocalCardView, ContactsError> {
    ensure_card_endpoint(&app).await;
    let pool = contacts_pool(&app).await?;
    let identity = identity::ensure_identity(&app, &pool).await?;
    let identity = card::rotate_card(&pool, identity).await?;
    card::local_card_view(&app, &identity).await
}

#[tauri::command]
pub async fn contacts_parse_card<R: Runtime>(
    app: AppHandle<R>,
    text: String,
) -> Result<ParsedCardView, ContactsError> {
    let signed = ganbaru_contacts::decode_card_text(&text)
        .map_err(|error| ContactsError::InvalidCard(error.to_string()))?;
    let pool = contacts_pool(&app).await?;
    let identity = identity::load_identity(&app, &pool).await?;
    let public_key = signed.card.public_key.to_text();
    let existing = store::contact_by_key(&pool, &public_key).await?;
    let pending_sent =
        store::pending_request(&pool, RequestDirection::Sent, &public_key, store::now())
            .await?
            .is_some();
    Ok(ParsedCardView {
        display_name: signed.card.display_name.clone(),
        full_name: Some(signed.card.full_name.clone()).filter(|name| !name.is_empty()),
        color: signed.card.color,
        verification_code: signed.verification_code(),
        contact_id: signed.card.public_key.contact_id(),
        // Only desktops deliver through a mailbox.
        has_endpoint: (cfg!(desktop) && signed.card.mailbox.is_some())
            || (signed.card.coordinator_fingerprint.is_some()
                && signed.card.endpoint_hint.parse().is_ok_and(|endpoint| {
                    ganbaru_handoff::dial::validate_dial_endpoint(endpoint).is_ok()
                })),
        is_self: identity.is_some_and(|identity| identity.public_key == signed.card.public_key),
        existing_state: existing.and_then(|row| ContactState::parse(&row.state)),
        pending_sent,
        public_key,
    })
}

#[tauri::command]
pub async fn contacts_decode_card_qr(
    width: usize,
    height: usize,
    luma: Vec<u8>,
) -> Result<String, ContactsError> {
    card::decode_card_qr(width, height, &luma)
}

#[tauri::command]
pub async fn contacts_send_request<R: Runtime>(
    app: AppHandle<R>,
    request: SendContactRequest,
) -> Result<ContactsSnapshot, ContactsError> {
    ensure_card_endpoint(&app).await;
    let pool = contacts_pool(&app).await?;
    let identity = identity::ensure_identity(&app, &pool).await?;
    requests::send_request(
        &app,
        &pool,
        &identity,
        &request.card_text,
        request.invite_trust,
        request.message_trust,
    )
    .await?;
    snapshot(&app, &pool).await
}

/// Sends a contact request to a person this person shares a space with, from the signed card
/// they publish in that space's member directory. The request then follows the same path as one
/// sent from a pasted card.
#[tauri::command]
pub async fn contacts_send_member_request<R: Runtime>(
    app: AppHandle<R>,
    request: SendMemberContactRequest,
) -> Result<ContactsSnapshot, ContactsError> {
    let person = ganbaru_contacts::PersonPublicKey::from_text(&request.public_key)
        .map_err(|error| ContactsError::InvalidCard(format!("person key: {error}")))?;
    ensure_card_endpoint(&app).await;
    let pool = contacts_pool(&app).await?;
    let identity = identity::ensure_identity(&app, &pool).await?;
    let now_ms = crate::vault::now_utc().timestamp_millis();
    let card = crate::collaboration::member_cards::member_card_of(&pool, &person, now_ms)
        .await?
        .ok_or_else(|| {
            ContactsError::InvalidCard(
                "this person publishes no contact card in a space you share".to_string(),
            )
        })?;
    requests::send_request(
        &app,
        &pool,
        &identity,
        &card.text(),
        request.invite_trust,
        request.message_trust,
    )
    .await?;
    snapshot(&app, &pool).await
}

#[tauri::command]
pub async fn contacts_accept_request<R: Runtime>(
    app: AppHandle<R>,
    request: AcceptContactRequest,
) -> Result<ContactsSnapshot, ContactsError> {
    let pool = contacts_pool(&app).await?;
    requests::accept_request(
        &pool,
        &request.id,
        request.expected_revision,
        request.invite_trust,
        request.message_trust,
        store::now(),
    )
    .await?;
    wake_mailbox_pass(&app);
    snapshot(&app, &pool).await
}

/// Has the mailbox pass send an answer that is owed through a mailbox without waiting its
/// interval.
#[cfg(desktop)]
fn wake_mailbox_pass<R: Runtime>(app: &AppHandle<R>) {
    use tauri::Manager;
    app.state::<crate::collaboration::CollaborationPass>()
        .wake();
}

/// Android polls no mailbox and owes no answer through one.
#[cfg(mobile)]
fn wake_mailbox_pass<R: Runtime>(_app: &AppHandle<R>) {}

#[tauri::command]
pub async fn contacts_decline_request<R: Runtime>(
    app: AppHandle<R>,
    request: RowRevision,
) -> Result<ContactsSnapshot, ContactsError> {
    let pool = contacts_pool(&app).await?;
    requests::close_request(
        &pool,
        &request.id,
        request.expected_revision,
        requests::RequestClosure::Decline,
    )
    .await?;
    wake_mailbox_pass(&app);
    snapshot(&app, &pool).await
}

#[tauri::command]
pub async fn contacts_cancel_request<R: Runtime>(
    app: AppHandle<R>,
    request: RowRevision,
) -> Result<ContactsSnapshot, ContactsError> {
    let pool = contacts_pool(&app).await?;
    requests::close_request(
        &pool,
        &request.id,
        request.expected_revision,
        requests::RequestClosure::Cancel,
    )
    .await?;
    snapshot(&app, &pool).await
}

#[tauri::command]
pub async fn contacts_block<R: Runtime>(
    app: AppHandle<R>,
    request: BlockPersonRequest,
) -> Result<ContactsSnapshot, ContactsError> {
    let pool = contacts_pool(&app).await?;
    requests::block_person(&pool, &request.public_key, store::now()).await?;
    snapshot(&app, &pool).await
}

#[tauri::command]
pub async fn contacts_unblock<R: Runtime>(
    app: AppHandle<R>,
    request: RowRevision,
) -> Result<ContactsSnapshot, ContactsError> {
    let pool = contacts_pool(&app).await?;
    remove_contact_in_state(
        &pool,
        &request.id,
        request.expected_revision,
        ContactState::Blocked,
    )
    .await?;
    snapshot(&app, &pool).await
}

#[tauri::command]
pub async fn contacts_remove<R: Runtime>(
    app: AppHandle<R>,
    request: RowRevision,
) -> Result<ContactsSnapshot, ContactsError> {
    let pool = contacts_pool(&app).await?;
    remove_contact_in_state(
        &pool,
        &request.id,
        request.expected_revision,
        ContactState::Active,
    )
    .await?;
    snapshot(&app, &pool).await
}

#[tauri::command]
pub async fn contacts_update_trust<R: Runtime>(
    app: AppHandle<R>,
    request: UpdateTrustRequest,
) -> Result<ContactsSnapshot, ContactsError> {
    let pool = contacts_pool(&app).await?;
    let now = store::now();
    let updated = store::update_contact_trust(
        &pool,
        &request.id,
        request.expected_revision,
        store::TrustGrant::new(request.invite_trust, now),
        store::TrustGrant::new(request.message_trust, now),
        now,
    )
    .await?;
    if !updated {
        return Err(ContactsError::RevisionConflict(
            "the contact changed since it was last read".to_string(),
        ));
    }
    snapshot(&app, &pool).await
}

#[tauri::command]
pub async fn contacts_sync_requests<R: Runtime>(
    app: AppHandle<R>,
) -> Result<ContactsSnapshot, ContactsError> {
    let pool = contacts_pool(&app).await?;
    if let Some(identity) = identity::load_identity(&app, &pool).await?
        && identity.key.is_some()
        && !requests::follows_coordinator(&app)?
    {
        requests::poll_sent_requests(&pool, &identity).await?;
    }
    snapshot(&app, &pool).await
}

/// Writes a PNG rendering of the card to a user-selected path. Returns false when cancelled.
#[cfg(desktop)]
#[tauri::command]
pub async fn contacts_save_card_image(
    app: AppHandle,
    title: String,
    file_name: String,
    png_base64: String,
) -> Result<bool, ContactsError> {
    const MAX_PNG_BYTES: usize = 2 * 1024 * 1024;
    use base64::Engine;
    if png_base64.len() > MAX_PNG_BYTES.div_ceil(3) * 4 {
        return Err(ContactsError::Failed("card image is too large".to_string()));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(png_base64)
        .map_err(|error| ContactsError::Failed(format!("decode card image: {error}")))?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(ContactsError::Failed("card image is not a PNG".to_string()));
    }
    let picked = tauri::async_runtime::spawn_blocking(move || {
        crate::vault::pick_save_path(
            &app,
            &title,
            &file_name,
            "PNG image",
            &["png"],
            crate::vault::existing_downloads_directory(&app),
        )
    })
    .await
    .map_err(|error| ContactsError::Failed(format!("save dialog: {error}")))??;
    let Some(path) = picked else {
        return Ok(false);
    };
    if path.extension().and_then(|value| value.to_str()) != Some("png") {
        return Err(ContactsError::Failed(
            "card image must be saved as a PNG file".to_string(),
        ));
    }
    std::fs::write(&path, bytes)
        .map_err(|error| ContactsError::Failed(format!("write card image: {error}")))?;
    Ok(true)
}

async fn remove_contact_in_state(
    pool: &SqlitePool,
    id: &str,
    expected_revision: i64,
    state: ContactState,
) -> Result<(), ContactsError> {
    let removed = store::remove_contact(pool, id, expected_revision, state, store::now()).await?;
    if removed {
        Ok(())
    } else {
        Err(ContactsError::RevisionConflict(
            "the contact changed since it was last read".to_string(),
        ))
    }
}
