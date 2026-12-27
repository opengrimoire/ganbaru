//! The stages of a sync pass that run once per shared space: sealing, key maintenance, the
//! space handshake with each peer the pass reached (the coordinator, the anchor server, and the
//! desktops that anchor a shared space),
//! asset transfer by reach and the exchange of the spaces that are not idle, the relay pass,
//! apply, proposals, acknowledgement, and the status of each space. A shared space is never
//! compacted, see [`ganbaru_sync::Engine::compact_with`], so its pass computes no stability.
//!
//! The personal space keeps the pass in `service.rs`. A shared space joins the pass while its
//! row is active and holds a charter, and leaves it when the space closes.

#[cfg(desktop)]
use super::ProposalRequest;
use super::host::SyncHost;
use super::relay_pass::relay_step;
use super::status::{HeldView, RelayDeliveryView, SyncPhase, SyncState, SyncStatusView};
use super::transport::{MemberTransport, PairedTransport};
use super::{ApplyMark, KeyRelease, MAX_FORK_RECOVERIES, RuntimeState, Session, acquire, blocking};
use crate::anchor_link::ServerTransport;
use crate::assets::{AssetMemory, AssetSession, AssetStore, AssetTransfer, MAX_ASSET_PASS_BYTES};
use crate::client::{ClientSession, Exchange, Exchanged, PeerIds, SyncTransport};
use crate::now_ms;
use crate::outbox::{Outbox, OutboxState};
use crate::peers::admission::fingerprint_hex;
use crate::peers::book::PeerBook;
use crate::quarantine::{PullSkips, Quarantine};
use crate::records::{RecordExchange, RecordLink};
#[cfg(desktop)]
use crate::relay::RelayedProposal;
use crate::relay::{MAX_RELAYED_PROPOSAL_AGE_MS, ProposalRole, relay_timely};
use crate::spaces;
use crate::writer::ActiveWriter;
use ganbaru_sync::{AuthorizationView, PurgeRefusal, SpaceContext, local};
#[cfg(desktop)]
use ganbaru_sync_contracts::ProposalRejection;
use ganbaru_sync_contracts::{
    DeviceKind, Digest32, SignedProposal, SpaceId, VersionVector, WriterId,
};
use ganbaru_sync_network::pairing::PairingManager;
use ganbaru_sync_network::protocol::{ControlMessage, MAX_SYNC_SPACES};
use sqlx::SqlitePool;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
#[cfg(desktop)]
use tokio::sync::oneshot;

#[cfg(desktop)]
mod channel_admins;
mod child_anchors;
mod child_enrollment;
#[cfg(desktop)]
mod child_relay;
mod enrollment;
pub(super) use enrollment::certified_spaces;
#[cfg(desktop)]
mod follow_anchor;
#[cfg(desktop)]
mod founding;
#[cfg(desktop)]
mod name_relay;
#[cfg(test)]
mod tests;
mod transfer;

#[cfg(desktop)]
pub(super) use founding::{ChildOf, SharedSpaceRequest};
#[cfg(desktop)]
pub use name_relay::RelayNamingProblem;
pub use transfer::{MAX_TRANSFER_ENDPOINTS, TAKE_GRACE_MS, TransferProgress, TransferRequest};

/// How often a space whose operation lanes are in step with the coordinator still exchanges
/// authorization records, which the head digest does not cover.
const IDLE_RECORD_INTERVAL: Duration = Duration::from_secs(15 * 60);

/// How long a device waits before it asks the anchor of an idle space again where a child
/// anchor it cannot reach listens.
const CHILD_ANCHOR_RETRY: Duration = Duration::from_secs(60);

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
    /// When this device last exchanged the space's operations with a peer, in Unix
    /// milliseconds.
    pub last_exchange_at_ms: Option<u64>,
    /// Whether the last space handshakes found the operation lanes in step with every peer that
    /// answered for the space, `None` on a device no peer answered, such as the coordinator.
    pub in_step: Option<bool>,
    /// Whether the selected log of the space removed this device. Such a space seals,
    /// acknowledges, and exchanges no operation, and still exchanges authorization records.
    pub removed: bool,
    /// Whether the space is closed by its log or by a dropped bind. Such a space exchanges authorization
    /// records only and moves no file.
    pub closed: bool,
    /// Whether this device joined the space from a checkpoint and the anchor its log names has
    /// not yet confirmed the imported log. Such a space has no writer here and exchanges
    /// authorization records only.
    pub joining: bool,
    /// Whether this device's join of the space ended, see [`super::join::EndedSpaces`]. Such a
    /// space seals, exchanges, and serves nothing while every pass retries its purge.
    pub left: bool,
    /// Whether the log names as the space's anchor another desktop that this device knows no
    /// endpoint for: neither the peer book nor a joined invitation pinning the same device
    /// and certificate names one, as after the anchor moved to a device this one never met.
    /// Such a space reaches its anchor through no link, while a relay the space names still
    /// carries it.
    pub anchor_unreachable: bool,
    /// Why the last purge of a left space was refused, until a purge succeeds.
    pub purge_refusal: Option<PurgeRefusal>,
    /// What the last relay pass of the space moved, `None` while the space names no relay.
    pub relay: Option<RelayDeliveryView>,
    /// Why the space could not name the relay the personal space names, until an attempt
    /// succeeds. The space stays direct meanwhile.
    #[cfg(desktop)]
    pub relay_naming: Option<RelayNamingProblem>,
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
            closed: false,
            joining: false,
            left: false,
            anchor_unreachable: false,
            purge_refusal: None,
            relay: None,
            #[cfg(desktop)]
            relay_naming: None,
            problem: None,
        }
    }

    /// Keeps the first problem of a pass, which the stages after it would otherwise hide.
    fn report(&mut self, problem: String) {
        self.problem.get_or_insert(problem);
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
    pull_skips: PullSkips,
    /// Record exchange cursors and windows of this space.
    records: RecordExchange,
    /// What the space remembers of each peer it exchanges with, by the peer's device id.
    peers: BTreeMap<String, PeerState>,
    status_mark: Option<StatusMark>,
    /// Where naming the sharer's relay on the space stands.
    #[cfg(desktop)]
    naming: name_relay::RelayNaming,
    /// The space's relay while passes leave it alone.
    relay_hold: crate::relay::RelayHold,
    /// Whether this run classified the space's operations held for a newer version again.
    held_released: bool,
    status: SpaceStatus,
}

impl SpaceState {
    fn new(space: SpaceId, records: &RecordExchange) -> Self {
        Self {
            writer: None,
            stalled_captures: None,
            applied: ApplyMark::default(),
            parent_head: None,
            pull_skips: PullSkips::default(),
            records: records.for_space(),
            peers: BTreeMap::new(),
            status_mark: None,
            #[cfg(desktop)]
            naming: name_relay::RelayNaming::default(),
            relay_hold: crate::relay::RelayHold::default(),
            held_released: false,
            status: SpaceStatus::new(space),
        }
    }

    fn peer(&mut self, device_id: &str) -> &mut PeerState {
        self.peers.entry(device_id.to_string()).or_default()
    }
}

/// What one space remembers of one peer between passes.
#[derive(Default)]
struct PeerState {
    /// The record store total and the time of the last record exchange with the peer.
    record_exchange: Option<(u64, Instant)>,
    /// Which files the peer holds, lacked, or refused.
    assets: AssetMemory,
    /// What the peer reported storing when it anchors the space and this pass left this device
    /// current with it, empty when the lanes were already in step. Cleared at the start of
    /// each pass, so only an exchange of the same pass vouches for it.
    anchor_stored: Option<VersionVector>,
    /// The endpoints this device last named to the peer, which anchors the space, and when that
    /// exchange ran; see [`SpacePass::child_contact_due`].
    child_contact: Option<(Vec<String>, Instant)>,
}

impl PeerState {
    /// Whether the record exchange of an idle space is due: the record store changed since the
    /// last one, or [`IDLE_RECORD_INTERVAL`] passed.
    fn records_due(&self, records: u64) -> bool {
        self.record_exchange
            .is_none_or(|(total, at)| total != records || at.elapsed() >= IDLE_RECORD_INTERVAL)
    }
}

/// How a link reaches its peer.
pub(super) enum LinkTransport {
    /// The coordinator this device is paired with.
    Coordinator(PairedTransport),
    /// The anchor server the personal log names, which serves the shared spaces that enroll it.
    Server(ServerTransport),
    /// A desktop that anchors a shared space and is neither the coordinator nor this device,
    /// dialed at the endpoints the peer book holds for it and pinned to the certificate the
    /// space's selected log enrolled.
    Member(MemberTransport),
}

impl SyncTransport for LinkTransport {
    async fn request(&self, message: ControlMessage) -> Result<ControlMessage, String> {
        match self {
            Self::Coordinator(transport) => transport.request(message).await,
            Self::Server(transport) => transport.request(message).await,
            Self::Member(transport) => transport.request(message).await,
        }
    }
}

/// The device id and certificate fingerprint of each live desktop that anchors one of the
/// shared spaces in `views` that holds `own_device_id` live, other than this device and the
/// devices in `enrolled`.
fn shared_anchors(
    views: &[AuthorizationView],
    own_device_id: &str,
    enrolled: &BTreeSet<String>,
) -> BTreeSet<(String, String)> {
    views
        .iter()
        .filter(|view| crate::hub::log_refusal(view, own_device_id).is_none())
        .filter(|view| {
            view.anchor_device_id != own_device_id && !enrolled.contains(&view.anchor_device_id)
        })
        .filter_map(|view| {
            view.devices
                .iter()
                .find(|device| {
                    device.device_id == view.anchor_device_id
                        && device.removed_revision.is_none()
                        && device.kind == DeviceKind::Desktop
                })
                .map(|device| {
                    (
                        device.device_id.clone(),
                        fingerprint_hex(&device.tls_fingerprint),
                    )
                })
        })
        .collect()
}

/// The links [`shared_anchor_links`] made, and the anchors it could not link.
#[derive(Default)]
pub(super) struct SharedAnchorLinks {
    pub(super) links: Vec<SpaceLink>,
    /// The device ids of the anchors no peer book entry, joined invitation, or transfer hint
    /// names an endpoint for, see [`SpaceStatus::anchor_unreachable`].
    pub(super) unreachable: BTreeSet<String>,
}

/// Links to the desktops that anchor a shared space this device is live in, to the desktops
/// that founded a child space one of those spaces binds, and to the taking desktop an ownership
/// transfer of a space this device anchors names, one per device and certificate, leaving out
/// this device and the devices in `enrolled`, which the pass already reaches. An anchor is dialed
/// at the endpoints the peer book holds for it, which keeps the person's own devices, or else at
/// the endpoints of a joined invitation whose anchor has the same device id and certificate
/// fingerprint as the log's anchor, the rule the join itself dials by, or else at the endpoints
/// of the space's transfer hint while the hinted desktop anchors the space or holds the admin
/// role this anchor offered it, or else at the endpoints a parent's anchor last reported for a
/// child anchor, or that this device's own hubs, `heard`, took from a child anchor's hellos of a
/// parent this device anchors, see [`child_anchors`]; an anchor none names is not enrolled and is
/// returned as unreachable. The space handshake then names to each link only the spaces whose
/// state shows that peer, so the anchor of one space learns nothing of the others.
pub(super) async fn shared_anchor_links<H: SyncHost>(
    personal: &Session<'_, H>,
    manager: &PairingManager,
    own_device_id: &str,
    (enrolled, heard): (&BTreeSet<String>, &crate::hub::child_anchors::ChildAnchors),
) -> Result<SharedAnchorLinks, String> {
    let personal_space = personal.ctx.space;
    let views = {
        let mut conn = acquire(&personal.pool).await?;
        let contexts = local::space_contexts(&mut conn, &personal.files.vault_id)
            .await
            .map_err(|error| format!("read sync spaces: {error}"))?;
        let mut views = Vec::new();
        for ctx in contexts.iter().filter(|ctx| ctx.space != personal_space) {
            let view = personal
                .engine
                .authorization(&mut conn, ctx)
                .await
                .map_err(|error| format!("read sync authorization: {error}"))?;
            views.extend(view.map(|view| (ctx.space, view)));
        }
        views
    };
    let hinted = transfer_targets(personal, &views, own_device_id, enrolled).await;
    let founders = child_anchors::founders_of(personal, &views, own_device_id, enrolled).await?;
    let spaces: Vec<SpaceId> = views.iter().map(|(space, _)| *space).collect();
    let views: Vec<AuthorizationView> = views.into_iter().map(|(_, view)| view).collect();
    let mut anchors = shared_anchors(&views, own_device_id, enrolled);
    anchors.extend(hinted.keys().cloned());
    anchors.extend(founders);
    if anchors.is_empty() {
        return Ok(SharedAnchorLinks::default());
    }
    let path = personal.files.peers_path();
    let book = blocking(move || {
        Ok(PeerBook::load(&path)
            .map(|book| book.endpoints().clone())
            .unwrap_or_default())
    })
    .await?;
    let invited = invited_anchor_endpoints(&personal.pool).await?;
    let reported = child_anchors::reported(personal, &spaces, (heard, own_device_id)).await;
    let mut result = SharedAnchorLinks::default();
    for (device_id, fingerprint) in anchors {
        let mut endpoints = book.endpoints(&device_id);
        let key = (device_id.clone(), fingerprint.clone());
        if endpoints.is_empty() {
            endpoints = invited.get(&key).cloned().unwrap_or_default();
        }
        if endpoints.is_empty() {
            endpoints = hinted.get(&key).cloned().unwrap_or_default();
        }
        if endpoints.is_empty() {
            endpoints = reported.get(&key.0).cloned().unwrap_or_default();
        }
        if endpoints.is_empty() {
            result.unreachable.insert(device_id);
            continue;
        }
        result.links.push(member_link(
            personal,
            manager,
            own_device_id,
            device_id,
            (endpoints, fingerprint),
        ));
    }
    Ok(result)
}

/// A link to the member listener of `device_id`, dialed at `endpoints` and pinned to
/// `fingerprint`, the hex of the certificate fingerprint its enrollment recorded.
pub(super) fn member_link<H: SyncHost>(
    personal: &Session<'_, H>,
    manager: &PairingManager,
    own_device_id: &str,
    device_id: String,
    (endpoints, fingerprint): (Vec<String>, String),
) -> SpaceLink {
    SpaceLink {
        transport: LinkTransport::Member(MemberTransport {
            manager: manager.clone(),
            device_id: device_id.clone(),
            endpoints,
            fingerprint,
            dialer: personal.host.dialer(),
        }),
        ids: PeerIds {
            vault_id: personal.files.vault_id.clone(),
            space_id: personal.ctx.space.to_hex(),
            device_id: own_device_id.to_string(),
        },
        device_id,
    }
}

/// The desktops an ownership transfer hint of a space in `views` names, with the endpoints it
/// keeps, by device id and certificate fingerprint: the desktop that took a space from this
/// device, and, while this device anchors the space, the desktop it offered the space to. The
/// devices in `enrolled` are left out. A hint that cannot be read is reported and skipped.
async fn transfer_targets<H: SyncHost>(
    personal: &Session<'_, H>,
    views: &[(SpaceId, AuthorizationView)],
    own_device_id: &str,
    enrolled: &BTreeSet<String>,
) -> BTreeMap<(String, String), Vec<String>> {
    let mut targets = BTreeMap::new();
    for (space, view) in views {
        let path = personal.files.space(space).transfer_hint_path();
        let hint = match blocking(move || transfer::read_hint(&path)).await {
            Ok(Some(hint)) => hint,
            Ok(None) => continue,
            Err(error) => {
                eprintln!("sync: space {}: {error}", space.to_hex());
                continue;
            }
        };
        if !enrolled.contains(&hint.device_id)
            && !hint.endpoints.is_empty()
            && crate::hub::log_refusal(view, own_device_id).is_none()
            && transfer::hinted_target(view, own_device_id, &hint)
        {
            targets.insert((hint.device_id, hint.fingerprint), hint.endpoints);
        }
    }
    targets
}

/// The dialable endpoints each joined invitation names for its anchor, by the anchor's device
/// id and certificate fingerprint, so an anchor is dialed there only while the log names the
/// identity the invitation pinned.
async fn invited_anchor_endpoints(
    pool: &SqlitePool,
) -> Result<BTreeMap<(String, String), Vec<String>>, String> {
    let stored = super::join::load_records(pool).await?;
    let mut endpoints = BTreeMap::new();
    for record in stored.joins.values() {
        if !matches!(
            record.status,
            ganbaru_collaboration::JoinStatus::Joined { .. }
        ) {
            continue;
        }
        let Some(received) = stored.inbox.get(&record.invitation) else {
            continue;
        };
        let anchor = &received.invitation.invitation.anchor;
        let dialable = super::join::dialable(&anchor.endpoints);
        if !dialable.is_empty() {
            endpoints.insert(
                (
                    anchor.device_id.clone(),
                    fingerprint_hex(&anchor.tls_fingerprint),
                ),
                dialable,
            );
        }
    }
    Ok(endpoints)
}

/// A peer this device reached in this pass: the coordinator, the anchor server, or a desktop
/// that anchors a shared space. A shared space exchanges with no other peer.
pub(super) struct SpaceLink {
    pub(super) transport: LinkTransport,
    /// The vault and this device's ids; each space presents its own space id.
    pub(super) ids: PeerIds,
    /// The peer's device id.
    pub(super) device_id: String,
}

/// What the personal pass hands the pass over shared spaces besides its links.
pub(super) struct RunOptions<'a> {
    /// Whether the shared spaces this device anchors may sequence entries in this pass.
    pub(super) may_sequence: bool,
    /// Whether the spaces run their relay step, which a paused sync skips.
    pub(super) relay: bool,
    pub(super) records: &'a RecordExchange,
    /// The anchors [`shared_anchor_links`] could not link.
    pub(super) unreachable_anchors: &'a BTreeSet<String>,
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
    /// Captures the seals of the last pass left in the vault, or `None` when captures may have
    /// arrived between them, so the next pass seals again.
    leftover: Option<u64>,
    /// The held roots and settled binds the last seal saw.
    bind_mark: Option<BindMark>,
    /// When each child space this device asks to enroll in may be asked again.
    child_backoff: child_enrollment::ChildBackoff,
}

/// What decides where held or bound captures may seal: the roots this device holds back and
/// the binds that settled. A change means captures a stalled space could not seal may now seal
/// in some space, without the count of captures changing. The hold times are summed along with
/// the count, so a release and a later hold between two seals still move the mark. The sum is
/// a heuristic: two different hold sets can collide on it, which only delays sealing the
/// stalled captures until the next local write moves the capture count.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct BindMark {
    held_roots: i64,
    held_since: i64,
    settled_binds: i64,
}

impl BindMark {
    /// Reads the mark of the vault behind `pool`.
    async fn read(pool: &SqlitePool) -> Result<Self, String> {
        let (held_roots, held_since, settled_binds): (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM sync_held_roots),
                    (SELECT COALESCE(SUM(held_at_ms % 1000000007), 0) FROM sync_held_roots),
                    (SELECT COUNT(*) FROM sync_binds WHERE outcome <> 'pending')",
        )
        .fetch_one(pool)
        .await
        .map_err(|error| format!("read held roots and settled binds: {error}"))?;
        Ok(Self {
            held_roots,
            held_since,
            settled_binds,
        })
    }
}

/// How many scopes are being bound and how many are bound. A change means the sharing state a
/// scope reads as moved.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct ScopeMark {
    pending: i64,
    active: i64,
}

impl ScopeMark {
    /// Reads the mark of the vault behind `pool`.
    pub(super) async fn read(pool: &SqlitePool) -> Result<Self, String> {
        let (pending, active): (i64, i64) = sqlx::query_as(
            "SELECT COUNT(*) FILTER (WHERE state = 'pending'),
                    COUNT(*) FILTER (WHERE state = 'active')
             FROM sync_scopes",
        )
        .fetch_one(pool)
        .await
        .map_err(|error| format!("read the scopes: {error}"))?;
        Ok(Self { pending, active })
    }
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

    /// Captures the seals of the last pass left in the vault, or `None` when unknown.
    pub(super) fn leftover(&self) -> Option<u64> {
        self.leftover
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

    /// Records why the purge of the left `space` was refused, or clears it once a purge went
    /// through. A space this pass does not track is ignored.
    pub(super) fn purge_refused(&mut self, space: SpaceId, refusal: Option<PurgeRefusal>) {
        if let Some(state) = self.states.get_mut(&space) {
            state.status.purge_refusal = refusal;
        }
    }

    /// Seals the pending captures of every shared space. The engine seals one space per call,
    /// and an apply of any space stops on captures no seal drained, so the shared spaces seal
    /// right after the personal one. A space that fails keeps its captures and reports why.
    /// `before_personal` counts the captures of the vault before the personal seal of this
    /// pass: when it differs from what the last pass left, captures arrived, so every space
    /// seals even if the personal seal brought the count back to where it was. A bind that
    /// settled or a hold that was taken or released since the last seal also lets every space
    /// seal, since it moves captures between spaces without changing their count.
    ///
    /// `left_by_personal` counts the captures the personal seal left. The spaces seal in separate
    /// transactions, so a capture can arrive between two of them after the seal of its own space.
    /// Returns whether what is left is known to be refused by every space: the last seal left
    /// nothing, or no shared space consumed or saw anything the personal seal did not leave.
    pub(super) async fn seal<H: SyncHost>(
        &mut self,
        personal: &Session<'_, H>,
        records: &RecordExchange,
        before_personal: u64,
        left_by_personal: u64,
    ) -> Result<bool, String> {
        let contexts = self
            .contexts(&personal.pool, &personal.files.vault_id, records)
            .await?;
        let bind_mark = BindMark::read(&personal.pool).await?;
        let binds_moved = self.bind_mark.replace(bind_mark) != Some(bind_mark);
        if binds_moved || self.leftover != Some(before_personal) {
            for state in self.states.values_mut() {
                state.stalled_captures = None;
            }
        }
        let ended = super::join::load_ended_spaces(
            &personal.pool,
            &personal.engine,
            &personal.files.vault_id,
            &personal.host.device_id()?,
        )
        .await?;
        let mut held_back = BTreeSet::new();
        let mut left = left_by_personal;
        let mut settled = true;
        for ctx in contexts {
            let Some(state) = self.states.get_mut(&ctx.space) else {
                continue;
            };
            state.status.problem = None;
            state.status.left = ended.contains(&ctx.space);
            if state.status.removed || state.status.left {
                continue;
            }
            let session = shared_session(personal, ctx)?;
            // A joining space keeps its captures until the anchor confirms the join, and seals
            // them on the first pass after, so it is never marked stalled.
            match session.joining().await {
                Ok(true) => {
                    held_back.insert(session.ctx.space);
                    state.stalled_captures = None;
                    continue;
                }
                Ok(false) => {}
                Err(error) => {
                    state.status.problem = Some(error);
                    continue;
                }
            }
            match session
                .seal_pending(&mut state.writer, &mut state.stalled_captures)
                .await
            {
                Ok(sealed) => {
                    settled &= sealed.consumed == 0 && sealed.left == left_by_personal;
                    left = sealed.left;
                }
                Err(error) => {
                    eprintln!("sync: seal space {}: {error}", session.ctx.space.to_hex());
                    state.status.problem = Some(error);
                }
            }
        }
        // Captures are not attributed to a space before they seal, so what every seal left
        // behind counts against each space that sealed.
        let settled = settled || left == 0;
        self.leftover = settled.then_some(left);
        if !settled {
            return Ok(false);
        }
        for (space, state) in &mut self.states {
            if !held_back.contains(space) {
                state.stalled_captures = (left > 0).then_some(left);
            }
        }
        Ok(true)
    }

    /// Runs the per-space stages after the personal space finished its own: for each peer in
    /// `links`, one space handshake and the exchange of every answered space that is not idle,
    /// with the files each space reaches; then the relay pass, apply, proposals, and
    /// acknowledgement of every space, and the status of each space, which `runtime` keeps and
    /// `view` summarizes. A space that fails reports why and leaves the others and the pass
    /// running, and never changes what the personal space waits for. Returns whether a space
    /// needs another pass at once.
    pub(super) async fn run<H: SyncHost>(
        &mut self,
        personal: &Session<'_, H>,
        manager: &PairingManager,
        links: &[SpaceLink],
        options: RunOptions<'_>,
        runtime: &RuntimeState,
        view: &mut SyncStatusView,
    ) -> Result<bool, String> {
        // A request this device proves installs the charter of its space, which joins the
        // contexts below. A failed enrollment step never stops the pass.
        if let Err(error) = enrollment::prove(personal, manager).await {
            eprintln!("sync: prove a device enrollment: {error}");
        }
        let mut contexts = self
            .contexts(&personal.pool, &personal.files.vault_id, options.records)
            .await?;
        let own_device_id = manager.device_id()?;
        // A space whose join ended is named to no peer and moves nothing while its purge is
        // pending; its status still reports it, with why a purge was refused.
        let ended = super::join::load_ended_spaces(
            &personal.pool,
            &personal.engine,
            &personal.files.vault_id,
            &own_device_id,
        )
        .await?;
        for (space, state) in &mut self.states {
            state.status.left = ended.contains(space);
        }
        contexts.retain(|ctx| !ended.contains(&ctx.space));
        if contexts.is_empty() {
            #[cfg(desktop)]
            for request in runtime.take_founding_requests(|request| request.child_of.is_some()) {
                let _ = request
                    .reply
                    .send(Err("this device holds no shared space".to_string()));
            }
            refuse_unknown_proposals(personal, runtime, &BTreeSet::new());
            #[cfg(desktop)]
            for request in runtime.take_child_relay_requests() {
                request.refuse();
            }
            runtime.set_space_statuses(
                self.states
                    .values()
                    .map(|state| state.status.clone())
                    .collect(),
            );
            return Ok(false);
        }
        if let Err(error) = enrollment::issue(personal, &own_device_id, &contexts).await {
            eprintln!("sync: issue device enrollments: {error}");
        }
        let personal_view = read_head(personal).await?.view;
        let parent_head = personal_view.as_ref().map(log_head);
        let assets = personal.host.asset_store(&personal.files.vault_id)?;
        let mut answered = Vec::with_capacity(links.len());
        for link in links {
            let offer = offer(personal, &contexts, &link.device_id).await?;
            for (space, error) in offer.unreadable {
                eprintln!("sync: space {}: {error}", space.to_hex());
                if let Some(state) = self.states.get_mut(&space) {
                    state.status.report(error);
                }
            }
            answered.push(handshake(offer.spaces, link).await);
        }
        let known: BTreeSet<SpaceId> = contexts.iter().map(|ctx| ctx.space).collect();
        let founded_parents = {
            let mut conn = acquire(&personal.pool).await?;
            child_anchors::founded_parents(&mut conn, &contexts, &own_device_id).await?
        };
        let listening = if founded_parents.is_empty() {
            Vec::new()
        } else {
            personal.host.serve_members().await
        };
        let mut more = false;
        let mut applied = false;
        let mut relay_silent = false;
        // The spaces whose pass found them ready to sequence, which a child space founded in
        // this pass may bind in.
        #[cfg(desktop)]
        let mut sequencing = BTreeSet::new();
        let held = contexts.clone();
        // Relay child enrollment steps are answered before the spaces' passes, so a proposal one
        // admits is sequenced by its child's pass below, and an upload reads the log the last
        // pass left.
        #[cfg(desktop)]
        self.serve_child_relay(
            personal,
            manager,
            runtime,
            &child_relay::Serving {
                held: &held,
                own_device_id: &own_device_id,
                may_sequence: options.may_sequence,
            },
        )
        .await;
        for ctx in contexts {
            let Some(state) = self.states.get_mut(&ctx.space) else {
                continue;
            };
            let space = ctx.space;
            let session = shared_session(personal, ctx)?;
            let mut pass = SpacePass {
                session: &session,
                personal,
                manager,
                own_device_id: &own_device_id,
                parent_head,
                personal_view: personal_view.as_ref(),
                links,
                answers: answered
                    .iter()
                    .map(|answers| answers.get(&space).copied())
                    .collect(),
                assets: &assets,
                may_sequence: options.may_sequence,
                relay: options.relay,
                relay_silent,
                unreachable_anchors: options.unreachable_anchors,
                listening: if founded_parents.contains(&space) {
                    &listening
                } else {
                    &[]
                },
                runtime,
            };
            state.status.in_step = pass.in_step();
            // The space, child enrollment, and founding steps are boxed so `Spaces::run` does not
            // hold their futures inline, see `crate::authority`.
            let ran = Box::pin(pass.run(state)).await;
            relay_silent = pass.relay_silent;
            match ran {
                Ok(outcome) => {
                    more |= outcome.more;
                    applied |= outcome.applied;
                    #[cfg(desktop)]
                    if pass.may_sequence && pass.moves_operations(state) {
                        sequencing.insert(space);
                    }
                }
                Err(error) => {
                    eprintln!("sync: space {}: {error}", space.to_hex());
                    state.status.report(error);
                }
            }
        }
        // A child the parent's log binds is enrolled in after the parent's pass applied what its
        // anchor holds, and a child imported here joins the contexts of the next pass.
        match Box::pin(child_enrollment::run(
            personal,
            manager,
            links,
            options.records,
            runtime,
            &held,
            &ended.lost,
            &mut self.child_backoff,
        ))
        .await
        {
            Ok(imported) => more |= imported,
            Err(error) => eprintln!("sync: enroll in child spaces: {error}"),
        }
        #[cfg(desktop)]
        {
            let children = runtime.take_founding_requests(|request| request.child_of.is_some());
            if !children.is_empty() {
                // The next pass applies the binds and names the relay on the children founded
                // here.
                more |= Box::pin(self.found_children(
                    personal,
                    manager,
                    options.records,
                    &sequencing,
                    children,
                ))
                .await;
            }
        }
        refuse_unknown_proposals(personal, runtime, &known);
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
    link: &SpaceLink,
) -> BTreeMap<SpaceId, bool> {
    if offered.is_empty() {
        return BTreeMap::new();
    }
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

/// Answers the queued proposals of a space that is neither the personal space nor one of the
/// `known` shared spaces of this pass, and the queued checkpoint uploads of any space that is not
/// one of them. A request of a known space that arrived after its turn waits for the next pass,
/// and the personal space sequences its own proposals.
fn refuse_unknown_proposals<H: SyncHost>(
    personal: &Session<'_, H>,
    runtime: &RuntimeState,
    known: &BTreeSet<SpaceId>,
) {
    #[cfg(desktop)]
    for request in runtime
        .take_proposal_requests(|space| unknown_proposal_space(space, &personal.ctx.space, known))
    {
        let _ = request.reply.send(Ok(Err(ProposalRejection::NotAnchor)));
    }
    #[cfg(desktop)]
    for request in runtime.take_checkpoint_uploads(|space| !known.contains(space)) {
        let _ = request.reply.send(Err(
            "this device holds no shared space to upload from".to_string()
        ));
    }
    #[cfg(mobile)]
    let _ = (personal, runtime, known);
}

/// Whether a proposal naming `space` has no pass to sequence it: it names neither `personal`
/// nor one of the `known` shared spaces.
#[cfg(desktop)]
fn unknown_proposal_space(space: &SpaceId, personal: &SpaceId, known: &BTreeSet<SpaceId>) -> bool {
    space != personal && !known.contains(space)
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
    #[cfg_attr(mobile, allow(dead_code))]
    personal: &'a Session<'s, H>,
    #[cfg_attr(mobile, allow(dead_code))]
    manager: &'a PairingManager,
    own_device_id: &'a str,
    parent_head: Option<LogHead>,
    /// The selected log of the personal space, read once before the shared spaces pass.
    #[cfg_attr(mobile, allow(dead_code))]
    personal_view: Option<&'a AuthorizationView>,
    links: &'a [SpaceLink],
    /// Each link's answer for the space in this pass's handshake, in the order of `links`.
    answers: Vec<Option<bool>>,
    assets: &'a Arc<dyn AssetStore>,
    /// Whether the space may sequence entries when this device anchors it.
    may_sequence: bool,
    /// Whether the space runs its relay step.
    relay: bool,
    /// Whether naming the relay found it unreachable in this pass, so no further space dials it
    /// for that.
    #[cfg_attr(mobile, allow(dead_code))]
    relay_silent: bool,
    /// The anchors of shared spaces that no link reaches for want of an endpoint.
    unreachable_anchors: &'a BTreeSet<String>,
    /// Where this device listens, named in the space's hellos while it anchors a child space
    /// it founded under the space, and empty otherwise.
    listening: &'a [String],
    runtime: &'a RuntimeState,
}

impl<H: SyncHost> SpacePass<'_, '_, H> {
    /// Whether every link that answered for the space found it in step, `None` when none did.
    fn in_step(&self) -> Option<bool> {
        self.answers
            .iter()
            .flatten()
            .copied()
            .reduce(|left, right| left && right)
    }

    /// The links that answered for the space, with whether each found it in step.
    fn answered(&self) -> impl Iterator<Item = (&SpaceLink, bool)> {
        self.links
            .iter()
            .zip(&self.answers)
            .filter_map(|(link, answer)| answer.map(|in_step| (link, in_step)))
    }

    async fn run(&mut self, state: &mut SpaceState) -> Result<SpaceOutcome, String> {
        let session = self.session;
        let mut outcome = SpaceOutcome::default();
        let head = read_head(session).await?;
        let records_before = head.records;
        if !state.held_released {
            match session.release_held().await {
                Ok(_) => state.held_released = true,
                Err(error) => state.status.report(error),
            }
        }
        state.status.removed = self.removed(&head);
        // A closure the records brought counts before an apply writes it to the derived state.
        state.status.closed = self.closed().await?
            || head
                .view
                .as_ref()
                .is_some_and(|view| view.closed_revision.is_some());
        state.status.joining = self.joining().await?;
        state.status.anchor_unreachable = head
            .view
            .as_ref()
            .is_some_and(|view| self.unreachable_anchors.contains(&view.anchor_device_id));
        if !state.status.removed && !state.status.joining {
            session.ensure_writer(&mut state.writer).await?;
        }
        for peer in state.peers.values_mut() {
            peer.anchor_stored = None;
        }
        #[cfg(desktop)]
        if self.may_sequence && self.moves_operations(state) {
            self.may_sequence = self.restore_ready(state).await?;
        }
        #[cfg(desktop)]
        if self.moves_operations(state)
            && let Err(error) = self.nominate_for_space().await
        {
            state
                .status
                .report(format!("follow the personal anchor: {error}"));
        }
        if self.moves_operations(state) {
            match session
                .maintain_space_keys(&mut state.writer, self.may_sequence)
                .await
            {
                Ok(sealed) => outcome.more |= sealed && !self.links.is_empty(),
                Err(error) => state.status.report(format!("maintain space keys: {error}")),
            }
        }
        #[cfg(desktop)]
        {
            outcome.more |= self.name_relay(state).await? && !self.links.is_empty();
        }
        let mut exchanged = false;
        for (link, in_step) in self.answered() {
            if self.moves_operations(state)
                && let Err(error) = self.upload(state, link).await
            {
                // Operations that name files the peer lacks would wait for them there.
                state.status.report(error);
                continue;
            }
            let head = read_head(session).await?;
            if !self.moves_operations(state)
                || (in_step
                    && self.idle(state, &head).await?
                    && !self.child_contact_due(state, link, &head).await?)
            {
                if self.moves_operations(state)
                    && head
                        .view
                        .as_ref()
                        .is_some_and(|view| view.anchor_device_id == link.device_id)
                {
                    // Lanes in step with the anchor leave nothing it stores that this device
                    // lacks.
                    state.peer(&link.device_id).anchor_stored = Some(VersionVector::new());
                }
                if state.peer(&link.device_id).records_due(head.records) {
                    self.exchange_records(state, link).await?;
                    exchanged = true;
                }
            } else {
                // An exchange the peer refuses still exchanged records first, which is how a
                // device learns that the space removed it.
                let done = self.exchange(state, link).await;
                state.status.removed = self.removed(&read_head(session).await?);
                if !state.status.removed {
                    outcome.more |= done?;
                }
                exchanged = true;
            }
        }
        #[cfg(desktop)]
        let mut relayed = Vec::new();
        // The proposals the outbox held when this pass offered them to the relay.
        let mut offered = None;
        // A paused pass keeps the last relay status.
        if !self.moves_operations(state) {
            state.status.relay = None;
            #[cfg(desktop)]
            state
                .naming
                .set(name_relay::RelayNaming::Due, &mut state.status);
        } else if self.relay {
            // An outbox that cannot be read stops its proposals alone, not records and removals.
            let role = match self.relay_proposals().await {
                Ok((role, waiting)) => {
                    offered = waiting;
                    role
                }
                Err(error) => {
                    state
                        .status
                        .report(format!("follow the proposal outbox: {error}"));
                    ProposalRole::Idle
                }
            };
            let previous = state.status.relay.as_ref();
            let step = relay_step(
                session,
                &state.records,
                &state.writer,
                previous,
                &mut state.relay_hold,
                role,
            )
            .await;
            #[cfg(desktop)]
            relayed.extend(step.proposals);
            exchanged |= step.status.is_some();
            outcome.more |= step.more;
            state.status.relay = step.status;
        }
        outcome.applied = self.apply_if_due(state).await?;
        if self.moves_operations(state) {
            match self.forward_enrollments(state).await {
                Ok(sealed) => outcome.more |= sealed && !self.links.is_empty(),
                Err(error) => state
                    .status
                    .report(format!("forward device enrollments: {error}")),
            }
        }
        if self.moves_operations(state) {
            match self.waiting_proposals().await {
                // What the outbox gained since the relay step goes to the relay on the next pass.
                Ok(waiting) => {
                    outcome.more |= state.status.relay.is_some()
                        && offered
                            .as_ref()
                            .is_some_and(|offered| !waiting.is_subset(offered));
                }
                Err(error) => state
                    .status
                    .report(format!("follow the proposal outbox: {error}")),
            }
            // The exchange and the apply may have moved the anchor, so the outbox goes to the
            // anchor the log names now.
            let head = read_head(session).await?;
            let anchor = head
                .view
                .as_ref()
                .map(|view| view.anchor_device_id.as_str());
            for (link, _) in self.answered() {
                outcome.more |= self.download(state, link).await;
                if anchor == Some(link.device_id.as_str()) {
                    session
                        .replay_outbox(&link.transport, &self.ids(link), &link.device_id)
                        .await;
                }
            }
            // After the replay, so a proposal that meets its anchor again is sent once more.
            if offered.is_some() && state.status.relay.is_some() {
                match self.lapse_proposals().await {
                    Ok(0) => {}
                    Ok(lapsed) => state.status.report(format!(
                        "changes to this space that expired before its owner's desktop answered \
                         them: {lapsed}"
                    )),
                    Err(error) => state
                        .status
                        .report(format!("expire old proposals: {error}")),
                }
            }
        }
        #[cfg(desktop)]
        {
            // Members learn of the new records from this device's links or from the relay.
            let reaches_members = !self.links.is_empty() || state.status.relay.is_some();
            outcome.more |= self.sequence_proposals(state, relayed).await? && reaches_members;
            self.upload_joiner_checkpoints(state).await;
            if self.moves_operations(state) {
                match self.take_from_old_anchor(state).await {
                    Ok(sealed) => outcome.more |= sealed,
                    Err(error) => state.status.report(error),
                }
            }
            match self.run_transfer(state).await {
                Ok(sealed) => outcome.more |= sealed,
                Err(error) => state
                    .status
                    .report(format!("transfer ownership of the space: {error}")),
            }
            match self.run_channel_admins(state).await {
                Ok(sealed) => outcome.more |= sealed,
                Err(error) => state
                    .status
                    .report(format!("move the channel between its admins: {error}")),
            }
            match self.maintain_people(state).await {
                Ok(sealed) => outcome.more |= sealed,
                Err(error) => state.status.report(error),
            }
        }
        if !state.status.removed {
            let acknowledged = session.acknowledge(&mut state.writer).await?;
            if acknowledged.sealed_ops > 0 && self.in_step().is_some() {
                // The peers learn of the acknowledgement on the next exchange.
                outcome.more = true;
            }
        }
        // A sequenced or received admission changes who the space admits, which the
        // collaboration lists show.
        if read_head(session).await?.records != records_before {
            self.runtime.note_collaboration_change();
        }
        self.refresh_status(state, exchanged || outcome.applied)
            .await?;
        Ok(outcome)
    }

    /// Whether this desktop may sequence the space after checking its own writer record against
    /// the space's log, as the personal space checks its own: an anchor whose database holds
    /// less of the space's log than it sealed sequences nothing while the members push back
    /// what it lost, then continues the log in a new epoch. The personal space's readiness
    /// never stands in for this check, since each space's records restore on their own.
    #[cfg(desktop)]
    async fn restore_ready(&self, state: &mut SpaceState) -> Result<bool, String> {
        let session = self.session;
        // Members that can return the log: the peers of this pass, or the devices enrolled with
        // this coordinator, or the clients of a server.
        let members_reachable = !self.links.is_empty()
            || session.host.is_server()
            || !self
                .manager
                .enrolled_peers_for(&session.files.vault_id)?
                .is_empty();
        let ready = super::ServiceState::writer_anchor_ready(
            session,
            self.manager,
            &mut state.writer,
            members_reachable,
        )
        .await?;
        if !ready {
            state.status.report(
                "the database holds less of this space's authorization log than this anchor \
                 sealed, so the space sequences nothing until its members return it"
                    .to_string(),
            );
        }
        Ok(ready)
    }

    /// Whether the space moves operations, keys, and files in this pass: its log has not
    /// removed this device, no dropped bind closed it, and its join is confirmed.
    fn moves_operations(&self, state: &SpaceState) -> bool {
        !state.status.removed && !state.status.closed && !state.status.joining
    }

    async fn joining(&self) -> Result<bool, String> {
        self.session.joining().await
    }

    async fn closed(&self) -> Result<bool, String> {
        let mut conn = acquire(&self.session.pool).await?;
        self.session
            .engine
            .space_suspended(&mut conn, self.session.ctx.space)
            .await
            .map_err(|error| format!("read whether the space is closed: {error}"))
    }

    fn asset_session<'c>(
        &'c self,
        link: &'c SpaceLink,
        ids: &'c PeerIds,
    ) -> AssetSession<'c, LinkTransport> {
        AssetSession {
            transport: &link.transport,
            ids,
            engine: &self.session.engine,
            pool: &self.session.pool,
            store: self.assets,
            max_bytes: MAX_ASSET_PASS_BYTES,
        }
    }

    /// Uploads the files the space reaches that this device holds and the peer lacks, before
    /// the operations that name them.
    async fn upload(&self, state: &mut SpaceState, link: &SpaceLink) -> Result<(), String> {
        let ids = self.ids(link);
        let mut transfer = AssetTransfer::default();
        self.asset_session(link, &ids)
            .upload(&mut state.peer(&link.device_id).assets, &mut transfer)
            .await
            .map_err(|error| format!("upload files to {}: {error}", link.device_id))?;
        if let Some(problem) = transfer.problem {
            state.status.report(problem);
        }
        Ok(())
    }

    /// Downloads the files the space reaches that this device lacks and the peer holds, once
    /// the operations that name them applied. Returns whether files remain to move.
    async fn download(&self, state: &mut SpaceState, link: &SpaceLink) -> bool {
        let ids = self.ids(link);
        let mut transfer = AssetTransfer::default();
        if let Err(error) = self
            .asset_session(link, &ids)
            .download(&mut state.peer(&link.device_id).assets, &mut transfer)
            .await
        {
            state
                .status
                .report(format!("download files from {}: {error}", link.device_id));
            return false;
        }
        if let Some(problem) = transfer.problem {
            state.status.report(problem);
        }
        transfer.more
    }

    /// Answers the queued relay checkpoint uploads of this space. A space that does not move
    /// operations here refuses them, and the space reports an upload that failed.
    #[cfg(desktop)]
    async fn upload_joiner_checkpoints(&self, state: &mut SpaceState) {
        let space = self.session.ctx.space;
        for request in self
            .runtime
            .take_checkpoint_uploads(|wanted| *wanted == space)
        {
            let outcome = if self.moves_operations(state) {
                super::checkpoint_upload::upload_joiner_checkpoint(
                    self.session,
                    &state.writer,
                    self.own_device_id,
                    &request.device_id,
                )
                .await
            } else {
                Err("the space is paused, closed, or removed here".to_string())
            };
            if let Err(error) = &outcome {
                state
                    .status
                    .report(format!("send a copy to a joining device: {error}"));
            }
            let _ = request.reply.send(outcome);
        }
    }

    /// The proposals that wait for the anchor, after following the selected chain with
    /// [`Outbox::prune`], so one whose entry came back over the relay settles with no link to the
    /// anchor.
    async fn waiting_proposals(&self) -> Result<BTreeSet<Digest32>, String> {
        let session = self.session;
        let path = session.space_files.outbox_path();
        let mut outbox = blocking(move || Outbox::load(&path)).await?;
        if outbox.entries().is_empty() {
            return Ok(BTreeSet::new());
        }
        let mut conn = acquire(&session.pool).await?;
        outbox
            .prune(&session.engine, &mut conn, &session.ctx)
            .await?;
        Ok(outbox.pending().iter().map(SignedProposal::hash).collect())
    }

    /// Lapses the proposals too old to travel over the relay. Returns how many lapsed ones the
    /// outbox holds that the person should still learn about, which is those no older than twice
    /// the bound, so the report does not outlast the change it is about.
    async fn lapse_proposals(&self) -> Result<usize, String> {
        let now = i64::try_from(now_ms()?).map_err(|_| "the clock is out of range".to_string())?;
        let path = self.session.space_files.outbox_path();
        blocking(move || {
            let mut outbox = Outbox::load(&path)?;
            outbox.lapse(|created| relay_timely(created, now))?;
            Ok(outbox
                .entries()
                .iter()
                .filter(|entry| matches!(entry.state, OutboxState::Lapsed))
                .filter(|entry| {
                    now.saturating_sub(entry.proposal.proposal.created_at_ms)
                        <= MAX_RELAYED_PROPOSAL_AGE_MS.saturating_mul(2)
                })
                .count())
        })
        .await
    }

    /// The part of the relay step in the proposal lane, and the proposals that wait while it
    /// deposits.
    async fn relay_proposals(&self) -> Result<(ProposalRole, Option<BTreeSet<Digest32>>), String> {
        let role = self.proposal_role().await?;
        let waiting = match role {
            ProposalRole::Deposit(_) => Some(self.waiting_proposals().await?),
            ProposalRole::Sequence | ProposalRole::Idle => None,
        };
        Ok((role, waiting))
    }

    /// What the relay step does with the proposal lane: the anchor sequences it while it may, and
    /// every other device deposits what its outbox holds.
    async fn proposal_role(&self) -> Result<ProposalRole, String> {
        let anchor = self.session.anchor_device_id().await?;
        if anchor.as_deref() != Some(self.own_device_id) {
            return Ok(ProposalRole::Deposit(
                self.session.space_files.outbox_path(),
            ));
        }
        Ok(if cfg!(desktop) && self.may_sequence {
            ProposalRole::Sequence
        } else {
            ProposalRole::Idle
        })
    }

    /// Sequences the queued proposals of the space, and after them the ones its relay served,
    /// when this device anchors it, may sequence, and the space moves operations, and refuses
    /// them otherwise. A relayed proposal passes the checks a queued one does and those that
    /// stand for the device a link authenticates, see [`crate::authority::origin_refusal`], and counts
    /// as handled whatever its answer is, since its depositor deposits it again while it waits.
    /// Returns whether an entry was sealed or the relay holds handled proposals to drop.
    #[cfg(desktop)]
    async fn sequence_proposals(
        &self,
        state: &mut SpaceState,
        relayed: Vec<RelayedProposal>,
    ) -> Result<bool, String> {
        let space = self.session.ctx.space;
        let mut requests = self
            .runtime
            .take_proposal_requests(|proposed| *proposed == space);
        if requests.is_empty() && relayed.is_empty() {
            return Ok(false);
        }
        if !self.moves_operations(state)
            || !self.may_sequence
            || !self.session.anchors_here(self.manager).await?
        {
            // A log that closed the space ends every proposal, which the outbox then drops, while
            // any other refusal waits for the chain or the anchor to move on.
            let closed_log = read_head(self.session)
                .await?
                .view
                .is_some_and(|view| view.closed_revision.is_some());
            let rejection = if closed_log {
                ProposalRejection::SpaceClosed
            } else {
                ProposalRejection::NotAnchor
            };
            for request in requests {
                let _ = request.reply.send(Ok(Err(rejection)));
            }
            return Ok(false);
        }
        let before = read_head(self.session).await?.records;
        let handled = !relayed.is_empty();
        for relayed in relayed {
            // Handled before sequencing, so no proposal that fails locally is served forever.
            state
                .records
                .handled_proposal(&relayed.relay, relayed.position);
            requests.push(ProposalRequest {
                origin: crate::service::ProposalOrigin::Relayed,
                proposal: relayed.proposal,
                reply: oneshot::channel().0,
            });
        }
        let requests = follow_anchor::refuse_carried_nominations(requests);
        let requests = self.answer_nominations(state, requests).await?;
        self.session
            .sequence_proposals(
                self.manager,
                &mut state.writer,
                requests,
                &VersionVector::new(),
            )
            .await;
        Ok(handled || read_head(self.session).await?.records != before)
    }

    /// Removes from the space a device that the parent's selected log removed,
    /// signed with this anchor's admin key, so a device removed from the personal space leaves
    /// every shared space it joined. One removal per pass, since the key epoch it opens seals
    /// before another entry may follow; a rejection that waits leaves it for a later pass.
    /// Returns whether a removal was sealed.
    #[cfg(desktop)]
    async fn cascade_removals(&self, active: &mut ActiveWriter) -> Result<bool, String> {
        let session = self.session;
        let removed = {
            let mut conn = acquire(&session.pool).await?;
            session
                .engine
                .removed_in_parent(&mut conn, &session.ctx)
                .await
                .map_err(|error| format!("read removals of the parent space: {error}"))?
        };
        let Some(device_id) = removed.first() else {
            return Ok(false);
        };
        let Some(view) = read_head(session).await?.view else {
            return Ok(false);
        };
        let own_role = view
            .devices
            .iter()
            .find(|device| device.device_id == self.own_device_id)
            .map(|device| &device.role);
        if !matches!(own_role, Some(ganbaru_sync_contracts::DeviceRole::Admin(_))) {
            return Ok(false);
        }
        let admin = session.admin_key().await?;
        if !crate::authority::is_admin(&view, self.own_device_id, &admin.public_key()) {
            return Ok(false);
        }
        let outcome = {
            let mut conn = acquire(&session.pool).await?;
            let now = now_ms()?;
            let proposal = crate::authority::propose(
                session.ctx.space,
                view.charter,
                &admin,
                crate::authority::remove_entry(device_id),
                now,
            )?;
            crate::authority::sequence(
                &session.engine,
                &mut conn,
                &session.ctx,
                &mut active.local(),
                &proposal,
                now,
            )
            .await?
        };
        session.record_commit(active).await?;
        match outcome {
            Ok(_) => Ok(true),
            Err(rejection) if !crate::outbox::is_final(rejection) => Ok(false),
            Err(rejection) => Err(format!(
                "remove a device the parent space removed: {rejection}"
            )),
        }
    }

    /// Removes the devices the parent removed, mirrors the parent's people into the
    /// space, and ends the grants whose end dates passed, when this device anchors the space,
    /// may sequence, and the space moves operations. Returns whether an entry was sealed or
    /// mirrored grants remain for the next pass.
    #[cfg(desktop)]
    async fn maintain_people(&self, state: &mut SpaceState) -> Result<bool, String> {
        let space = self.session.ctx.space;
        if state.status.closed {
            self.runtime.stopped(space);
        }
        if !self.moves_operations(state) || !self.may_sequence {
            return Ok(false);
        }
        if !self.session.anchors_here(self.manager).await? {
            // Only the anchor stops sharing, so a request that outlived the anchor's move ends.
            self.runtime.stopped(space);
            return Ok(false);
        }
        let Some(active) = state.writer.as_mut() else {
            return Ok(false);
        };
        if self.runtime.stopping(space) {
            return self.stop_sharing(active).await;
        }
        if self.cascade_removals(active).await? {
            return Ok(true);
        }
        let session = self.session;
        let outcome = {
            let mut conn = acquire(&session.pool).await?;
            crate::authority::maintain_people(
                &session.engine,
                &mut conn,
                &session.ctx,
                &mut active.local(),
                now_ms()?,
            )
            .await?
        };
        // The record must name what the step sealed, also when a rejection stopped it.
        session.record_commit(active).await?;
        match outcome {
            Ok(done) => Ok(!done.revisions.is_empty() || done.more),
            Err(rejection) => Err(format!("maintain the people of the space: {rejection}")),
        }
    }

    /// Takes one bounded step of stopping sharing the space, see
    /// [`ganbaru_sync::Engine::stop_sharing`]. Returns whether the service passes again: people
    /// remain, or the last one left and the mirror owes its next step.
    #[cfg(desktop)]
    async fn stop_sharing(&self, active: &mut ActiveWriter) -> Result<bool, String> {
        let session = self.session;
        let mut keys = crate::authority::RotatedDiscoveryKeys::generate()?;
        let outcome = {
            let mut conn = acquire(&session.pool).await?;
            // Boxed: the engine future is about 12 KB in debug builds, see `crate::authority`.
            Box::pin(session.engine.stop_sharing(
                &mut conn,
                &session.ctx,
                &mut active.local(),
                now_ms()?,
                &mut || keys.next_key(),
            ))
            .await
            .map_err(|error| format!("stop sharing the space: {error}"))?
        };
        // The record must name what the step sealed, also when a rejection stopped it.
        session.record_commit(active).await?;
        match outcome {
            Ok(ganbaru_sync::StopSharing::Stopped) => {
                self.runtime.stopped(session.ctx.space);
                Ok(true)
            }
            Ok(ganbaru_sync::StopSharing::Removing) => Ok(true),
            Err(rejection) => Err(format!("stop sharing the space: {rejection}")),
        }
    }

    /// Places the proven enrollment requests of the space, and the removals of this person's
    /// devices the personal log removed in a space another person owns, in its outbox when the
    /// selected log holds this device live. The next exchange carries them to the anchor; a
    /// desktop or server that anchors the space and may sequence sequences its outbox here,
    /// since no exchange reaches itself. The proposals this device requested wait while the
    /// space stops sharing, so a person invited after the stop is not removed with the people
    /// before it. Returns whether an entry was sealed.
    async fn forward_enrollments(&self, state: &mut SpaceState) -> Result<bool, String> {
        let Some(view) = read_head(self.session).await?.view else {
            return Ok(false);
        };
        if crate::hub::log_refusal(&view, self.own_device_id).is_some() {
            return Ok(false);
        }
        if let Some(personal) = self.personal_view {
            enrollment::forward(self.session, &view, personal).await?;
            enrollment::remove_dropped(self.session, &view, personal, self.own_device_id).await?;
        }
        #[cfg(desktop)]
        if !self.runtime.stopping(self.session.ctx.space) {
            let space = self.session.ctx.space;
            let requested = self.runtime.take_space_proposals(space);
            if !requested.is_empty() {
                let proposals = requested
                    .iter()
                    .map(|queued| queued.proposal.clone())
                    .collect();
                match enrollment::place_requested(self.session, &view, proposals).await {
                    Ok(outcomes) => {
                        for (queued, outcome) in requested.into_iter().zip(outcomes) {
                            let _ = queued.reply.send(outcome);
                        }
                    }
                    Err(error) => {
                        self.runtime.return_space_proposals(space, requested);
                        return Err(error);
                    }
                }
            }
        }
        #[cfg(desktop)]
        if self.may_sequence
            && view.anchor_device_id == self.own_device_id
            && let Some(active) = state.writer.as_mut()
        {
            return self
                .session
                .sequence_own_outbox(active, &VersionVector::new())
                .await;
        }
        #[cfg(not(desktop))]
        let _ = state;
        Ok(false)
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

    /// Whether an idle space still exchanges with `link`, the desktop that anchors it, for the
    /// endpoints of child anchors, which only a sync hello and a sync state carry: this device
    /// founded a child of the space and has not named where it listens to the anchor, named
    /// other endpoints, or named them [`IDLE_RECORD_INTERVAL`] ago, since the anchor keeps
    /// them in memory only; or the space binds a child whose founder no link reaches for want
    /// of an endpoint and [`CHILD_ANCHOR_RETRY`] passed since the last report.
    async fn child_contact_due(
        &self,
        state: &SpaceState,
        link: &SpaceLink,
        head: &SpaceHead,
    ) -> Result<bool, String> {
        if !head
            .view
            .as_ref()
            .is_some_and(|view| view.anchor_device_id == link.device_id)
        {
            return Ok(false);
        }
        let last = state
            .peers
            .get(&link.device_id)
            .and_then(|peer| peer.child_contact.as_ref());
        if !self.listening.is_empty()
            && last.is_none_or(|(named, at)| {
                named.as_slice() != self.listening || at.elapsed() >= IDLE_RECORD_INTERVAL
            })
        {
            return Ok(true);
        }
        if self.unreachable_anchors.is_empty()
            || last.is_some_and(|(_, at)| at.elapsed() < CHILD_ANCHOR_RETRY)
        {
            return Ok(false);
        }
        let mut conn = acquire(&self.session.pool).await?;
        Ok(local::bound_children(&mut conn, self.session.ctx.space)
            .await
            .map_err(|error| format!("read the children of the space: {error}"))?
            .iter()
            .filter_map(|child| child.anchor_device_id.as_ref())
            .any(|founder| self.unreachable_anchors.contains(founder)))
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
        link: &'c SpaceLink,
        ids: &'c PeerIds,
        own_writers: &'c BTreeSet<WriterId>,
        quarantined: &'c BTreeSet<String>,
    ) -> ClientSession<'c, LinkTransport> {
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
            listening: self.listening,
            records: Some(RecordLink {
                state: &state.records,
                peer: &link.device_id,
            }),
            // A shared space reaches other people's devices, which learn nothing of this build.
            build: None,
        }
    }

    fn ids(&self, link: &SpaceLink) -> PeerIds {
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
        link: &SpaceLink,
    ) -> Result<(), String> {
        let quarantine = self.quarantine().await?;
        let ids = self.ids(link);
        let own_writers = BTreeSet::new();
        self.client(state, link, &ids, &own_writers, quarantine.devices())
            .exchange_records_only()
            .await?;
        state.peer(&link.device_id).record_exchange =
            Some((self.record_total().await?, Instant::now()));
        Ok(())
    }

    /// Exchanges operations and records with the coordinator, re-sealing after a fork of this
    /// installation's chain. Returns whether the exchange stopped at its byte bound.
    async fn exchange(&self, state: &mut SpaceState, link: &SpaceLink) -> Result<bool, String> {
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
                    state.peer(&link.device_id).record_exchange =
                        Some((self.record_total().await?, Instant::now()));
                    return self.finish_exchange(state, link, *done).await;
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
        link: &SpaceLink,
        done: Exchanged,
    ) -> Result<bool, String> {
        let session = self.session;
        state.status.last_exchange_at_ms = Some(now_ms()?);
        if done.pulled > 0 {
            // Files the peer lacked may have arrived with the operations that name them.
            state.peer(&link.device_id).assets.hub_changed();
        }
        // Anchor marks mean something only from the anchor; another peer, such as the anchor
        // server, only holds operations.
        let view = read_head(session)
            .await?
            .view
            .filter(|view| view.anchor_device_id == link.device_id);
        let anchors = view.is_some();
        // Only the anchor reports where child anchors listen; a failure to keep the report
        // leaves the last one and never fails the exchange.
        if let Some(view) = &view
            && let Err(error) =
                child_anchors::keep_report(session.space_files.clone(), view, &done.members).await
        {
            eprintln!("sync: space {}: {error}", session.ctx.space.to_hex());
        }
        if anchors {
            state.peer(&link.device_id).child_contact =
                Some((self.listening.to_vec(), Instant::now()));
            let mut conn = acquire(&session.pool).await?;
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
        if anchors && done.problem.is_none() && !done.more && !done.bootstrap_required {
            state.peer(&link.device_id).anchor_stored = Some(done.hub.clone());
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
