//! Receiving invitations under the sender's trust standing.

use super::fixtures::{NOW, World, person, shared_charter};
use crate::error::CollaborationError;
use crate::inbox::{InvitationInbox, Receipt, ReceivedState, SenderStanding};
use crate::limits::{MAX_RECEIVED_FROM_UNKNOWN, MAX_RECEIVED_PER_SENDER};
use crate::message::invitation_message;
use chrono::{DateTime, Duration};
use ganbaru_contacts::TrustKind;
use ganbaru_sync_contracts::ScopeKind;
use ganbaru_sync_contracts::mailbox::{MailboxMessage, MailboxMessageKind};

fn contact(invite_trust: TrustKind) -> SenderStanding {
    SenderStanding::Contact {
        invite_trust,
        trust_expires_at: None,
    }
}

fn message(world: &mut World) -> MailboxMessage {
    let issued = world.issue();
    invitation_message(&issued.invitation, NOW).unwrap()
}

#[test]
/// Invariant 9: receipt accepts nothing.
fn a_trusted_contacts_invitation_is_presented_and_others_are_held() {
    let mut world = World::new();
    let message = message(&mut world);
    let guest = world.guest.public_key();
    let receive = |standing: SenderStanding| {
        InvitationInbox::new().receive(&message, &guest, standing, &world.scopes, NOW)
    };
    assert_eq!(
        receive(contact(TrustKind::UntilRevoked)),
        Ok(Receipt::Presented {
            consumes_once: false
        })
    );
    assert_eq!(
        receive(contact(TrustKind::Once)),
        Ok(Receipt::Presented {
            consumes_once: true
        })
    );
    assert_eq!(receive(contact(TrustKind::NotAllowed)), Ok(Receipt::Held));
    assert_eq!(receive(SenderStanding::Unknown), Ok(Receipt::Held));
    let lapsed = DateTime::from_timestamp_millis(NOW).unwrap() - Duration::days(1);
    assert_eq!(
        receive(SenderStanding::Contact {
            invite_trust: TrustKind::SevenDays,
            trust_expires_at: Some(lapsed),
        }),
        Ok(Receipt::Held)
    );
}

#[test]
/// Invariant 11.
fn a_blocked_senders_message_is_dropped_before_it_is_read() {
    let world = World::new();
    let garbage = MailboxMessage::new(
        MailboxMessageKind::Invitation,
        person().public_key(),
        NOW,
        vec![0xff; 12],
    )
    .unwrap();
    let mut inbox = InvitationInbox::new();
    assert_eq!(
        inbox.receive(
            &garbage,
            &world.guest.public_key(),
            SenderStanding::Blocked,
            &world.scopes,
            NOW
        ),
        Ok(Receipt::Dropped)
    );
    assert_eq!(inbox.entries().count(), 0);
    assert!(
        inbox
            .receive(
                &garbage,
                &world.guest.public_key(),
                SenderStanding::Unknown,
                &world.scopes,
                NOW
            )
            .is_err()
    );
}

#[test]
/// Invariant 9.
fn an_invitation_is_filed_once_and_answered_once() {
    let mut world = World::new();
    let message = message(&mut world);
    let guest = world.guest.public_key();
    let mut inbox = InvitationInbox::new();
    inbox
        .receive(
            &message,
            &guest,
            SenderStanding::Unknown,
            &world.scopes,
            NOW,
        )
        .unwrap();
    assert_eq!(
        inbox.receive(
            &message,
            &guest,
            SenderStanding::Unknown,
            &world.scopes,
            NOW
        ),
        Err(CollaborationError::Duplicate)
    );
    let id = inbox.entries().next().unwrap().invitation.invitation.id;
    let expires = inbox.get(&id).unwrap().invitation.invitation.expires_at_ms;
    assert_eq!(
        inbox.accept(&id, expires).err(),
        Some(CollaborationError::Expired)
    );
    inbox.accept(&id, NOW).unwrap();
    assert_eq!(inbox.get(&id).unwrap().state, ReceivedState::Accepted);
    assert_eq!(
        inbox.accept(&id, NOW).err(),
        Some(CollaborationError::NotPending)
    );
    assert_eq!(inbox.decline(&id), Err(CollaborationError::NotPending));

    let restored = InvitationInbox::from_entries(inbox.entries().cloned()).unwrap();
    assert_eq!(restored, inbox);
    inbox.lapse(expires);
    assert_eq!(inbox.entries().count(), 0);
}

#[test]
/// Invariants 9 and 13.
fn an_invitation_for_someone_else_or_a_scope_the_build_does_not_open_is_refused() {
    let mut world = World::new();
    let message = message(&mut world);
    let mut inbox = InvitationInbox::new();
    assert_eq!(
        inbox.receive(
            &message,
            &person().public_key(),
            SenderStanding::Unknown,
            &world.scopes,
            NOW
        ),
        Err(CollaborationError::WrongInvitee)
    );
    assert_eq!(
        inbox.receive(
            &message,
            &world.guest.public_key(),
            SenderStanding::Unknown,
            &crate::ShareableScopes::for_tests(&[ScopeKind::Project]),
            NOW
        ),
        Err(CollaborationError::ScopeNotShareable)
    );
}

#[test]
/// Invariant 11.
fn one_sender_cannot_fill_the_inbox() {
    let mut world = World::new();
    let guest = world.guest.public_key();
    let mut inbox = InvitationInbox::new();
    for index in 0..=MAX_RECEIVED_PER_SENDER {
        let mut draft = world.draft();
        draft.charter = shared_charter(
            &world.owner,
            &world.owner_device,
            ScopeKind::NotesPage,
            &format!("page-{index}"),
        );
        world.ledger = crate::InvitationLedger::new();
        let issued = world.issue_draft(draft).unwrap();
        let message = invitation_message(&issued.invitation, NOW).unwrap();
        let received = inbox.receive(
            &message,
            &guest,
            SenderStanding::Unknown,
            &world.scopes,
            NOW,
        );
        if index < MAX_RECEIVED_PER_SENDER {
            received.unwrap();
        } else {
            assert_eq!(received, Err(CollaborationError::Limit));
        }
    }
}

#[test]
/// Invariant 11.
fn strangers_cannot_take_the_room_contacts_need() {
    let guest = World::new().guest;
    let own = guest.public_key();
    let mut inbox = InvitationInbox::new();
    let from_new_inviter = || {
        let mut world = World::new();
        let issued = world.issue_draft(world.draft_for(own)).unwrap();
        (
            invitation_message(&issued.invitation, NOW).unwrap(),
            world.scopes,
        )
    };
    for _ in 0..MAX_RECEIVED_FROM_UNKNOWN {
        let (message, scopes) = from_new_inviter();
        inbox
            .receive(&message, &own, SenderStanding::Unknown, &scopes, NOW)
            .unwrap();
    }
    let (message, scopes) = from_new_inviter();
    assert_eq!(
        inbox.receive(&message, &own, SenderStanding::Unknown, &scopes, NOW),
        Err(CollaborationError::Limit)
    );
    assert_eq!(
        inbox.receive(
            &message,
            &own,
            contact(TrustKind::UntilRevoked),
            &scopes,
            NOW
        ),
        Ok(Receipt::Presented {
            consumes_once: false
        })
    );
    let (message, scopes) = from_new_inviter();
    assert_eq!(
        inbox.receive(&message, &own, contact(TrustKind::NotAllowed), &scopes, NOW),
        Ok(Receipt::Held)
    );
}
