//! The person identity, the device-local copy of its signing key, the profile it shares, and the
//! stored contacts and contact requests. It names no transport: contact exchange, the key request
//! between devices, and collaboration build on it.
//!
//! The person's private key never enters the vault; it lives in native credential storage on
//! desktop and in an app-private file on Android. Everything else is vault SQLite state.

mod card_nonce;
pub(crate) mod identity;
pub(crate) mod keys;
pub(crate) mod profile;
mod shorthands;
pub(crate) mod sources;
pub(crate) mod store;

pub(crate) use card_nonce::rotate_card;
use ganbaru_contacts::TrustKind;
use serde::Serialize;
pub(crate) use shorthands::{
    connect_with_identity, ensure_identity, load_identity, local_person, read_profile,
};
use store::{ContactState, RequestDirection, RequestState};

/// Stable Contacts failure codes the frontend branches on.
#[derive(Debug, Serialize)]
#[serde(tag = "code", content = "message", rename_all = "snake_case")]
pub enum ContactsError {
    /// No identity exists yet and this device cannot create one.
    IdentityUnavailable(String),
    /// The identity exists but this device holds no copy of the private key.
    KeyUnavailable(String),
    /// The profile has no display name, so no card can be signed.
    ProfileIncomplete(String),
    /// The card text or QR payload did not decode or verify.
    InvalidCard(String),
    /// The recipient regenerated their card after this one was issued.
    CardRevoked(String),
    /// The recipient could not be reached through the hint in the card.
    RecipientUnreachable(String),
    /// The recipient's mailbox takes no more messages, or no more from this network, for now.
    #[cfg_attr(mobile, allow(dead_code))]
    MailboxFull(String),
    /// Only a mailbox reaches the recipient, and this person has none for the answer.
    #[cfg_attr(mobile, allow(dead_code))]
    OwnMailboxMissing(String),
    /// The row changed since the frontend last read it.
    RevisionConflict(String),
    Failed(String),
}

impl From<String> for ContactsError {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

impl ContactsError {
    /// The failure message without its code.
    pub(crate) fn into_message(self) -> String {
        match self {
            Self::IdentityUnavailable(message)
            | Self::KeyUnavailable(message)
            | Self::ProfileIncomplete(message)
            | Self::InvalidCard(message)
            | Self::CardRevoked(message)
            | Self::RecipientUnreachable(message)
            | Self::MailboxFull(message)
            | Self::OwnMailboxMissing(message)
            | Self::RevisionConflict(message)
            | Self::Failed(message) => message,
        }
    }
}

/// The local person as the frontend sees it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentityView {
    pub public_key: String,
    pub contact_id: String,
    pub card_revision: i64,
    pub private_key_available: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactView {
    pub id: String,
    pub public_key: String,
    pub display_name: String,
    /// The full name the contact's card shares, absent when they share none.
    pub full_name: Option<String>,
    pub color: u8,
    pub state: ContactState,
    pub invite_trust: TrustKind,
    pub invite_trust_expires_at: Option<String>,
    pub message_trust: TrustKind,
    pub message_trust_expires_at: Option<String>,
    pub accepted_at: Option<String>,
    pub blocked_at: Option<String>,
    pub revision: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactRequestView {
    pub id: String,
    pub direction: RequestDirection,
    pub public_key: String,
    pub contact_id: String,
    pub display_name: String,
    /// The full name the request's card shares, absent when the person shares none.
    pub full_name: Option<String>,
    pub color: u8,
    pub verification_code: String,
    pub invite_trust: TrustKind,
    pub message_trust: TrustKind,
    pub state: RequestState,
    pub expires_at: String,
    pub last_attempt_at: Option<String>,
    pub last_error_code: Option<String>,
    pub revision: i64,
    pub created_at: String,
    pub updated_at: String,
}
