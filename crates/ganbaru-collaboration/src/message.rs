//! Mailbox carriage of invitations, acceptances, code redemptions, and code refusals.
//!
//! The mailbox message's signature, checked when it is opened, proves who sent it; these
//! helpers additionally require that sender to be the person who signed the body, so a relay or
//! a third person cannot forward someone else's invitation, acceptance, or redemption as their
//! own. A code refusal has no body signature: its sender is the inviter that answers.

use crate::acceptance::SignedAcceptance;
use crate::code::{CodeRefusal, Redemption};
use crate::contact_mail::check_message;
use crate::error::CollaborationError;
use crate::invitation::SignedInvitation;
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::mailbox::{MailboxMessage, MailboxMessageKind};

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

/// The mailbox message that carries `redemption` from its redeemer, created at `now_ms`.
pub fn redemption_message(
    redemption: &Redemption,
    now_ms: i64,
) -> Result<MailboxMessage, CollaborationError> {
    Ok(MailboxMessage::new(
        MailboxMessageKind::CodeRedemption,
        redemption.redeemer(),
        now_ms,
        redemption.encode(),
    )?)
}

/// The code redemption an opened mailbox `message` carries, checked to be current at `now_ms`
/// and signed by the message's sender. [`crate::CodeBook::redeem`] checks it against the code.
pub fn read_redemption(
    message: &MailboxMessage,
    now_ms: i64,
) -> Result<Redemption, CollaborationError> {
    check_message(message, MailboxMessageKind::CodeRedemption, now_ms)?;
    let redemption = Redemption::decode(&message.body)?;
    if redemption.redeemer() != message.sender {
        return Err(CollaborationError::WrongSender);
    }
    Ok(redemption)
}

/// The mailbox message that carries `refusal` from the code's inviter `inviter`, created at
/// `now_ms`.
pub fn code_refusal_message(
    refusal: &CodeRefusal,
    inviter: PersonPublicKey,
    now_ms: i64,
) -> Result<MailboxMessage, CollaborationError> {
    Ok(MailboxMessage::new(
        MailboxMessageKind::CodeRefusal,
        inviter,
        now_ms,
        refusal.encode(),
    )?)
}

/// The code refusal an opened mailbox `message` carries, checked to be current at `now_ms`. The
/// caller accepts it only for a code it redeemed from the message's sender.
pub fn read_code_refusal(
    message: &MailboxMessage,
    now_ms: i64,
) -> Result<CodeRefusal, CollaborationError> {
    check_message(message, MailboxMessageKind::CodeRefusal, now_ms)?;
    CodeRefusal::decode(&message.body)
}

/// Whether the body of `message` starts with a format version newer than this build reads, so
/// the recipient keeps the message for an update instead of refusing it as malformed. Contact
/// bodies carry no version byte, and reserved kinds never reach a reader.
pub fn mailbox_body_is_newer(message: &MailboxMessage) -> bool {
    let current = match message.kind {
        MailboxMessageKind::Invitation => crate::invitation::INVITATION_VERSION,
        MailboxMessageKind::Acceptance => crate::acceptance::ACCEPTANCE_VERSION,
        MailboxMessageKind::CodeRedemption | MailboxMessageKind::CodeRefusal => {
            crate::code::CODE_VERSION
        }
        MailboxMessageKind::CheckpointGrant => crate::checkpoint_grant::CHECKPOINT_GRANT_VERSION,
        MailboxMessageKind::TransferOffer | MailboxMessageKind::TransferAnswer => {
            crate::transfer::TRANSFER_VERSION
        }
        MailboxMessageKind::ChildEnrollRequest => crate::child_enroll::CHILD_ENROLL_REQUEST_VERSION,
        MailboxMessageKind::ChildCheckpointGrant => {
            crate::child_enroll::CHILD_CHECKPOINT_GRANT_VERSION
        }
        MailboxMessageKind::ChildEnrollRefusal => crate::child_enroll::CHILD_ENROLL_REFUSAL_VERSION,
        MailboxMessageKind::ContactRequest
        | MailboxMessageKind::ContactResponse
        | MailboxMessageKind::EnrollmentRequest
        | MailboxMessageKind::ApprovalNotice => return false,
    };
    message
        .body
        .first()
        .is_some_and(|version| *version > current)
}
