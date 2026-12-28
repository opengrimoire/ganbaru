//! Contact messages that travel through a relay mailbox: sending and admitting contact requests
//! and their answers under the same rules as over the LAN, and the address messages to a contact
//! are sealed to.
//!
//! The collaboration mailbox pass polls the relay and calls these contacts store entry points.

use super::requests::{
    OutgoingRequest, admit_received_request, apply_status_response, expires_at, pinned_card,
    verified_request_card,
};
use crate::sync::lan::protocol::{ContactRequestOutcome, ControlMessage};
use chrono::{DateTime, Duration, Utc};
use ganbaru_collaboration::{
    CollaborationError, ContactAddress, MailboxContactAnswer, read_contact_request,
    read_contact_response,
};
use ganbaru_contacts::{PersonKeyPair, PersonPublicKey, SIGNATURE_BYTES, SignedCard};
use ganbaru_people::ContactsError;
use ganbaru_people::identity::LocalIdentity;
use ganbaru_people::store::{self, ContactState, RequestDirection, RequestRow, RequestState};
use ganbaru_sync_contracts::mailbox::{
    ContactRequestBody, ContactResponseBody, ContactResponseOutcome, MailboxMessage,
};
use ganbaru_sync_replica::relay::mailbox::MailboxContent;
use ganbaru_sync_replica::relay::{RelayError, RelayProblem};
use sqlx::SqlitePool;

/// Most owed answers one pass sends, so relays their requesters chose cannot hold it.
const MAX_ANSWERS_PER_PASS: i64 = 4;
/// How long an answer waits after its first failed attempt; each later failure doubles it.
const ANSWER_RETRY_MINUTES: i64 = 1;
/// Most times the wait doubles, so an answer is tried every few hours at worst.
const ANSWER_RETRY_DOUBLINGS: i64 = 8;

/// What became of a contact request opened from this person's mailbox.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum MailboxRequestOutcome {
    /// The request verified. It is stored as pending, or dropped exactly as the LAN path drops
    /// it (a blocked requester or a repeated delivery); the two look the same to the requester.
    Admitted,
    /// The message does not carry a valid request for this person, and nothing was stored.
    Refused(CollaborationError),
}

/// Admits the contact request an opened mailbox `message` carries for `identity`, checked at
/// `now`. The body must verify, come from the requester's own key, and echo this person's
/// current card nonce; admission then follows the LAN rules, and no trust is granted.
pub(crate) async fn receive_mailbox_request(
    pool: &SqlitePool,
    identity: &LocalIdentity,
    message: &MailboxMessage,
    now: DateTime<Utc>,
) -> Result<MailboxRequestOutcome, String> {
    let request = match read_contact_request(
        message,
        &identity.public_key,
        identity.card_nonce.as_ref(),
        now.timestamp_millis(),
    ) {
        Ok(request) => request,
        Err(error) => return Ok(MailboxRequestOutcome::Refused(error)),
    };
    // The requester counts the deadline from sending, so a request read late must not outlive
    // it: an answer given after it would be refused there.
    let deadline = DateTime::from_timestamp_millis(message.expires_at_ms)
        .map_or(expires_at(now), |lapses| lapses.min(expires_at(now)));
    admit_received_request(pool, &request.requester, &request.request_id, deadline, now).await?;
    // A crash before this line loses nothing: the entry is acknowledged after it, so the relay
    // serves it again and the repeated delivery records the debt.
    store::owe_mailbox_answer(
        pool,
        &request.requester.card.public_key.to_text(),
        &request.request_id,
    )
    .await?;
    Ok(MailboxRequestOutcome::Admitted)
}

/// What became of a contact response opened from this person's mailbox.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum MailboxResponseOutcome {
    /// The response closed a pending request this person sent to its sender.
    Applied,
    /// The response answers nothing this person asked of its sender, and nothing changed.
    Refused(String),
}

/// Applies the contact response an opened mailbox `message` carries, checked at `now`. It counts
/// only for a request this person sent to the message's sender that is still pending and within
/// its deadline, so it is accepted once, and the trust it grants is what this person chose when
/// sending the request.
pub(crate) async fn receive_mailbox_response(
    pool: &SqlitePool,
    message: &MailboxMessage,
    now: DateTime<Utc>,
) -> Result<MailboxResponseOutcome, String> {
    let refused = |reason: &str| Ok(MailboxResponseOutcome::Refused(reason.to_string()));
    // The sender is checked against the person asked below, once the request id names one.
    let response = match read_contact_response(message, &message.sender, now.timestamp_millis()) {
        Ok(response) => response,
        Err(error) => return Ok(MailboxResponseOutcome::Refused(error.to_string())),
    };
    let row = store::request_by_id(pool, &response.request_id)
        .await?
        .filter(|row| {
            RequestDirection::parse(&row.direction) == Some(RequestDirection::Sent)
                && RequestState::parse(&row.state) == Some(RequestState::Pending)
                && row.expires_at > store::format_time(now)
                && row.public_key == message.sender.to_text()
        });
    let Some(row) = row else {
        return refused("it answers no pending request to its sender");
    };
    let (state, recipient_card) = match response.answer {
        MailboxContactAnswer::Accepted(card) => {
            (ContactRequestOutcome::Accepted, Some(card.text()))
        }
        MailboxContactAnswer::Declined => (ContactRequestOutcome::Declined, None),
    };
    let state = ControlMessage::ContactRequestState {
        state,
        recipient_card,
    };
    if apply_status_response(pool, &row, Ok(state), now).await? {
        Ok(MailboxResponseOutcome::Applied)
    } else {
        refused("its card does not match the one on file")
    }
}

/// Leaves a contact request in the mailbox `recipient`'s card names. It carries what the LAN
/// request carries, under the same id and signature: a copy that arrives over both paths is one
/// request, and the signature already names this recipient's card, so neither path gains
/// anything from the other's bytes.
///
/// The answer comes back through the mailbox `own_card` names, so a card without one sends
/// nothing. The pending row is stored before the deposit and removed only when the request
/// definitely did not arrive: a crash or a lost reply leaves a row the answer still finds.
pub(super) async fn deliver_request<F, Fut>(
    pool: &SqlitePool,
    key: &PersonKeyPair,
    own_card: &SignedCard,
    request: &OutgoingRequest<'_>,
    signature: [u8; SIGNATURE_BYTES],
    deposit: F,
) -> Result<(), ContactsError>
where
    F: FnOnce(ContactAddress, MailboxMessage) -> Fut,
    Fut: Future<Output = Result<(), DepositError>>,
{
    if own_card.card.mailbox.is_none() {
        return Err(ContactsError::OwnMailboxMissing(
            "this person has no mailbox the answer could return to".to_string(),
        ));
    }
    let recipient = request.recipient;
    let address = ContactAddress::from_card(recipient, &recipient.card.public_key, None)
        .map_err(|error| ContactsError::RecipientUnreachable(error.to_string()))?;
    let message = MailboxContent::ContactRequest(ContactRequestBody {
        recipient_card_nonce: recipient.card.nonce,
        request_id: request.id.clone(),
        requester_card: own_card.bytes.clone(),
        signature,
    })
    .message(key, request.created_at.timestamp_millis())
    .map_err(|error| ContactsError::Failed(format!("build the contact request: {error}")))?;
    request.store(pool).await?;
    match deposit(address, message).await {
        Ok(()) => {
            request.keep(pool, store::now()).await?;
            Ok(())
        }
        Err(failure) => {
            if failure.is_definite() {
                request.discard(pool).await?;
            } else {
                request.update_trust(pool, store::now()).await?;
            }
            Err(request_error(failure.error))
        }
    }
}

/// Why a deposit failed, and how far it got.
#[derive(Debug)]
pub(crate) struct DepositError {
    pub(crate) error: RelayError,
    /// Whether the message may have left this device.
    pub(crate) sent: bool,
}

impl DepositError {
    /// Whether the relay certainly does not hold the message: it never left this device, or the
    /// relay answered that it took nothing. [`RelayProblem::Refused`] is not definite, because it
    /// also covers an answer this device does not understand.
    fn is_definite(&self) -> bool {
        !self.sent
            || matches!(
                self.error.problem,
                RelayProblem::MailboxFull
                    | RelayProblem::NotClaimed
                    | RelayProblem::Busy
                    | RelayProblem::RelayNeedsUpdate
                    | RelayProblem::DeviceNeedsUpdate
            )
    }
}

fn request_error(error: RelayError) -> ContactsError {
    match error.problem {
        RelayProblem::MailboxFull => ContactsError::MailboxFull(error.detail),
        RelayProblem::Unreachable
        | RelayProblem::RelayNeedsUpdate
        | RelayProblem::DeviceNeedsUpdate
        | RelayProblem::NotClaimed
        | RelayProblem::Busy => ContactsError::RecipientUnreachable(error.detail),
        _ => ContactsError::Failed(error.detail),
    }
}

/// An answer owed through the requester's mailbox whose attempt is due.
#[derive(Debug)]
pub(crate) struct OwedAnswer {
    row: RequestRow,
    /// The id the requester chose, which the answer names.
    peer_request_id: String,
    attempts: i64,
}

impl OwedAnswer {
    /// Whether the answer accepts the request, so it carries this person's card.
    pub(crate) fn accepts(&self) -> bool {
        RequestState::parse(&self.row.state) == Some(RequestState::Accepted)
    }
}

/// The answers due at `now`, at most [`MAX_ANSWERS_PER_PASS`], after forgetting the ones that
/// can no longer be sent. Only requests that arrived through this device's mailbox are owed one:
/// a LAN request is answered over the LAN, so it never makes this device dial a relay its
/// requester chose.
pub(crate) async fn due_answers(
    pool: &SqlitePool,
    now: DateTime<Utc>,
) -> Result<Vec<OwedAnswer>, String> {
    store::prune_mailbox_answers(pool, now).await?;
    let mut due = Vec::new();
    let owed = store::due_mailbox_answers(pool, now, MAX_ANSWERS_PER_PASS).await?;
    for (id, peer_request_id, attempts) in owed {
        if let Some(row) = store::request_by_id(pool, &id).await? {
            due.push(OwedAnswer {
                row,
                peer_request_id,
                attempts,
            });
        }
    }
    Ok(due)
}

/// Sends `due` answers through `deposit`, accepted ones with `own_card`. One that fails or cannot
/// be made yet is tried again after a growing delay until its request's deadline, without holding
/// the others, and one whose requester has no mailbox is forgotten, because only a LAN poll can
/// fetch it.
pub(crate) async fn send_answers<F, Fut>(
    pool: &SqlitePool,
    key: &PersonKeyPair,
    own_card: Result<&SignedCard, &str>,
    due: Vec<OwedAnswer>,
    now: DateTime<Utc>,
    deposit: F,
) -> Result<(), String>
where
    F: Fn(ContactAddress, MailboxMessage) -> Fut,
    Fut: Future<Output = Result<(), DepositError>>,
{
    for answer in due {
        let waits = match answer_message(pool, key, own_card, &answer, now).await? {
            AnswerStep::Send(address, message) => deposit(*address, *message)
                .await
                .err()
                .map(|failure| failure.error.to_string()),
            AnswerStep::Wait(reason) => Some(reason),
            AnswerStep::Drop => None,
        };
        if let Some(reason) = waits {
            eprintln!("collaboration: contact answer waits: {reason}");
            let doublings = answer.attempts.clamp(0, ANSWER_RETRY_DOUBLINGS);
            let delay = Duration::minutes(ANSWER_RETRY_MINUTES << doublings);
            let next = (now + delay).timestamp_millis();
            store::retry_mailbox_answer(pool, &answer.row.id, next).await?;
        } else {
            store::forget_mailbox_answer(pool, &answer.row.id).await?;
        }
    }
    Ok(())
}

/// What to do with an owed answer.
enum AnswerStep {
    /// Leave this message at this address.
    Send(Box<ContactAddress>, Box<MailboxMessage>),
    /// Try again later, for this reason.
    Wait(String),
    /// The requester has no mailbox to send it to.
    Drop,
}

/// The next step of an owed answer. An acceptance carries this person's card, so it needs the
/// requester to be an active contact still. It waits otherwise, because an enrolled device may have
/// accepted and its contact row may arrive after the request row.
async fn answer_message(
    pool: &SqlitePool,
    key: &PersonKeyPair,
    own_card: Result<&SignedCard, &str>,
    answer: &OwedAnswer,
    now: DateTime<Utc>,
) -> Result<AnswerStep, String> {
    let card = match verified_request_card(pool, &answer.row).await {
        Ok(card) => card,
        Err(error) => {
            eprintln!("collaboration: contact answer dropped: {error}");
            return Ok(AnswerStep::Drop);
        }
    };
    let Ok(address) = ContactAddress::from_card(&card, &card.card.public_key, None) else {
        return Ok(AnswerStep::Drop);
    };
    let outcome = if answer.accepts() {
        let active = store::contact_by_key(pool, &answer.row.public_key)
            .await?
            .is_some_and(|contact| {
                ContactState::parse(&contact.state) == Some(ContactState::Active)
            });
        if !active {
            return Ok(AnswerStep::Wait(
                "the requester is not an active contact".to_string(),
            ));
        }
        let own_card = match own_card {
            Ok(card) => card,
            Err(reason) => return Ok(AnswerStep::Wait(reason.to_string())),
        };
        ContactResponseOutcome::Accepted {
            recipient_card: own_card.bytes.clone(),
        }
    } else {
        ContactResponseOutcome::Declined
    };
    let message = MailboxContent::ContactResponse(ContactResponseBody {
        request_id: answer.peer_request_id.clone(),
        outcome,
    })
    .message(key, now.timestamp_millis());
    Ok(match message {
        Ok(message) => AnswerStep::Send(Box::new(address), Box::new(message)),
        Err(error) => AnswerStep::Wait(format!("build the contact answer: {error}")),
    })
}

/// The relay mailbox and encryption key of an active contact, read from the verified card
/// stored with the contact.
pub(crate) async fn contact_address(
    pool: &SqlitePool,
    public_key: &PersonPublicKey,
) -> Result<ContactAddress, ContactsError> {
    let contact = store::contact_by_key(pool, &public_key.to_text())
        .await?
        .filter(|contact| ContactState::parse(&contact.state) == Some(ContactState::Active))
        .ok_or_else(|| ContactsError::Failed("this person is not a contact".to_string()))?;
    let card = pinned_card(pool, public_key).await?.ok_or_else(|| {
        ContactsError::Failed(format!(
            "no verified card is stored for {}",
            contact.display_name
        ))
    })?;
    ContactAddress::from_card(&card, public_key, None)
        .map_err(|error| ContactsError::Failed(format!("the contact cannot be reached: {error}")))
}
