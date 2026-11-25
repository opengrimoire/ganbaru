//! The invitee's inbox: invitations received from others, filtered by the sender's standing.
//!
//! A blocked sender's invitation is dropped before it is decoded. A contact with an active
//! invitation trust scope has the invitation presented to the person; an unknown sender, a
//! removed contact, and a contact without that scope have it held for review instead. Senders
//! that are not contacts share a pool smaller than the inbox, so contacts always have room. Either
//! way the person decides: nothing is accepted on receipt.

use crate::error::CollaborationError;
use crate::invitation::{InvitationId, SignedInvitation};
use crate::limits::{MAX_RECEIVED, MAX_RECEIVED_FROM_UNKNOWN, MAX_RECEIVED_PER_SENDER};
use crate::message::read_invitation;
use crate::scopes::ShareableScopes;
use chrono::{DateTime, Utc};
use ganbaru_contacts::{PersonPublicKey, TrustKind};
use ganbaru_sync_contracts::mailbox::MailboxMessage;
use std::collections::BTreeMap;

/// The sender's standing with the receiving person, from the contacts store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SenderStanding {
    /// Not a contact, or a removed one.
    Unknown,
    /// A blocked contact.
    Blocked,
    /// A contact and the invitation trust scope granted to them.
    Contact {
        /// The trust kind of the invitation scope.
        invite_trust: TrustKind,
        /// When that trust lapses, as stored with the grant.
        trust_expires_at: Option<DateTime<Utc>>,
    },
}

/// How a received invitation was filed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Receipt {
    /// Shown to the person. `consumes_once` is set when the sender's trust was a one-time grant
    /// that this invitation used up, which the caller records in the contacts store.
    Presented {
        /// Whether a one-time trust grant was consumed.
        consumes_once: bool,
    },
    /// Kept for review without a prompt.
    Held,
    /// Discarded because the sender is blocked.
    Dropped,
}

/// What the person did with a received invitation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceivedState {
    /// Not yet answered.
    Pending,
    /// The person accepted it.
    Accepted,
    /// The person declined it.
    Declined,
}

/// One received invitation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceivedInvitation {
    /// The verified invitation.
    pub invitation: SignedInvitation,
    /// Whether it was presented or held on receipt.
    pub receipt: Receipt,
    /// Whether the sender was not a contact on receipt, which counts against
    /// [`MAX_RECEIVED_FROM_UNKNOWN`].
    pub from_unknown: bool,
    /// What the person did with it.
    pub state: ReceivedState,
}

/// Every invitation this device received and has not yet let lapse.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InvitationInbox {
    entries: BTreeMap<InvitationId, ReceivedInvitation>,
}

impl InvitationInbox {
    /// An empty inbox.
    pub fn new() -> Self {
        Self::default()
    }

    /// An inbox restored from persisted entries, refusing a repeated id.
    pub fn from_entries(
        entries: impl IntoIterator<Item = ReceivedInvitation>,
    ) -> Result<Self, CollaborationError> {
        let mut inbox = Self::new();
        for entry in entries {
            let id = entry.invitation.invitation.id;
            if inbox.entries.insert(id, entry).is_some() {
                return Err(CollaborationError::Duplicate);
            }
        }
        Ok(inbox)
    }

    /// Every entry, by id.
    pub fn entries(&self) -> impl Iterator<Item = &ReceivedInvitation> {
        self.entries.values()
    }

    /// The entry of `id`.
    pub fn get(&self, id: &InvitationId) -> Option<&ReceivedInvitation> {
        self.entries.get(id)
    }

    /// Files the invitation `message` carries for `own_key`, given the sender's `standing`.
    ///
    /// Refuses a message that does not carry a valid invitation from its sender to this person,
    /// one outside its lifetime, a scope kind `scopes` does not allow, an invitation already
    /// received, and a sender or inbox at its pending limit.
    pub fn receive(
        &mut self,
        message: &MailboxMessage,
        own_key: &PersonPublicKey,
        standing: SenderStanding,
        scopes: &ShareableScopes,
        now_ms: i64,
    ) -> Result<Receipt, CollaborationError> {
        if standing == SenderStanding::Blocked {
            return Ok(Receipt::Dropped);
        }
        let invitation = read_invitation(message, now_ms)?;
        invitation.check_received(own_key, scopes, now_ms)?;
        let id = invitation.invitation.id;
        if self.entries.contains_key(&id) {
            return Err(CollaborationError::Duplicate);
        }
        let from_unknown = standing == SenderStanding::Unknown;
        self.check_limits(&invitation.invitation.inviter(), from_unknown, now_ms)?;
        let receipt = file(standing, now_ms);
        self.entries.insert(
            id,
            ReceivedInvitation {
                invitation,
                receipt,
                from_unknown,
                state: ReceivedState::Pending,
            },
        );
        Ok(receipt)
    }

    /// Marks the pending invitation `id` accepted at `now_ms` and returns it for
    /// [`crate::accept_invitation`]. An expired invitation cannot be accepted.
    pub fn accept(
        &mut self,
        id: &InvitationId,
        now_ms: i64,
    ) -> Result<&SignedInvitation, CollaborationError> {
        let entry = self.pending_mut(id)?;
        if now_ms >= entry.invitation.invitation.expires_at_ms {
            return Err(CollaborationError::Expired);
        }
        entry.state = ReceivedState::Accepted;
        Ok(&entry.invitation)
    }

    /// Marks the pending invitation `id` declined.
    pub fn decline(&mut self, id: &InvitationId) -> Result<(), CollaborationError> {
        self.pending_mut(id)?.state = ReceivedState::Declined;
        Ok(())
    }

    /// Forgets every entry whose invitation has expired at `now_ms`. Expiry keeps the inbox
    /// bounded; a forgotten id received again is refused as expired.
    pub fn lapse(&mut self, now_ms: i64) {
        self.entries
            .retain(|_, entry| now_ms < entry.invitation.invitation.expires_at_ms);
    }

    fn pending_mut(
        &mut self,
        id: &InvitationId,
    ) -> Result<&mut ReceivedInvitation, CollaborationError> {
        let entry = self
            .entries
            .get_mut(id)
            .ok_or(CollaborationError::Unknown)?;
        if entry.state != ReceivedState::Pending {
            return Err(CollaborationError::NotPending);
        }
        Ok(entry)
    }

    fn check_limits(
        &self,
        sender: &PersonPublicKey,
        from_unknown: bool,
        now_ms: i64,
    ) -> Result<(), CollaborationError> {
        let open = || {
            self.entries.values().filter(|entry| {
                entry.state == ReceivedState::Pending
                    && now_ms < entry.invitation.invitation.expires_at_ms
            })
        };
        let from_sender = open()
            .filter(|entry| entry.invitation.invitation.inviter() == *sender)
            .count();
        if from_sender >= MAX_RECEIVED_PER_SENDER || open().count() >= MAX_RECEIVED {
            return Err(CollaborationError::Limit);
        }
        if from_unknown
            && open().filter(|entry| entry.from_unknown).count() >= MAX_RECEIVED_FROM_UNKNOWN
        {
            return Err(CollaborationError::Limit);
        }
        Ok(())
    }
}

/// Presents the invitation when the sender holds an active invitation trust scope, and holds it
/// otherwise.
fn file(standing: SenderStanding, now_ms: i64) -> Receipt {
    let SenderStanding::Contact {
        invite_trust,
        trust_expires_at,
    } = standing
    else {
        return Receipt::Held;
    };
    let active = DateTime::from_timestamp_millis(now_ms)
        .is_some_and(|now| invite_trust.is_active(trust_expires_at, now));
    if active {
        Receipt::Presented {
            consumes_once: invite_trust == TrustKind::Once,
        }
    } else {
        Receipt::Held
    }
}
