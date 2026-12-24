//! Contact requests and responses that arrive through a relay mailbox.
//!
//! A mailbox contact request carries the fields of a LAN contact request and is checked the
//! same way: the requester card decodes and verifies, the request signature verifies under the
//! card's key, the echoed nonce matches this person's current card, and the requester is
//! someone else. On top of that, the card's key must be the key that signed the mailbox message,
//! so a relay or a third person cannot deliver another person's request or answer as their own.
//!
//! These checks only make the body trustworthy. Admission stays with the contacts store, under
//! the LAN rules: a blocked requester is acknowledged and dropped, one pending request per
//! person, the received pending cap, and no trust granted on receipt.

use crate::error::CollaborationError;
use ganbaru_contacts::{
    CARD_NONCE_BYTES, PersonPublicKey, SignedCard, decode_card, nonces_match,
    request_signature_payload, verify,
};
use ganbaru_sync_contracts::mailbox::{
    ContactRequestBody, ContactResponseBody, ContactResponseOutcome, MailboxError, MailboxMessage,
    MailboxMessageKind,
};

/// A verified contact request from a mailbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailboxContactRequest {
    /// The requester's request id.
    pub request_id: String,
    /// The requester's verified card, whose key sent the message.
    pub requester: SignedCard,
}

/// A verified answer to a contact request this person sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MailboxContactAnswer {
    /// The recipient accepted and sent its verified card.
    Accepted(Box<SignedCard>),
    /// The recipient declined.
    Declined,
}

/// A verified contact response from a mailbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailboxContactResponse {
    /// The request id being answered.
    pub request_id: String,
    /// The answer.
    pub answer: MailboxContactAnswer,
}

/// The contact request an opened mailbox `message` carries for `own_key`, whose current card
/// nonce is `current_nonce`, checked at `now_ms`.
///
/// Refuses a message of another kind or past its lifetime, a body that does not decode, a card
/// or request signature that does not verify, a card key other than the message's sender, a
/// request from this person, and a nonce of an older card ([`CollaborationError::StaleCard`],
/// which the LAN path answers as revoked).
pub fn read_contact_request(
    message: &MailboxMessage,
    own_key: &PersonPublicKey,
    current_nonce: Option<&[u8; CARD_NONCE_BYTES]>,
    now_ms: i64,
) -> Result<MailboxContactRequest, CollaborationError> {
    check_message(message, MailboxMessageKind::ContactRequest, now_ms)?;
    let body = ContactRequestBody::decode(&message.body)?;
    let requester = decode_card(&body.requester_card).map_err(|_| CollaborationError::Card)?;
    let key = requester.card.public_key;
    let payload = request_signature_payload(&body.recipient_card_nonce, &body.request_id);
    verify(&key, &payload, &body.signature).map_err(|_| CollaborationError::Signature)?;
    if key != message.sender {
        return Err(CollaborationError::WrongSender);
    }
    if key == *own_key {
        return Err(CollaborationError::NamesOwner);
    }
    if !current_nonce.is_some_and(|current| nonces_match(&body.recipient_card_nonce, current)) {
        return Err(CollaborationError::StaleCard);
    }
    Ok(MailboxContactRequest {
        request_id: body.request_id,
        requester,
    })
}

/// The contact response an opened mailbox `message` carries from `recipient`, the person this
/// device sent the request to, checked at `now_ms`.
///
/// The message must come from `recipient`, and an accepted answer must carry a verified card of
/// that same person. Matching the request id to a sent request is the contacts store's check.
pub fn read_contact_response(
    message: &MailboxMessage,
    recipient: &PersonPublicKey,
    now_ms: i64,
) -> Result<MailboxContactResponse, CollaborationError> {
    check_message(message, MailboxMessageKind::ContactResponse, now_ms)?;
    if message.sender != *recipient {
        return Err(CollaborationError::WrongSender);
    }
    let body = ContactResponseBody::decode(&message.body)?;
    let answer = match body.outcome {
        ContactResponseOutcome::Accepted { recipient_card } => {
            let card = decode_card(&recipient_card).map_err(|_| CollaborationError::Card)?;
            if card.card.public_key != message.sender {
                return Err(CollaborationError::WrongSender);
            }
            MailboxContactAnswer::Accepted(Box::new(card))
        }
        ContactResponseOutcome::Declined => MailboxContactAnswer::Declined,
    };
    Ok(MailboxContactResponse {
        request_id: body.request_id,
        answer,
    })
}

/// Refuses a message of a kind other than `kind` or past its lifetime at `now_ms`.
pub(crate) fn check_message(
    message: &MailboxMessage,
    kind: MailboxMessageKind,
    now_ms: i64,
) -> Result<(), CollaborationError> {
    if message.kind != kind {
        return Err(MailboxError::UnsupportedKind(message.kind).into());
    }
    if !message.is_current(now_ms) {
        return Err(MailboxError::Expired.into());
    }
    Ok(())
}
