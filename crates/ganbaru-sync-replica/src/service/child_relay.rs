//! Child enrollment over the relay, for a parent member whose device cannot reach the parent's
//! anchor on the LAN.
//!
//! The enrolling device's pass queues a [`ChildEnrollRequest`] for the person who anchors the
//! parent, and the collaboration pass seals it into that person's mailbox. On the anchor, the
//! collaboration pass hands the opened request to [`RuntimeState::serve_child_enrollment`],
//! which runs it through the gate the LAN hub applies to a child enrollment, sequences what
//! passes, and uploads the child's checkpoint to the relay the parent and child both name. The
//! collaboration pass seals the [`ChildCheckpointGrant`] back to the requester, whose pass
//! imports the checkpoint through the parent's relay and spends the grant. A member of the
//! parent whom the child does not list gets a [`ChildEnrollRefusal`], the answer the LAN gives
//! too, so the requester drops what it kept of a channel made private without its person. Every
//! other refusal sends nothing.

use super::{RuntimeState, keep_newest_grant};
use ganbaru_collaboration::{
    ChildCheckpointGrant, ChildEnrollRefusal, ChildEnrollRequest, read_child_checkpoint_grant,
    read_child_enroll_refusal,
};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::mailbox::{MailboxMessage, MailboxMessageKind};
use ganbaru_sync_contracts::{DevicePublicKey, SpaceId};
use std::collections::BTreeSet;
use std::sync::Mutex;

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

/// What the anchor answers a child enrollment request from the relay with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChildEnrollAnswer {
    /// The child enrolls the device, which fetches its checkpoint with this grant.
    Grant(ChildCheckpointGrant),
    /// The child does not list the device's person.
    NotListed(ChildEnrollRefusal),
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

    /// Records the people whose answers to a child enrollment request the next pass reads: the
    /// anchoring person of each child this device asked for over the relay in the last pass.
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
        self.keep_child_answer(&self.child_grants, message)
    }

    /// Hands the service an opened mailbox message of kind
    /// [`MailboxMessageKind::ChildEnrollRefusal`], under the same rules as
    /// [`Self::deliver_child_checkpoint_grant`].
    pub fn deliver_child_enroll_refusal(&self, message: MailboxMessage) -> Result<(), String> {
        if message.kind != MailboxMessageKind::ChildEnrollRefusal {
            return Ok(());
        }
        self.keep_child_answer(&self.child_refusals, message)
    }

    /// Keeps `message` in `answers` for the next pass when its sender is a person this device
    /// asked for a child over the relay in the last pass, and wakes the service.
    fn keep_child_answer(
        &self,
        answers: &Mutex<Vec<MailboxMessage>>,
        message: MailboxMessage,
    ) -> Result<(), String> {
        let asked = self
            .child_grant_senders
            .lock()
            .map_err(|_| "sync child grant lock is unavailable".to_string())?
            .contains(&message.sender);
        if !asked {
            return Ok(());
        }
        let mut delivered = answers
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

    /// Whether `sender` told `device_key` that `child` of `parent` does not list its person, in a
    /// refusal that still opens at `now_ms`. Every delivered refusal naming `child` leaves, so a
    /// refusal is read at most once.
    pub(super) fn take_child_refusal(
        &self,
        sender: &PersonPublicKey,
        parent: SpaceId,
        child: SpaceId,
        device_key: &DevicePublicKey,
        now_ms: i64,
    ) -> bool {
        let Ok(mut delivered) = self.child_refusals.lock() else {
            return false;
        };
        let (named, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut *delivered)
            .into_iter()
            .partition(|message| {
                ChildEnrollRefusal::decode(&message.body)
                    .is_ok_and(|refusal| refusal.child == child)
            });
        *delivered = kept;
        named.iter().any(|message| {
            &message.sender == sender
                && read_child_enroll_refusal(message, device_key, now_ms)
                    .is_ok_and(|refusal| refusal.parent == parent)
        })
    }
}

#[cfg(desktop)]
pub(super) use anchor::ChildAdmission;
#[cfg(desktop)]
pub(super) use anchor::ChildRelayRequest;
#[cfg(desktop)]
pub use anchor::anchors_parent_member;
#[cfg(desktop)]
pub(super) use anchor::{ServedChildRequests, fresh_child_request};

/// The anchor's side: the queue the space pass answers and the chain the collaboration pass
/// runs for one opened request.
#[cfg(desktop)]
mod anchor {
    use super::super::RuntimeState;
    use super::ChildEnrollAnswer;
    use ganbaru_collaboration::{ChildCheckpointGrant, ChildEnrollRefusal, ChildEnrollRequest};
    use ganbaru_contacts::PersonPublicKey;
    use ganbaru_sync_contracts::mailbox::{
        MAILBOX_CLOCK_TOLERANCE_MS, MAX_MAILBOX_MESSAGE_LIFETIME_MS,
    };
    use ganbaru_sync_contracts::{Entry, SpaceId};
    use std::collections::BTreeMap;
    use std::time::{Duration, Instant};
    use tokio::sync::oneshot;

    /// The most devices whose last served request the anchor remembers.
    const MAX_SERVED_CHILD_REQUESTS: usize = 256;
    /// How long after serving a request for a child and device the anchor serves the next one,
    /// measured on the anchor's own clock, which bounds the checkpoints one device can make the
    /// anchor upload. Tests settle in passes run back to back, so they space requests by
    /// nothing unless a test sets a spacing.
    const CHILD_REQUEST_SPACING: Duration = if cfg!(test) {
        Duration::ZERO
    } else {
        Duration::from_secs(60)
    };
    /// The most requests of one person, across their devices and children, the anchor serves
    /// within one spacing.
    const MAX_CHILD_REQUESTS_PER_PERSON: usize = 4;

    /// The last relay child enrollment request served for one child and device.
    #[derive(Debug, Clone)]
    struct ServedRequest {
        /// The person who certified the device.
        person: PersonPublicKey,
        /// The proposal's creation time, which a later request must exceed so a replay is
        /// refused.
        created_at_ms: i64,
        /// When the anchor served it, on its own clock.
        served_at: Instant,
    }

    /// The relay child enrollment requests the anchor served, by child and device.
    #[derive(Debug)]
    pub(in crate::service) struct ServedChildRequests {
        served: BTreeMap<(SpaceId, String), ServedRequest>,
        spacing: Duration,
    }

    impl Default for ServedChildRequests {
        fn default() -> Self {
            Self {
                served: BTreeMap::new(),
                spacing: CHILD_REQUEST_SPACING,
            }
        }
    }

    impl ServedChildRequests {
        /// Records that the request `created_at_ms` of `device_id`, certified by `person`, for
        /// `child` is served at `now`. Refuses a request no newer than the last one served for
        /// the same child and device, one that arrives within the spacing of it, and one past
        /// the person's share of the spacing. Returns whether it may be served.
        fn claim(
            &mut self,
            child: SpaceId,
            device_id: &str,
            person: &PersonPublicKey,
            created_at_ms: i64,
            now: Instant,
        ) -> bool {
            let key = (child, device_id.to_string());
            if let Some(last) = self.served.get(&key)
                && (created_at_ms <= last.created_at_ms
                    || now.saturating_duration_since(last.served_at) < self.spacing)
            {
                return false;
            }
            let recent = self
                .served
                .values()
                .filter(|served| &served.person == person)
                .filter(|served| now.saturating_duration_since(served.served_at) < self.spacing)
                .count();
            if recent >= MAX_CHILD_REQUESTS_PER_PERSON {
                return false;
            }
            self.served.insert(
                key,
                ServedRequest {
                    person: *person,
                    created_at_ms,
                    served_at: now,
                },
            );
            while self.served.len() > MAX_SERVED_CHILD_REQUESTS {
                let Some(oldest) = self.oldest() else {
                    break;
                };
                self.served.remove(&oldest);
            }
            true
        }

        /// The remembered request served longest ago.
        fn oldest(&self) -> Option<(SpaceId, String)> {
            self.served
                .iter()
                .min_by_key(|(_, served)| served.served_at)
                .map(|(key, _)| key.clone())
        }
    }

    /// Whether a proposal created at `created_at_ms` falls inside the window a mailbox message
    /// read at `now_ms` may claim, so a request cannot reserve spacing with a far future or long
    /// past creation time.
    pub(in crate::service) fn fresh_child_request(created_at_ms: i64, now_ms: i64) -> bool {
        created_at_ms <= now_ms.saturating_add(MAILBOX_CLOCK_TOLERANCE_MS)
            && created_at_ms > now_ms.saturating_sub(MAX_MAILBOX_MESSAGE_LIFETIME_MS)
    }

    /// What the anchor's gate made of a child enrollment request that arrived over the relay.
    #[derive(Debug)]
    pub(in crate::service) enum ChildAdmission {
        /// The gate refused it, or the request repeats one served too recently. Nothing is
        /// answered.
        Refused,
        /// The child does not list the person, and this anchor does not wait to admit them. The
        /// requester is told so, as a request over the LAN is. The answer costs one mailbox
        /// message for the one that asked, so it takes no share of the spacing of served
        /// requests, which would hold back the person's other children.
        NotListed,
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

        /// Claims the request `created_at_ms` of `device_id`, certified by `person`, for `child`
        /// against the requests already served, at this moment of the anchor's clock. Returns
        /// whether it may be served.
        pub(in crate::service) fn claim_child_request(
            &self,
            child: SpaceId,
            device_id: &str,
            person: &PersonPublicKey,
            created_at_ms: i64,
        ) -> bool {
            self.child_requests_served.lock().is_ok_and(|mut served| {
                served.claim(child, device_id, person, created_at_ms, Instant::now())
            })
        }

        /// Sets how long the anchor waits between served requests for one child and device.
        #[cfg(test)]
        pub(in crate::service) fn set_child_request_spacing(&self, spacing: Duration) {
            if let Ok(mut served) = self.child_requests_served.lock() {
                served.spacing = spacing;
            }
        }

        /// Serves the child enrollment `requests` people sent through the mailbox: the gate the
        /// LAN hub applies, then the sequencer for a proposal that passes, then an upload of the
        /// child's checkpoint to the relay the parent names. Every request's step is queued
        /// before the first answer is awaited, so one pass of the sync service answers the
        /// whole batch at each step. Returns, in request order, the answer to seal back to each
        /// sender, or `None` when the request is refused in a way that answers nothing. A step
        /// not answered within `wait` of the call fails its request, and its abandoned step is
        /// dropped by the pass that takes it.
        pub async fn serve_child_enrollments(
            &self,
            requests: Vec<ChildEnrollRequest>,
            wait: Duration,
        ) -> Vec<Result<Option<ChildEnrollAnswer>, String>> {
            let deadline = tokio::time::Instant::now() + wait;
            let admitting: Vec<_> = requests
                .into_iter()
                .map(|request| self.queue_admit(request))
                .collect();
            let mut admitted = Vec::with_capacity(admitting.len());
            for step in admitting {
                admitted.push(match step {
                    Ok(Some((target, reply))) => admitted_target(deadline, target, reply).await,
                    other => other.map(|_| Admitted::Refused),
                });
            }
            let uploading: Vec<_> = admitted
                .into_iter()
                .map(|step| match step? {
                    Admitted::Served(target) => self.queue_upload(target).map(Uploading::Waiting),
                    Admitted::NotListed(refusal) => Ok(Uploading::Answered(Some(
                        ChildEnrollAnswer::NotListed(refusal),
                    ))),
                    Admitted::Refused => Ok(Uploading::Answered(None)),
                })
                .collect();
            let mut served = Vec::with_capacity(uploading.len());
            for step in uploading {
                served.push(match step {
                    Ok(Uploading::Waiting((target, reply))) => {
                        uploaded_grant(deadline, target, reply)
                            .await
                            .map(|grant| grant.map(ChildEnrollAnswer::Grant))
                    }
                    Ok(Uploading::Answered(answer)) => Ok(answer),
                    Err(error) => Err(error),
                });
            }
            served
        }

        /// Queues the gate step of `request`. `None` refuses a request that enrolls no device.
        fn queue_admit(
            &self,
            request: ChildEnrollRequest,
        ) -> Result<Option<(ChildTarget, AdmitReply)>, String> {
            let Entry::PersonDevice(device) = &request.proposal.proposal.entry else {
                return Ok(None);
            };
            let target = ChildTarget {
                parent: request.parent,
                child: request.proposal.proposal.space,
                certificate: device.certificate.certificate.clone(),
            };
            let (reply, admitted) = oneshot::channel();
            self.queue_child_relay(ChildRelayRequest::Admit {
                request: Box::new(request),
                reply,
            })?;
            Ok(Some((target, admitted)))
        }

        /// Queues the upload step of `target`.
        fn queue_upload(&self, target: ChildTarget) -> Result<(ChildTarget, UploadReply), String> {
            let (reply, uploaded) = oneshot::channel();
            self.queue_child_relay(ChildRelayRequest::Upload {
                parent: target.parent,
                child: target.child,
                device_id: target.certificate.device_id.clone(),
                reply,
            })?;
            Ok((target, uploaded))
        }
    }

    /// Whether `request` names a parent space whose selected log has `device_id` as its anchor,
    /// or binds the requested child as a member child space `device_id` founded, and lists the
    /// request's device as a live device of a member person. One read of the
    /// vault database lets the collaboration pass drop a request from a stranger before it
    /// waits for the sync service; the gate checks everything again.
    pub async fn anchors_parent_member(
        pool: &sqlx::SqlitePool,
        device_id: &str,
        request: &ChildEnrollRequest,
    ) -> Result<bool, String> {
        let Entry::PersonDevice(device) = &request.proposal.proposal.entry else {
            return Ok(false);
        };
        let certificate = &device.certificate.certificate;
        let read = |error: ganbaru_sync::SyncError| format!("read the parent space: {error}");
        let mut conn = super::super::acquire(pool).await?;
        let Some(charter) = ganbaru_sync::local::installed_charter(&mut conn, request.parent)
            .await
            .map_err(read)?
        else {
            return Ok(false);
        };
        if charter.charter.space != request.parent || charter.charter.shared_space_id().is_none() {
            return Ok(false);
        }
        let ctx = ganbaru_sync::SpaceContext {
            space: request.parent,
            person_key: charter.charter.founder,
        };
        let engine = ganbaru_sync::Engine::vault();
        let anchored = engine
            .authorization(&mut conn, &ctx)
            .await
            .map_err(read)?
            .is_some_and(|view| view.anchor_device_id == device_id);
        let child = request.proposal.proposal.space;
        let founded = !anchored
            && ganbaru_sync::local::bound_children(&mut conn, request.parent)
                .await
                .map_err(read)?
                .iter()
                .any(|bound| {
                    bound.space == child && bound.anchor_device_id.as_deref() == Some(device_id)
                });
        if !anchored && !founded {
            return Ok(false);
        }
        Ok(engine
            .person_access(&mut conn, &ctx, &certificate.person_key)
            .await
            .map_err(read)?
            .is_some_and(|access| access.member && access.devices.contains(&certificate.device_id)))
    }

    /// The answer channel of a gate step.
    type AdmitReply = oneshot::Receiver<Result<ChildAdmission, String>>;

    /// The answer channel of an upload step.
    type UploadReply = oneshot::Receiver<Result<Option<crate::relay::RelayCheckpoint>, String>>;

    /// The child, parent, and device certificate one relay request names.
    struct ChildTarget {
        parent: SpaceId,
        child: SpaceId,
        certificate: ganbaru_sync_contracts::DeviceCertificate,
    }

    /// What the gate step made of a request.
    enum Admitted {
        /// The child enrolls the device, so its checkpoint is uploaded next.
        Served(ChildTarget),
        /// The child does not list the device's person, which the requester is told.
        NotListed(ChildEnrollRefusal),
        /// Refused without an answer.
        Refused,
    }

    /// A request after its gate step.
    enum Uploading {
        /// The upload step waits for the space pass.
        Waiting((ChildTarget, UploadReply)),
        /// The request needs no upload.
        Answered(Option<ChildEnrollAnswer>),
    }

    /// The answer `reply` carries by `deadline`.
    async fn answer<T>(
        deadline: tokio::time::Instant,
        reply: oneshot::Receiver<Result<T, String>>,
    ) -> Result<T, String> {
        tokio::time::timeout_at(deadline, reply)
            .await
            .map_err(|_| "the child enrollment did not finish in time".to_string())?
            .map_err(|_| "the child enrollment got no answer".to_string())?
    }

    /// What the gate step `reply` answers made of the request for `target`, once its proposal,
    /// if it needed one, is sequenced.
    async fn admitted_target(
        deadline: tokio::time::Instant,
        target: ChildTarget,
        reply: AdmitReply,
    ) -> Result<Admitted, String> {
        Ok(match answer(deadline, reply).await? {
            ChildAdmission::Refused => Admitted::Refused,
            ChildAdmission::NotListed => Admitted::NotListed(ChildEnrollRefusal {
                parent: target.parent,
                child: target.child,
                device_key: target.certificate.device_key,
            }),
            ChildAdmission::Enrolled => Admitted::Served(target),
            ChildAdmission::Sequencing(sequenced) => match answer(deadline, sequenced).await? {
                Ok(_) => Admitted::Served(target),
                Err(_) => Admitted::Refused,
            },
        })
    }

    /// The grant for `target` once its upload step `reply` answers. `None` refuses.
    async fn uploaded_grant(
        deadline: tokio::time::Instant,
        target: ChildTarget,
        reply: UploadReply,
    ) -> Result<Option<ChildCheckpointGrant>, String> {
        let Some(checkpoint) = answer(deadline, reply).await? else {
            return Ok(None);
        };
        Ok(Some(ChildCheckpointGrant {
            parent: target.parent,
            child: target.child,
            device_key: target.certificate.device_key,
            locator: *checkpoint.locator.as_bytes(),
            secret: *checkpoint.secret.as_bytes(),
            digest: checkpoint.digest,
            size: checkpoint.size,
        }))
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use ganbaru_sync_contracts::ids::ID_BYTES;

        const NOW_MS: i64 = 1_800_000_000_000;

        fn spaced(spacing: Duration) -> ServedChildRequests {
            ServedChildRequests {
                served: BTreeMap::new(),
                spacing,
            }
        }

        #[test]
        fn a_claim_is_spaced_by_the_anchors_clock_and_refuses_a_replay() {
            let mut served = spaced(Duration::from_secs(60));
            let child = SpaceId::from_bytes([1; ID_BYTES]);
            let person = PersonPublicKey::from_bytes([2; 32]);
            let start = Instant::now();
            assert!(served.claim(child, "device-a", &person, 1_000, start));
            assert!(
                !served.claim(child, "device-a", &person, 500_000, start),
                "a later creation time does not shorten the spacing"
            );
            let after = start + Duration::from_secs(61);
            assert!(
                !served.claim(child, "device-a", &person, 1_000, after),
                "a replay stays refused after the spacing"
            );
            assert!(served.claim(child, "device-a", &person, 1_001, after));
        }

        #[test]
        fn one_person_gets_a_bounded_share_of_a_spacing() {
            let mut served = spaced(Duration::from_secs(60));
            let person = PersonPublicKey::from_bytes([2; 32]);
            let other = PersonPublicKey::from_bytes([3; 32]);
            let now = Instant::now();
            for index in 0..MAX_CHILD_REQUESTS_PER_PERSON {
                let child = SpaceId::from_bytes([u8::try_from(index).expect("index"); ID_BYTES]);
                assert!(served.claim(child, "device-a", &person, 1, now));
            }
            let child = SpaceId::from_bytes([200; ID_BYTES]);
            assert!(!served.claim(child, "device-a", &person, 1, now));
            assert!(served.claim(child, "device-b", &other, 1, now));
            let later = now + Duration::from_secs(61);
            assert!(served.claim(child, "device-a", &person, 1, later));
        }

        #[test]
        fn a_request_is_fresh_only_inside_the_mailbox_window() {
            assert!(fresh_child_request(NOW_MS, NOW_MS));
            assert!(fresh_child_request(
                NOW_MS + MAILBOX_CLOCK_TOLERANCE_MS,
                NOW_MS
            ));
            assert!(!fresh_child_request(
                NOW_MS + MAILBOX_CLOCK_TOLERANCE_MS + 1,
                NOW_MS
            ));
            assert!(!fresh_child_request(
                NOW_MS - MAX_MAILBOX_MESSAGE_LIFETIME_MS,
                NOW_MS
            ));
            assert!(fresh_child_request(
                NOW_MS - MAX_MAILBOX_MESSAGE_LIFETIME_MS + 1,
                NOW_MS
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_collaboration::child_enroll_refusal_message;
    use ganbaru_sync_contracts::ids::ID_BYTES;

    const NOW_MS: i64 = 1_800_000_000_000;
    const PARENT: SpaceId = SpaceId::from_bytes([1; ID_BYTES]);
    const CHILD: SpaceId = SpaceId::from_bytes([2; ID_BYTES]);

    fn anchor() -> PersonPublicKey {
        PersonPublicKey::from_bytes([3; 32])
    }

    fn device() -> DevicePublicKey {
        DevicePublicKey::from_bytes([4; 32])
    }

    /// A refusal of `child` for [`device`], sent by `sender`.
    fn refusal(sender: PersonPublicKey, child: SpaceId) -> MailboxMessage {
        let refusal = ChildEnrollRefusal {
            parent: PARENT,
            child,
            device_key: device(),
        };
        child_enroll_refusal_message(&refusal, sender, NOW_MS).expect("refusal message")
    }

    /// A runtime whose last pass asked [`anchor`] and one other person.
    fn asked() -> RuntimeState {
        let runtime = RuntimeState::default();
        runtime.set_child_grant_senders(BTreeSet::from([
            anchor(),
            PersonPublicKey::from_bytes([5; 32]),
        ]));
        runtime
    }

    #[test]
    fn a_refusal_counts_once_and_only_for_the_child_it_names() {
        let runtime = asked();
        runtime
            .deliver_child_enroll_refusal(refusal(anchor(), CHILD))
            .expect("deliver");
        let other = SpaceId::from_bytes([9; ID_BYTES]);
        assert!(!runtime.take_child_refusal(&anchor(), PARENT, other, &device(), NOW_MS));
        assert!(runtime.take_child_refusal(&anchor(), PARENT, CHILD, &device(), NOW_MS));
        assert!(!runtime.take_child_refusal(&anchor(), PARENT, CHILD, &device(), NOW_MS));
    }

    #[test]
    fn a_refusal_from_someone_this_device_did_not_ask_is_never_kept() {
        let runtime = asked();
        let stranger = PersonPublicKey::from_bytes([6; 32]);
        runtime
            .deliver_child_enroll_refusal(refusal(stranger, CHILD))
            .expect("deliver");
        assert!(!runtime.take_child_refusal(&stranger, PARENT, CHILD, &device(), NOW_MS));

        let mut mislabeled = refusal(anchor(), CHILD);
        mislabeled.kind = MailboxMessageKind::ChildCheckpointGrant;
        runtime
            .deliver_child_enroll_refusal(mislabeled)
            .expect("deliver");
        assert!(!runtime.take_child_refusal(&anchor(), PARENT, CHILD, &device(), NOW_MS));
    }

    #[test]
    fn a_refusal_of_another_anchor_parent_device_or_time_is_ignored() {
        let other_anchor = PersonPublicKey::from_bytes([5; 32]);
        let other_parent = SpaceId::from_bytes([8; ID_BYTES]);
        let other_device = DevicePublicKey::from_bytes([7; 32]);
        let expired = refusal(anchor(), CHILD).expires_at_ms + 24 * 60 * 60 * 1000;
        for (sender, parent, device_key, now_ms) in [
            (other_anchor, PARENT, device(), NOW_MS),
            (anchor(), other_parent, device(), NOW_MS),
            (anchor(), PARENT, other_device, NOW_MS),
            (anchor(), PARENT, device(), expired),
        ] {
            let runtime = asked();
            runtime
                .deliver_child_enroll_refusal(refusal(sender, CHILD))
                .expect("deliver");
            assert!(!runtime.take_child_refusal(&anchor(), parent, CHILD, &device_key, now_ms));
        }
    }
}
