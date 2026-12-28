//! Contact requests: receiving them on the coordinator, sending and polling them from any
//! writable device, and the local accept, decline, cancel, and block transitions.

use super::card::sign_local_card;
use crate::peers::SyncServices;
use crate::peers::background::Job;
use crate::sync::lan::pairing::random_token;
use crate::sync::lan::protocol::{
    ContactRequestOutcome, ControlMessage, PROTOCOL_VERSION, unix_time_ms,
};
use crate::sync::lan::transport::unauthenticated_exchange;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Duration, Utc};
use ganbaru_contacts::{
    PersonPublicKey, SignedCard, TrustKind, decode_card_text, encode_nonce,
    request_signature_payload, status_signature_payload,
};
#[cfg(any(desktop, test))]
use ganbaru_contacts::{SIGNATURE_BYTES, decode_nonce, nonces_match, verify};
use ganbaru_people::ContactsError;
use ganbaru_people::identity::LocalIdentity;
use ganbaru_people::store::{
    self, ClosedRequestState, ContactState, NewContact, NewRequest, RequestDirection, RequestRow,
    RequestState, TrustGrant,
};
use sqlx::SqlitePool;

pub(crate) use ganbaru_contacts::REQUEST_TTL_DAYS;

/// Upper bound on pending received requests before the oldest are deleted.
#[cfg(any(desktop, test))]
pub(crate) const MAX_PENDING_RECEIVED: i64 = 64;
/// How long accepted, declined, and expired requests are kept. It outlasts the requester's
/// pending window, so a status poll still learns the outcome.
pub(crate) const HANDLED_REQUEST_RETENTION_DAYS: i64 = 30;
/// Upper bound on accepted, declined, and expired requests kept at once.
pub(crate) const MAX_HANDLED_REQUESTS: i64 = 512;
pub(crate) const INITIAL_POLL_DELAY: std::time::Duration = std::time::Duration::from_secs(10);
pub(crate) const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(60);
const BACKOFF_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5 * 60);

pub(crate) const CARD_REVOKED_CODE: &str = "card_revoked";
pub(crate) const INVALID_REQUEST_CODE: &str = "invalid_request";
pub(crate) const RECIPIENT_UNAVAILABLE_CODE: &str = "recipient_unavailable";
/// The recipient is handling too many contact messages; the requester retries later.
pub(crate) const RECIPIENT_BUSY_CODE: &str = "recipient_busy";

/// What the coordinator answers to an unauthenticated Contacts message.
#[cfg(any(desktop, test))]
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PeerReply {
    Received {
        request_id: String,
    },
    State {
        state: ContactRequestOutcome,
        recipient_card: Option<String>,
    },
    Rejected {
        code: &'static str,
        message: &'static str,
        retryable: bool,
    },
}

#[cfg(any(desktop, test))]
impl PeerReply {
    fn invalid() -> Self {
        Self::Rejected {
            code: INVALID_REQUEST_CODE,
            message: "the contact request did not verify",
            retryable: false,
        }
    }

    fn revoked() -> Self {
        Self::Rejected {
            code: CARD_REVOKED_CODE,
            message: "the recipient regenerated their contact card",
            retryable: false,
        }
    }

    #[cfg(desktop)]
    fn unavailable() -> Self {
        Self::Rejected {
            code: RECIPIENT_UNAVAILABLE_CODE,
            message: "the recipient cannot receive contact requests right now",
            retryable: true,
        }
    }

    /// The answer when the recipient is handling too many contact messages.
    #[cfg(desktop)]
    pub(crate) fn busy() -> Self {
        Self::Rejected {
            code: RECIPIENT_BUSY_CODE,
            message: "the recipient is handling too many contact requests; retry shortly",
            retryable: true,
        }
    }
}

pub(super) fn expires_at(now: DateTime<Utc>) -> DateTime<Utc> {
    now + Duration::days(REQUEST_TTL_DAYS)
}

/// Applies the retention bounds to handled requests.
async fn prune_handled<'e, E>(executor: E, now: DateTime<Utc>) -> Result<(), String>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let cutoff = now - Duration::days(HANDLED_REQUEST_RETENTION_DAYS);
    store::prune_handled_requests(executor, cutoff, MAX_HANDLED_REQUESTS).await
}

#[cfg(any(desktop, test))]
fn decode_signature(text: &str) -> Option<[u8; SIGNATURE_BYTES]> {
    let bytes = URL_SAFE_NO_PAD.decode(text).ok()?;
    bytes.try_into().ok()
}

#[cfg(any(desktop, test))]
fn fingerprint_hex(card: &SignedCard) -> String {
    card.card
        .coordinator_fingerprint
        .map(|fingerprint| store::encode_hex(&fingerprint))
        .unwrap_or_default()
}

/// Stores a request addressed to this person's current card. Blocked requesters and
/// requests that cannot be stored get the same acknowledgement as stored ones.
#[cfg(any(desktop, test))]
pub(crate) async fn receive_request(
    pool: &SqlitePool,
    identity: &LocalIdentity,
    now: DateTime<Utc>,
    recipient_card_nonce: &str,
    requester_card: &str,
    request_id: &str,
    signature: &str,
) -> Result<PeerReply, String> {
    let Some(nonce) = decode_nonce(recipient_card_nonce) else {
        return Ok(PeerReply::invalid());
    };
    let Ok(signed) = decode_card_text(requester_card) else {
        return Ok(PeerReply::invalid());
    };
    let Some(signature) = decode_signature(signature) else {
        return Ok(PeerReply::invalid());
    };
    let payload = request_signature_payload(&nonce, request_id);
    if verify(&signed.card.public_key, &payload, &signature).is_err() {
        return Ok(PeerReply::invalid());
    }
    if !identity
        .card_nonce
        .is_some_and(|current| nonces_match(&nonce, &current))
    {
        return Ok(PeerReply::revoked());
    }
    if signed.card.public_key == identity.public_key {
        return Ok(PeerReply::invalid());
    }
    admit_received_request(pool, &signed, request_id, expires_at(now), now).await?;
    Ok(PeerReply::Received {
        request_id: request_id.to_string(),
    })
}

/// Stores a verified request under the admission rules every transport shares, and returns
/// whether a row was written. A blocked requester is dropped, a repeated delivery writes
/// nothing, a newer request replaces the person's pending one, and receiving a request grants no
/// trust. Past [`MAX_PENDING_RECEIVED`] the oldest pending requests of strangers give way first,
/// and a stranger's request never displaces one from a contact or from someone this person sent
/// a request: it is dropped instead. The caller acknowledges every outcome alike, so a requester
/// cannot learn that it was blocked. The row lapses at `deadline`.
#[cfg(any(desktop, test))]
pub(crate) async fn admit_received_request(
    pool: &SqlitePool,
    signed: &SignedCard,
    request_id: &str,
    deadline: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<bool, String> {
    let public_key = signed.card.public_key.to_text();
    if let Some(contact) = store::contact_by_key(pool, &public_key).await?
        && ContactState::parse(&contact.state) == Some(ContactState::Blocked)
    {
        return Ok(false);
    }
    // A repeated delivery of a stored request writes nothing: a pending row keeps its id, so
    // enrolled devices see no churn, and an answered row keeps its answer.
    if store::received_request_by_peer(pool, &public_key, request_id)
        .await?
        .is_some()
    {
        return Ok(false);
    }
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| format!("begin contact request transaction: {error}"))?;
    store::delete_pending(&mut *tx, RequestDirection::Received, &public_key).await?;
    if store::pending_received_count(&mut *tx).await? >= MAX_PENDING_RECEIVED {
        if !store::is_known_person(&mut *tx, &public_key, now).await?
            && store::known_pending_received_count(&mut *tx, now).await? >= MAX_PENDING_RECEIVED
        {
            return Ok(false);
        }
        store::delete_oldest_pending_received(&mut *tx, MAX_PENDING_RECEIVED - 1, now).await?;
    }
    prune_handled(&mut *tx, now).await?;
    let digest = store::encode_hex(&signed.digest);
    let fingerprint = fingerprint_hex(signed);
    let card_text = signed.text();
    // The row gets its own id: the requester's id is only unique for that person, and a
    // deleted row's id must not be reused.
    let id = random_token("contact-request")?;
    store::insert_request(
        &mut *tx,
        NewRequest {
            id: &id,
            direction: RequestDirection::Received,
            public_key: &public_key,
            peer_request_id: Some(request_id),
            display_name: &signed.card.display_name,
            color: signed.card.color,
            card: &card_text,
            card_digest: &digest,
            endpoint_hint: &signed.card.endpoint_hint,
            coordinator_fingerprint: &fingerprint,
            invite_trust: TrustKind::NotAllowed,
            message_trust: TrustKind::NotAllowed,
            expires_at: deadline,
        },
        now,
    )
    .await?;
    tx.commit()
        .await
        .map_err(|error| format!("commit contact request: {error}"))?;
    Ok(true)
}

/// What a requester learns when polling. Unknown and blocked requests look pending, and so does
/// an accepted one while its requester is not an active contact.
#[cfg(any(desktop, test))]
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum StatusOutcome {
    Invalid,
    Pending,
    Declined,
    Accepted,
}

#[cfg(any(desktop, test))]
pub(crate) async fn request_state(
    pool: &SqlitePool,
    request_id: &str,
    requester_public_key: &str,
    issued_at_ms: i64,
    signature: &str,
) -> Result<StatusOutcome, String> {
    let Ok(public_key) = PersonPublicKey::from_text(requester_public_key) else {
        return Ok(StatusOutcome::Invalid);
    };
    let Some(signature) = decode_signature(signature) else {
        return Ok(StatusOutcome::Invalid);
    };
    let payload = status_signature_payload(request_id, issued_at_ms);
    if verify(&public_key, &payload, &signature).is_err() {
        return Ok(StatusOutcome::Invalid);
    }
    let Some(row) = store::received_request_by_peer(pool, requester_public_key, request_id).await?
    else {
        return Ok(StatusOutcome::Pending);
    };
    let contact = store::contact_by_key(pool, &row.public_key)
        .await?
        .and_then(|contact| ContactState::parse(&contact.state));
    if contact == Some(ContactState::Blocked) {
        return Ok(StatusOutcome::Pending);
    }
    Ok(match RequestState::parse(&row.state) {
        Some(RequestState::Accepted) if contact == Some(ContactState::Active) => {
            StatusOutcome::Accepted
        }
        Some(RequestState::Declined) => StatusOutcome::Declined,
        _ => StatusOutcome::Pending,
    })
}

/// The person identity without its key, read from the vault alone. Unauthenticated contact
/// messages never touch the credential store; only an accepted status reads the key.
#[cfg(desktop)]
async fn coordinator_identity(
    peers: &SyncServices,
    pool: &SqlitePool,
) -> Result<Option<LocalIdentity>, String> {
    if follows_coordinator(peers)? {
        return Ok(None);
    }
    let Some(row) = ganbaru_people::identity::load_identity_row(pool).await? else {
        return Ok(None);
    };
    ganbaru_people::identity::identity_from_row(row, None).map(Some)
}

#[cfg(desktop)]
pub(crate) async fn receive_request_for_coordinator(
    peers: &SyncServices,
    recipient_card_nonce: &str,
    requester_card: &str,
    request_id: &str,
    signature: &str,
) -> Result<PeerReply, String> {
    let pool = peers.vault().connect().await?;
    let Some(identity) = coordinator_identity(peers, &pool).await? else {
        return Ok(PeerReply::unavailable());
    };
    receive_request(
        &pool,
        &identity,
        store::now(),
        recipient_card_nonce,
        requester_card,
        request_id,
        signature,
    )
    .await
}

#[cfg(desktop)]
pub(crate) async fn request_state_for_coordinator(
    peers: &SyncServices,
    request_id: &str,
    requester_public_key: &str,
    issued_at_ms: i64,
    signature: &str,
) -> Result<PeerReply, String> {
    let pool = peers.vault().connect().await?;
    let Some(mut identity) = coordinator_identity(peers, &pool).await? else {
        return Ok(PeerReply::unavailable());
    };
    let outcome = request_state(
        &pool,
        request_id,
        requester_public_key,
        issued_at_ms,
        signature,
    )
    .await?;
    let pending = PeerReply::State {
        state: ContactRequestOutcome::Pending,
        recipient_card: None,
    };
    Ok(match outcome {
        StatusOutcome::Invalid => PeerReply::invalid(),
        StatusOutcome::Pending => pending,
        StatusOutcome::Declined => PeerReply::State {
            state: ContactRequestOutcome::Declined,
            recipient_card: None,
        },
        StatusOutcome::Accepted => {
            identity.key = peers.person().key_matching(&identity.public_key).await?;
            match sign_local_card(peers, &identity).await {
                Ok(card) => PeerReply::State {
                    state: ContactRequestOutcome::Accepted,
                    recipient_card: Some(card.text()),
                },
                Err(_) => pending,
            }
        }
    })
}

/// Delivers a request to the person whose card text was pasted or scanned, then records it.
pub(crate) async fn send_request(
    peers: &SyncServices,
    pool: &SqlitePool,
    identity: &LocalIdentity,
    card_text: &str,
    invite_trust: TrustKind,
    message_trust: TrustKind,
) -> Result<(), ContactsError> {
    let recipient = decode_card_text(card_text)
        .map_err(|error| ContactsError::InvalidCard(error.to_string()))?;
    if recipient.card.public_key == identity.public_key {
        return Err(ContactsError::InvalidCard(
            "this is your own contact card".to_string(),
        ));
    }
    let public_key = recipient.card.public_key.to_text();
    if let Some(contact) = store::contact_by_key(pool, &public_key).await? {
        let message = match ContactState::parse(&contact.state) {
            Some(ContactState::Blocked) => "this person is blocked",
            _ => "this person is already a contact",
        };
        return Err(ContactsError::Failed(message.to_string()));
    }
    let key = identity.signing_key()?;
    let own_card = sign_local_card(peers, identity).await?;
    let request = OutgoingRequest::prepare(
        pool,
        &recipient,
        card_text,
        invite_trust,
        message_trust,
        store::now(),
    )
    .await?;
    let signature = key.sign(&request_signature_payload(
        &recipient.card.nonce,
        &request.id,
    ));
    let message = ControlMessage::ContactRequest {
        protocol_version: PROTOCOL_VERSION,
        recipient_card_nonce: encode_nonce(&recipient.card.nonce),
        requester_card: own_card.text(),
        request_id: request.id.clone(),
        signature: URL_SAFE_NO_PAD.encode(signature),
    };
    if let Err(unreachable) = deliver_by_lan(&recipient, &request.id, message).await? {
        #[cfg(mobile)]
        return Err(ContactsError::RecipientUnreachable(unreachable));
        #[cfg(desktop)]
        {
            if recipient.card.mailbox.is_none() {
                return Err(ContactsError::RecipientUnreachable(unreachable));
            }
            return super::mailbox::deliver_request(
                pool,
                key,
                &own_card,
                &request,
                signature,
                async |address, message| {
                    crate::collaboration::deposit(key, &address, &message).await
                },
            )
            .await;
        }
    }
    request.store(pool).await?;
    request.keep(pool, store::now()).await?;
    Ok(())
}

/// A request to the person whose card was pasted or scanned, from its preparation until its
/// delivery is settled.
pub(super) struct OutgoingRequest<'a> {
    pub(super) id: String,
    /// When the request was made, which its deadline on both sides counts from.
    pub(super) created_at: DateTime<Utc>,
    pub(super) recipient: &'a SignedCard,
    /// Whether an earlier attempt, whose delivery was not refused, stored the row.
    pub(super) stored_before: bool,
    card_text: &'a str,
    invite_trust: TrustKind,
    message_trust: TrustKind,
}

impl<'a> OutgoingRequest<'a> {
    /// A request to `recipient`. While one to the same card is pending, its id and time are used
    /// again: the recipient may hold it already, and knows a repeated id as the same request.
    pub(super) async fn prepare(
        pool: &SqlitePool,
        recipient: &'a SignedCard,
        card_text: &'a str,
        invite_trust: TrustKind,
        message_trust: TrustKind,
        now: DateTime<Utc>,
    ) -> Result<Self, String> {
        let public_key = recipient.card.public_key.to_text();
        let digest = store::encode_hex(&recipient.digest);
        let mut request = Self {
            id: random_token("contact")?,
            created_at: now,
            recipient,
            stored_before: false,
            card_text,
            invite_trust,
            message_trust,
        };
        for row in store::pending_requests(pool, RequestDirection::Sent, now).await? {
            if row.public_key != public_key {
                continue;
            }
            let same_card = store::request_card(pool, &row.id)
                .await?
                .is_some_and(|(_, stored)| stored == digest);
            if let (true, Ok(deadline)) = (same_card, DateTime::parse_from_rfc3339(&row.expires_at))
            {
                request.id = row.id;
                request.created_at =
                    deadline.with_timezone(&Utc) - Duration::days(REQUEST_TTL_DAYS);
                request.stored_before = true;
            }
        }
        Ok(request)
    }

    /// Stores the pending row, unless an earlier attempt did.
    pub(super) async fn store(&self, pool: &SqlitePool) -> Result<(), String> {
        if self.stored_before {
            return Ok(());
        }
        insert_sent_request(
            pool,
            self.recipient,
            self.card_text,
            &self.id,
            self.invite_trust,
            self.message_trust,
            self.created_at,
        )
        .await
    }

    /// Settles a delivered request: it carries the trust chosen now and replaces the older
    /// pending ones to the same person.
    pub(super) async fn keep(&self, pool: &SqlitePool, now: DateTime<Utc>) -> Result<(), String> {
        self.update_trust(pool, now).await?;
        let public_key = self.recipient.card.public_key.to_text();
        store::delete_other_pending_sent(pool, &public_key, &self.id).await
    }

    /// Gives a row an earlier attempt stored the trust chosen now.
    pub(super) async fn update_trust(
        &self,
        pool: &SqlitePool,
        now: DateTime<Utc>,
    ) -> Result<(), String> {
        if !self.stored_before {
            return Ok(());
        }
        store::set_sent_trust(pool, &self.id, self.invite_trust, self.message_trust, now).await
    }

    /// Removes the row after a definite refusal, unless an earlier attempt may have delivered it.
    #[cfg(any(desktop, test))]
    pub(super) async fn discard(&self, pool: &SqlitePool) -> Result<(), String> {
        if self.stored_before {
            return Ok(());
        }
        store::delete_pending_sent(pool, &self.id).await
    }
}

/// Delivers a request over the LAN. The inner error says why no local path answered, so another
/// transport may carry it; whatever the recipient answers is final.
async fn deliver_by_lan(
    recipient: &SignedCard,
    request_id: &str,
    message: ControlMessage,
) -> Result<Result<(), String>, ContactsError> {
    let Some(fingerprint) = recipient
        .card
        .coordinator_fingerprint
        .filter(|_| !recipient.card.endpoint_hint.is_empty())
    else {
        return Ok(Err("the card carries no delivery address".to_string()));
    };
    let fingerprint = store::encode_hex(&fingerprint);
    match unauthenticated_exchange(&recipient.card.endpoint_hint, &fingerprint, message).await {
        Ok(ControlMessage::ContactRequestReceived { request_id: echoed })
            if echoed == request_id =>
        {
            Ok(Ok(()))
        }
        Ok(ControlMessage::Error { code, message, .. }) => Err(peer_error(&code, message)),
        Ok(_) => Err(ContactsError::Failed(
            "the recipient answered with an unexpected message".to_string(),
        )),
        Err(unreachable) => Ok(Err(unreachable)),
    }
}

/// Records a pending sent request made at `now`.
pub(super) async fn insert_sent_request(
    pool: &SqlitePool,
    recipient: &SignedCard,
    card_text: &str,
    request_id: &str,
    invite_trust: TrustKind,
    message_trust: TrustKind,
    now: DateTime<Utc>,
) -> Result<(), String> {
    let public_key = recipient.card.public_key.to_text();
    let fingerprint_hex = recipient
        .card
        .coordinator_fingerprint
        .map(|fingerprint| store::encode_hex(&fingerprint))
        .unwrap_or_default();
    let digest = store::encode_hex(&recipient.digest);
    store::insert_request(
        pool,
        NewRequest {
            id: request_id,
            direction: RequestDirection::Sent,
            public_key: &public_key,
            peer_request_id: None,
            display_name: &recipient.card.display_name,
            color: recipient.card.color,
            card: card_text,
            card_digest: &digest,
            endpoint_hint: &recipient.card.endpoint_hint,
            coordinator_fingerprint: &fingerprint_hex,
            invite_trust,
            message_trust,
            expires_at: expires_at(now),
        },
        now,
    )
    .await
}

fn peer_error(code: &str, message: String) -> ContactsError {
    match code {
        CARD_REVOKED_CODE => ContactsError::CardRevoked(message),
        RECIPIENT_UNAVAILABLE_CODE | RECIPIENT_BUSY_CODE => {
            ContactsError::RecipientUnreachable(message)
        }
        _ => ContactsError::Failed(message),
    }
}

fn revision_conflict() -> ContactsError {
    ContactsError::RevisionConflict("the request changed since it was last read".to_string())
}

/// The pending request with this id in the given direction. A request past its deadline
/// counts as handled even before a poll marks it expired.
async fn pending_row_in_direction(
    pool: &SqlitePool,
    id: &str,
    direction: RequestDirection,
    now: DateTime<Utc>,
) -> Result<RequestRow, ContactsError> {
    let row = store::request_by_id(pool, id)
        .await?
        .ok_or_else(revision_conflict)?;
    if RequestDirection::parse(&row.direction) != Some(direction)
        || RequestState::parse(&row.state) != Some(RequestState::Pending)
        || row.expires_at <= store::format_time(now)
    {
        return Err(revision_conflict());
    }
    Ok(row)
}

/// The signed card a received request carries, checked again before it grants trust. A
/// request row may arrive from an enrolled device, so its stored columns are not proof that the
/// card was ever verified here.
pub(super) async fn verified_request_card(
    pool: &SqlitePool,
    row: &RequestRow,
) -> Result<SignedCard, String> {
    let (card_text, card_digest) = store::request_card(pool, &row.id)
        .await?
        .ok_or_else(|| "the contact request has no stored card".to_string())?;
    let signed = decode_card_text(&card_text)
        .map_err(|error| format!("the stored contact card is invalid: {error}"))?;
    if signed.card.public_key.to_text() != row.public_key
        || store::encode_hex(&signed.digest) != card_digest
    {
        return Err("the stored contact card does not match its request".to_string());
    }
    Ok(signed)
}

/// The card stored for `public_key`, verified to be that person's, whatever their standing.
/// A stored card that does not decode or names someone else pins nothing: only an enrolled device
/// can write it, and the card that replaces it is verified first.
pub(crate) async fn pinned_card<'e, E>(
    executor: E,
    public_key: &PersonPublicKey,
) -> Result<Option<SignedCard>, String>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let Some(text) = store::stored_contact_card(executor, &public_key.to_text()).await? else {
        return Ok(None);
    };
    Ok(decode_card_text(&text)
        .ok()
        .filter(|card| card.card.public_key == *public_key))
}

/// Refuses `card` when the card already stored for the same person carries another encryption
/// key, so a newer card cannot redirect messages sealed to the contact.
pub(crate) fn check_pinned_key(
    card: &SignedCard,
    pinned: Option<&SignedCard>,
) -> Result<(), String> {
    if pinned.is_some_and(|pinned| {
        !pinned
            .card
            .encryption_key
            .same_point(&card.card.encryption_key)
    }) {
        return Err("the contact card names a different encryption key".to_string());
    }
    Ok(())
}

/// Accepts a received request: the row becomes accepted and the person an active contact.
pub(crate) async fn accept_request(
    pool: &SqlitePool,
    id: &str,
    expected_revision: i64,
    invite_trust: TrustKind,
    message_trust: TrustKind,
    now: DateTime<Utc>,
) -> Result<(), ContactsError> {
    let row = pending_row_in_direction(pool, id, RequestDirection::Received, now).await?;
    let card = verified_request_card(pool, &row)
        .await
        .map_err(ContactsError::Failed)?;
    let card_text = card.text();
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| format!("begin accept transaction: {error}"))?;
    let pinned = pinned_card(&mut *tx, &card.card.public_key).await?;
    check_pinned_key(&card, pinned.as_ref()).map_err(ContactsError::Failed)?;
    let updated = store::set_request_state(
        &mut *tx,
        id,
        Some(expected_revision),
        ClosedRequestState::Accepted,
        None,
        now,
    )
    .await?;
    if !updated {
        return Err(revision_conflict());
    }
    let stored = store::upsert_active_contact(
        &mut *tx,
        NewContact {
            public_key: &row.public_key,
            display_name: &card.card.display_name,
            color: card.card.color,
            card: Some(&card_text),
        },
        &TrustGrant::new(invite_trust, now),
        &TrustGrant::new(message_trust, now),
        now,
    )
    .await?;
    if !stored {
        return Err(ContactsError::Failed("this person is blocked".to_string()));
    }
    store::close_pending_from(
        &mut *tx,
        RequestDirection::Sent,
        &row.public_key,
        ClosedRequestState::Expired,
        now,
    )
    .await?;
    tx.commit()
        .await
        .map_err(|error| format!("commit accept: {error}"))?;
    Ok(())
}

/// How the user closes a pending request without accepting it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RequestClosure {
    /// Declines a received request.
    Decline,
    /// Cancels a sent request, which then counts as expired.
    Cancel,
}

impl RequestClosure {
    /// The direction of the requests this closure applies to.
    pub(crate) const fn direction(self) -> RequestDirection {
        match self {
            Self::Decline => RequestDirection::Received,
            Self::Cancel => RequestDirection::Sent,
        }
    }

    /// The final state this closure moves a pending request to.
    pub(crate) const fn target(self) -> ClosedRequestState {
        match self {
            Self::Decline => ClosedRequestState::Declined,
            Self::Cancel => ClosedRequestState::Expired,
        }
    }
}

/// Declines a received request or cancels a sent one.
pub(crate) async fn close_request(
    pool: &SqlitePool,
    id: &str,
    expected_revision: i64,
    closure: RequestClosure,
) -> Result<(), ContactsError> {
    let now = store::now();
    pending_row_in_direction(pool, id, closure.direction(), now).await?;
    let updated = store::set_request_state(
        pool,
        id,
        Some(expected_revision),
        closure.target(),
        None,
        now,
    )
    .await?;
    if updated {
        Ok(())
    } else {
        Err(revision_conflict())
    }
}

/// Blocks a person by public key, closing every pending request with them. The person is a
/// contact, someone who sent a request, or a member of a shared space this vault holds, whose
/// name and color come from the space's member directory. The blocked row replicates to every
/// enrolled device like any contact.
pub(crate) async fn block_person(
    pool: &SqlitePool,
    public_key: &str,
    now: DateTime<Utc>,
) -> Result<(), ContactsError> {
    let person = PersonPublicKey::from_text(public_key)
        .map_err(|error| ContactsError::Failed(format!("public key is invalid: {error}")))?;
    let own = ganbaru_people::identity::load_identity_row(pool).await?;
    if own.is_some_and(|own| own.public_key == public_key) {
        return Err(ContactsError::Failed(
            "you cannot block yourself".to_string(),
        ));
    }
    let (display_name, color) =
        if let Some(contact) = store::contact_by_key(pool, public_key).await? {
            (contact.display_name, store::color_from_row(contact.color))
        } else if let Some(request) = store::latest_request_from(pool, public_key).await? {
            (request.display_name, store::color_from_row(request.color))
        } else if let Some(entry) = store::member_directory_entry(pool, &person).await? {
            entry
        } else {
            return Err(ContactsError::Failed("this person is unknown".to_string()));
        };
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| format!("begin block transaction: {error}"))?;
    store::block_contact(
        &mut *tx,
        NewContact {
            public_key,
            display_name: &display_name,
            color,
            card: None,
        },
        now,
    )
    .await?;
    store::close_pending_from(
        &mut *tx,
        RequestDirection::Received,
        public_key,
        ClosedRequestState::Declined,
        now,
    )
    .await?;
    store::close_pending_from(
        &mut *tx,
        RequestDirection::Sent,
        public_key,
        ClosedRequestState::Expired,
        now,
    )
    .await?;
    tx.commit()
        .await
        .map_err(|error| format!("commit block: {error}"))?;
    Ok(())
}

/// Asks each recipient of a pending sent request for its state. Returns whether any request
/// is still pending afterwards.
pub(crate) async fn poll_sent_requests(
    pool: &SqlitePool,
    identity: &LocalIdentity,
) -> Result<bool, String> {
    let key = identity
        .signing_key()
        .map_err(|_| "this device holds no person key".to_string())?;
    let now = store::now();
    store::expire_stale_requests(pool, now).await?;
    prune_handled(pool, now).await?;
    let mut still_pending = false;
    for row in store::pending_requests(pool, RequestDirection::Sent, now).await? {
        // A mailbox keeps the request and its answer, so a person who names one is not
        // unavailable while no LAN path reaches them.
        let by_mailbox = names_mailbox(pool, &row).await?;
        if row.endpoint_hint.is_empty() || row.coordinator_fingerprint.is_empty() {
            let code = (!by_mailbox).then_some(RECIPIENT_UNAVAILABLE_CODE);
            store::touch_request_attempt(pool, &row.id, now, code).await?;
            still_pending = true;
            continue;
        }
        let issued_at_ms = unix_time_ms();
        let signature = key.sign(&status_signature_payload(&row.id, issued_at_ms));
        let message = ControlMessage::ContactRequestStatus {
            protocol_version: PROTOCOL_VERSION,
            request_id: row.id.clone(),
            requester_public_key: identity.public_key.to_text(),
            issued_at_ms,
            signature: URL_SAFE_NO_PAD.encode(signature),
        };
        let response =
            unauthenticated_exchange(&row.endpoint_hint, &row.coordinator_fingerprint, message)
                .await;
        if by_mailbox && response.is_err() {
            store::touch_request_attempt(pool, &row.id, now, None).await?;
            still_pending = true;
            continue;
        }
        let resolved = apply_status_response(pool, &row, response, now).await?;
        still_pending |= !resolved;
    }
    Ok(still_pending)
}

/// Whether the card a sent request was addressed to names a mailbox.
async fn names_mailbox(pool: &SqlitePool, row: &RequestRow) -> Result<bool, String> {
    Ok(store::request_card(pool, &row.id)
        .await?
        .and_then(|(card, _)| decode_card_text(&card).ok())
        .is_some_and(|card| card.card.mailbox.is_some()))
}

/// Records one status answer for a sent request. Returns true when the row left `pending`.
pub(super) async fn apply_status_response(
    pool: &SqlitePool,
    row: &RequestRow,
    response: Result<ControlMessage, String>,
    now: DateTime<Utc>,
) -> Result<bool, String> {
    match response {
        Ok(ControlMessage::ContactRequestState {
            state: ContactRequestOutcome::Accepted,
            recipient_card: Some(card_text),
        }) => {
            let Ok(card) = decode_card_text(&card_text) else {
                store::touch_request_attempt(pool, &row.id, now, Some(INVALID_REQUEST_CODE))
                    .await?;
                return Ok(false);
            };
            let pinned = pinned_card(pool, &card.card.public_key).await?;
            if card.card.public_key.to_text() != row.public_key
                || check_pinned_key(&card, pinned.as_ref()).is_err()
            {
                store::touch_request_attempt(pool, &row.id, now, Some(INVALID_REQUEST_CODE))
                    .await?;
                return Ok(false);
            }
            let card_text = card.text();
            let invite = TrustKind::parse(&row.invite_trust).unwrap_or(TrustKind::NotAllowed);
            let message = TrustKind::parse(&row.message_trust).unwrap_or(TrustKind::NotAllowed);
            let mut tx = pool
                .begin()
                .await
                .map_err(|error| format!("begin accepted transaction: {error}"))?;
            let accepted = store::set_request_state(
                &mut *tx,
                &row.id,
                None,
                ClosedRequestState::Accepted,
                None,
                now,
            )
            .await?;
            if !accepted {
                // A local cancel or block closed the request while the poll was in flight.
                return Ok(true);
            }
            let stored = store::upsert_active_contact(
                &mut *tx,
                NewContact {
                    public_key: &row.public_key,
                    display_name: &card.card.display_name,
                    color: card.card.color,
                    card: Some(&card_text),
                },
                &TrustGrant::new(invite, now),
                &TrustGrant::new(message, now),
                now,
            )
            .await?;
            if !stored {
                tx.rollback()
                    .await
                    .map_err(|error| format!("roll back accepted request: {error}"))?;
                store::set_request_state(
                    pool,
                    &row.id,
                    None,
                    ClosedRequestState::Expired,
                    None,
                    now,
                )
                .await?;
                return Ok(true);
            }
            store::close_pending_from(
                &mut *tx,
                RequestDirection::Sent,
                &row.public_key,
                ClosedRequestState::Expired,
                now,
            )
            .await?;
            tx.commit()
                .await
                .map_err(|error| format!("commit accepted request: {error}"))?;
            Ok(true)
        }
        Ok(ControlMessage::ContactRequestState {
            state: ContactRequestOutcome::Declined,
            ..
        }) => {
            // Enrolled devices may each hold a pending row for this person; the answer closes
            // them all so no duplicate keeps polling.
            let mut tx = pool
                .begin()
                .await
                .map_err(|error| format!("begin declined transaction: {error}"))?;
            let declined = store::set_request_state(
                &mut *tx,
                &row.id,
                None,
                ClosedRequestState::Declined,
                None,
                now,
            )
            .await?;
            if !declined {
                // A local cancel or block closed the request while the poll was in flight, so a
                // newer request to the same person is not this answer's to close.
                tx.rollback()
                    .await
                    .map_err(|error| format!("roll back declined request: {error}"))?;
                return Ok(true);
            }
            store::close_pending_from(
                &mut *tx,
                RequestDirection::Sent,
                &row.public_key,
                ClosedRequestState::Expired,
                now,
            )
            .await?;
            tx.commit()
                .await
                .map_err(|error| format!("commit declined request: {error}"))?;
            Ok(true)
        }
        Ok(ControlMessage::ContactRequestState { .. }) => {
            store::touch_request_attempt(pool, &row.id, now, None).await?;
            Ok(false)
        }
        Ok(ControlMessage::Error { code, .. }) if code == CARD_REVOKED_CODE => {
            store::set_request_state(
                pool,
                &row.id,
                None,
                ClosedRequestState::Expired,
                Some(CARD_REVOKED_CODE),
                now,
            )
            .await?;
            Ok(true)
        }
        Ok(ControlMessage::Error { code, .. }) => {
            store::touch_request_attempt(pool, &row.id, now, Some(&code)).await?;
            Ok(false)
        }
        Ok(_) => {
            store::touch_request_attempt(pool, &row.id, now, Some(INVALID_REQUEST_CODE)).await?;
            Ok(false)
        }
        Err(_) => {
            store::touch_request_attempt(pool, &row.id, now, Some(RECIPIENT_UNAVAILABLE_CODE))
                .await?;
            Ok(false)
        }
    }
}

/// Whether this device follows a pinned coordinator, which delivers and answers contact
/// requests for the person instead of it.
pub(crate) fn follows_coordinator(peers: &SyncServices) -> Result<bool, String> {
    Ok(peers.pairing().coordinator_pin()?.is_some())
}

/// Runs the background loop that fetches a missing person key on enrolled devices and polls
/// pending sent requests while this device does not follow a coordinator.
pub(crate) fn start_request_polling(peers: &SyncServices) {
    let polled = peers.clone();
    peers.background().start(
        Job::RequestPolling,
        peers.vault().runtime(),
        |mut stop| async move {
            if !stop.rest(INITIAL_POLL_DELAY).await {
                return;
            }
            loop {
                let interval = match poll_once(&polled).await {
                    Ok(()) => POLL_INTERVAL,
                    Err(()) => BACKOFF_INTERVAL,
                };
                if !stop.rest(interval).await {
                    return;
                }
            }
        },
    );
}

/// Closes the pending requests this device may judge. Every device closes rows no reader can
/// show. Rows judged against a clock are left to the device that receives requests, so one
/// follower with a bad clock cannot close honest rows for the whole vault.
pub(crate) async fn sweep_pending_requests(
    pool: &SqlitePool,
    follows: bool,
    now: DateTime<Utc>,
) -> Result<(), String> {
    if follows {
        store::close_unreadable_requests(pool, now).await
    } else {
        store::expire_stale_requests(pool, now).await
    }
}

async fn poll_once(peers: &SyncServices) -> Result<(), ()> {
    super::key_release::try_release(peers).await;
    let Ok(pool) = peers.vault().connect().await else {
        return Ok(());
    };
    let follows = follows_coordinator(peers).unwrap_or(true);
    if let Err(error) = sweep_pending_requests(&pool, follows, store::now()).await {
        eprintln!("contact request expiry failed: {error}");
    }
    if follows {
        return Ok(());
    }
    let Ok(Some(identity)) = peers.person().load_identity(&pool).await else {
        return Ok(());
    };
    if identity.key.is_none() {
        return Ok(());
    }
    let has_pending = store::pending_requests(&pool, RequestDirection::Sent, store::now())
        .await
        .map(|rows| !rows.is_empty())
        .unwrap_or(false);
    if !has_pending {
        return Ok(());
    }
    poll_sent_requests(&pool, &identity)
        .await
        .map(|_| ())
        .map_err(|_| ())
}
