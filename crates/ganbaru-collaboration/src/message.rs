//! Mailbox carriage of invitations and acceptances.
//!
//! The mailbox message's signature, checked when it is opened, proves who sent it; these
//! helpers additionally require that sender to be the person who signed the body, so a relay or
//! a third person cannot forward someone else's invitation or acceptance as their own.

use crate::acceptance::SignedAcceptance;
use crate::error::CollaborationError;
use crate::invitation::SignedInvitation;
use ganbaru_sync_contracts::mailbox::{MailboxError, MailboxMessage, MailboxMessageKind};

/// The mailbox message that carries `invitation` from its inviter, created at `now_ms`.
pub fn invitation_message(
    invitation: &SignedInvitation,
    now_ms: i64,
) -> Result<MailboxMessage, CollaborationError> {
    Ok(MailboxMessage::new(
        MailboxMessageKind::Invitation,
        invitation.invitation.inviter(),
        now_ms,
        invitation.encode(),
    )?)
}

/// The invitation an opened mailbox `message` carries, checked to be current at `now_ms` and
/// signed by the message's sender.
pub fn read_invitation(
    message: &MailboxMessage,
    now_ms: i64,
) -> Result<SignedInvitation, CollaborationError> {
    check_message(message, MailboxMessageKind::Invitation, now_ms)?;
    let invitation = SignedInvitation::decode(&message.body)?;
    if invitation.invitation.inviter() != message.sender {
        return Err(CollaborationError::WrongSender);
    }
    Ok(invitation)
}

/// The mailbox message that carries `acceptance` from its invitee, created at `now_ms`.
pub fn acceptance_message(
    acceptance: &SignedAcceptance,
    now_ms: i64,
) -> Result<MailboxMessage, CollaborationError> {
    let invitee = acceptance
        .acceptance
        .invitee()
        .ok_or(CollaborationError::WrongEntry)?;
    Ok(MailboxMessage::new(
        MailboxMessageKind::Acceptance,
        invitee,
        now_ms,
        acceptance.encode(),
    )?)
}

/// The acceptance an opened mailbox `message` carries, checked to be current at `now_ms` and
/// signed by the message's sender.
pub fn read_acceptance(
    message: &MailboxMessage,
    now_ms: i64,
) -> Result<SignedAcceptance, CollaborationError> {
    check_message(message, MailboxMessageKind::Acceptance, now_ms)?;
    let acceptance = SignedAcceptance::decode(&message.body)?;
    if acceptance.acceptance.invitee() != Some(message.sender) {
        return Err(CollaborationError::WrongSender);
    }
    Ok(acceptance)
}

fn check_message(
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
