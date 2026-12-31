//! The anchor's gate on a child enrollment: a member of a parent space asks the anchor, over
//! the parent's channel, to enroll its own device in a child space the parent's log binds.
//!
//! The hub answers a [`ControlMessage::SyncChildEnroll`] only after the checks every request
//! of the parent passes: the requesting device is enrolled live in the parent's selected log,
//! not departing, held, or joining. The gate then requires, each with its own rejection:
//!
//! - The proposal names a child space and charter the parent's selected log binds, or a space
//!   whose own selected log adopted it into the parent with a space parent entry and is not
//!   closed, with the charter this anchor installed for it
//!   ([`ProposalRejection::ChildNotBound`]).
//! - Its entry is a person device entry ([`ProposalRejection::NotPermitted`]) whose certificate
//!   and TLS proof verify ([`ProposalRejection::Malformed`]); the person signature already
//!   verified when the proposal decoded.
//! - The certified device key signed it ([`ProposalRejection::AuthorNotDevice`]).
//! - The certificate is for the requesting device, with the keys, fingerprint, and kind the
//!   parent holds for it, and the parent lists that device under the certified person
//!   ([`ProposalRejection::NotOwnDevice`]).
//! - The person is a member of the parent ([`ProposalRejection::NotParentMember`]).
//! - The person is a member of the child. A child with its own member list refuses anyone it
//!   does not list ([`ProposalRejection::NotListed`]), which the requester takes as the anchor
//!   leaving its person out. A person this anchor still means to admit waits instead, as does
//!   everyone until the anchor mirrors the parent into an inheriting child
//!   ([`ProposalRejection::CatchingUp`]).
//!
//! A device the child already enrolls with the certified facts is answered with its enrolling
//! revision, so a replayed request changes nothing. What passes goes to the anchor's sequencer,
//! which checks the entry again as it checks any person device entry, including that the parent
//! holds the device live.
//!
//! A member learns which spaces were adopted into the parent from
//! [`ControlMessage::SyncAdoptedChildren`], answered over the parent's channel after the same
//! checks with the adopted spaces this hub anchors, see [`adopted_list`].
//!
//! [`ControlMessage::SyncChildEnroll`]: ganbaru_sync_network::protocol::ControlMessage::SyncChildEnroll
//! [`ControlMessage::SyncAdoptedChildren`]: ganbaru_sync_network::protocol::ControlMessage::SyncAdoptedChildren

use ganbaru_collaboration::admission_waits;
use ganbaru_sync::{AuthorizationView, Engine, SpaceContext, local};
use ganbaru_sync_contracts::ids;
use ganbaru_sync_contracts::{
    DeviceCertificate, Digest32, Entry, ProposalRejection, SignedProposal, SpaceKind,
    SpaceMembership,
};
use ganbaru_sync_network::protocol::{MAX_SYNC_ADOPTED_CHILDREN, SyncAdoptedChild};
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
    let Some(target) = linked_child(conn, parent, &proposal)
        .await
        .map_err(read)?
        .filter(|_| child != parent.space)
    else {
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
        charter.hash() == target.charter_digest
            && (target.adopted
                || matches!(charter.charter.kind, SpaceKind::Shared { parent: founded, .. } if founded == parent.space))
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
        let same = enrolled.device_key == certificate.device_key
            && enrolled.tls_fingerprint == certificate.tls_fingerprint;
        let outcome = match enrolled.removed_revision {
            // A device that left with its person enrolls again once the child lists the person,
            // which the member check below answers.
            Some(_) if same && enrolled.may_return => None,
            Some(_) => Some(Err(ProposalRejection::DeviceRemoved)),
            None if same => Some(Ok(enrolled.enrolled_revision)),
            None => Some(Err(ProposalRejection::AlreadyEnrolled)),
        };
        if let Some(outcome) = outcome {
            return Ok(ChildEnrollment::Answered(outcome));
        }
    }
    let child_member = engine
        .person_access(conn, child_ctx, &certificate.person_key)
        .await
        .map_err(read)?
        .is_some_and(|access| access.member);
    if !child_member {
        let listed_soon = match target.membership {
            SpaceMembership::Explicit => admission_waits(conn, &child, &certificate.person_key)
                .await
                .map_err(|error| format!("read the people waiting for a private space: {error}"))?,
            SpaceMembership::Inherit => true,
        };
        return answered(if listed_soon {
            ProposalRejection::CatchingUp
        } else {
            ProposalRejection::NotListed
        });
    }
    Ok(ChildEnrollment::Sequence(Box::new(proposal)))
}

/// A child space linked to a parent, by the parent's bind or by the child's own space parent
/// entry.
struct LinkedChild {
    /// Who belongs to the child through the parent.
    membership: SpaceMembership,
    /// The child's charter digest the link names.
    charter_digest: Digest32,
    /// Whether the link is the child's own space parent entry rather than a bind.
    adopted: bool,
}

/// The child `proposal` names, with the charter it names, when the selected log of `parent`
/// binds it or its own selected log adopted it into `parent` and is not closed.
async fn linked_child(
    conn: &mut SqliteConnection,
    parent: &SpaceContext,
    proposal: &SignedProposal,
) -> ganbaru_sync::SyncResult<Option<LinkedChild>> {
    let child = proposal.proposal.space;
    let charter = proposal.proposal.charter;
    let bound = local::bound_children(conn, parent.space)
        .await?
        .into_iter()
        .find(|bound| bound.space == child && bound.charter_digest == charter);
    if let Some(bound) = bound {
        return Ok(Some(LinkedChild {
            membership: bound.membership,
            charter_digest: bound.charter_digest,
            adopted: false,
        }));
    }
    let adopted = local::adopted_children(conn, parent.space)
        .await?
        .into_iter()
        .find(|adopted| adopted.space == child && adopted.charter_digest == charter);
    Ok(adopted.map(|adopted| LinkedChild {
        membership: adopted.membership,
        charter_digest: adopted.charter_digest,
        adopted: true,
    }))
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

/// Whether a parent of the shared space `ctx`, when the hub holds it among `contexts`, removed
/// `device_id` or is removing it, so a child checkpoint never reaches a device its parent let go
/// before the anchor carried the removal into the child. A space adopted into a project answers
/// to the parent its charter names and to the project, see [`Engine::parents_of_device`].
pub(crate) async fn parent_lets_go(
    engine: &Engine,
    conn: &mut SqliteConnection,
    ctx: &SpaceContext,
    contexts: &[SpaceContext],
    device_id: &str,
) -> Result<bool, String> {
    let read = |error: ganbaru_sync::SyncError| format!("read sync authorization: {error}");
    let parents = engine
        .parents_of_device(conn, ctx, device_id)
        .await
        .map_err(read)?;
    for parent in parents {
        let Some(parent) = contexts.iter().find(|held| held.space == parent) else {
            continue;
        };
        let Some(view) = engine.authorization(conn, parent).await.map_err(read)? else {
            continue;
        };
        if super::removes_device(&view, device_id) {
            return Ok(true);
        }
        let departing = engine
            .pending_removal_devices(conn, parent)
            .await
            .map_err(|error| format!("read the pending sync removal: {error}"))?;
        if departing.iter().any(|departing| departing == device_id) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The spaces adopted into the shared space `parent` that this hub anchors among `contexts`,
/// ascending by space id and at most [`MAX_SYNC_ADOPTED_CHILDREN`], each with the charter digest
/// a member's device needs to enroll in it through `parent`. Fails only on a read.
pub(crate) async fn adopted_list(
    conn: &mut SqliteConnection,
    parent: &SpaceContext,
    contexts: &[SpaceContext],
    hub_device_id: &str,
) -> Result<Vec<SyncAdoptedChild>, String> {
    let adopted = local::adopted_children(conn, parent.space)
        .await
        .map_err(|error| format!("read the adopted sync spaces: {error}"))?;
    Ok(adopted
        .into_iter()
        .filter(|adopted| {
            adopted.anchor_device_id == hub_device_id
                && contexts.iter().any(|ctx| ctx.space == adopted.space)
        })
        .take(MAX_SYNC_ADOPTED_CHILDREN)
        .map(|adopted| SyncAdoptedChild {
            space_id: adopted.space.to_hex(),
            charter_digest: ids::hex(&adopted.charter_digest),
        })
        .collect())
}
