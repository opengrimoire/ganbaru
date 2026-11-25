//! Contact messages that travel through a relay mailbox: admitting a received contact request
//! under the same rules as a LAN one, and the address messages to a contact are sealed to.
//!
//! The mailbox transport that polls the relay belongs to the collaboration join step; these are
//! the contacts store entry points it calls.

use super::ContactsError;
use super::identity::LocalIdentity;
use super::requests::{admit_received_request, pinned_card};
use super::store::{self, ContactState};
use chrono::{DateTime, Utc};
use ganbaru_collaboration::{CollaborationError, ContactAddress, read_contact_request};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::mailbox::MailboxMessage;
use sqlx::SqlitePool;

/// What became of a contact request opened from this person's mailbox.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum MailboxRequestOutcome {
    /// The request verified. It is stored as pending, or dropped exactly as the LAN path drops
    /// it (a blocked requester or a repeated delivery); the two look the same to the requester.
    Admitted,
    /// The message does not carry a valid request for this person, and nothing was stored.
    Refused(CollaborationError),
}

/// Admits the contact request an opened mailbox `message` carries for `identity`, checked at
/// `now`. The body must verify, come from the requester's own key, and echo this person's
/// current card nonce; admission then follows the LAN rules, and no trust is granted.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the mailbox poll of the join step calls it")
)]
pub(crate) async fn receive_mailbox_request(
    pool: &SqlitePool,
    identity: &LocalIdentity,
    message: &MailboxMessage,
    now: DateTime<Utc>,
) -> Result<MailboxRequestOutcome, String> {
    let request = match read_contact_request(
        message,
        &identity.public_key,
        identity.card_nonce.as_ref(),
        now.timestamp_millis(),
    ) {
        Ok(request) => request,
        Err(error) => return Ok(MailboxRequestOutcome::Refused(error)),
    };
    admit_received_request(pool, &request.requester, &request.request_id, now).await?;
    Ok(MailboxRequestOutcome::Admitted)
}

/// The relay mailbox and encryption key of an active contact, read from the verified card
/// stored with the contact.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "sending invitations to contacts calls it")
)]
pub(crate) async fn contact_address(
    pool: &SqlitePool,
    public_key: &PersonPublicKey,
) -> Result<ContactAddress, ContactsError> {
    let contact = store::contact_by_key(pool, &public_key.to_text())
        .await?
        .filter(|contact| ContactState::parse(&contact.state) == Some(ContactState::Active))
        .ok_or_else(|| ContactsError::Failed("this person is not a contact".to_string()))?;
    let card = pinned_card(pool, public_key).await?.ok_or_else(|| {
        ContactsError::Failed(format!(
            "no verified card is stored for {}",
            contact.display_name
        ))
    })?;
    ContactAddress::from_card(&card, public_key, None)
        .map_err(|error| ContactsError::Failed(format!("the contact cannot be reached: {error}")))
}
