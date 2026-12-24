//! Contact requests and responses through a mailbox.

use super::fixtures::{NOW, card, person};
use crate::contact_mail::{MailboxContactAnswer, read_contact_request, read_contact_response};
use crate::error::CollaborationError;
use ganbaru_contacts::{PersonKeyPair, request_signature_payload};
use ganbaru_sync_contracts::mailbox::{
    ContactRequestBody, ContactResponseBody, ContactResponseOutcome, MailboxMessage,
    MailboxMessageKind,
};

const NONCE: [u8; 16] = [7u8; 16];

fn request(requester: &PersonKeyPair, sender: &PersonKeyPair, nonce: [u8; 16]) -> MailboxMessage {
    let body = ContactRequestBody {
        recipient_card_nonce: nonce,
        request_id: "request-1".to_string(),
        requester_card: card(requester, false).bytes,
        signature: requester.sign(&request_signature_payload(&nonce, "request-1")),
    };
    MailboxMessage::new(
        MailboxMessageKind::ContactRequest,
        sender.public_key(),
        NOW,
        body.encode().unwrap(),
    )
    .unwrap()
}

fn response(sender: &PersonKeyPair, outcome: ContactResponseOutcome) -> MailboxMessage {
    let body = ContactResponseBody {
        request_id: "request-1".to_string(),
        outcome,
    };
    MailboxMessage::new(
        MailboxMessageKind::ContactResponse,
        sender.public_key(),
        NOW,
        body.encode().unwrap(),
    )
    .unwrap()
}

#[test]
/// Invariant 11: a relayed or forwarded request is refused.
fn a_mailbox_contact_request_must_come_from_its_requester() {
    let recipient = person();
    let requester = person();
    let own = recipient.public_key();
    let read = read_contact_request(
        &request(&requester, &requester, NONCE),
        &own,
        Some(&NONCE),
        NOW,
    )
    .unwrap();
    assert_eq!(read.request_id, "request-1");
    assert_eq!(read.requester.card.public_key, requester.public_key());

    let relayed = request(&requester, &person(), NONCE);
    assert_eq!(
        read_contact_request(&relayed, &own, Some(&NONCE), NOW).err(),
        Some(CollaborationError::WrongSender)
    );
}

#[test]
/// Invariant 11.
fn a_mailbox_contact_request_passes_the_lan_checks() {
    let recipient = person();
    let requester = person();
    let own = recipient.public_key();
    let message = request(&requester, &requester, NONCE);
    assert_eq!(
        read_contact_request(&message, &own, Some(&[8u8; 16]), NOW).err(),
        Some(CollaborationError::StaleCard)
    );
    assert_eq!(
        read_contact_request(&message, &own, None, NOW).err(),
        Some(CollaborationError::StaleCard)
    );
    assert_eq!(
        read_contact_request(&message, &requester.public_key(), Some(&NONCE), NOW).err(),
        Some(CollaborationError::NamesOwner)
    );

    let mut forged = message.clone();
    let mut body = ContactRequestBody::decode(&forged.body).unwrap();
    body.request_id = "request-2".to_string();
    forged.body = body.encode().unwrap();
    assert_eq!(
        read_contact_request(&forged, &own, Some(&NONCE), NOW).err(),
        Some(CollaborationError::Signature)
    );

    let mut mislabeled = message;
    mislabeled.kind = MailboxMessageKind::Invitation;
    assert!(read_contact_request(&mislabeled, &own, Some(&NONCE), NOW).is_err());
}

#[test]
/// Invariant 11.
fn a_mailbox_contact_response_must_come_from_the_requested_person() {
    let recipient = person();
    let accepted = response(
        &recipient,
        ContactResponseOutcome::Accepted {
            recipient_card: card(&recipient, false).bytes,
        },
    );
    let read = read_contact_response(&accepted, &recipient.public_key(), NOW).unwrap();
    assert!(matches!(
        read.answer,
        MailboxContactAnswer::Accepted(card) if card.card.public_key == recipient.public_key()
    ));
    assert_eq!(
        read_contact_response(&accepted, &person().public_key(), NOW).err(),
        Some(CollaborationError::WrongSender)
    );

    let other_card = response(
        &recipient,
        ContactResponseOutcome::Accepted {
            recipient_card: card(&person(), false).bytes,
        },
    );
    assert_eq!(
        read_contact_response(&other_card, &recipient.public_key(), NOW).err(),
        Some(CollaborationError::WrongSender)
    );

    let declined = response(&recipient, ContactResponseOutcome::Declined);
    assert_eq!(
        read_contact_response(&declined, &recipient.public_key(), NOW)
            .unwrap()
            .answer,
        MailboxContactAnswer::Declined
    );
}
