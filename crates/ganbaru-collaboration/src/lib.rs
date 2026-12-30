//! Invitations between people: the invitation, its acceptance, the invitation code, approval of
//! a redeemed code, the trust scope checks on receipt, the join state machine, the limits, the
//! list of scope kinds that may be shared, the people a private channel or direct conversation
//! admits, the checks on contact requests and responses that arrive by mailbox, and the stored
//! form of the records.
//!
//! Everything here is hostile input from another person or from a relay. Every format decodes
//! under a fixed bound, refuses trailing bytes, and checks its signature against the key that
//! must have made it. Nothing in this crate grants membership or reveals a space key: issuing an
//! invitation yields the `PersonAdmit` proposal its inviter's device signs, and an acceptance
//! yields the invitee's `PersonDevice` proposal. Only the anchor's sequencing of those
//! proposals, under the space log's own rules for the signer's authority, admits anyone.
//!
//! The crate is Tauri-free. Its SQL is the read-only `space_read` module over the sync
//! authorization tables, the read-only `project_shares` module, which finds the earlier shares
//! inside a project, and the `scope_context` module, which reads and writes the replicated
//! scope context of a space. The ledgers expose their records and the store module encodes them
//! as the rows of the personal `collaboration_records` table, which the caller reads and writes;
//! replay and revocation hold across restarts through those rows.

mod acceptance;
mod address;
mod channels;
mod checkpoint_grant;
mod child_enroll;
mod code;
mod contact_mail;
mod error;
mod inbox;
mod invitation;
mod join;
mod ledger;
pub mod limits;
mod message;
mod people;
mod private_admissions;
mod private_start;
mod project_shares;
mod resend;
mod scope_context;
mod scopes;
mod space_read;
mod store;
mod transfer;
mod wire;

#[cfg(test)]
mod tests;

pub use acceptance::{
    ACCEPTANCE_SIGNATURE_DOMAIN, ACCEPTANCE_VERSION, Acceptance, AcceptingDevice,
    MAX_ACCEPTANCE_BYTES, SignedAcceptance, accept_invitation,
};
pub use address::ContactAddress;
pub use channels::{
    PrivateAdmission, PrivateConversationKind, PrivateMembersError, plan_private_members,
};
pub use checkpoint_grant::{
    CHECKPOINT_GRANT_BYTES, CHECKPOINT_GRANT_FIELD_BYTES, CheckpointGrant,
    checkpoint_grant_message, read_checkpoint_grant,
};
pub use child_enroll::{
    CHILD_CHECKPOINT_GRANT_BYTES, CHILD_ENROLL_REFUSAL_BYTES, ChildCheckpointGrant,
    ChildEnrollRefusal, ChildEnrollRequest, MAX_CHILD_ENROLL_REQUEST_BYTES,
    child_checkpoint_grant_message, child_enroll_refusal_message, child_enroll_request_message,
    read_child_checkpoint_grant, read_child_enroll_refusal, read_child_enroll_request,
};
pub use code::{
    CODE_ID_BYTES, CODE_REFUSAL_BYTES, CODE_SIGNATURE_DOMAIN, CODE_TEXT_PREFIX, CODE_TOKEN_BYTES,
    CODE_VERSION, CodeBook, CodeId, CodeRefusal, CodeRefusalReason, CodeState, InvitationCode,
    IssuedCode, MAX_CODE_BYTES, MAX_REDEMPTION_BYTES, PendingApproval, REDEMPTION_SIGNATURE_DOMAIN,
    Redemption,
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
pub use join::{Join, JoinEnd, JoinError, JoinPhase, JoinRecord, JoinStatus, LogAnchor};
pub use ledger::{
    Honored, InvitationDraft, InvitationLedger, InviteeStanding, InviterDevice, InviterStanding,
    Issued, IssuedInvitation, IssuedState, Revocation,
};
pub use message::{
    acceptance_message, code_refusal_message, invitation_message, mailbox_body_is_newer,
    read_acceptance, read_code_refusal, read_invitation, read_redemption, redemption_message,
};
pub use people::{
    COLOR_HUES, PeopleSources, PersonEntry, PersonSource, PersonView, key_hue, shows_name,
};
pub use private_admissions::admission_waits;
pub use private_start::{
    FINISHED_START_RETENTION_MS, MAX_START_CONVERSATION_ID_BYTES, MAX_START_MEMBERS,
    MAX_START_NAME_BYTES, MAX_START_PASSED_DESKTOPS, MAX_START_PROJECT_ID_BYTES,
    MAX_START_STATE_RANK, MAX_START_TOPIC_BYTES, PRIVATE_START_ID_BYTES, PrivateStart,
    PrivateStartId, PrivateStartRequest, PrivateStartState, START_CLAIM_LEASE_MS,
    START_FAILOVER_MS, StartCandidate, StartFailure, choose_start_actor,
};
pub use project_shares::{
    Adoption, EarlierShare, MAX_EARLIER_SHARES, MAX_PROJECT_WALK, earlier_shares_in_project,
};
pub use resend::{AcceptanceResend, Regrants};
pub use scope_context::{
    ScopeContextAncestor, ScopeContextError, ScopeContextKind, scope_context_key,
    scope_context_of_space, write_scope_context,
};
pub use scopes::{ChildSpaces, RELEASED_SHAREABLE_SCOPE_KINDS, ShareableScopes};
pub use space_read::{
    GrantSource, Member, MemberStatus, ScopeSpace, ScopeState, SpaceInvitations, SpaceReadError,
    invitations_of_space, members_of_space, members_of_space_on, owner_of_space, scope_of_space,
    space_of_scope, space_title,
};
pub use store::{
    CollaborationRecords, RecordKind, StoredCode, StoredRecord, code_row, issued_row, join_row,
    received_row, start_row,
};
pub use transfer::{
    MAX_TRANSFER_ANSWER_BYTES, TRANSFER_OFFER_BYTES, TRANSFER_OFFER_ID_BYTES, TakingDevice,
    TransferAnswer, TransferOffer, TransferOfferId, read_transfer_answer, read_transfer_offer,
    transfer_answer_message, transfer_answer_offer, transfer_offer_message,
};
