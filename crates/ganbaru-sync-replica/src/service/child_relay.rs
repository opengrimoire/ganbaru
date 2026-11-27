//! Child enrollment over the relay, for a parent member whose device cannot reach the parent's
//! anchor on the LAN.
//!
//! The enrolling device's pass queues a [`ChildEnrollRequest`] for the person who anchors the
//! parent, and the collaboration pass seals it into that person's mailbox. On the anchor, the
//! collaboration pass hands the opened request to [`RuntimeState::serve_child_enrollment`],
//! which runs it through the gate the LAN hub applies to a child enrollment, sequences what
//! passes, and uploads the child's checkpoint to the relay the parent and child both name. The
//! collaboration pass seals the [`ChildCheckpointGrant`] back to the requester, whose pass
//! imports the checkpoint through the parent's relay and spends the grant. A refusal sends
//! nothing, so the requester learns no more than a LAN request that gets no answer.

use super::{RuntimeState, keep_newest_grant};
use ganbaru_collaboration::{
    ChildCheckpointGrant, ChildEnrollRequest, read_child_checkpoint_grant,
};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::mailbox::{MailboxMessage, MailboxMessageKind};
use ganbaru_sync_contracts::{DevicePublicKey, SpaceId};
use std::collections::BTreeSet;

/// The most child enrollment requests that wait for the collaboration pass, one per child.
const MAX_OUTGOING_CHILD_REQUESTS: usize = 16;

/// A child enrollment request the collaboration pass seals for the person who anchors the
/// request's parent space.
#[derive(Clone, Debug)]
pub struct OutgoingChildEnroll {
    /// The person whose device anchors the parent space.
    pub anchor: PersonPublicKey,
    /// The request.
    pub request: ChildEnrollRequest,
}

impl RuntimeState {
    /// Queues `outgoing` for the collaboration pass, replacing the request already waiting for
    /// the same child. At most [`MAX_OUTGOING_CHILD_REQUESTS`] wait; a request for another
    /// child beyond that is dropped and asked again on a later pass.
    pub(super) fn queue_child_enroll(&self, outgoing: OutgoingChildEnroll) -> Result<(), String> {
        let mut queued = self
            .child_enroll_outbox
            .lock()
            .map_err(|_| "sync child enrollment lock is unavailable".to_string())?;
        let child = outgoing.request.proposal.proposal.space;
        if let Some(waiting) = queued
            .iter_mut()
            .find(|waiting| waiting.request.proposal.proposal.space == child)
        {
            *waiting = outgoing;
        } else if queued.len() < MAX_OUTGOING_CHILD_REQUESTS {
            queued.push(outgoing);
        }
        Ok(())
    }

    /// Takes the child enrollment requests waiting to be sealed for the anchoring person.
    pub fn take_child_enroll_requests(&self) -> Vec<OutgoingChildEnroll> {
        self.child_enroll_outbox
            .lock()
            .map(|mut queued| std::mem::take(&mut *queued))
            .unwrap_or_default()
    }

    /// Records the people whose child checkpoint grants the next pass reads: the anchoring
    /// person of each parent whose child this device asked for over the relay in the last pass.
    pub(super) fn set_child_grant_senders(&self, senders: BTreeSet<PersonPublicKey>) {
        if let Ok(mut kept) = self.child_grant_senders.lock() {
            *kept = senders;
        }
    }

    /// Hands the service an opened mailbox message of kind
    /// [`MailboxMessageKind::ChildCheckpointGrant`]. A message of another kind, or from a
    /// person this device did not ask for a child over the relay in the last pass, is dropped at
    /// once; the next pass checks the rest against the parent's anchor and its own device key.
    /// At most [`super::MAX_DELIVERED_GRANTS`] wait, the newest by creation time.
    pub fn deliver_child_checkpoint_grant(&self, message: MailboxMessage) -> Result<(), String> {
        if message.kind != MailboxMessageKind::ChildCheckpointGrant {
            return Ok(());
        }
        let asked = self
            .child_grant_senders
            .lock()
            .map_err(|_| "sync child grant lock is unavailable".to_string())?
            .contains(&message.sender);
        if !asked {
            return Ok(());
        }
        let mut delivered = self
            .child_grants
            .lock()
            .map_err(|_| "sync child grant lock is unavailable".to_string())?;
        keep_newest_grant(&mut delivered, message);
        drop(delivered);
        self.now.notify_one();
        Ok(())
    }

    /// Whether a delivered grant names `child`, so its enrollment runs before its wait ends.
    pub(super) fn holds_child_grant(&self, child: SpaceId) -> bool {
        self.child_grants.lock().is_ok_and(|delivered| {
            delivered.iter().any(|message| {
                ChildCheckpointGrant::decode(&message.body).is_ok_and(|grant| grant.child == child)
            })
        })
    }

    /// Takes the grant `sender` made out to `device_key` for `child` of `parent`, when one was
    /// delivered and still opens at `now_ms`. Every delivered grant naming `child` leaves, so a
    /// grant is read at most once.
    pub(super) fn take_child_grant(
        &self,
        sender: &PersonPublicKey,
        parent: SpaceId,
        child: SpaceId,
        device_key: &DevicePublicKey,
        now_ms: i64,
    ) -> Option<ChildCheckpointGrant> {
        let mut delivered = self.child_grants.lock().ok()?;
        let (named, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut *delivered)
            .into_iter()
            .partition(|message| {
                ChildCheckpointGrant::decode(&message.body).is_ok_and(|grant| grant.child == child)
            });
        *delivered = kept;
        named
            .iter()
            .filter(|message| &message.sender == sender)
            .filter_map(|message| {
                read_child_checkpoint_grant(message, device_key, now_ms)
                    .ok()
                    .filter(|grant| grant.parent == parent)
                    .map(|grant| (message.created_at_ms, grant))
            })
            .max_by_key(|(created_at_ms, _)| *created_at_ms)
            .map(|(_, grant)| grant)
    }
}

#[cfg(desktop)]
pub(super) use anchor::ChildAdmission;
#[cfg(desktop)]
pub(super) use anchor::ChildRelayRequest;

/// The anchor's side: the queue the space pass answers and the chain the collaboration pass
/// runs for one opened request.
#[cfg(desktop)]
mod anchor {
    use super::super::RuntimeState;
    use ganbaru_collaboration::{ChildCheckpointGrant, ChildEnrollRequest};
    use ganbaru_sync_contracts::{Entry, SpaceId};
    use std::collections::BTreeMap;
    use tokio::sync::oneshot;

    /// The most devices whose last served request the anchor remembers.
    const MAX_SERVED_CHILD_REQUESTS: usize = 256;
    /// How much newer a request must be than the last one the anchor served for the same child
    /// and device, which bounds the checkpoints one device can make the anchor upload. Tests
    /// settle in passes run back to back, so they space requests by nothing.
    const CHILD_REQUEST_SPACING_MS: i64 = if cfg!(test) { 0 } else { 60_000 };

    /// What the anchor's gate made of a child enrollment request that arrived over the relay.
    #[derive(Debug)]
    pub(in crate::service) enum ChildAdmission {
        /// The gate refused it, or the request repeats one served too recently. Nothing is
        /// answered.
        Refused,
        /// The child already enrolls the device.
        Enrolled,
        /// The proposal passed the gate and waits in the sequencer queue, which this pass of the
        /// child answers.
        Sequencing(oneshot::Receiver<super::super::ProposalOutcome>),
    }

    /// A step of a relay child enrollment waiting for the space pass.
    pub(in crate::service) enum ChildRelayRequest {
        /// Run `request` through the gate.
        Admit {
            request: Box<ChildEnrollRequest>,
            reply: oneshot::Sender<Result<ChildAdmission, String>>,
        },
        /// Upload the checkpoint of `child` for `device_id`, which the child enrolls, once the
        /// parent still holds the device and both spaces name one relay. `None` refuses.
        Upload {
            parent: SpaceId,
            child: SpaceId,
            device_id: String,
            reply: oneshot::Sender<Result<Option<crate::relay::RelayCheckpoint>, String>>,
        },
    }

    impl ChildRelayRequest {
        /// Answers the step as refused, for a pass that cannot serve it.
        pub(in crate::service) fn refuse(self) {
            match self {
                Self::Admit { reply, .. } => {
                    let _ = reply.send(Ok(ChildAdmission::Refused));
                }
                Self::Upload { reply, .. } => {
                    let _ = reply.send(Ok(None));
                }
            }
        }
    }

    impl RuntimeState {
        fn queue_child_relay(&self, request: ChildRelayRequest) -> Result<(), String> {
            self.child_relay
                .lock()
                .map_err(|_| "sync child enrollment lock is unavailable".to_string())?
                .push(request);
            self.now.notify_one();
            Ok(())
        }

        /// Takes the relay child enrollment steps waiting for the space pass.
        pub(in crate::service) fn take_child_relay_requests(&self) -> Vec<ChildRelayRequest> {
            self.child_relay
                .lock()
                .map(|mut queued| std::mem::take(&mut *queued))
                .unwrap_or_default()
        }

        /// Records that the request `created_at_ms` of `device_id` for `child` is served, unless
        /// the last one served for them is not at least [`CHILD_REQUEST_SPACING_MS`] older.
        /// Returns whether it may be served.
        pub(in crate::service) fn claim_child_request(
            &self,
            child: SpaceId,
            device_id: &str,
            created_at_ms: i64,
        ) -> bool {
            let Ok(mut served) = self.child_requests_served.lock() else {
                return false;
            };
            let key = (child, device_id.to_string());
            if let Some(last) = served.get(&key)
                && (created_at_ms <= *last
                    || created_at_ms < last.saturating_add(CHILD_REQUEST_SPACING_MS))
            {
                return false;
            }
            served.insert(key, created_at_ms);
            while served.len() > MAX_SERVED_CHILD_REQUESTS {
                let Some(oldest) = oldest_served(&served) else {
                    break;
                };
                served.remove(&oldest);
            }
            true
        }

        /// Serves one child enrollment `request` a person sent through the mailbox: the gate the
        /// LAN hub applies, then the sequencer for a proposal that passes, then an upload of the
        /// child's checkpoint to the relay the parent names. Returns the grant to seal back to
        /// the sender, or `None` when the request is refused, which answers nothing. Each step
        /// waits for a pass of the sync service, so the caller bounds the wait.
        pub async fn serve_child_enrollment(
            &self,
            request: ChildEnrollRequest,
        ) -> Result<Option<ChildCheckpointGrant>, String> {
            let parent = request.parent;
            let child = request.proposal.proposal.space;
            let Entry::PersonDevice(device) = &request.proposal.proposal.entry else {
                return Ok(None);
            };
            let certificate = device.certificate.certificate.clone();
            let (reply, admitted) = oneshot::channel();
            self.queue_child_relay(ChildRelayRequest::Admit {
                request: Box::new(request),
                reply,
            })?;
            let admitted = admitted
                .await
                .map_err(|_| "the child enrollment got no answer".to_string())??;
            match admitted {
                ChildAdmission::Refused => return Ok(None),
                ChildAdmission::Enrolled => {}
                ChildAdmission::Sequencing(sequenced) => {
                    let sequenced = sequenced
                        .await
                        .map_err(|_| "the child enrollment got no answer".to_string())??;
                    if sequenced.is_err() {
                        return Ok(None);
                    }
                }
            }
            let (reply, uploaded) = oneshot::channel();
            self.queue_child_relay(ChildRelayRequest::Upload {
                parent,
                child,
                device_id: certificate.device_id,
                reply,
            })?;
            let Some(checkpoint) = uploaded
                .await
                .map_err(|_| "the child checkpoint upload got no answer".to_string())??
            else {
                return Ok(None);
            };
            Ok(Some(ChildCheckpointGrant {
                parent,
                child,
                device_key: certificate.device_key,
                locator: *checkpoint.locator.as_bytes(),
                secret: *checkpoint.secret.as_bytes(),
                digest: checkpoint.digest,
                size: checkpoint.size,
            }))
        }
    }

    /// The remembered request served longest ago.
    fn oldest_served(served: &BTreeMap<(SpaceId, String), i64>) -> Option<(SpaceId, String)> {
        served
            .iter()
            .min_by_key(|(_, created_at_ms)| **created_at_ms)
            .map(|(key, _)| key.clone())
    }
}
