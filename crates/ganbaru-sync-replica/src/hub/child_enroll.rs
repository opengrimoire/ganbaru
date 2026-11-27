//! The anchor's gate on a child enrollment: a member of a parent space asks the anchor, over
//! the parent's channel, to enroll its own device in a child space the parent's log binds.
//!
//! The hub answers a [`ControlMessage::SyncChildEnroll`] only after the checks every request
//! of the parent passes: the requesting device is enrolled live in the parent's selected log,
//! not departing, held, or joining. The gate then requires, each with its own rejection:
//!
//! - The proposal names a child space and charter the parent's selected log binds
//!   ([`ProposalRejection::ChildNotBound`]).
//! - Its entry is a person device entry ([`ProposalRejection::NotPermitted`]) whose certificate
//!   and TLS proof verify ([`ProposalRejection::Malformed`]); the person signature already
//!   verified when the proposal decoded.
//! - The certified device key signed it ([`ProposalRejection::AuthorNotDevice`]).
//! - The certificate is for the requesting device, with the keys, fingerprint, and kind the
//!   parent holds for it, and the parent lists that device under the certified person
//!   ([`ProposalRejection::NotOwnDevice`]).
//! - The person is a member of the parent ([`ProposalRejection::NotParentMember`]).
//! - The person is a member of the child: a child with its own member list refuses anyone it
//!   does not list ([`ProposalRejection::NotListed`]), and an inheriting child waits for the
//!   anchor to mirror the parent ([`ProposalRejection::CatchingUp`]).
//!
//! A device the child already enrolls with the certified facts is answered with its enrolling
//! revision, so a replayed request changes nothing. What passes goes to the anchor's sequencer,
//! which checks the entry again as it checks any person device entry, including that the parent
//! holds the device live.
//!
//! [`ControlMessage::SyncChildEnroll`]: ganbaru_handoff::protocol::ControlMessage::SyncChildEnroll

use ganbaru_sync::{AuthorizationView, Engine, SpaceContext, local};
use ganbaru_sync_contracts::{
    DeviceCertificate, Entry, ProposalRejection, SignedProposal, SpaceKind, SpaceMembership,
};
use sqlx::SqliteConnection;

/// What the gate makes of a child enrollment.
#[derive(Debug)]
pub(crate) enum ChildEnrollment {
    /// The proposal passed the gate and goes to the sequencer.
    Sequence(Box<SignedProposal>),
    /// The answer the request gets without sequencing anything.
    Answered(Result<u64, ProposalRejection>),
}

/// Gates the child enrollment `proposal` that `requester` sent over the parent space
/// `parent`, whose selected log `parent_view` enrolls `requester` live. `contexts` are the
/// spaces the hub holds and `hub_device_id` is the hub's own device. Fails only on a read.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn admit(
    engine: &Engine,
    conn: &mut SqliteConnection,
    parent: &SpaceContext,
    parent_view: &AuthorizationView,
    contexts: &[SpaceContext],
    hub_device_id: &str,
    requester: &str,
    proposal: SignedProposal,
) -> Result<ChildEnrollment, String> {
    let answered = |rejection| Ok(ChildEnrollment::Answered(Err(rejection)));
    let child = proposal.proposal.space;
    let read = |error: ganbaru_sync::SyncError| format!("read sync authorization: {error}");
    let bound = local::bound_children(conn, parent.space)
        .await
        .map_err(read)?
        .into_iter()
        .find(|bound| bound.space == child && bound.charter_digest == proposal.proposal.charter);
    let Some(bound) = bound.filter(|_| child != parent.space) else {
        return answered(ProposalRejection::ChildNotBound);
    };
    let Entry::PersonDevice(device) = &proposal.proposal.entry else {
        return answered(ProposalRejection::NotPermitted);
    };
    if device.verify().is_err() {
        return answered(ProposalRejection::Malformed);
    }
    let certificate = &device.certificate.certificate;
    if proposal.proposal.device_author() != Some(certificate.device_key) {
        return answered(ProposalRejection::AuthorNotDevice);
    }
    if !holds_requester(parent_view, requester, certificate) {
        return answered(ProposalRejection::NotOwnDevice);
    }
    let parent_access = engine
        .person_access(conn, parent, &certificate.person_key)
        .await
        .map_err(read)?;
    let Some(parent_access) = parent_access.filter(|access| access.member) else {
        return answered(ProposalRejection::NotParentMember);
    };
    if !parent_access.devices.iter().any(|id| id == requester) {
        return answered(ProposalRejection::NotOwnDevice);
    }
    let Some(child_ctx) = contexts.iter().find(|ctx| ctx.space == child) else {
        return answered(ProposalRejection::NotAnchor);
    };
    let charter = engine.charter(conn, child_ctx).await.map_err(read)?;
    let founded_under_parent = charter.as_ref().is_some_and(|charter| {
        charter.hash() == bound.charter_digest
            && matches!(charter.charter.kind, SpaceKind::Shared { parent: founded, .. } if founded == parent.space)
    });
    if !founded_under_parent {
        return answered(ProposalRejection::ChildNotBound);
    }
    let Some(child_view) = engine.authorization(conn, child_ctx).await.map_err(read)? else {
        return answered(ProposalRejection::CatchingUp);
    };
    if child_view.anchor_device_id != hub_device_id {
        return answered(ProposalRejection::NotAnchor);
    }
    if let Some(enrolled) = child_view
        .devices
        .iter()
        .find(|enrolled| enrolled.device_id == certificate.device_id)
    {
        let outcome = if enrolled.removed_revision.is_some() {
            Err(ProposalRejection::DeviceRemoved)
        } else if enrolled.device_key == certificate.device_key
            && enrolled.tls_fingerprint == certificate.tls_fingerprint
        {
            Ok(enrolled.enrolled_revision)
        } else {
            Err(ProposalRejection::AlreadyEnrolled)
        };
        return Ok(ChildEnrollment::Answered(outcome));
    }
    let child_member = engine
        .person_access(conn, child_ctx, &certificate.person_key)
        .await
        .map_err(read)?
        .is_some_and(|access| access.member);
    if !child_member {
        return answered(match bound.membership {
            SpaceMembership::Explicit => ProposalRejection::NotListed,
            SpaceMembership::Inherit => ProposalRejection::CatchingUp,
        });
    }
    Ok(ChildEnrollment::Sequence(Box::new(proposal)))
}

/// Whether `view` holds `requester` live with exactly the facts `certificate` states for it.
fn holds_requester(
    view: &AuthorizationView,
    requester: &str,
    certificate: &DeviceCertificate,
) -> bool {
    certificate.device_id == requester
        && view.devices.iter().any(|device| {
            device.device_id == requester
                && device.removed_revision.is_none()
                && device.device_key == certificate.device_key
                && device.tls_fingerprint == certificate.tls_fingerprint
                && device.kind == certificate.device_kind
                && device
                    .encryption_key
                    .is_none_or(|key| key == certificate.encryption_key)
        })
}

/// Whether the parent of the shared space `ctx`, when the hub holds it among `contexts`,
/// removed `device_id` or is removing it, so a child checkpoint never reaches a device its
/// parent let go before the anchor carried the removal into the child.
pub(crate) async fn parent_lets_go(
    engine: &Engine,
    conn: &mut SqliteConnection,
    ctx: &SpaceContext,
    contexts: &[SpaceContext],
    device_id: &str,
) -> Result<bool, String> {
    let read = |error: ganbaru_sync::SyncError| format!("read sync authorization: {error}");
    let Some(charter) = engine.charter(conn, ctx).await.map_err(read)? else {
        return Ok(false);
    };
    let SpaceKind::Shared { parent, .. } = charter.charter.kind else {
        return Ok(false);
    };
    let Some(parent) = contexts.iter().find(|held| held.space == parent) else {
        return Ok(false);
    };
    let Some(view) = engine.authorization(conn, parent).await.map_err(read)? else {
        return Ok(false);
    };
    if super::removes_device(&view, device_id) {
        return Ok(true);
    }
    let departing = engine
        .pending_removal_devices(conn, parent)
        .await
        .map_err(|error| format!("read the pending sync removal: {error}"))?;
    Ok(departing.iter().any(|departing| departing == device_id))
}
