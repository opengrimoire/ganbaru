//! Where an invitation to a contact is delivered.

use crate::error::CollaborationError;
use ganbaru_contacts::{CardMailbox, PersonEncryptionKey, PersonPublicKey, SignedCard};

/// A contact's verified relay mailbox and the encryption key messages to it are sealed to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactAddress {
    /// The contact's person key.
    pub person: PersonPublicKey,
    /// The key mailbox messages are sealed to.
    pub encryption_key: PersonEncryptionKey,
    /// The contact's relay mailbox.
    pub mailbox: CardMailbox,
}

impl ContactAddress {
    /// The address `card` publishes for the contact `expected`.
    ///
    /// `card` must be a verified card of `expected`. When the device already holds an
    /// encryption key for the contact, `pinned` names it and the card must carry the same
    /// point, so a newer card cannot silently redirect sealed messages to another key.
    pub fn from_card(
        card: &SignedCard,
        expected: &PersonPublicKey,
        pinned: Option<&PersonEncryptionKey>,
    ) -> Result<Self, CollaborationError> {
        let card = &card.card;
        if card.public_key != *expected {
            return Err(CollaborationError::CardMismatch);
        }
        if pinned.is_some_and(|pinned| !pinned.same_point(&card.encryption_key)) {
            return Err(CollaborationError::CardMismatch);
        }
        let mailbox = card.mailbox.clone().ok_or(CollaborationError::NoMailbox)?;
        Ok(Self {
            person: card.public_key,
            encryption_key: card.encryption_key,
            mailbox,
        })
    }
}
