//! The collaboration mailbox pass: polls the person mailbox this device created, routes what
//! arrives, and resends acceptances that wait for their join.
//!
//! The pass runs on its own loop next to the sync service, on an interval and whenever a
//! command wakes it. It does nothing while the vault, the person key, or the mailbox is missing,
//! so a device without a relay keeps the LAN path alone and logs nothing.
//!
//! Everything the relay returns is hostile. A message reaches routing only through
//! [`MailboxInbox::admit`], and every route checks the body against the stores again: contact
//! requests under the LAN rules, invitations against the sender's standing, acceptances against
//! the ledger, and checkpoint grants against the open joins in the sync service. Child
//! enrollment requests pass the sync service's child enrollment gate on the anchor, and its
//! answers to them are checked against the children the device asked for.

use super::mailbox::{self as mailbox_store, PersonMailbox};
use crate::contacts::collaboration as records_store;
use crate::contacts::mailbox::{
    DepositError, MailboxRequestOutcome, MailboxResponseOutcome, contact_address,
    receive_mailbox_request, receive_mailbox_response,
};
use chrono::{DateTime, Utc};
use ganbaru_collaboration::{
    CollaborationRecords, ContactAddress, JoinStatus, Receipt, SenderStanding, ShareableScopes,
    SignedAcceptance, acceptance_message, checkpoint_grant_message, child_enroll_request_message,
    mailbox_body_is_newer, read_acceptance, read_child_enroll_request,
};
#[cfg(desktop)]
use ganbaru_collaboration::{child_checkpoint_grant_message, child_enroll_refusal_message};
use ganbaru_contacts::{PersonKeyPair, PersonPublicKey, TrustKind};
use ganbaru_people::identity::LocalIdentity;
use ganbaru_people::store::{self, ContactState, RequestDirection, TrustGrant};
use ganbaru_sync_contracts::DeviceCertificate;
use ganbaru_sync_contracts::mailbox::{
    MailboxId, MailboxMessage, MailboxMessageKind, OpenedMailboxMessage, SealedMailboxMessage,
};
use ganbaru_sync_replica::relay::mailbox::{
    Admitted, InboxRefusal, MailboxConnection, MailboxInbox, person_inbox_key, person_owner_key,
    seal_for_contact,
};
use ganbaru_sync_replica::relay::{RelayError, RelayHold, RelayProblem, RelayTarget};
#[cfg(desktop)]
use ganbaru_sync_replica::service::{ChildEnrollAnswer, ProposalOrigin, anchors_parent_member};
use ganbaru_sync_replica::service::{RELAY_LOOPBACK, SyncRuntime, resends};
use sqlx::SqlitePool;
use std::collections::HashSet;

/// Most pages one pass polls, so a relay that always reports more cannot hold the pass.
const MAX_POLL_PAGES: usize = 16;

/// How long the pass waits for the sync service to upload a joining device's checkpoint. A
/// pass of the space answers the request; a pass stuck longer leaves the grant to a later
/// acceptance resend.
const CHECKPOINT_UPLOAD_WAIT: std::time::Duration = std::time::Duration::from_secs(120);

/// What one pass needs from the app beyond the vault database.
pub(crate) struct PassContext<'a> {
    pub pool: &'a SqlitePool,
    pub identity: &'a LocalIdentity,
    pub key: &'a PersonKeyPair,
    pub runtime: &'a SyncRuntime,
    /// This installation's device id, which must have issued an invitation to answer it.
    pub device_id: &'a str,
    /// The code refusals the pass admitted, applied to the waiting ledger after it.
    pub code_refusals: &'a super::codes::refusal::CodeRefusals,
    /// The scope kinds this build lets an invitation offer.
    pub scopes: &'a ShareableScopes,
    pub now: DateTime<Utc>,
}

/// The replay memory of the mailbox the loop polls, kept across passes, restored from the ids
/// stored with the last acknowledged page, and dropped when the mailbox changes or a pass fails
/// before acknowledging what it admitted.
#[derive(Default)]
pub(crate) struct InboxMemory {
    inbox: Option<MailboxInbox>,
    mailbox: Option<MailboxId>,
    /// The mailbox relay while polls leave it alone, and the problem its last poll reported.
    hold: RelayHold,
    /// Whether this run already reopened the messages kept for an update. An update needs a
    /// restart, so once per run reads everything the running build can.
    deferred_reopened: bool,
}

impl InboxMemory {
    fn for_mailbox(&mut self, mailbox: &PersonMailbox, now_ms: i64) -> &mut MailboxInbox {
        if self.mailbox != Some(mailbox.id) {
            self.mailbox = Some(mailbox.id);
            self.inbox = None;
        }
        self.inbox
            .get_or_insert_with(|| MailboxInbox::restore(mailbox.id, &mailbox.seen, now_ms))
    }

    fn forget(&mut self) {
        self.inbox = None;
        self.mailbox = None;
    }
}

/// Runs one pass and returns whether collaboration or contact state changed.
pub(crate) async fn run(
    context: &PassContext<'_>,
    memory: &mut InboxMemory,
) -> Result<bool, String> {
    let mut changed = false;
    let mut child_requests = ChildRequests::default();
    if !memory.deferred_reopened {
        changed |= reopen_deferred(context, &mut child_requests).await?;
        memory.deferred_reopened = true;
    }
    if let Some(mailbox) = mailbox_store::load(context.pool).await? {
        let target = relay_target(&mailbox.relay, mailbox.relay_pin);
        let now_ms = u64::try_from(context.now.timestamp_millis()).unwrap_or(0);
        if !memory.hold.holds(&target, now_ms) {
            match poll(context, &mailbox, &target, memory, &mut child_requests).await {
                Ok(polled) => {
                    memory.hold.record(&target, None, now_ms);
                    changed |= polled;
                }
                Err(failure) => {
                    // Admitted ids that were never acknowledged must open again on the next poll.
                    memory.forget();
                    // A relay that keeps answering with the same problem is logged once.
                    let new_problem = memory.hold.record(&target, failure.problem, now_ms);
                    if new_problem || failure.problem.is_none() {
                        eprintln!("collaboration: poll the person mailbox: {}", failure.detail);
                    }
                }
            }
        }
    }
    send_child_enroll_requests(context).await;
    changed |= resend_acceptances(context).await?;
    changed |= super::codes::redeliver_invitations(context).await?;
    changed |= super::transfer::carry_out_transfers(context).await?;
    // Served last and after the mailbox connection closed, since each step waits for a pass of
    // the sync service.
    serve_child_requests(context, child_requests).await;
    // Sent after the mailbox connection closed and capped per pass, since each one dials the
    // relay a redeemer's card names.
    super::codes::refusal::send_queued_refusals(context).await;
    Ok(changed)
}

/// The most child enrollment requests one pass serves, one per sender.
const MAX_CHILD_REQUESTS_PER_PASS: usize = 8;

/// The child enrollment requests a poll opened, kept for the end of the pass so that serving
/// them never holds the mailbox connection.
#[derive(Default)]
pub(super) struct ChildRequests {
    /// Each sender's newest request, in the order the senders first appeared.
    requests: Vec<(PersonPublicKey, ganbaru_collaboration::ChildEnrollRequest)>,
}

impl ChildRequests {
    /// Keeps `request` from `sender`, replacing an older one the sender sent in this pass. A
    /// sender beyond [`MAX_CHILD_REQUESTS_PER_PASS`] is dropped; an honest requester asks again
    /// on a later pass of its sync service.
    fn keep(
        &mut self,
        sender: PersonPublicKey,
        request: ganbaru_collaboration::ChildEnrollRequest,
    ) {
        let created_at_ms = request.proposal.proposal.created_at_ms;
        if let Some((_, kept)) = self.requests.iter_mut().find(|(kept, _)| *kept == sender) {
            if created_at_ms > kept.proposal.proposal.created_at_ms {
                *kept = request;
            }
        } else if self.requests.len() < MAX_CHILD_REQUESTS_PER_PASS {
            self.requests.push((sender, request));
        } else {
            eprintln!("collaboration: child enrollment request dropped: too many in one pass");
        }
    }

    /// How many requests are kept.
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.requests.len()
    }
}

/// The relay target a card mailbox names.
pub(crate) fn relay_target(relay: &ganbaru_contacts::RelayAddress, pin: [u8; 32]) -> RelayTarget {
    RelayTarget {
        endpoints: vec![relay.as_str().to_string()],
        certificate_fingerprint: pin,
    }
}

/// Why a mailbox poll failed: the relay problem behind it when the relay reported one, and the
/// text the log keeps.
struct PollFailure {
    problem: Option<RelayProblem>,
    detail: String,
}

impl PollFailure {
    /// A relay fault during `step`.
    fn relay(step: &str, error: RelayError) -> Self {
        Self {
            problem: Some(error.problem),
            detail: format!("{step}: {error}"),
        }
    }
}

impl From<String> for PollFailure {
    fn from(detail: String) -> Self {
        Self {
            problem: None,
            detail,
        }
    }
}

/// Polls `mailbox` at `target` page by page, routes each admitted message, keeps each authentic
/// message newer than this build for an update, and acknowledges each page through the last
/// entry it handled, refused entries included, so a hostile entry is never served again. An
/// entry refused because the inbox is saturated, or newer with no room left to keep it, ends
/// the poll unacknowledged, with every entry after it. Child enrollment requests are kept in
/// `child_requests` for the end of the pass instead of being served while the connection waits.
async fn poll(
    context: &PassContext<'_>,
    mailbox: &PersonMailbox,
    target: &RelayTarget,
    memory: &mut InboxMemory,
    child_requests: &mut ChildRequests,
) -> Result<bool, PollFailure> {
    let owner = person_owner_key(context.key, &mailbox.id)
        .map_err(|error| format!("derive the mailbox owner key: {error}"))?;
    let pair = person_inbox_key(context.key)
        .map_err(|error| format!("derive the mailbox key: {error}"))?;
    let mut connection = MailboxConnection::open(target, mailbox.id, RELAY_LOOPBACK)
        .await
        .map_err(|error| PollFailure::relay("open the mailbox", error))?;
    connection
        .authenticate(&owner)
        .await
        .map_err(|error| PollFailure::relay("authenticate to the mailbox", error))?;
    let known = known_senders(context.pool, context.now).await?;
    let now_ms = context.now.timestamp_millis();
    let mut after = mailbox.read_through;
    let mut changed = false;
    let mut defer_room = mailbox_store::MAX_DEFERRED_MESSAGES
        .saturating_sub(mailbox_store::deferred_count(context.pool).await?);
    for _ in 0..MAX_POLL_PAGES {
        let page = connection
            .poll(after)
            .await
            .map_err(|error| PollFailure::relay("poll the mailbox", error))?;
        let mut handled = None;
        let mut saturated = false;
        for polled in &page.entries {
            if let Ok(sealed) = &polled.sealed {
                let inbox = memory.for_mailbox(mailbox, now_ms);
                let admitted = inbox.admit_or_defer(
                    sealed,
                    &pair,
                    now_ms,
                    |sender| known.contains(sender),
                    defer_room > 0,
                );
                match admitted {
                    Ok(Admitted::Message(message)) => {
                        let received_at_ms = polled.received_at_ms(now_ms);
                        changed |=
                            handle(context, &message, received_at_ms, child_requests).await?;
                    }
                    Ok(Admitted::Newer(newer)) => {
                        // Written before the page is acknowledged, so the relay keeps the
                        // message until this row holds it.
                        let received_at_ms = polled.received_at_ms(now_ms);
                        mailbox_store::defer(
                            context.pool,
                            &mailbox.id,
                            &newer,
                            sealed,
                            received_at_ms,
                        )
                        .await?;
                        defer_room -= 1;
                    }
                    Err(InboxRefusal::Saturated) => {
                        // The entry and those after it stay on the relay until tracked ids
                        // or kept messages lapse, so a full inbox delays mail but never drops
                        // it. Each sender holds a bounded share of the ids, so no one contact
                        // fills it.
                        saturated = true;
                        break;
                    }
                    Err(refusal) => eprintln!("collaboration: mailbox message refused: {refusal}"),
                }
            }
            handled = Some(polled.seq);
        }
        let Some(last) = handled else {
            break;
        };
        connection
            .acknowledge(last)
            .await
            .map_err(|error| PollFailure::relay("acknowledge the mailbox", error))?;
        let seen = memory.for_mailbox(mailbox, now_ms).seen_bytes();
        mailbox_store::acknowledged(context.pool, &mailbox.id, last, &seen).await?;
        after = last;
        if saturated || !page.more {
            break;
        }
    }
    Ok(changed)
}

/// Reopens the messages kept for an update: one this build reads is routed and removed, one
/// that no longer opens for the person key or expired is removed, and one still newer stays.
/// The inbox admitted each kept message once, so they are not admitted again.
pub(super) async fn reopen_deferred(
    context: &PassContext<'_>,
    child_requests: &mut ChildRequests,
) -> Result<bool, String> {
    let now_ms = context.now.timestamp_millis();
    let kept = mailbox_store::deferred(context.pool, now_ms).await?;
    if kept.is_empty() {
        return Ok(false);
    }
    let pair = person_inbox_key(context.key)
        .map_err(|error| format!("derive the mailbox key: {error}"))?;
    let mut changed = false;
    for entry in kept {
        let opened = SealedMailboxMessage::decode(&entry.sealed)
            .and_then(|sealed| sealed.open_any(&entry.mailbox, &pair, now_ms));
        match opened {
            Ok(OpenedMailboxMessage::Readable(message)) if !mailbox_body_is_newer(&message) => {
                changed |= handle(context, &message, entry.received_at_ms, child_requests).await?;
                mailbox_store::remove_deferred(context.pool, &entry.message_id).await?;
            }
            Ok(_) => {}
            Err(error) => {
                eprintln!("collaboration: kept mailbox message dropped: {error}");
                mailbox_store::remove_deferred(context.pool, &entry.message_id).await?;
            }
        }
    }
    Ok(changed)
}

/// The person keys the inbox holds to a known sender's share instead of a stranger's: active
/// contacts, and the people who owe an answer to a contact request of this person, so strangers
/// cannot crowd that answer out.
pub(crate) async fn known_senders(
    pool: &SqlitePool,
    now: DateTime<Utc>,
) -> Result<HashSet<PersonPublicKey>, String> {
    let contacts = store::list_contacts(pool)
        .await?
        .into_iter()
        .filter(|contact| ContactState::parse(&contact.state) == Some(ContactState::Active))
        .map(|contact| contact.public_key);
    let asked = store::pending_requests(pool, RequestDirection::Sent, now)
        .await?
        .into_iter()
        .map(|request| request.public_key);
    Ok(contacts
        .chain(asked)
        .filter_map(|key| PersonPublicKey::from_text(&key).ok())
        .collect())
}

/// Handles one admitted message that reached this person at `received_at_ms`: a child
/// enrollment request that opens is kept in `child_requests`, and every other message is routed
/// at once.
pub(super) async fn handle(
    context: &PassContext<'_>,
    message: &MailboxMessage,
    received_at_ms: i64,
    child_requests: &mut ChildRequests,
) -> Result<bool, String> {
    if message.kind != MailboxMessageKind::ChildEnrollRequest {
        return route(context, message, received_at_ms).await;
    }
    match read_child_enroll_request(message, context.now.timestamp_millis()) {
        Ok(request) => child_requests.keep(message.sender, request),
        Err(error) => eprintln!("collaboration: child enrollment request refused: {error}"),
    }
    Ok(false)
}

/// Routes one admitted message by its kind. `received_at_ms` is when the message reached this
/// person: the relay's storage time, bounded by this device's clock, for a message polled from
/// the mailbox. A message that does not verify for its route is logged and dropped; only store
/// failures end the pass.
pub(super) async fn route(
    context: &PassContext<'_>,
    message: &MailboxMessage,
    received_at_ms: i64,
) -> Result<bool, String> {
    match message.kind {
        MailboxMessageKind::ContactRequest => {
            match receive_mailbox_request(context.pool, context.identity, message, context.now)
                .await?
            {
                MailboxRequestOutcome::Admitted => Ok(true),
                MailboxRequestOutcome::Refused(error) => {
                    eprintln!("collaboration: contact request refused: {error}");
                    Ok(false)
                }
            }
        }
        MailboxMessageKind::Invitation => receive_invitation(context, message).await,
        MailboxMessageKind::Acceptance => answer_acceptance(context, message).await,
        MailboxMessageKind::CodeRedemption => {
            super::codes::receive_redemption(context, message, received_at_ms).await
        }
        MailboxMessageKind::CodeRefusal => {
            super::codes::refusal::receive_code_refusal(context, message)
        }
        MailboxMessageKind::TransferOffer => super::transfer::receive_offer(context, message).await,
        MailboxMessageKind::TransferAnswer => {
            super::transfer::receive_answer(context, message).await
        }
        MailboxMessageKind::CheckpointGrant => {
            context.runtime.deliver_checkpoint_grant(message.clone())?;
            context.runtime.sync_now();
            Ok(false)
        }
        MailboxMessageKind::ContactResponse => {
            match receive_mailbox_response(context.pool, message, context.now).await? {
                MailboxResponseOutcome::Applied => Ok(true),
                MailboxResponseOutcome::Refused(reason) => {
                    eprintln!("collaboration: contact response refused: {reason}");
                    Ok(false)
                }
            }
        }
        // A poll keeps these for the end of the pass through [`handle`].
        MailboxMessageKind::ChildEnrollRequest => Ok(false),
        MailboxMessageKind::ChildCheckpointGrant => {
            context
                .runtime
                .deliver_child_checkpoint_grant(message.clone())?;
            context.runtime.sync_now();
            Ok(false)
        }
        MailboxMessageKind::ChildEnrollRefusal => {
            context
                .runtime
                .deliver_child_enroll_refusal(message.clone())?;
            context.runtime.sync_now();
            Ok(false)
        }
        MailboxMessageKind::EnrollmentRequest | MailboxMessageKind::ApprovalNotice => Ok(false),
    }
}

/// Seals each child enrollment request the sync service queued into the mailbox of the person
/// who anchors its parent space. A request that cannot be sent is logged and asked again by a
/// later pass of the service.
async fn send_child_enroll_requests(context: &PassContext<'_>) {
    let now_ms = context.now.timestamp_millis();
    for outgoing in context.runtime.take_child_enroll_requests() {
        let sent = match child_enroll_request_message(&outgoing.request, now_ms) {
            Ok(message) => {
                deposit_for_contact(context.pool, context.key, &outgoing.anchor, &message).await
            }
            Err(error) => Err(error.to_string()),
        };
        if let Err(error) = sent {
            eprintln!("collaboration: send a child enrollment request: {error}");
        }
    }
}

/// Answers the child enrollment requests a poll kept. A request whose sender's device is not a
/// live member device of the parent it names, in a parent this device anchors, is dropped
/// before it reaches the sync service. The rest are served as one batch, so one pass of the
/// sync service answers each step for all of them, and only a request that passes the gate a
/// request over the LAN meets gets a grant back. A member of the parent whom the child does not
/// list is told so, as over the LAN, and every other refusal answers nothing.
#[cfg(desktop)]
pub(super) async fn serve_child_requests(context: &PassContext<'_>, kept: ChildRequests) {
    let mut senders = Vec::with_capacity(kept.requests.len());
    let mut requests = Vec::with_capacity(kept.requests.len());
    for (sender, request) in kept.requests {
        match anchors_parent_member(context.pool, context.device_id, &request).await {
            Ok(true) => {
                senders.push(sender);
                requests.push(request);
            }
            Ok(false) => {}
            Err(error) => eprintln!("collaboration: check a child enrollment request: {error}"),
        }
    }
    if requests.is_empty() {
        return;
    }
    let served = context
        .runtime
        .serve_child_enrollments(requests, CHECKPOINT_UPLOAD_WAIT)
        .await;
    for (sender, served) in senders.iter().zip(served) {
        let answer = match served {
            Ok(Some(answer)) => answer,
            Ok(None) => continue,
            Err(error) => {
                eprintln!("collaboration: serve a child enrollment: {error}");
                continue;
            }
        };
        let now_ms = Utc::now().timestamp_millis();
        let own_key = context.key.public_key();
        let message = match &answer {
            ChildEnrollAnswer::Grant(grant) => {
                child_checkpoint_grant_message(grant, own_key, now_ms)
            }
            ChildEnrollAnswer::NotListed(refusal) => {
                child_enroll_refusal_message(refusal, own_key, now_ms)
            }
        };
        let sent = match message {
            Ok(message) => deposit_for_contact(context.pool, context.key, sender, &message).await,
            Err(error) => Err(error.to_string()),
        };
        if let Err(error) = sent {
            eprintln!("collaboration: answer a child enrollment request: {error}");
        }
    }
}

/// A phone anchors no shared space, so it serves no child enrollment.
#[cfg(mobile)]
pub(super) async fn serve_child_requests(_context: &PassContext<'_>, _kept: ChildRequests) {}

/// The sender's standing in the contacts store at `now`. A row whose trust does not decode
/// counts as no contact, which holds the invitation instead of presenting it.
pub(crate) async fn sender_standing(
    pool: &SqlitePool,
    sender: &PersonPublicKey,
) -> Result<SenderStanding, String> {
    let Some(contact) = store::contact_by_key(pool, &sender.to_text()).await? else {
        return Ok(SenderStanding::Unknown);
    };
    Ok(match ContactState::parse(&contact.state) {
        Some(ContactState::Blocked) => SenderStanding::Blocked,
        Some(ContactState::Active) => {
            let kind = TrustKind::parse(&contact.invite_trust);
            let expires = contact
                .invite_trust_expires_at
                .as_deref()
                .map(|text| DateTime::parse_from_rfc3339(text).map(|time| time.to_utc()));
            match (kind, expires.transpose()) {
                (Some(invite_trust), Ok(trust_expires_at)) => SenderStanding::Contact {
                    invite_trust,
                    trust_expires_at,
                },
                _ => SenderStanding::Unknown,
            }
        }
        _ => SenderStanding::Unknown,
    })
}

/// Files an invitation in the received inbox under the sender's standing. A one-time trust
/// grant the invitation uses up is spent before the invitation is saved, so a failed save can
/// lose the invitation but never leave the grant usable twice.
async fn receive_invitation(
    context: &PassContext<'_>,
    message: &MailboxMessage,
) -> Result<bool, String> {
    let standing = sender_standing(context.pool, &message.sender).await?;
    let mut records = records_store::load(context.pool).await?;
    let receipt = match records.inbox.receive(
        message,
        &context.identity.public_key,
        standing,
        context.scopes,
        context.now.timestamp_millis(),
    ) {
        Ok(receipt) => receipt,
        Err(error) => {
            eprintln!("collaboration: invitation refused: {error}");
            return Ok(false);
        }
    };
    match receipt {
        Receipt::Dropped => return Ok(false),
        Receipt::Presented {
            consumes_once: true,
        } => spend_once_trust(context, &message.sender).await?,
        Receipt::Presented { .. } | Receipt::Held => {}
    }
    records_store::save(context.pool, &records).await?;
    Ok(true)
}

/// Sets the invitation trust of `sender` to not allowed after a one-time grant was used.
async fn spend_once_trust(
    context: &PassContext<'_>,
    sender: &PersonPublicKey,
) -> Result<(), String> {
    let contact = store::contact_by_key(context.pool, &sender.to_text())
        .await?
        .ok_or_else(|| "the inviting contact disappeared".to_string())?;
    let message_trust = TrustKind::parse(&contact.message_trust)
        .ok_or_else(|| format!("unknown trust kind {:?}", contact.message_trust))?;
    let spent = store::update_contact_trust(
        context.pool,
        &contact.id,
        contact.revision,
        TrustGrant::new(TrustKind::NotAllowed, context.now),
        TrustGrant {
            kind: message_trust,
            expires_at: contact.message_trust_expires_at,
        },
        context.now,
    )
    .await?;
    if spent {
        Ok(())
    } else {
        Err("the inviting contact changed while its one-time trust was spent".to_string())
    }
}

/// Honors an acceptance of an invitation this person issued and forwards the enrollment it
/// carries to the anchor pass. A repeated acceptance forwards the same enrollment again.
async fn answer_acceptance(
    context: &PassContext<'_>,
    message: &MailboxMessage,
) -> Result<bool, String> {
    let now_ms = context.now.timestamp_millis();
    let acceptance = match read_acceptance(message, now_ms) {
        Ok(acceptance) if acceptance.acceptance.inviter == context.identity.public_key => {
            acceptance
        }
        Ok(_) => {
            eprintln!("collaboration: acceptance names another inviter");
            return Ok(false);
        }
        Err(error) => {
            eprintln!("collaboration: acceptance refused: {error}");
            return Ok(false);
        }
    };
    let mut records = records_store::load(context.pool).await?;
    if !records.issued_invitation_here(&acceptance.acceptance.invitation_id, context.device_id) {
        // Only the issuing device holds the regrant budget and answers; the person mailbox is
        // polled by one device, so invitations sent through it are issued there.
        eprintln!("collaboration: the accepted invitation was not issued on this device");
        return Ok(false);
    }
    let answer =
        match resends::answer_acceptance(context.pool, &mut records, &acceptance, now_ms).await {
            Ok(answer) => answer,
            Err(error) => {
                eprintln!("collaboration: {error}");
                return Ok(false);
            }
        };
    records_store::save(context.pool, &records).await?;
    if let resends::AcceptanceAnswer::Grant { device } = &answer {
        if let Err(error) = send_checkpoint_grant(context, &records, &acceptance, device).await {
            eprintln!("collaboration: send a checkpoint grant: {error}");
        }
        return Ok(false);
    }
    let Some(enrollment) = answer.enrollment() else {
        return Ok(false);
    };
    let outcome = context
        .runtime
        .request_proposal(ProposalOrigin::Enrollment, enrollment.clone())?;
    tokio::spawn(async move {
        match outcome.await {
            Ok(Ok(Ok(_))) => {}
            Ok(Ok(Err(rejection))) => {
                eprintln!("collaboration: the enrollment was rejected: {rejection:?}");
            }
            Ok(Err(error)) => eprintln!("collaboration: forward the enrollment: {error}"),
            Err(_) => eprintln!("collaboration: the enrollment got no answer"),
        }
    });
    Ok(true)
}

/// Sends each acceptance whose resend is due to its inviter's mailbox, and forgets those whose
/// join was confirmed or ended. A failed send waits for the next resend like a sent one.
pub(super) async fn resend_acceptances(context: &PassContext<'_>) -> Result<bool, String> {
    let now_ms = context.now.timestamp_millis();
    let due = resends::due_acceptances(context.pool, now_ms).await?;
    if due.is_empty() {
        return Ok(false);
    }
    let records = records_store::load(context.pool).await?;
    let mut changed = false;
    for pending in due {
        let id = pending.acceptance.acceptance.invitation_id;
        if matches!(
            records.joins.get(&id).map(|join| &join.status),
            Some(JoinStatus::Joined { .. } | JoinStatus::Ended(_))
        ) {
            resends::drop_acceptance(context.pool, &id).await?;
            changed = true;
            continue;
        }
        if let Err(error) = send_acceptance(context, &pending, now_ms).await {
            eprintln!("collaboration: send the acceptance: {error}");
        }
        resends::acceptance_sent(context.pool, &pending, now_ms).await?;
    }
    Ok(changed)
}

/// Seals the kept acceptance in a fresh message and leaves it in the inviter's mailbox.
async fn send_acceptance(
    context: &PassContext<'_>,
    pending: &resends::PendingAcceptance,
    now_ms: i64,
) -> Result<(), String> {
    let message =
        acceptance_message(&pending.acceptance, now_ms).map_err(|error| error.to_string())?;
    deposit_for_contact(context.pool, context.key, &pending.inviter, &message).await
}

/// Has the sync service upload the checkpoint of the enrolled `device` that accepted through
/// `acceptance` to the relay of the invitation's space, then sends the grant that opens it to
/// the invitee's mailbox and counts it against the regrant budget. The attempt is recorded
/// before the upload, so a failure waits the regrant spacing before a later resend tries
/// again, while only a delivered grant spends the budget.
async fn send_checkpoint_grant(
    context: &PassContext<'_>,
    records: &CollaborationRecords,
    acceptance: &SignedAcceptance,
    device: &DeviceCertificate,
) -> Result<(), String> {
    let id = acceptance.acceptance.invitation_id;
    let issued = records
        .ledger
        .get(&id)
        .ok_or("the accepted invitation is unknown")?;
    let invitation = &issued.invitation.invitation;
    let space = invitation.space();
    resends::record_grant_attempt(context.pool, &id, Utc::now().timestamp_millis()).await?;
    let upload = context
        .runtime
        .request_checkpoint_upload(space, device.device_id.clone())?;
    let checkpoint = tokio::time::timeout(CHECKPOINT_UPLOAD_WAIT, upload)
        .await
        .map_err(|_| "the checkpoint upload did not finish in time".to_string())?
        .map_err(|_| "the checkpoint upload got no answer".to_string())??;
    let grant = checkpoint.grant(id, space, device.device_key);
    let now_ms = Utc::now().timestamp_millis();
    let message =
        checkpoint_grant_message(&grant, invitation, now_ms).map_err(|error| error.to_string())?;
    deposit_for_contact(context.pool, context.key, &invitation.invitee, &message).await?;
    resends::record_grant(context.pool, &id, now_ms).await
}

/// Seals `message` for the contact `person` and leaves it in the mailbox their card names.
pub(super) async fn deposit_for_contact(
    pool: &SqlitePool,
    key: &PersonKeyPair,
    person: &PersonPublicKey,
    message: &MailboxMessage,
) -> Result<(), String> {
    let address = contact_address(pool, person)
        .await
        .map_err(|error| error.into_message())?;
    deposit_to_address(key, &address, message).await
}

/// Seals `message` for the person at `address` and leaves it in the mailbox it names.
pub(super) async fn deposit_to_address(
    key: &PersonKeyPair,
    address: &ContactAddress,
    message: &MailboxMessage,
) -> Result<(), String> {
    deposit(key, address, message)
        .await
        .map_err(|failure| format!("deposit the message: {}", failure.error))
}

/// Like [`deposit_to_address`], keeping what the relay answered, and whether the message was
/// sent, for callers that act on it.
pub(crate) async fn deposit(
    key: &PersonKeyPair,
    address: &ContactAddress,
    message: &MailboxMessage,
) -> Result<(), DepositError> {
    let unsent = |error| DepositError { error, sent: false };
    let mailbox = MailboxId::from_bytes(address.mailbox.mailbox_id);
    let sealed =
        seal_for_contact(message, key, &mailbox, &address.encryption_key).map_err(|error| {
            unsent(RelayError::new(
                RelayProblem::Failed,
                format!("seal the message: {error}"),
            ))
        })?;
    let target = relay_target(&address.mailbox.relay_address, address.mailbox.relay_pin);
    let mut connection = MailboxConnection::open(&target, mailbox, RELAY_LOOPBACK)
        .await
        .map_err(unsent)?;
    connection
        .deposit(&sealed)
        .await
        .map_err(|error| DepositError { error, sent: true })?;
    Ok(())
}
