//! Why an invitation, acceptance, or code was refused.

use ganbaru_sync_contracts::authorization::AuthorizationError;
use ganbaru_sync_contracts::mailbox::MailboxError;
use ganbaru_sync_contracts::{CharterError, CodecError, DeviceCertificateError};
use std::fmt;

/// An invitation, acceptance, invitation code, or redemption that cannot be built, decoded, or
/// honored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollaborationError {
    /// The encoding is malformed, truncated, oversized, or has trailing bytes.
    Codec(CodecError),
    /// The format version is unknown.
    Version,
    /// The embedded space charter is malformed or its founder signature does not verify.
    Charter(CharterError),
    /// The embedded device certificate is malformed or its person signature does not verify.
    DeviceCertificate(DeviceCertificateError),
    /// The embedded authorization proposal is malformed or does not verify.
    Authorization(AuthorizationError),
    /// The embedded contact card is malformed or its signature does not verify.
    Card,
    /// The mailbox message cannot be built or does not carry this format.
    Mailbox(MailboxError),
    /// The text form has the wrong prefix or is not valid base64url.
    Text,
    /// The outer signature does not verify against the key that must have made it.
    Signature,
    /// The space is personal; only a shared space can be offered.
    NotShared,
    /// The space's scope kind is not on the list of kinds that may be shared.
    ScopeNotShareable,
    /// The space title is empty, too long, or holds a disallowed character.
    Title,
    /// An anchor or relay endpoint, device id, or the relay configuration is malformed.
    Endpoint,
    /// The capabilities carry unknown bits or an impossible combination.
    Capabilities,
    /// The access end date is not after the Unix epoch, or is already past.
    AccessEnd,
    /// The lifetime is malformed or longer than allowed.
    Lifetime,
    /// The item has expired.
    Expired,
    /// The item claims a creation time further ahead than the clock tolerance.
    NotYetValid,
    /// The item names another invitee than this person.
    WrongInvitee,
    /// The item names another inviter than this person.
    WrongInviter,
    /// The mailbox sender is not the person who signed the body.
    WrongSender,
    /// The person would invite themselves or the space's owner.
    NamesOwner,
    /// The inviter does not hold the capability the grant needs.
    NotPermitted,
    /// The grant exceeds the inviter's own capabilities or access end.
    AboveOwnAccess,
    /// The acceptance names another space or charter than its invitation.
    WrongSpace,
    /// The acceptance does not carry a device enrollment of the invitee signed by that device.
    WrongEntry,
    /// The device TLS certificate is larger than an acceptance may carry.
    TlsCertificate,
    /// No invitation or code with this id is known.
    Unknown,
    /// The invitation or code was revoked.
    Revoked,
    /// The invitation was already accepted, or the code already redeemed.
    Replayed,
    /// The item is not in a state that allows the step.
    NotPending,
    /// An invitation with this id was already received.
    Duplicate,
    /// A pending invitation or code limit is reached.
    Limit,
    /// The code's one-time token does not match.
    WrongToken,
    /// The contact card belongs to another person, or its encryption key changed.
    CardMismatch,
    /// The contact card names no relay mailbox.
    NoMailbox,
    /// The request echoes the nonce of a card this person no longer publishes.
    StaleCard,
    /// The space log already grants the invitee access, which a second admission cannot change.
    AlreadyAdmitted,
    /// The secure random source failed.
    Random,
}

impl fmt::Display for CollaborationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Codec(error) => return write!(formatter, "collaboration: {error}"),
            Self::Charter(error) => return write!(formatter, "collaboration: {error}"),
            Self::DeviceCertificate(error) => return write!(formatter, "collaboration: {error}"),
            Self::Authorization(error) => return write!(formatter, "collaboration: {error}"),
            Self::Mailbox(error) => return write!(formatter, "collaboration: {error}"),
            Self::Version => "format version is unsupported",
            Self::Card => "contact card is invalid",
            Self::Text => "text form is invalid",
            Self::Signature => "signature does not verify",
            Self::NotShared => "space is not shared",
            Self::ScopeNotShareable => "scope kind cannot be shared",
            Self::Title => "space title is invalid",
            Self::Endpoint => "endpoint or server configuration is invalid",
            Self::Capabilities => "capabilities are invalid",
            Self::AccessEnd => "access end date is invalid",
            Self::Lifetime => "lifetime is invalid",
            Self::Expired => "item has expired",
            Self::NotYetValid => "item is not yet valid",
            Self::WrongInvitee => "item names another invitee",
            Self::WrongInviter => "item names another inviter",
            Self::WrongSender => "mailbox sender did not sign the body",
            Self::NamesOwner => "invitation names the inviter or the space owner",
            Self::NotPermitted => "inviter lacks the needed capability",
            Self::AboveOwnAccess => "grant exceeds the inviter's access",
            Self::WrongSpace => "acceptance names another space",
            Self::WrongEntry => "acceptance does not enroll the invitee's device",
            Self::TlsCertificate => "device TLS certificate is too large",
            Self::Unknown => "no such invitation or code",
            Self::Revoked => "invitation or code was revoked",
            Self::Replayed => "invitation or code was already used",
            Self::NotPending => "item is not pending",
            Self::Duplicate => "invitation was already received",
            Self::Limit => "pending limit reached",
            Self::WrongToken => "code token does not match",
            Self::CardMismatch => "contact card does not match the contact",
            Self::NoMailbox => "contact card names no mailbox",
            Self::StaleCard => "request names an outdated contact card",
            Self::AlreadyAdmitted => "invitee is already admitted to the space",
            Self::Random => "secure random source failed",
        };
        formatter.write_str(text)
    }
}

impl std::error::Error for CollaborationError {}

impl From<CodecError> for CollaborationError {
    fn from(error: CodecError) -> Self {
        Self::Codec(error)
    }
}

impl From<CharterError> for CollaborationError {
    fn from(error: CharterError) -> Self {
        Self::Charter(error)
    }
}

impl From<DeviceCertificateError> for CollaborationError {
    fn from(error: DeviceCertificateError) -> Self {
        Self::DeviceCertificate(error)
    }
}

impl From<AuthorizationError> for CollaborationError {
    fn from(error: AuthorizationError) -> Self {
        Self::Authorization(error)
    }
}

impl From<MailboxError> for CollaborationError {
    fn from(error: MailboxError) -> Self {
        Self::Mailbox(error)
    }
}
