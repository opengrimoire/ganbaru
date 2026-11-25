//! The inviter's ledger: every invitation this device issued and what became of it.
//!
//! Each record moves from pending to accepted or revoked exactly once, and a pending record
//! whose expiry has passed can no longer be accepted. Issuing refuses a grant the space log
//! would refuse for the inviter's standing, so a person is not told about access they can never
//! receive; the log still decides on its own when the anchor sequences the `PersonAdmit`.

use crate::acceptance::SignedAcceptance;
use crate::error::CollaborationError;
use crate::invitation::{
    AnchorAddress, Invitation, InvitationId, SignedInvitation, sign_invitation, validate_grant,
};
use crate::limits::{
    MAX_INVITATION_LIFETIME_MS, MAX_PENDING_PER_INVITEE, MAX_PENDING_PER_SPACE, REGRANT_WINDOW_MS,
};
use crate::scopes::ShareableScopes;
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::{
    AdminPublicKey, Capabilities, DeviceKeyPair, Digest32, Entry, PersonAdmit, PersonRemove,
    Proposal, Server, SignedCharter, SignedDeviceCertificate, SignedProposal, sign_device_proposal,
};
use std::collections::BTreeMap;

/// What the inviter chooses when issuing an invitation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvitationDraft {
    /// The founder-signed charter of the space to offer.
    pub charter: SignedCharter,
    /// Title of the space as the inviter shows it.
    pub title: String,
    /// The space's current anchor.
    pub anchor: AnchorAddress,
    /// The space's server configuration.
    pub relay: Option<Server>,
    /// What the invitee may do once admitted.
    pub capabilities: Capabilities,
    /// When the invitee's access ends, in Unix milliseconds.
    pub access_end_ms: Option<i64>,
    /// The invited person, from a contact the inviter holds.
    pub invitee: PersonPublicKey,
    /// How long the invitation stays open, at most [`MAX_INVITATION_LIFETIME_MS`].
    pub lifetime_ms: i64,
}

/// The inviter's standing in the space log when the invitation is issued.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InviterStanding {
    /// The inviter's own capabilities.
    pub capabilities: Capabilities,
    /// When the inviter's own access ends.
    pub access_end_ms: Option<i64>,
}

/// Whether the space log already names the invitee.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InviteeStanding {
    /// The log has never named the person.
    New,
    /// The log names the person without a current grant, after a removal; admitting them again
    /// undoes a membership decision and needs `manage_members`.
    Removed,
    /// The person holds a current grant, for example from an earlier invitation that lapsed
    /// with its admission still in the log. The log refuses a second `PersonAdmit`, so an
    /// invitation would enroll the invitee under the earlier grant.
    Admitted,
}

/// The inviting device: its key and the certificate the inviter's person key signed for it.
pub struct InviterDevice<'a> {
    /// The device key, which signs the invitation and its proposals.
    pub device: &'a DeviceKeyPair,
    /// The device's certificate.
    pub certificate: SignedDeviceCertificate,
}

/// A newly issued invitation and the proposal that admits its invitee.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issued {
    /// The invitation to deliver to the invitee.
    pub invitation: SignedInvitation,
    /// The device-signed `PersonAdmit` proposal to send to the anchor.
    pub admit: SignedProposal,
}

/// The proposal that withdraws a pending invitation's admission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revocation {
    /// The device-signed `PersonRemove` proposal to send to the anchor.
    pub remove: SignedProposal,
}

/// How the ledger honored an acceptance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Honored {
    /// The first acceptance of the invitation; its enrollment goes to the anchor.
    First(SignedProposal),
    /// The same acceptance arrived again, as when the invitee resends it after a lost grant.
    /// The enrollment is the one already honored, which the caller forwards again when the log
    /// lacks the device and answers with a checkpoint grant only within the regrant limits.
    Again(SignedProposal),
}

impl Honored {
    /// The enrollment proposal to forward to the anchor.
    pub fn enrollment(&self) -> &SignedProposal {
        match self {
            Self::First(enrollment) | Self::Again(enrollment) => enrollment,
        }
    }
}

/// What became of one issued invitation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssuedState {
    /// Waiting for the invitee; lapsed once its expiry passes.
    Pending,
    /// The invitee accepted at the given instant.
    Accepted {
        /// Acceptance time in Unix milliseconds by the inviter's clock.
        accepted_at_ms: i64,
        /// Hash of the honored enrollment proposal, which only the same acceptance matches.
        enrollment: Digest32,
    },
    /// The inviter revoked it at the given instant.
    Revoked {
        /// Revocation time in Unix milliseconds.
        revoked_at_ms: i64,
    },
}

/// One issued invitation and its state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuedInvitation {
    /// The invitation as issued.
    pub invitation: SignedInvitation,
    /// What became of it.
    pub state: IssuedState,
}

impl IssuedInvitation {
    /// Whether the invitation still waits for its invitee at `now_ms`.
    pub fn is_open(&self, now_ms: i64) -> bool {
        self.state == IssuedState::Pending && now_ms < self.invitation.invitation.expires_at_ms
    }
}

/// Every invitation this device issued.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InvitationLedger {
    records: BTreeMap<InvitationId, IssuedInvitation>,
}

impl InvitationLedger {
    /// An empty ledger.
    pub fn new() -> Self {
        Self::default()
    }

    /// A ledger restored from persisted records. A later record with the same id as an earlier
    /// one is refused, so a corrupted store never reopens a handled invitation.
    pub fn from_records(
        records: impl IntoIterator<Item = IssuedInvitation>,
    ) -> Result<Self, CollaborationError> {
        let mut ledger = Self::new();
        for record in records {
            let id = record.invitation.invitation.id;
            if ledger.records.insert(id, record).is_some() {
                return Err(CollaborationError::Duplicate);
            }
        }
        Ok(ledger)
    }

    /// Every record, by id.
    pub fn records(&self) -> impl Iterator<Item = &IssuedInvitation> {
        self.records.values()
    }

    /// The record of `id`.
    pub fn get(&self, id: &InvitationId) -> Option<&IssuedInvitation> {
        self.records.get(id)
    }

    /// Issues an invitation from `draft` at `now_ms`, with the `PersonAdmit` proposal that
    /// admits its invitee.
    ///
    /// Refuses a scope kind `scopes` does not allow, a grant the inviter's `standing` cannot
    /// make under the space log's rules, an invitation to the inviter or the space's owner, and
    /// an invitee or space already at its pending limit or with an open invitation to the same
    /// person.
    pub fn issue(
        &mut self,
        draft: InvitationDraft,
        standing: InviterStanding,
        invitee: InviteeStanding,
        inviter: InviterDevice<'_>,
        scopes: &ShareableScopes,
        now_ms: i64,
    ) -> Result<Issued, CollaborationError> {
        if draft.lifetime_ms <= 0 || draft.lifetime_ms > MAX_INVITATION_LIFETIME_MS {
            return Err(CollaborationError::Lifetime);
        }
        validate_grant(draft.capabilities, draft.access_end_ms, now_ms)?;
        check_grant(standing, invitee, draft.capabilities, draft.access_end_ms)?;
        let invitation = Invitation {
            id: InvitationId::generate()?,
            charter: draft.charter,
            title: draft.title,
            anchor: draft.anchor,
            relay: draft.relay,
            capabilities: draft.capabilities,
            access_end_ms: draft.access_end_ms,
            invitee: draft.invitee,
            created_at_ms: now_ms,
            expires_at_ms: now_ms.saturating_add(draft.lifetime_ms),
            inviter_device: inviter.certificate,
        };
        match invitation.scope_kind() {
            Some(kind) if scopes.allows(kind) => {}
            Some(_) => return Err(CollaborationError::ScopeNotShareable),
            None => return Err(CollaborationError::NotShared),
        }
        self.check_pending_limits(&invitation, now_ms)?;
        let invitation = sign_invitation(invitation, inviter.device)?;
        let admit = sign_person_entry(
            &invitation.invitation,
            inviter.device,
            now_ms,
            Entry::PersonAdmit(PersonAdmit {
                person_key: invitation.invitation.invitee,
                capabilities: invitation.invitation.capabilities,
                expires_at_ms: invitation.invitation.access_end_ms,
            }),
        )?;
        self.records.insert(
            invitation.invitation.id,
            IssuedInvitation {
                invitation: invitation.clone(),
                state: IssuedState::Pending,
            },
        );
        Ok(Issued { invitation, admit })
    }

    /// Honors `acceptance` at `now_ms` and returns the enrollment proposal to forward to the
    /// anchor.
    ///
    /// The acceptance must answer an open invitation of this ledger, be signed by the invitee
    /// that invitation names, and enroll a device of that invitee in the invitation's space.
    /// Each invitation is accepted at most once. The same acceptance arriving again within
    /// [`REGRANT_WINDOW_MS`] of the first is [`Honored::Again`]; any other acceptance of an
    /// accepted invitation, such as one from a second device of the invitee, is a replay.
    pub fn accept(
        &mut self,
        acceptance: &SignedAcceptance,
        now_ms: i64,
    ) -> Result<Honored, CollaborationError> {
        let answer = &acceptance.acceptance;
        let record = self
            .records
            .get_mut(&answer.invitation_id)
            .ok_or(CollaborationError::Unknown)?;
        match record.state {
            IssuedState::Pending => {}
            IssuedState::Accepted {
                accepted_at_ms,
                enrollment,
            } => {
                let same = answer.enrollment.hash() == enrollment
                    && now_ms < accepted_at_ms.saturating_add(REGRANT_WINDOW_MS);
                return if same {
                    Ok(Honored::Again(answer.enrollment.clone()))
                } else {
                    Err(CollaborationError::Replayed)
                };
            }
            IssuedState::Revoked { .. } => return Err(CollaborationError::Revoked),
        }
        let offered = &record.invitation.invitation;
        if now_ms >= offered.expires_at_ms {
            return Err(CollaborationError::Expired);
        }
        acceptance.check_created(now_ms)?;
        if answer.invitee() != Some(offered.invitee) {
            return Err(CollaborationError::WrongInvitee);
        }
        if answer.inviter != offered.inviter() {
            return Err(CollaborationError::WrongInviter);
        }
        if answer.space != offered.space() || answer.charter != offered.charter_digest() {
            return Err(CollaborationError::WrongSpace);
        }
        answer.validate()?;
        record.state = IssuedState::Accepted {
            accepted_at_ms: now_ms,
            enrollment: answer.enrollment.hash(),
        };
        Ok(Honored::First(answer.enrollment.clone()))
    }

    /// Revokes the pending invitation `id` at `now_ms` and returns the `PersonRemove` proposal
    /// that withdraws its admission before any device of the invitee enrolls. An accepted or
    /// already revoked invitation cannot be revoked; removing an enrolled person is a member
    /// change, not a revocation.
    pub fn revoke(
        &mut self,
        id: &InvitationId,
        device: &DeviceKeyPair,
        now_ms: i64,
    ) -> Result<Revocation, CollaborationError> {
        let record = self
            .records
            .get_mut(id)
            .ok_or(CollaborationError::Unknown)?;
        match record.state {
            IssuedState::Pending => {}
            IssuedState::Accepted { .. } => return Err(CollaborationError::Replayed),
            IssuedState::Revoked { .. } => return Err(CollaborationError::Revoked),
        }
        let remove = sign_person_entry(
            &record.invitation.invitation,
            device,
            now_ms,
            Entry::PersonRemove(PersonRemove {
                person_key: record.invitation.invitation.invitee,
            }),
        )?;
        record.state = IssuedState::Revoked {
            revoked_at_ms: now_ms,
        };
        Ok(Revocation { remove })
    }

    /// The pending invitations whose expiry has passed at `now_ms`. Their admissions stay in the
    /// space log until revoked.
    pub fn lapsed(&self, now_ms: i64) -> impl Iterator<Item = &IssuedInvitation> {
        self.records.values().filter(move |record| {
            record.state == IssuedState::Pending
                && now_ms >= record.invitation.invitation.expires_at_ms
        })
    }

    fn check_pending_limits(
        &self,
        invitation: &Invitation,
        now_ms: i64,
    ) -> Result<(), CollaborationError> {
        let open = || {
            self.records
                .values()
                .filter(|record| record.is_open(now_ms))
        };
        let same_pair = open().any(|record| {
            let other = &record.invitation.invitation;
            other.space() == invitation.space() && other.invitee == invitation.invitee
        });
        if same_pair {
            return Err(CollaborationError::Duplicate);
        }
        let in_space = open()
            .filter(|record| record.invitation.invitation.space() == invitation.space())
            .count();
        let to_invitee = open()
            .filter(|record| record.invitation.invitation.invitee == invitation.invitee)
            .count();
        if in_space >= MAX_PENDING_PER_SPACE || to_invitee >= MAX_PENDING_PER_INVITEE {
            return Err(CollaborationError::Limit);
        }
        Ok(())
    }
}

/// Mirrors the space log's grant rule for a `PersonAdmit`: the inviter holds `invite`, or
/// `manage_members` for a person the log removed; a person already admitted is refused, since
/// the log refuses a second admission; a grant of `manage_members` or `manage_space` needs
/// `manage_members`; the grant stays within the inviter's own bits and ends no later than the
/// inviter's access.
fn check_grant(
    standing: InviterStanding,
    invitee: InviteeStanding,
    capabilities: Capabilities,
    access_end_ms: Option<i64>,
) -> Result<(), CollaborationError> {
    let held = standing.capabilities;
    let required = match invitee {
        InviteeStanding::New => Capabilities::INVITE,
        InviteeStanding::Removed => Capabilities::MANAGE_MEMBERS,
        InviteeStanding::Admitted => return Err(CollaborationError::AlreadyAdmitted),
    };
    if !held.grants(required) {
        return Err(CollaborationError::NotPermitted);
    }
    let management = Capabilities::MANAGE_MEMBERS.union(Capabilities::MANAGE_SPACE);
    if capabilities.bits() & management.bits() != 0 && !held.grants(Capabilities::MANAGE_MEMBERS) {
        return Err(CollaborationError::NotPermitted);
    }
    if !capabilities.within(held) {
        return Err(CollaborationError::AboveOwnAccess);
    }
    if let Some(end) = standing.access_end_ms
        && access_end_ms.is_none_or(|grant_end| grant_end > end)
    {
        return Err(CollaborationError::AboveOwnAccess);
    }
    Ok(())
}

fn sign_person_entry(
    invitation: &Invitation,
    device: &DeviceKeyPair,
    now_ms: i64,
    entry: Entry,
) -> Result<SignedProposal, CollaborationError> {
    let proposal = Proposal {
        space: invitation.space(),
        charter: invitation.charter_digest(),
        author: AdminPublicKey::from_bytes(*device.public_key().as_bytes()),
        created_at_ms: now_ms,
        entry,
    };
    Ok(sign_device_proposal(&proposal, device)?)
}
