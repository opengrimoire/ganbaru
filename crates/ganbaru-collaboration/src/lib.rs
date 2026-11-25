//! Invitations between people: the invitation, its acceptance, the invitation code, approval of
//! a redeemed code, the trust scope checks on receipt, the join state machine, the limits, the
//! list of scope kinds that may be shared, and the checks on contact requests and responses that
//! arrive by mailbox.
//!
//! Everything here is hostile input from another person or from a relay. Every format decodes
//! under a fixed bound, refuses trailing bytes, and checks its signature against the key that
//! must have made it. Nothing in this crate grants membership or reveals a space key: issuing an
//! invitation yields the `PersonAdmit` proposal its inviter's device signs, and an acceptance
//! yields the invitee's `PersonDevice` proposal. Only the anchor's sequencing of those
//! proposals, under the space log's own rules for the signer's authority, admits anyone.
//!
//! The crate is Tauri-free and keeps no storage of its own. The ledgers expose their records so
//! the caller persists them; replay and revocation hold across restarts only through that.

mod acceptance;
mod address;
mod code;
mod contact_mail;
mod error;
mod inbox;
mod invitation;
mod join;
mod ledger;
pub mod limits;
mod message;
mod scopes;
mod wire;

#[cfg(test)]
mod tests;

pub use acceptance::{
    ACCEPTANCE_SIGNATURE_DOMAIN, ACCEPTANCE_VERSION, Acceptance, AcceptingDevice,
    MAX_ACCEPTANCE_BYTES, SignedAcceptance, accept_invitation,
};
pub use address::ContactAddress;
pub use code::{
    CODE_ID_BYTES, CODE_SIGNATURE_DOMAIN, CODE_TEXT_PREFIX, CODE_TOKEN_BYTES, CODE_VERSION,
    CodeBook, CodeId, CodeState, InvitationCode, IssuedCode, MAX_CODE_BYTES, MAX_REDEMPTION_BYTES,
    PendingApproval, REDEMPTION_SIGNATURE_DOMAIN, Redemption,
};
pub use contact_mail::{
    MailboxContactAnswer, MailboxContactRequest, MailboxContactResponse, read_contact_request,
    read_contact_response,
};
pub use error::CollaborationError;
pub use inbox::{InvitationInbox, Receipt, ReceivedInvitation, ReceivedState, SenderStanding};
pub use invitation::{
    AnchorAddress, INVITATION_ID_BYTES, INVITATION_SIGNATURE_DOMAIN, INVITATION_TEXT_PREFIX,
    INVITATION_VERSION, Invitation, InvitationId, MAX_INVITATION_BYTES, SignedInvitation,
};
pub use join::{Join, JoinEnd, JoinError, JoinPhase, LogAnchor};
pub use ledger::{
    InvitationDraft, InvitationLedger, InviteeStanding, InviterDevice, InviterStanding, Issued,
    IssuedInvitation, IssuedState, Revocation,
};
pub use message::{
    acceptance_message, invitation_message, read_acceptance, read_invitation, read_redemption,
    redemption_message,
};
pub use scopes::{RELEASED_SHAREABLE_SCOPE_KINDS, ShareableScopes};
