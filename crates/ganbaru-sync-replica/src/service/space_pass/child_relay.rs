//! The anchor's answers to the child enrollment steps that arrived over the relay. Each step
//! passes the gate the LAN hub applies to the same request from the same device, so a request
//! over the mailbox is held to what a request over the parent's channel is held to.

use super::{SpaceState, Spaces, shared_session};
use crate::hub::child_enroll::{self, ChildEnrollment};
use crate::hub::serving_gate;
use crate::now_ms;
use crate::quarantine::Quarantine;
use crate::service::checkpoint_upload::upload_joiner_checkpoint;
use crate::service::child_relay::{ChildAdmission, ChildRelayRequest, fresh_child_request};
use crate::service::host::SyncHost;
use crate::service::relay_pass::relay_target;
use crate::service::{ProposalOrigin, RuntimeState, Session, acquire, blocking};
use ganbaru_collaboration::ChildEnrollRequest;
use ganbaru_sync::{Engine, SpaceContext};
use ganbaru_sync_contracts::{Entry, ProposalRejection, SpaceId, SpaceKind};
use ganbaru_sync_network::pairing::PairingManager;

/// What the anchor checks a relay step against in this pass.
pub(super) struct Serving<'a> {
    /// The shared spaces this device holds.
    pub(super) held: &'a [SpaceContext],
    /// This device's id.
    pub(super) own_device_id: &'a str,
    /// Whether this device may sequence in this pass.
    pub(super) may_sequence: bool,
}

impl Spaces {
    /// Answers every relay child enrollment step `runtime` holds. A step that fails to read is
    /// answered with the failure, and only a request of a person the child does not list is
    /// refused with an answer to the requester.
    pub(super) async fn serve_child_relay<H: SyncHost>(
        &self,
        personal: &Session<'_, H>,
        manager: &PairingManager,
        runtime: &RuntimeState,
        serving: &Serving<'_>,
    ) {
        for request in runtime.take_child_relay_requests() {
            // A step whose caller stopped waiting is dropped, so it spends no claim, sequences
            // nothing, and uploads no checkpoint for nobody.
            match request {
                ChildRelayRequest::Admit { reply, .. } if reply.is_closed() => {}
                ChildRelayRequest::Upload { reply, .. } if reply.is_closed() => {}
                ChildRelayRequest::Admit { request, reply } => {
                    let admitted = admit(personal, manager, runtime, serving, *request).await;
                    let _ = reply.send(admitted);
                }
                ChildRelayRequest::Upload {
                    parent,
                    child,
                    device_id,
                    reply,
                } => {
                    let state = self.states.get(&child);
                    let uploaded =
                        upload(personal, manager, serving, state, parent, child, &device_id).await;
                    let _ = reply.send(uploaded);
                }
            }
        }
    }
}

/// The held context of `space`.
fn held_ctx(serving: &Serving<'_>, space: SpaceId) -> Option<SpaceContext> {
    serving.held.iter().find(|ctx| ctx.space == space).cloned()
}

/// Whether this device serves `device_id` in the shared space `ctx` as its hub serves a
/// checkpoint or child enrollment: this device may sequence, anchors the space when
/// `anchoring` asks it to, the device is not quarantined, and the hub's serving gate admits
/// it without holding it in a contest. A parent is served without anchoring it, since a
/// member child space is anchored by the member who founded it rather than by the parent's
/// anchor, and the child gate checks the child's anchor.
async fn serves<H: SyncHost>(
    session: &Session<'_, H>,
    manager: &PairingManager,
    serving: &Serving<'_>,
    device_id: &str,
    anchoring: bool,
) -> Result<bool, String> {
    if !serving.may_sequence || (anchoring && !session.anchors_here(manager).await?) {
        return Ok(false);
    }
    let path = session.files.quarantine_path();
    if blocking(move || Quarantine::load(&path))
        .await?
        .contains(device_id)
    {
        return Ok(false);
    }
    let mut conn = acquire(&session.pool).await?;
    let gate = serving_gate(
        &mut conn,
        &session.ctx,
        true,
        serving.own_device_id,
        device_id,
    )
    .await;
    Ok(matches!(gate, Ok(None)))
}

/// Runs `request` through the hub's child enrollment gate for the device its certificate
/// names, which must pass the parent's serving gate first, then claims the request against
/// the spacing of served requests.
async fn admit<H: SyncHost>(
    personal: &Session<'_, H>,
    manager: &PairingManager,
    runtime: &RuntimeState,
    serving: &Serving<'_>,
    request: ChildEnrollRequest,
) -> Result<ChildAdmission, String> {
    let Entry::PersonDevice(device) = &request.proposal.proposal.entry else {
        return Ok(ChildAdmission::Refused);
    };
    let requester = device.certificate.certificate.device_id.clone();
    let person = device.certificate.certificate.person_key;
    let created_at_ms = request.proposal.proposal.created_at_ms;
    let child = request.proposal.proposal.space;
    let now = i64::try_from(now_ms()?).map_err(|_| "system clock is out of range".to_string())?;
    if !fresh_child_request(created_at_ms, now) {
        return Ok(ChildAdmission::Refused);
    }
    let Some(parent) = held_ctx(serving, request.parent) else {
        return Ok(ChildAdmission::Refused);
    };
    let session = shared_session(personal, parent.clone())?;
    if !serves(&session, manager, serving, &requester, false).await? {
        return Ok(ChildAdmission::Refused);
    }
    let engine = Engine::vault();
    let mut conn = acquire(&session.pool).await?;
    let read = |error: ganbaru_sync::SyncError| format!("read sync authorization: {error}");
    let Some(view) = engine
        .authorization(&mut conn, &parent)
        .await
        .map_err(read)?
    else {
        return Ok(ChildAdmission::Refused);
    };
    let admitted = child_enroll::admit(
        &engine,
        &mut conn,
        &parent,
        &view,
        serving.held,
        serving.own_device_id,
        &requester,
        request.proposal,
    )
    .await?;
    let proposal = match admitted {
        ChildEnrollment::Answered(Ok(_)) => None,
        ChildEnrollment::Answered(Err(ProposalRejection::NotListed)) => {
            return Ok(ChildAdmission::NotListed);
        }
        ChildEnrollment::Answered(Err(_)) => return Ok(ChildAdmission::Refused),
        ChildEnrollment::Sequence(proposal) => Some(proposal),
    };
    if !runtime.claim_child_request(child, &requester, &person, created_at_ms) {
        return Ok(ChildAdmission::Refused);
    }
    // The proposal is queued here, before the spaces' passes run, so the child's pass in this
    // pass sequences it.
    match proposal {
        Some(proposal) => Ok(ChildAdmission::Sequencing(
            runtime.request_proposal(ProposalOrigin::Enrollment, *proposal)?,
        )),
        None => Ok(ChildAdmission::Enrolled),
    }
}

/// Uploads the checkpoint of `child` for `device_id` when the parent still serves the device,
/// the child serves it as the hub serves a checkpoint, the child was founded under `parent`,
/// the parent has not let the device go, and both spaces name the same relay, since a grant
/// never names its relay and the device fetches through the parent's. `None` refuses.
async fn upload<H: SyncHost>(
    personal: &Session<'_, H>,
    manager: &PairingManager,
    serving: &Serving<'_>,
    state: Option<&SpaceState>,
    parent: SpaceId,
    child: SpaceId,
    device_id: &str,
) -> Result<Option<crate::relay::RelayCheckpoint>, String> {
    let (Some(parent), Some(child), Some(state)) =
        (held_ctx(serving, parent), held_ctx(serving, child), state)
    else {
        return Ok(None);
    };
    if state.status.removed || state.status.closed || state.status.joining {
        return Ok(None);
    }
    let parent_session = shared_session(personal, parent.clone())?;
    let child_session = shared_session(personal, child.clone())?;
    if !serves(&parent_session, manager, serving, device_id, false).await?
        || !serves(&child_session, manager, serving, device_id, true).await?
    {
        return Ok(None);
    }
    {
        let engine = Engine::vault();
        let mut conn = acquire(&child_session.pool).await?;
        let charter = engine
            .charter(&mut conn, &child)
            .await
            .map_err(|error| format!("read sync authorization: {error}"))?;
        let founded_under_parent = charter.is_some_and(|charter| {
            matches!(charter.charter.kind, SpaceKind::Shared { parent: founded, .. } if founded == parent.space)
        });
        if !founded_under_parent
            || child_enroll::parent_lets_go(&engine, &mut conn, &child, serving.held, device_id)
                .await?
        {
            return Ok(None);
        }
    }
    let target = relay_target(&parent_session).await?;
    if target.is_none() || target != relay_target(&child_session).await? {
        return Ok(None);
    }
    upload_joiner_checkpoint(
        &child_session,
        &state.writer,
        serving.own_device_id,
        device_id,
    )
    .await
    .map(Some)
}
