//! Contacts: signed contact cards, trust scopes, blocked contacts, and contact requests exchanged
//! over the LAN sync transport or a relay mailbox, on top of the stored people in
//! [`ganbaru_people`].

pub(crate) mod card;
pub(crate) mod collaboration;
pub(crate) mod commands;
pub(crate) mod key_release;
#[cfg(any(desktop, test))]
pub(crate) mod mailbox;
pub(crate) mod requests;
#[cfg(test)]
pub(crate) mod tests;

use crate::peers::{Collaboration, PeersStore, SyncServices};
use crate::sync::lan::protocol::QrMatrix;
use ganbaru_contacts::TrustKind;
use ganbaru_people::{
    ContactRequestView, ContactView, ContactsError, IdentityView, rotate_card, store,
};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use store::{ContactState, RequestDirection};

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

/// Whether the active vault holds a person identity, so a card handed out earlier may name
/// this device. Only the identity row is read, never the keyring. A vault database that exists
/// but cannot be read counts as holding one, so requests keep arriving.
#[cfg(desktop)]
pub(crate) async fn person_identity_exists(peers: &PeersStore) -> bool {
    let Ok(database) = ganbaru_vault::active_database_path_in(peers.vault().config_dir()) else {
        return false;
    };
    if !database.is_file() {
        return false;
    }
    match peers.vault().connect().await {
        Ok(pool) => ganbaru_people::identity::load_identity_row(&pool)
            .await
            .map_or(true, |row| row.is_some()),
        Err(_) => true,
    }
}

/// Starts the listener a contact card names before the card is signed, on a desktop that
/// coordinates its own devices. Without a LAN address the card stays unreachable, as before.
async fn ensure_card_endpoint(peers: &SyncServices) {
    #[cfg(desktop)]
    if let Err(error) = crate::sync::lan::ensure_desktop_coordinator(peers).await {
        eprintln!("contact card delivery listener is unavailable: {error}");
    }
    #[cfg(not(desktop))]
    let _ = peers;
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

async fn snapshot(
    peers: &PeersStore,
    pool: &SqlitePool,
) -> Result<ContactsSnapshot, ContactsError> {
    let identity = peers
        .person()
        .load_identity(pool)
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

pub async fn contacts_list(peers: &PeersStore) -> Result<ContactsSnapshot, ContactsError> {
    let pool = peers.vault().connect().await?;
    snapshot(peers, &pool).await
}

pub async fn contacts_local_card(peers: &SyncServices) -> Result<LocalCardView, ContactsError> {
    ensure_card_endpoint(peers).await;
    let pool = peers.vault().connect().await?;
    let identity = peers.person().ensure_identity(&pool).await?;
    card::local_card_view(peers, &identity).await
}

pub async fn contacts_regenerate_card(
    peers: &SyncServices,
) -> Result<LocalCardView, ContactsError> {
    ensure_card_endpoint(peers).await;
    let pool = peers.vault().connect().await?;
    let identity = peers.person().ensure_identity(&pool).await?;
    let identity = rotate_card(&pool, identity).await?;
    card::local_card_view(peers, &identity).await
}

pub async fn contacts_parse_card(
    peers: &PeersStore,
    text: String,
) -> Result<ParsedCardView, ContactsError> {
    let signed = ganbaru_contacts::decode_card_text(&text)
        .map_err(|error| ContactsError::InvalidCard(error.to_string()))?;
    let pool = peers.vault().connect().await?;
    let identity = peers.person().load_identity(&pool).await?;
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
                    ganbaru_sync_network::dial::validate_dial_endpoint(endpoint).is_ok()
                })),
        is_self: identity.is_some_and(|identity| identity.public_key == signed.card.public_key),
        existing_state: existing.and_then(|row| ContactState::parse(&row.state)),
        pending_sent,
        public_key,
    })
}

pub async fn contacts_decode_card_qr(
    width: usize,
    height: usize,
    luma: Vec<u8>,
) -> Result<String, ContactsError> {
    card::decode_card_qr(width, height, &luma)
}

pub async fn contacts_send_request(
    peers: &SyncServices,
    request: SendContactRequest,
) -> Result<ContactsSnapshot, ContactsError> {
    ensure_card_endpoint(peers).await;
    let pool = peers.vault().connect().await?;
    let identity = peers.person().ensure_identity(&pool).await?;
    requests::send_request(
        peers,
        &pool,
        &identity,
        &request.card_text,
        request.invite_trust,
        request.message_trust,
    )
    .await?;
    snapshot(peers, &pool).await
}

/// Sends a contact request to a person this person shares a space with, from the signed card
/// they publish in that space's member directory. The request then follows the same path as one
/// sent from a pasted card.
pub async fn contacts_send_member_request(
    peers: &SyncServices,
    request: SendMemberContactRequest,
) -> Result<ContactsSnapshot, ContactsError> {
    let person = ganbaru_contacts::PersonPublicKey::from_text(&request.public_key)
        .map_err(|error| ContactsError::InvalidCard(format!("person key: {error}")))?;
    ensure_card_endpoint(peers).await;
    let pool = peers.vault().connect().await?;
    let identity = peers.person().ensure_identity(&pool).await?;
    let now_ms = ganbaru_vault::now_utc().timestamp_millis();
    let card = crate::collaboration::member_cards::member_card_of(&pool, &person, now_ms)
        .await?
        .ok_or_else(|| {
            ContactsError::InvalidCard(
                "this person publishes no contact card in a space you share".to_string(),
            )
        })?;
    requests::send_request(
        peers,
        &pool,
        &identity,
        &card.text(),
        request.invite_trust,
        request.message_trust,
    )
    .await?;
    snapshot(peers, &pool).await
}

pub async fn contacts_accept_request(
    peers: &Collaboration,
    request: AcceptContactRequest,
) -> Result<ContactsSnapshot, ContactsError> {
    let pool = peers.vault().connect().await?;
    requests::accept_request(
        &pool,
        &request.id,
        request.expected_revision,
        request.invite_trust,
        request.message_trust,
        store::now(),
    )
    .await?;
    wake_mailbox_pass(peers);
    snapshot(peers, &pool).await
}

/// Has the mailbox pass send an answer that is owed through a mailbox without waiting its
/// interval.
#[cfg(desktop)]
fn wake_mailbox_pass(peers: &Collaboration) {
    peers.pass().wake();
}

/// Android polls no mailbox and owes no answer through one.
#[cfg(mobile)]
fn wake_mailbox_pass(_peers: &PeersStore) {}

pub async fn contacts_decline_request(
    peers: &Collaboration,
    request: RowRevision,
) -> Result<ContactsSnapshot, ContactsError> {
    let pool = peers.vault().connect().await?;
    requests::close_request(
        &pool,
        &request.id,
        request.expected_revision,
        requests::RequestClosure::Decline,
    )
    .await?;
    wake_mailbox_pass(peers);
    snapshot(peers, &pool).await
}

pub async fn contacts_cancel_request(
    peers: &PeersStore,
    request: RowRevision,
) -> Result<ContactsSnapshot, ContactsError> {
    let pool = peers.vault().connect().await?;
    requests::close_request(
        &pool,
        &request.id,
        request.expected_revision,
        requests::RequestClosure::Cancel,
    )
    .await?;
    snapshot(peers, &pool).await
}

pub async fn contacts_block(
    peers: &PeersStore,
    request: BlockPersonRequest,
) -> Result<ContactsSnapshot, ContactsError> {
    let pool = peers.vault().connect().await?;
    requests::block_person(&pool, &request.public_key, store::now()).await?;
    snapshot(peers, &pool).await
}

pub async fn contacts_unblock(
    peers: &PeersStore,
    request: RowRevision,
) -> Result<ContactsSnapshot, ContactsError> {
    let pool = peers.vault().connect().await?;
    remove_contact_in_state(
        &pool,
        &request.id,
        request.expected_revision,
        ContactState::Blocked,
    )
    .await?;
    snapshot(peers, &pool).await
}

pub async fn contacts_remove(
    peers: &PeersStore,
    request: RowRevision,
) -> Result<ContactsSnapshot, ContactsError> {
    let pool = peers.vault().connect().await?;
    remove_contact_in_state(
        &pool,
        &request.id,
        request.expected_revision,
        ContactState::Active,
    )
    .await?;
    snapshot(peers, &pool).await
}

pub async fn contacts_update_trust(
    peers: &PeersStore,
    request: UpdateTrustRequest,
) -> Result<ContactsSnapshot, ContactsError> {
    let pool = peers.vault().connect().await?;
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
    snapshot(peers, &pool).await
}

pub async fn contacts_sync_requests(
    peers: &SyncServices,
) -> Result<ContactsSnapshot, ContactsError> {
    let pool = peers.vault().connect().await?;
    if let Some(identity) = peers.person().load_identity(&pool).await?
        && identity.key.is_some()
        && !requests::follows_coordinator(peers)?
    {
        requests::poll_sent_requests(&pool, &identity).await?;
    }
    snapshot(peers, &pool).await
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
