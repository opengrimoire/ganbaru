//! Mailbox carriage and contact addresses.

use super::fixtures::{DAY, NOW, World, card, person};
use crate::address::ContactAddress;
use crate::error::CollaborationError;
use crate::message::{acceptance_message, invitation_message, read_acceptance, read_invitation};
use ganbaru_sync_contracts::mailbox::{MAX_MAILBOX_BODY_BYTES, MailboxError, MailboxMessageKind};

#[test]
/// Invariant 9.
fn invitations_and_acceptances_travel_in_mailbox_messages_from_their_signer() {
    let mut world = World::new();
    let issued = world.issue();
    let message = invitation_message(&issued.invitation, NOW).unwrap();
    assert_eq!(message.sender, world.owner.public_key());
    assert_eq!(read_invitation(&message, NOW).unwrap(), issued.invitation);

    let acceptance = world.accept(&issued);
    assert!(acceptance.encode().len() <= MAX_MAILBOX_BODY_BYTES);
    let message = acceptance_message(&acceptance, NOW).unwrap();
    assert_eq!(message.sender, world.guest.public_key());
    assert_eq!(read_acceptance(&message, NOW).unwrap(), acceptance);
}

#[test]
/// Invariants 9 and 11.
fn a_forwarded_or_mislabeled_message_is_refused() {
    let mut world = World::new();
    let issued = world.issue();
    let mut forwarded = invitation_message(&issued.invitation, NOW).unwrap();
    forwarded.sender = person().public_key();
    assert_eq!(
        read_invitation(&forwarded, NOW).err(),
        Some(CollaborationError::WrongSender)
    );
    let mut mislabeled = invitation_message(&issued.invitation, NOW).unwrap();
    mislabeled.kind = MailboxMessageKind::Acceptance;
    assert_eq!(
        read_invitation(&mislabeled, NOW).err(),
        Some(CollaborationError::Mailbox(MailboxError::UnsupportedKind(
            MailboxMessageKind::Acceptance
        )))
    );
    assert!(read_acceptance(&mislabeled, NOW).is_err());

    let acceptance = world.accept(&issued);
    let mut forwarded = acceptance_message(&acceptance, NOW).unwrap();
    forwarded.sender = world.owner.public_key();
    assert_eq!(
        read_acceptance(&forwarded, NOW).err(),
        Some(CollaborationError::WrongSender)
    );
}

#[test]
/// Invariant 11.
fn an_expired_mailbox_message_is_refused() {
    let mut world = World::new();
    let issued = world.issue();
    let message = invitation_message(&issued.invitation, NOW).unwrap();
    assert_eq!(
        read_invitation(&message, message.expires_at_ms + DAY).err(),
        Some(CollaborationError::Mailbox(MailboxError::Expired))
    );
}

#[test]
/// Invariant 11.
fn a_contact_address_needs_the_expected_person_a_mailbox_and_the_pinned_key() {
    let contact = person();
    let with_mailbox = card(&contact, true);
    let address = ContactAddress::from_card(&with_mailbox, &contact.public_key(), None).unwrap();
    assert_eq!(address.person, contact.public_key());
    assert!(
        ContactAddress::from_card(
            &with_mailbox,
            &contact.public_key(),
            Some(&contact.encryption_key_pair().public_key())
        )
        .is_ok()
    );
    assert_eq!(
        ContactAddress::from_card(
            &with_mailbox,
            &contact.public_key(),
            Some(&person().encryption_key_pair().public_key())
        )
        .err(),
        Some(CollaborationError::CardMismatch)
    );
    assert_eq!(
        ContactAddress::from_card(&with_mailbox, &person().public_key(), None).err(),
        Some(CollaborationError::CardMismatch)
    );
    assert_eq!(
        ContactAddress::from_card(&card(&contact, false), &contact.public_key(), None).err(),
        Some(CollaborationError::NoMailbox)
    );
}
