//! The stages of a sync pass that run once per shared space: sealing, the space handshake with
//! the coordinator, the exchange of the spaces that are not idle, apply, acknowledgement,
//! stability, compaction, and the status of each space.
//!
//! The personal space keeps the pass in `service.rs`. A shared space joins the pass while its
//! row is active and holds a charter, and leaves it when the space closes.

use super::host::SyncHost;
use super::status::{HeldView, SyncPhase, SyncState, SyncStatusView};
use super::transport::PairedTransport;
use super::{ApplyMark, KeyRelease, MAX_FORK_RECOVERIES, RuntimeState, Session, acquire, blocking};
use crate::client::{ClientSession, Exchange, Exchanged, PeerIds};
use crate::now_ms;
use crate::outbox::Outbox;
use crate::quarantine::{PullSkips, Quarantine};
use crate::records::{RecordExchange, RecordLink};
use crate::spaces;
use crate::writer::ActiveWriter;
use ganbaru_handoff::pairing::PairingManager;
use ganbaru_handoff::protocol::MAX_SYNC_SPACES;
use ganbaru_sync::{AuthorizationView, SpaceContext, compaction_limit, local};
use ganbaru_sync_contracts::{Digest32, Seq, SpaceId, VersionVector, WriterId};
use sqlx::SqlitePool;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

#[cfg(all(desktop, any(test, feature = "test-support")))]
mod founding;
#[cfg(test)]
mod tests;

#[cfg(all(desktop, any(test, feature = "test-support")))]
pub(super) use founding::SharedSpaceRequest;
#[cfg(all(desktop, any(test, feature = "test-support")))]
pub use founding::install_shared_charter;

/// How often a space whose operation lanes are in step with the coordinator still exchanges
/// authorization records, which the head digest does not cover.
const IDLE_RECORD_INTERVAL: Duration = Duration::from_secs(15 * 60);

/// What a device knows of one shared space after a pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpaceStatus {
    pub space: SpaceId,
    /// Stored operations that wait to apply.
    pub waiting: usize,
    /// Stored operations that cannot be applied, by reason.
    pub held: HeldView,
    /// Changes of this device the anchor has not confirmed storing.
    pub unconfirmed: usize,
    /// When the oldest unconfirmed change was stored, in Unix milliseconds.
    pub oldest_unconfirmed_at_ms: Option<u64>,
    /// Superseded versions kept until the anchor confirms the changes that superseded them.
    pub displaced_versions: usize,
    /// When this device last exchanged the space with the coordinator, in Unix milliseconds.
    pub last_exchange_at_ms: Option<u64>,
    /// Whether the last space handshake found the operation lanes in step with the coordinator,
    /// `None` on the coordinator and while the coordinator has not answered for the space.
    pub in_step: Option<bool>,
    /// Whether the selected log of the space removed this device. Such a space seals,
    /// acknowledges, and exchanges no operation, and still exchanges authorization records.
    pub removed: bool,
    /// Why the last pass of the space stopped, when it did.
    pub problem: Option<String>,
}

impl SpaceStatus {
    fn new(space: SpaceId) -> Self {
        Self {
            space,
            waiting: 0,
            held: HeldView::default(),
            unconfirmed: 0,
            oldest_unconfirmed_at_ms: None,
            displaced_versions: 0,
            last_exchange_at_ms: None,
            in_step: None,
            removed: false,
            problem: None,
        }
    }
}

/// The selected head of a log: its epoch, revision, and entry hash.
type LogHead = (u32, u64, Digest32);

fn log_head(view: &AuthorizationView) -> LogHead {
    (view.epoch, view.revision, view.entry_hash)
}

/// What the status of a space was last read at.
#[derive(Clone, PartialEq, Eq)]
struct StatusMark {
    stored: VersionVector,
    records: u64,
}

/// State one service run keeps of one shared space between passes.
struct SpaceState {
    writer: Option<ActiveWriter>,
    /// Captures a seal of this space left in place.
    stalled_captures: Option<u64>,
    applied: ApplyMark,
    /// The selected head of the parent log at the last apply. The operations of a bound space
    /// wait for the bind in the parent log, so a parent head that moved makes an apply due.
    parent_head: Option<LogHead>,
    /// The head of the active writer the coordinator last confirmed holding.
    confirmed: Option<(WriterId, Seq)>,
    pull_skips: PullSkips,
    /// Record exchange cursors and windows of this space.
    records: RecordExchange,
    /// The record store total and the time of the last record exchange with the coordinator.
    record_exchange: Option<(u64, Instant)>,
    status_mark: Option<StatusMark>,
    status: SpaceStatus,
}

impl SpaceState {
    fn new(space: SpaceId, records: &RecordExchange) -> Self {
        Self {
            writer: None,
            stalled_captures: None,
            applied: ApplyMark::default(),
            parent_head: None,
            confirmed: None,
            pull_skips: PullSkips::default(),
            records: records.for_space(),
            record_exchange: None,
            status_mark: None,
            status: SpaceStatus::new(space),
        }
    }

    /// Whether the record exchange of an idle space is due: the record store changed since the
    /// last one, or [`IDLE_RECORD_INTERVAL`] passed.
    fn records_due(&self, records: u64) -> bool {
        self.record_exchange
            .is_none_or(|(total, at)| total != records || at.elapsed() >= IDLE_RECORD_INTERVAL)
    }
}

/// The coordinator a linked device reached in this pass.
pub(super) struct CoordinatorLink<'a> {
    pub(super) transport: PairedTransport,
    pub(super) ids: &'a PeerIds,
    /// The coordinator's device id.
    pub(super) device_id: String,
}

/// What one pass of one space did.
#[derive(Default)]
struct SpaceOutcome {
    /// Whether another pass should follow at once.
    more: bool,
    /// Whether an apply ran.
    applied: bool,
}

/// What a space looks like before its exchange.
struct SpaceHead {
    view: Option<AuthorizationView>,
    stored: VersionVector,
    records: u64,
}

/// The shared spaces of one service run.
#[derive(Default)]
pub(super) struct Spaces {
    states: BTreeMap<SpaceId, SpaceState>,
    /// Which shared space runs stability and compaction in the next pass.
    turn: usize,
    /// Captures the seals of the last pass left in the vault.
    leftover: u64,
}

/// A session of the shared space `ctx` over the pool of the vault session `personal`.
fn shared_session<'a, H: SyncHost>(
    personal: &Session<'a, H>,
    ctx: SpaceContext,
) -> Result<Session<'a, H>, String> {
    let files = personal.files.clone();
    Ok(Session {
        host: personal.host,
        pool: personal.pool.clone(),
        engine: personal.host.engine()?,
        space_files: files.space(&ctx.space),
        files,
        keys: personal.keys.clone(),
        ctx,
        key_release: KeyRelease::Request,
    })
}

async fn read_head<H: SyncHost>(session: &Session<'_, H>) -> Result<SpaceHead, String> {
    let mut conn = acquire(&session.pool).await?;
    let view = session
        .engine
        .authorization(&mut conn, &session.ctx)
        .await
        .map_err(|error| format!("read sync authorization: {error}"))?;
    let stored = session
        .engine
        .stored_vector(&mut conn, &session.ctx)
        .await
        .map_err(|error| format!("read sync log: {error}"))?;
    let records = session
        .engine
        .authorization_totals(&mut conn, &session.ctx)
        .await
        .map_err(|error| format!("read authorization storage: {error}"))?
        .envelopes;
    Ok(SpaceHead {
        view,
        stored,
        records,
    })
}

/// Whether this device's own state of a space shows `peer` in it: the selected log enrolls the
/// peer and has not removed it, or, before the device holds any log of the space, the charter
/// names the peer as the anchor. The space handshake names a space to a peer only then, so it
/// tells the peer nothing about spaces it is not in.
async fn shows_peer<H: SyncHost>(
    session: &Session<'_, H>,
    view: Option<&AuthorizationView>,
    peer: &str,
) -> Result<bool, String> {
    if let Some(view) = view {
        return Ok(crate::hub::log_refusal(view, peer).is_none());
    }
    let mut conn = acquire(&session.pool).await?;
    Ok(session
        .engine
        .charter(&mut conn, &session.ctx)
        .await
        .map_err(|error| format!("read sync charter: {error}"))?
        .is_some_and(|charter| charter.charter.anchor_device_id == peer))
}

impl Spaces {
    /// Whether the run holds a shared space, which the long poll of the personal space does
    /// not cover.
    pub(super) fn any(&self) -> bool {
        !self.states.is_empty()
    }

    /// The active shared spaces of the vault in space id order. The state of a space that is
    /// no longer among them is dropped, so a closed space stops, and a new space starts with
    /// fresh state.
    async fn contexts(
        &mut self,
        pool: &SqlitePool,
        vault_id: &str,
        records: &RecordExchange,
    ) -> Result<Vec<SpaceContext>, String> {
        let personal = SpaceId::personal(vault_id);
        let contexts: Vec<SpaceContext> = {
            let mut conn = acquire(pool).await?;
            local::space_contexts(&mut conn, vault_id)
                .await
                .map_err(|error| format!("read sync spaces: {error}"))?
        }
        .into_iter()
        .filter(|ctx| ctx.space != personal)
        .collect();
        self.states
            .retain(|space, _| contexts.iter().any(|ctx| ctx.space == *space));
        for ctx in &contexts {
            self.states
                .entry(ctx.space)
                .or_insert_with(|| SpaceState::new(ctx.space, records));
        }
        Ok(contexts)
    }

    /// Seals the pending captures of every shared space. The engine seals one space per call,
    /// and an apply of any space stops on captures no seal drained, so the shared spaces seal
    /// right after the personal one. A space that fails keeps its captures and reports why.
    /// `before_personal` counts the captures of the vault before the personal seal of this
    /// pass: when it differs from what the last pass left, captures arrived, so every space
    /// seals even if the personal seal brought the count back to where it was.
    pub(super) async fn seal<H: SyncHost>(
        &mut self,
        personal: &Session<'_, H>,
        records: &RecordExchange,
        before_personal: u64,
    ) -> Result<(), String> {
        let contexts = self
            .contexts(&personal.pool, &personal.files.vault_id, records)
            .await?;
        if before_personal != self.leftover {
            for state in self.states.values_mut() {
                state.stalled_captures = None;
            }
        }
        for ctx in contexts {
            let Some(state) = self.states.get_mut(&ctx.space) else {
                continue;
            };
            state.status.problem = None;
            if state.status.removed {
                continue;
            }
            let session = shared_session(personal, ctx)?;
            if let Err(error) = session
                .seal_pending(&mut state.writer, &mut state.stalled_captures)
                .await
            {
                eprintln!("sync: seal space {}: {error}", session.ctx.space.to_hex());
                state.status.problem = Some(error);
            }
        }
        // Captures are not attributed to a space before they seal, so what every seal left
        // behind counts against each space.
        let remaining = personal.pending_captures().await?;
        self.leftover = remaining;
        for state in self.states.values_mut() {
            state.stalled_captures = (remaining > 0).then_some(remaining);
        }
        Ok(())
    }

    /// Runs the per-space stages after the personal space finished its own: on a linked device
    /// that reached its coordinator, one space handshake and the exchange of every answered
    /// space that is not idle; then apply and acknowledgement of every space, stability and
    /// compaction of the space whose turn it is, and the status of each space, which `runtime`
    /// keeps and `view` summarizes. A space that fails reports why and leaves the others and
    /// the pass running, and never changes what the personal space waits for. Returns whether
    /// a space needs another pass at once.
    pub(super) async fn run<H: SyncHost>(
        &mut self,
        personal: &Session<'_, H>,
        manager: &PairingManager,
        link: Option<CoordinatorLink<'_>>,
        records: &RecordExchange,
        runtime: &RuntimeState,
        view: &mut SyncStatusView,
    ) -> Result<bool, String> {
        let contexts = self
            .contexts(&personal.pool, &personal.files.vault_id, records)
            .await?;
        if contexts.is_empty() {
            runtime.set_space_statuses(Vec::new());
            return Ok(false);
        }
        let own_device_id = manager.device_id()?;
        let parent_head = read_head(personal).await?.view.as_ref().map(log_head);
        let answered = match &link {
            None => BTreeMap::new(),
            Some(link) => {
                let offer = offer(personal, &contexts, &link.device_id).await?;
                for (space, error) in offer.unreadable {
                    eprintln!("sync: space {}: {error}", space.to_hex());
                    if let Some(state) = self.states.get_mut(&space) {
                        state.status.problem = Some(error);
                    }
                }
                handshake(offer.spaces, link).await
            }
        };
        let turn = self.turn % contexts.len();
        self.turn = turn + 1;
        let mut more = false;
        let mut applied = false;
        for (index, ctx) in contexts.into_iter().enumerate() {
            let Some(state) = self.states.get_mut(&ctx.space) else {
                continue;
            };
            let space = ctx.space;
            let session = shared_session(personal, ctx)?;
            let pass = SpacePass {
                session: &session,
                own_device_id: &own_device_id,
                parent_head,
                link: link.as_ref(),
                in_step: answered.get(&space).copied(),
                turn: index == turn,
                runtime,
            };
            state.status.in_step = pass.in_step;
            match pass.run(state).await {
                Ok(outcome) => {
                    more |= outcome.more;
                    applied |= outcome.applied;
                }
                Err(error) => {
                    eprintln!("sync: space {}: {error}", space.to_hex());
                    state.status.problem = Some(error);
                }
            }
        }
        if applied {
            personal.repair_notes().await;
        }
        let statuses: Vec<SpaceStatus> = self
            .states
            .values()
            .map(|state| state.status.clone())
            .collect();
        summarize(view, &statuses);
        runtime.set_space_statuses(statuses);
        Ok(more)
    }
}

/// What a space handshake names to a peer.
#[derive(Default)]
struct Offer {
    /// The spaces whose own state shows the peer in them, each with this device's head digest.
    spaces: BTreeMap<SpaceId, Option<String>>,
    /// The spaces whose state could not be read, with why. They are not named.
    unreadable: BTreeMap<SpaceId, String>,
}

/// The offer of the spaces among `contexts` to `peer`. A space that cannot be read is left out
/// and does not keep the others from being named.
async fn offer<H: SyncHost>(
    personal: &Session<'_, H>,
    contexts: &[SpaceContext],
    peer: &str,
) -> Result<Offer, String> {
    let mut offer = Offer::default();
    for ctx in contexts {
        let session = shared_session(personal, ctx.clone())?;
        let named = async {
            let head = read_head(&session).await?;
            Ok::<_, String>(
                shows_peer(&session, head.view.as_ref(), peer)
                    .await?
                    .then(|| spaces::head_digest(&ctx.space, head.view.as_ref(), &head.stored)),
            )
        };
        match named.await {
            Ok(Some(digest)) => {
                offer.spaces.insert(ctx.space, Some(digest));
            }
            Ok(None) => {}
            Err(error) => {
                offer.unreadable.insert(ctx.space, error);
            }
        }
    }
    Ok(offer)
}

/// Runs the space handshake with the coordinator for the spaces `offered` names, in requests
/// of at most [`MAX_SYNC_SPACES`] spaces. Returns the spaces the coordinator answered, with
/// whether the operation lanes are in step. A request that fails leaves the spaces the
/// earlier ones answered.
async fn handshake(
    offered: BTreeMap<SpaceId, Option<String>>,
    link: &CoordinatorLink<'_>,
) -> BTreeMap<SpaceId, bool> {
    let offered: Vec<(SpaceId, Option<String>)> = offered.into_iter().collect();
    let mut answered = BTreeMap::new();
    for chunk in offered.chunks(MAX_SYNC_SPACES) {
        let chunk: BTreeMap<SpaceId, Option<String>> = chunk.iter().cloned().collect();
        match spaces::handshake(&link.transport, &link.ids.device_id, &chunk).await {
            Ok(peers) => answered.extend(peers.into_iter().map(|peer| (peer.space, peer.in_step))),
            Err(error) => {
                eprintln!("sync: space handshake: {error}");
                break;
            }
        }
    }
    answered
}

/// Adds the counts of the shared spaces to the summary the status surface shows, and reports
/// the problem of a space while nothing else is reported.
fn summarize(view: &mut SyncStatusView, statuses: &[SpaceStatus]) {
    for status in statuses {
        view.waiting += status.waiting;
        view.held.newer_format += status.held.newer_format;
        view.held.newer_manifest += status.held.newer_manifest;
        view.held.invalid += status.held.invalid;
        view.unconfirmed += status.unconfirmed;
        view.oldest_unconfirmed_at_ms = match (
            view.oldest_unconfirmed_at_ms,
            status.oldest_unconfirmed_at_ms,
        ) {
            (Some(left), Some(right)) => Some(left.min(right)),
            (left, right) => left.or(right),
        };
        view.displaced_versions += status.displaced_versions;
    }
    if view.state() == SyncState::Idle
        && let Some(problem) = statuses.iter().find_map(|status| status.problem.as_ref())
    {
        view.set_phase(SyncPhase::error(problem.clone(), None));
    }
}

/// One pass of one shared space.
struct SpacePass<'a, 's, H: SyncHost> {
    session: &'a Session<'s, H>,
    own_device_id: &'a str,
    parent_head: Option<LogHead>,
    link: Option<&'a CoordinatorLink<'a>>,
    /// The coordinator's answer for the space in this pass's handshake.
    in_step: Option<bool>,
    /// Whether the space runs stability and compaction in this pass.
    turn: bool,
    runtime: &'a RuntimeState,
}

impl<H: SyncHost> SpacePass<'_, '_, H> {
    async fn run(&self, state: &mut SpaceState) -> Result<SpaceOutcome, String> {
        let session = self.session;
        let mut outcome = SpaceOutcome::default();
        let head = read_head(session).await?;
        state.status.removed = self.removed(&head);
        if !state.status.removed {
            session.ensure_writer(&mut state.writer).await?;
        }
        let mut exchanged = false;
        if let (Some(link), Some(in_step)) = (self.link, self.in_step) {
            if state.status.removed || (in_step && self.idle(state, &head).await?) {
                if state.records_due(head.records) {
                    self.exchange_records(state, link).await?;
                    exchanged = true;
                }
            } else {
                // An exchange the coordinator refuses still exchanged records first, which is
                // how a device learns that the space removed it.
                let done = self.exchange(state, link).await;
                state.status.removed = self.removed(&read_head(session).await?);
                if !state.status.removed {
                    outcome.more |= done?;
                }
                exchanged = true;
            }
        }
        outcome.applied = self.apply_if_due(state).await?;
        if !state.status.removed {
            let acknowledged = session.acknowledge(&mut state.writer).await?;
            if acknowledged.sealed_ops > 0 && self.link.is_some() && self.in_step.is_some() {
                // The coordinator learns of the acknowledgement on the next exchange.
                outcome.more = true;
            }
            if self.turn {
                outcome.more |= self.compact(state).await?;
            }
        }
        self.refresh_status(state, exchanged || outcome.applied)
            .await?;
        Ok(outcome)
    }

    /// Whether the selected log at `head` removed this device.
    fn removed(&self, head: &SpaceHead) -> bool {
        head.view
            .as_ref()
            .is_some_and(|view| crate::hub::removes_device(view, self.own_device_id))
    }

    /// Whether the space needs no operation exchange once the handshake found it in step: its
    /// last seal left no capture behind, no stored operation waits to apply, an apply is not
    /// due, and its outbox holds no proposal.
    async fn idle(&self, state: &SpaceState, head: &SpaceHead) -> Result<bool, String> {
        if state.stalled_captures.is_some()
            || state.status_mark.is_none()
            || state.status.waiting > 0
            || self.apply_due(state, head).await?
        {
            return Ok(false);
        }
        let path = self.session.space_files.outbox_path();
        blocking(move || {
            Ok(Outbox::load(&path)?
                .entries()
                .iter()
                .all(|entry| !entry.pending()))
        })
        .await
    }

    async fn apply_due(&self, state: &SpaceState, head: &SpaceHead) -> Result<bool, String> {
        let pending = self.session.pending_captures().await?;
        Ok(state.applied.due(&head.stored, head.records, pending)
            || state.parent_head != self.parent_head)
    }

    /// Applies the stored operations of the space once its log grew, its record store or the
    /// parent's selected head changed, or captures changed since an apply stopped on them.
    /// Returns whether an apply ran.
    async fn apply_if_due(&self, state: &mut SpaceState) -> Result<bool, String> {
        let head = read_head(self.session).await?;
        if !self.apply_due(state, &head).await? {
            return Ok(false);
        }
        let applied = self.session.apply_ready(&mut state.writer).await?;
        self.session.report(applied.tables, &applied.notices).await;
        state.applied = ApplyMark {
            stored: Some(head.stored),
            records: head.records,
            blocked_at: applied.blocked_at,
        };
        state.parent_head = self.parent_head;
        Ok(true)
    }

    fn client<'c>(
        &'c self,
        state: &'c SpaceState,
        link: &'c CoordinatorLink<'_>,
        ids: &'c PeerIds,
        own_writers: &'c BTreeSet<WriterId>,
        quarantined: &'c BTreeSet<String>,
    ) -> ClientSession<'c, PairedTransport> {
        ClientSession {
            transport: &link.transport,
            ids,
            engine: &self.session.engine,
            pool: &self.session.pool,
            ctx: &self.session.ctx,
            writer: state.writer.as_ref().map(ActiveWriter::id),
            own_writers,
            quarantined,
            pull_skips: Some(&state.pull_skips),
            max_bytes: crate::client::MAX_EXCHANGE_BYTES,
            listening: &[],
            records: Some(RecordLink {
                state: &state.records,
                peer: &link.device_id,
            }),
        }
    }

    fn ids(&self, link: &CoordinatorLink<'_>) -> PeerIds {
        PeerIds {
            space_id: self.session.ctx.space.to_hex(),
            vault_id: link.ids.vault_id.clone(),
            device_id: link.ids.device_id.clone(),
        }
    }

    async fn quarantine(&self) -> Result<Quarantine, String> {
        let path = self.session.files.quarantine_path();
        blocking(move || Quarantine::load(&path)).await
    }

    async fn record_total(&self) -> Result<u64, String> {
        Ok(read_head(self.session).await?.records)
    }

    /// Exchanges authorization records alone, for a space whose operation lanes are in step or
    /// whose log removed this device.
    async fn exchange_records(
        &self,
        state: &mut SpaceState,
        link: &CoordinatorLink<'_>,
    ) -> Result<(), String> {
        let quarantine = self.quarantine().await?;
        let ids = self.ids(link);
        let own_writers = BTreeSet::new();
        self.client(state, link, &ids, &own_writers, quarantine.devices())
            .exchange_records_only()
            .await?;
        state.record_exchange = Some((self.record_total().await?, Instant::now()));
        Ok(())
    }

    /// Exchanges operations and records with the coordinator, re-sealing after a fork of this
    /// installation's chain. Returns whether the exchange stopped at its byte bound.
    async fn exchange(
        &self,
        state: &mut SpaceState,
        link: &CoordinatorLink<'_>,
    ) -> Result<bool, String> {
        let session = self.session;
        let quarantine = self.quarantine().await?;
        let ids = self.ids(link);
        for _ in 0..MAX_FORK_RECOVERIES {
            let own_writers = state
                .writer
                .as_ref()
                .map(ActiveWriter::own_writers)
                .unwrap_or_default();
            let exchange = self
                .client(state, link, &ids, &own_writers, quarantine.devices())
                .exchange()
                .await?;
            match exchange {
                Exchange::Done(done) => {
                    state.record_exchange = Some((self.record_total().await?, Instant::now()));
                    return self.finish_exchange(state, link, done).await;
                }
                Exchange::UnprovenFork(fork) => {
                    return Err(format!(
                        "the coordinator claims writer {} forked and shows no signed operation \
                         for it",
                        fork.writer.to_hex()
                    ));
                }
                Exchange::Fork(fork) => {
                    if !session.recover_fork(&mut state.writer, fork).await? {
                        return Err(
                            "recovering a forked writer waits for the person key".to_string()
                        );
                    }
                    state.applied = ApplyMark::default();
                }
            }
        }
        Err("sync fork recovery did not settle".to_string())
    }

    async fn finish_exchange(
        &self,
        state: &mut SpaceState,
        link: &CoordinatorLink<'_>,
        done: Exchanged,
    ) -> Result<bool, String> {
        let session = self.session;
        state.status.last_exchange_at_ms = Some(now_ms()?);
        {
            let mut conn = acquire(&session.pool).await?;
            session
                .engine
                .record_stable(&mut conn, &session.ctx, &done.stable)
                .await
                .map_err(|error| format!("record sync stability: {error}"))?;
            crate::client::record_anchor_marks(
                &session.engine,
                &mut conn,
                &session.ctx,
                self.own_device_id,
                &link.device_id,
                &done.hub,
            )
            .await
            .map_err(|error| format!("record anchor marks: {error}"))?;
        }
        if done.confirmed.is_some() {
            state.confirmed = done.confirmed;
        }
        if done.bootstrap_required {
            return Err(done.problem.unwrap_or_else(|| {
                "the hub no longer holds operations this device lacks".to_string()
            }));
        }
        match done.problem {
            Some(problem) => Err(problem),
            None => Ok(done.more),
        }
    }

    /// Runs stability and compaction of the space. The device that anchors the space computes
    /// stability over its counted devices and, on a desktop, publishes it for the hub; any
    /// other device compacts below the stable vector the coordinator last reported, with its
    /// own writers capped at the confirmed head. Returns whether bodies below the limit
    /// remain.
    async fn compact(&self, state: &SpaceState) -> Result<bool, String> {
        let session = self.session;
        let mut conn = acquire(&session.pool).await?;
        let anchors = session
            .engine
            .authorization(&mut conn, &session.ctx)
            .await
            .map_err(|error| format!("read sync authorization: {error}"))?
            .is_some_and(|view| view.anchor_device_id == self.own_device_id);
        let limit = if anchors {
            let devices = session
                .engine
                .counted_devices(&mut conn, &session.ctx, self.own_device_id)
                .await
                .map_err(|error| format!("read the sync counted set: {error}"))?;
            let stable = session
                .engine
                .stability(&mut conn, &session.ctx, &devices, now_ms()?)
                .await
                .map_err(|error| format!("compute sync stability: {error}"))?
                .stable;
            #[cfg(desktop)]
            self.runtime
                .stability
                .publish(session.ctx.space, stable.clone());
            stable
        } else {
            let stable = session
                .engine
                .stable_vector(&mut conn, &session.ctx)
                .await
                .map_err(|error| format!("read sync stability: {error}"))?;
            let own_writers = state
                .writer
                .as_ref()
                .map(ActiveWriter::own_writers)
                .unwrap_or_default();
            compaction_limit(&stable, &own_writers, state.confirmed)
        };
        #[cfg(mobile)]
        let _ = self.runtime;
        Ok(session
            .engine
            .compact(&mut conn, &session.ctx, &limit)
            .await
            .map_err(|error| format!("compact sync log: {error}"))?
            .more)
    }

    /// Reads the counts of the space when the pass changed it, its log or record store moved
    /// since the last reading, or it was never read.
    async fn refresh_status(&self, state: &mut SpaceState, changed: bool) -> Result<(), String> {
        let head = read_head(self.session).await?;
        let mark = StatusMark {
            stored: head.stored,
            records: head.records,
        };
        if !changed && state.status_mark.as_ref() == Some(&mark) {
            return Ok(());
        }
        let status = {
            let mut conn = acquire(&self.session.pool).await?;
            self.session
                .engine
                .status(&mut conn, &self.session.ctx)
                .await
                .map_err(|error| format!("read sync status: {error}"))?
        };
        state.status.waiting = status.waiting;
        state.status.held = HeldView {
            newer_format: status.held.newer_format,
            newer_manifest: status.held.newer_manifest,
            invalid: status.held.invalid,
        };
        state.status.unconfirmed = status.unconfirmed;
        state.status.oldest_unconfirmed_at_ms = status.oldest_unconfirmed_ms;
        state.status.displaced_versions = status.displaced;
        state.status_mark = Some(mark);
        Ok(())
    }
}
