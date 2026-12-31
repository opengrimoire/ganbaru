//! The hub side of sync. The coordinator stores what enrolled devices push, serves what they pull,
//! and answers long polls when its log grows. Its own service applies what the hub stores.

pub(crate) mod child_anchors;
pub(crate) mod child_enroll;

use super::assets::{
    ASSET_REFUSED, ASSET_UNAVAILABLE, AssetStore, AssetStoreError, INVALID_ASSET,
    STALE_STAGING_AGE, StagedAsset, blocking, partition_present, write_staged,
};
use super::checkpoint::{
    BuiltCheckpoint, CHECKPOINT_RESTART, CHECKPOINT_UNAVAILABLE, HubCheckpoints,
    JoinerCheckpointRefusal, joiner_checkpoint,
};
use super::records::{self, RecordExchange};
use super::version_gaps::ServedVersionGaps;
use super::wire::{
    asset_from_wire, asset_key, bytes_from_wire, bytes_to_wire, forked_to_wire, hash_from_wire,
    hash_to_wire, ops_from_wire, ops_to_wire, proposed_to_wire, vector_from_wire, vector_to_wire,
    writer_from_wire,
};
use crate::peer_builds::HubBuildNotes;
use crate::peer_reach::HubContactNotes;
use ganbaru_sync::assets::AssetRef;
use ganbaru_sync::{
    Engine, EvidenceOutcome, EvidenceRefusal, SpaceContext, StoreOutcome, StoreRefusal, SyncError,
    local,
};
use ganbaru_sync_contracts::{
    Digest32, Envelope, OlderSide, ProposalRejection, Seq, SignedProposal, SpaceId, VersionVector,
    WriterId,
};
use ganbaru_sync_network::protocol::{
    ControlMessage, MemberEndpoint, PeerBuild, SYNC_ASSET_CHUNK_BYTES, SyncAssetKey, SyncRefusal,
    SyncRefusalCode, SyncSpaceHead, decode_sync_proposal, encode_sync_proposal,
    sync_proposal_is_newer, validate_member_endpoints,
};
use sqlx::SqlitePool;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::watch;

/// How long a wait is held before the hub answers with its unchanged state. It stays below the
/// control timeout of the transport.
pub const WAIT_TIMEOUT: Duration = Duration::from_secs(12);
/// How long a pending upload survives without a new chunk. A peer that disconnected mid-upload
/// restarts from the beginning, and its temporary file is removed with the next upload request
/// any peer makes.
const UPLOAD_IDLE_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// How many delivered assets the hub remembers per peer and space. A forgotten one costs the
/// peer one more upload, whose bytes the hub verifies and keeps as they are.
const MAX_DELIVERED_ASSETS: usize = 1_024;
const _: () = assert!(
    STALE_STAGING_AGE.as_secs() > UPLOAD_IDLE_TIMEOUT.as_secs(),
    "a sweep of stale staged assets must spare uploads the hub still waits for"
);

pub use super::wire::BOOTSTRAP_REQUIRED;

/// The vault database the hub serves.
pub struct HubVault {
    pub pool: SqlitePool,
    pub vault_id: String,
    /// The vault's managed asset files.
    pub assets: Arc<dyn AssetStore>,
    /// Devices this installation quarantined, whose writers' operations the hub does not store.
    pub quarantined: BTreeSet<String>,
    /// This installation's device id. Once the selected log removed it, the hub answers record
    /// exchange only, so a removed coordinator takes in no operations or assets.
    pub device_id: String,
}

/// Opens the vault the hub serves, or `None` while it cannot replicate.
pub type OpenHubVault = Arc<
    dyn Fn() -> Pin<Box<dyn Future<Output = Result<Option<HubVault>, String>> + Send>>
        + Send
        + Sync,
>;

/// Sequences an admin-signed proposal an enrolled device sent, answering the revision that holds
/// it or why the anchor rejected it. The coordinator's service owns the anchor writer, so the
/// hub hands proposals to it instead of sealing them here. The first argument is the
/// authenticated device id of the requester.
pub type HubProposals = Arc<
    dyn Fn(
            String,
            SignedProposal,
        )
            -> Pin<Box<dyn Future<Output = Result<Result<u64, ProposalRejection>, String>> + Send>>
        + Send
        + Sync,
>;

/// Hands an anchor that is not the hub the proposals the hub holds for it. The first argument
/// is the authenticated device id of the requester, the second the final rejections the anchor
/// gave proposals of an earlier answer, named by proposal hash. The coordinator's service owns
/// the outbox the proposals wait in and answers only the device the selected log names as
/// anchor.
pub type HubForwards = Arc<
    dyn Fn(
            String,
            Vec<(Digest32, ProposalRejection)>,
        ) -> Pin<Box<dyn Future<Output = Result<Vec<SignedProposal>, String>> + Send>>
        + Send
        + Sync,
>;

/// How enrolled devices reach the members of a vault: the listener endpoints the hub knows, its
/// own first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HubContact {
    pub members: Vec<MemberEndpoint>,
}

/// Reports the hub's contact for the vault with the given ID.
pub type HubContactSource = Arc<dyn Fn(&str) -> Result<HubContact, String> + Send + Sync>;

/// Receives the listener endpoints an authenticated member reported in its sync hello, with
/// the vault and device ids it presented, so the hub's peer book learns where members listen.
pub type HubPeerHints = Arc<dyn Fn(&str, &str, &[String]) + Send + Sync>;

/// Stability the coordinator service last computed, published for the sync states the hub
/// answers, by space. A space without a published value reports an empty stable vector, which
/// every device holds.
#[derive(Clone, Debug, Default)]
pub struct HubStability(Arc<Mutex<BTreeMap<SpaceId, VersionVector>>>);

impl HubStability {
    /// Publishes the stable vector of `space`, replacing what the space published before.
    pub fn publish(&self, space: SpaceId, stable: VersionVector) {
        if let Ok(mut published) = self.0.lock() {
            published.insert(space, stable);
        }
    }

    /// Forgets every published value, as when the coordinator switches vaults.
    pub fn clear(&self) {
        if let Ok(mut published) = self.0.lock() {
            published.clear();
        }
    }

    /// The stable vector published for `space`, or the empty vector.
    pub fn stable(&self, space: &SpaceId) -> VersionVector {
        self.0
            .lock()
            .ok()
            .and_then(|published| published.get(space).cloned())
            .unwrap_or_default()
    }
}

/// What every sync state reports besides the stored vector.
struct StateReport {
    contact: HubContact,
    stable: VersionVector,
}

/// A failed hub request, answered as a protocol error.
#[derive(Debug, PartialEq, Eq)]
pub struct HubError {
    pub code: &'static str,
    pub message: String,
    pub retryable: bool,
}

impl HubError {
    fn unavailable(message: impl Into<String>) -> Self {
        Self {
            code: "sync_unavailable",
            message: message.into(),
            retryable: true,
        }
    }

    fn failed(message: impl Into<String>) -> Self {
        Self {
            code: "sync_failed",
            message: message.into(),
            retryable: true,
        }
    }

    fn rejected(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            retryable: false,
        }
    }
}

/// Why the selected log refuses every sync request of `device_id`: the log does not enroll it,
/// or removed it. A hub serves only the devices its log admits, whatever pairing still links.
pub fn log_refusal(
    view: &ganbaru_sync::AuthorizationView,
    device_id: &str,
) -> Option<super::peers::admission::MemberRefusal> {
    use super::peers::admission::MemberRefusal;
    match view
        .devices
        .iter()
        .find(|device| device.device_id == device_id)
    {
        None => Some(MemberRefusal::Unknown),
        Some(device) if device.removed_revision.is_some() => Some(MemberRefusal::Removed),
        Some(_) => None,
    }
}

/// The refusal of `device_id` in the shared space `ctx` while the removal pending at its
/// selected head names it, as it names every device of a removed person. Such a device keeps
/// record exchange, which is how it learns the removal, and is served nothing else although the
/// removal completes only once the anchor's key epoch follows it.
async fn departing_refusal(
    conn: &mut sqlx::SqliteConnection,
    ctx: &SpaceContext,
    device_id: &str,
) -> Result<Option<super::peers::admission::MemberRefusal>, HubError> {
    let departing = Engine::vault()
        .pending_removal_devices(conn, ctx)
        .await
        .map_err(|error| HubError::failed(format!("read the pending sync removal: {error}")))?;
    Ok(departing
        .iter()
        .any(|departing| departing == device_id)
        .then_some(super::peers::admission::MemberRefusal::Removed))
}

/// The gate every sync request but record exchange passes for `device_id` in the space `ctx`
/// that the hub device `hub_device_id` holds, `shared` unless it is the vault's personal space:
/// the selected log enrolls the device live and no pending removal names it, the hub's own
/// device is not removed, and the space is neither closed nor joining. It returns the writers
/// of the device when a frozen contest holds it. A shared space refuses an unknown requester
/// before anything else, so the requester cannot tell that the hub holds the space. The LAN
/// hub and the relay child enrollment path answer through this one gate.
pub(crate) async fn serving_gate(
    conn: &mut sqlx::SqliteConnection,
    ctx: &SpaceContext,
    shared: bool,
    hub_device_id: &str,
    device_id: &str,
) -> Result<Option<BTreeSet<WriterId>>, HubError> {
    let view = Engine::vault()
        .authorization(conn, ctx)
        .await
        .map_err(|error| HubError::failed(format!("read sync authorization: {error}")))?;
    let hub_removed = view
        .as_ref()
        .is_some_and(|view| removes_device(view, hub_device_id));
    let mut refusal = view.as_ref().and_then(|view| log_refusal(view, device_id));
    if shared && refusal.is_none() {
        refusal = departing_refusal(conn, ctx, device_id).await?;
    }
    // The personal space serves its paired devices before a charter exists. A shared
    // space starts from its charter, so one without a selected log enrolls no device.
    // A shared space checks the requester first, so a device it never enrolled gets the
    // answer an absent space gives and cannot tell that the hub holds the space.
    if shared {
        if let Some(refusal) = refusal {
            return Err(HubError::rejected(refusal.code(), refusal.describe()));
        }
        if view.is_none() {
            return Err(not_enrolled());
        }
    }
    if hub_removed {
        return Err(HubError::rejected(
            HUB_REMOVED,
            "the selected log removed this device, so it answers record exchange only",
        ));
    }
    if let Some(refusal) = refusal {
        return Err(HubError::rejected(refusal.code(), refusal.describe()));
    }
    let read = |error: SyncError| HubError::failed(format!("read sync authorization: {error}"));
    let engine = Engine::vault();
    // A closed space keeps rows no selected entry orders, so it serves nothing but
    // record exchange until an admin resolves it.
    if engine
        .space_suspended(conn, ctx.space)
        .await
        .map_err(read)?
    {
        return Err(HubError::rejected(
            SPACE_CLOSED,
            "the space is closed by its log or until an admin resolves a dropped bind",
        ));
    }
    // A space this device joined from a checkpoint and has not confirmed with its
    // anchor may hold a log a later entry ends, so it serves record exchange alone.
    if engine
        .joining_head(conn, ctx.space)
        .await
        .map_err(read)?
        .is_some()
    {
        return Err(HubError::rejected(
            SPACE_JOINING,
            "this device has not confirmed its join of the space with the anchor",
        ));
    }
    if engine
        .device_held(conn, ctx, device_id)
        .await
        .map_err(read)?
    {
        Ok(Some(
            engine
                .device_writers(conn, ctx, device_id)
                .await
                .map_err(read)?,
        ))
    } else {
        Ok(None)
    }
}

/// The error code of every sync request but record exchange that a hub answers once its
/// selected log removed the hub's own device.
pub const HUB_REMOVED: &str = "hub_removed";

/// The error code of every sync request but record exchange for a space the hub holds closed,
/// see [`Engine::space_suspended`].
pub const SPACE_CLOSED: &str = "space_closed";

/// The error code of every sync request but record exchange for a space the hub joined from a
/// checkpoint and has not confirmed with the anchor, see [`Engine::joining_head`].
pub const SPACE_JOINING: &str = "space_joining";

/// Whether the selected log `view` removed `device_id`. A device the log never enrolled is not
/// removed.
pub fn removes_device(view: &ganbaru_sync::AuthorizationView, device_id: &str) -> bool {
    view.devices
        .iter()
        .any(|device| device.device_id == device_id && device.removed_revision.is_some())
}

/// Whether the selected log `view` enrolls or enrolled `device_id`.
fn names_device(view: &ganbaru_sync::AuthorizationView, device_id: &str) -> bool {
    view.devices
        .iter()
        .any(|device| device.device_id == device_id)
}

/// The refusal of a request that names a space the hub does not hold, or one whose log never
/// enrolled the device. Both are answered alike.
fn not_enrolled() -> HubError {
    let refusal = super::peers::admission::MemberRefusal::Unknown;
    HubError::rejected(refusal.code(), refusal.describe())
}

/// The assets each peer delivered in each space, newest last.
type DeliveredAssets = HashMap<(SpaceId, String), VecDeque<SyncAssetKey>>;

/// The hub handle the coordinator listener routes sync requests to.
#[derive(Clone)]
pub struct SyncHub {
    open: OpenHubVault,
    /// Bumped whenever the hub's log may have grown, by stores here and by its own service.
    changes: watch::Sender<u64>,
    /// The current wait of each peer in each space; a newer wait ends the older one.
    waits: Arc<Mutex<HashMap<(SpaceId, String), u64>>>,
    /// The asset each peer is uploading in each space; a peer uploads one at a time per space.
    uploads: Arc<Mutex<HashMap<(SpaceId, String), PendingUpload>>>,
    /// The assets each peer delivered in each space, newest last, so the hub can tell the peer
    /// it holds them before a row of the space names them without telling it about anyone
    /// else's files.
    delivered: Arc<Mutex<DeliveredAssets>>,
    /// The contact every sync state carries; without it the hub answers no state.
    contact: Option<HubContactSource>,
    /// Where member listener endpoints from sync hellos go; without it they are ignored.
    peer_hints: Option<HubPeerHints>,
    /// Where the anchors of member-founded child spaces listen, from hellos of their parents.
    child_anchors: child_anchors::ChildAnchors,
    /// The stable vector every sync state carries.
    stability: HubStability,
    /// Where proposals go; without it the hub answers that it is not the anchor.
    proposals: Option<HubProposals>,
    /// Where an anchor that is not the hub collects proposals; without it the hub holds none.
    forwards: Option<HubForwards>,
    /// Whether a pushed genesis may name another device than the pusher. A member hub relays
    /// geneses and leaves enrollment and device key checks to the engine; the coordinator
    /// takes a genesis only from the device it certifies.
    relay_geneses: bool,
    /// Device-local record exchange state, shared with this device's sessions.
    records: RecordExchange,
    /// The checkpoints the hub builds for joining devices; without it the hub builds none.
    checkpoints: Option<HubCheckpoints>,
    /// Version gaps of enrolled devices that dialed this hub's listener, for the sync status.
    version_gaps: ServedVersionGaps,
    /// The build this device runs, answered to the own vault's enrolled devices.
    own_build: Option<PeerBuild>,
    /// Where the builds the own vault's enrolled devices report in their hellos go.
    build_notes: HubBuildNotes,
    /// When the own vault's enrolled devices last contacted this hub, for their reachability.
    contact_notes: HubContactNotes,
}

/// The received prefix of an upload, staged in a temporary file beside its final path.
struct PendingUpload {
    key: SyncAssetKey,
    staged: StagedAsset,
    /// When the last chunk arrived.
    touched: Instant,
}

impl SyncHub {
    pub fn new(open: OpenHubVault, changes: watch::Sender<u64>) -> Self {
        Self {
            open,
            changes,
            waits: Arc::default(),
            uploads: Arc::default(),
            delivered: Arc::default(),
            contact: None,
            peer_hints: None,
            child_anchors: child_anchors::ChildAnchors::default(),
            stability: HubStability::default(),
            proposals: None,
            forwards: None,
            relay_geneses: false,
            records: RecordExchange::default(),
            checkpoints: None,
            version_gaps: ServedVersionGaps::default(),
            own_build: None,
            build_notes: HubBuildNotes::default(),
            contact_notes: HubContactNotes::default(),
        }
    }

    /// Shares where the hub's listener records the version gaps of enrolled devices with the
    /// sync pass.
    pub fn with_version_gaps(mut self, gaps: ServedVersionGaps) -> Self {
        self.version_gaps = gaps;
        self
    }

    /// Answers `own` to the own vault's enrolled devices and records the builds they report in
    /// `notes`, for the sync pass.
    pub fn with_builds(mut self, own: Option<PeerBuild>, notes: HubBuildNotes) -> Self {
        self.own_build = own;
        self.build_notes = notes;
        self
    }

    /// Records in `notes` when the own vault's enrolled devices say hello or long poll, for the
    /// sync pass.
    pub fn with_contacts(mut self, notes: HubContactNotes) -> Self {
        self.contact_notes = notes;
        self
    }

    /// Records that enrolled device `device_id` dialed with a version gap whose older side is
    /// `side`, from this device's view.
    pub fn note_version_gap(&self, device_id: &str, side: OlderSide) {
        match crate::now_ms() {
            Ok(now_ms) => self.version_gaps.note(device_id, side, now_ms),
            Err(error) => eprintln!("sync: record the version gap of {device_id}: {error}"),
        }
    }

    /// Lets the hub build checkpoints for the devices its selected logs enroll, signed with
    /// the device key `checkpoints` reads.
    pub fn with_checkpoints(mut self, checkpoints: HubCheckpoints) -> Self {
        self.checkpoints = Some(checkpoints);
        self
    }

    /// Sets the record exchange state this device's sessions share, for one set of windows and
    /// one backstop.
    pub fn with_records(mut self, records: RecordExchange) -> Self {
        self.records = records;
        self
    }

    /// Sets where the hub hands the proposals enrolled devices send.
    pub fn with_proposals(mut self, proposals: HubProposals) -> Self {
        self.proposals = Some(proposals);
        self
    }

    /// Sets where an anchor that is not the hub collects the proposals the hub holds for it.
    pub fn with_forwards(mut self, forwards: HubForwards) -> Self {
        self.forwards = Some(forwards);
        self
    }

    /// Lets peers push geneses of other devices, for a member listener that relays writers
    /// between members while the anchor is away. The engine still refuses a genesis of a device
    /// the selected log has not enrolled, or whose certificate names another device key.
    pub fn with_relayed_geneses(mut self) -> Self {
        self.relay_geneses = true;
        self
    }

    /// Sets where the hub reads the member contact that each sync state reports.
    pub fn with_contact(mut self, contact: HubContactSource) -> Self {
        self.contact = Some(contact);
        self
    }

    /// Sets where the hub reports the listener endpoints members send in their sync hellos.
    pub fn with_peer_hints(mut self, hints: HubPeerHints) -> Self {
        self.peer_hints = Some(hints);
        self
    }

    /// Shares the child anchor endpoints the hub hears with the device's other hubs, so a hub
    /// built for one request reports what another heard.
    pub(crate) fn with_child_anchors(mut self, anchors: child_anchors::ChildAnchors) -> Self {
        self.child_anchors = anchors;
        self
    }

    /// Sets where the hub reads the stable vector that each sync state reports.
    pub fn with_stability(mut self, stability: HubStability) -> Self {
        self.stability = stability;
        self
    }

    /// The chunk at `offset` of the checkpoint of `ctx`'s space for `device_id`. A fetch from
    /// the first byte reuses a fresh checkpoint or builds one, sealed to the encryption key the
    /// selected log certifies for the device, never a key the request names. A later offset is
    /// served only from the checkpoint the fetch started on.
    async fn checkpoint(
        &self,
        vault: &HubVault,
        ctx: &SpaceContext,
        device_id: &str,
        offset: u64,
    ) -> Result<ControlMessage, HubError> {
        let Some(checkpoints) = &self.checkpoints else {
            return Err(HubError::rejected(
                CHECKPOINT_UNAVAILABLE,
                "this device does not build checkpoints",
            ));
        };
        let cached = checkpoints.cached(ctx.space, device_id);
        let built = match cached {
            Some(built) => built,
            None if offset > 0 => {
                return Err(HubError::rejected(
                    CHECKPOINT_RESTART,
                    "the checkpoint this fetch continues is gone",
                ));
            }
            None => {
                let engine = Engine::vault();
                let mut conn = acquire(&vault.pool).await?;
                let keys = checkpoints
                    .keys(&vault.vault_id)
                    .await
                    .map_err(HubError::failed)?;
                let bytes = joiner_checkpoint(
                    &engine,
                    &mut conn,
                    ctx,
                    &vault.vault_id,
                    &vault.device_id,
                    &keys,
                    device_id,
                )
                .await
                .map_err(|refusal| match refusal {
                    JoinerCheckpointRefusal::NotEnrolled => not_enrolled(),
                    JoinerCheckpointRefusal::Unavailable(message)
                    | JoinerCheckpointRefusal::Refused(message) => {
                        HubError::rejected(CHECKPOINT_UNAVAILABLE, message)
                    }
                    JoinerCheckpointRefusal::Failed(message) => HubError::failed(message),
                })?;
                checkpoints.hold(BuiltCheckpoint::new(
                    ctx.space,
                    device_id.to_string(),
                    bytes,
                ))
            }
        };
        built.chunk(offset).ok_or_else(|| {
            HubError::rejected(
                "invalid_sync_request",
                "the offset is past the end of the checkpoint",
            )
        })
    }

    /// Answers the child enrollment `proposal` that `device_id`, enrolled live in the parent
    /// space `parent`, sent. The gate in [`child_enroll::admit`] answers what it refuses or
    /// already holds, and the anchor's sequencer gets what passes.
    async fn child_enroll(
        &self,
        vault: &HubVault,
        parent: &SpaceContext,
        contexts: &[SpaceContext],
        device_id: &str,
        proposal: &str,
    ) -> Result<ControlMessage, HubError> {
        let proposal = decode_sync_proposal(proposal).map_err(invalid)?;
        let engine = Engine::vault();
        let admitted = {
            let mut conn = acquire(&vault.pool).await?;
            let Some(view) = engine
                .authorization(&mut conn, parent)
                .await
                .map_err(|error| HubError::failed(format!("read sync authorization: {error}")))?
            else {
                return Err(not_enrolled());
            };
            child_enroll::admit(
                &engine,
                &mut conn,
                parent,
                &view,
                contexts,
                &vault.device_id,
                device_id,
                proposal,
            )
            .await
            .map_err(HubError::failed)?
        };
        let outcome = match admitted {
            child_enroll::ChildEnrollment::Answered(outcome) => outcome,
            child_enroll::ChildEnrollment::Sequence(proposal) => match self.proposals.as_ref() {
                Some(sequence) => sequence(device_id.to_string(), *proposal)
                    .await
                    .map_err(HubError::unavailable)?,
                None => Err(ProposalRejection::NotAnchor),
            },
        };
        if outcome.is_ok() {
            self.changes.send_modify(|generation| *generation += 1);
        }
        Ok(proposed_to_wire(outcome))
    }

    /// The contact and stable vector a sync state of `space` reports to `requester`, which is
    /// `None` for a held peer. The personal space of `vault_id` lists where the devices of the
    /// vault listen. A shared space reaches devices of other people, so it lists only where the
    /// anchors of the member-founded child spaces it binds listen, and nothing to a held peer.
    fn report(
        &self,
        vault_id: &str,
        space: &SpaceId,
        requester: Option<&str>,
    ) -> Result<StateReport, HubError> {
        let contact = if *space == SpaceId::personal(vault_id) {
            self.contact(vault_id)?
        } else {
            HubContact {
                members: requester
                    .map(|requester| self.child_anchors.report(space, requester))
                    .unwrap_or_default(),
            }
        };
        Ok(StateReport {
            contact,
            stable: self.stability.stable(space),
        })
    }

    /// The member contact for `vault_id`, checked against the wire bounds so a bad source
    /// fails this request instead of the frame.
    fn contact(&self, vault_id: &str) -> Result<HubContact, HubError> {
        let source = self
            .contact
            .as_ref()
            .ok_or_else(|| HubError::unavailable("the hub cannot report its contact"))?;
        let contact = source(vault_id).map_err(HubError::unavailable)?;
        validate_member_endpoints(&contact.members)
            .map_err(|error| HubError::failed(format!("member contact: {error}")))?;
        Ok(contact)
    }

    /// Answers one sync request of a peer whose identity the listener verified.
    pub async fn respond(&self, request: ControlMessage) -> ControlMessage {
        Self::answer(self.respond_inner(None, request).await)
    }

    /// Answers one sync request of a peer the listener verified by its pairing, which links
    /// it to `enrolled_vault_id`. A peer enrolled in another vault than the hub serves is refused
    /// whatever space it names, since pairing vouches for it in that vault alone.
    pub async fn respond_paired(
        &self,
        enrolled_vault_id: &str,
        request: ControlMessage,
    ) -> ControlMessage {
        Self::answer(self.respond_inner(Some(enrolled_vault_id), request).await)
    }

    fn answer(result: Result<ControlMessage, HubError>) -> ControlMessage {
        match result {
            Ok(response) => response,
            Err(error) => ControlMessage::Error {
                code: error.code.to_string(),
                message: error.message,
                retryable: error.retryable,
            },
        }
    }

    async fn respond_inner(
        &self,
        enrolled_vault_id: Option<&str>,
        request: ControlMessage,
    ) -> Result<ControlMessage, HubError> {
        if request.sync_device().is_none() {
            return Err(HubError::rejected(
                "unsupported_message",
                "the hub only answers sync requests",
            ));
        }
        let Some(vault) = (self.open)().await.map_err(HubError::unavailable)? else {
            return Err(HubError::unavailable("the hub vault cannot replicate now"));
        };
        if enrolled_vault_id.is_some_and(|enrolled| enrolled != vault.vault_id) {
            return Err(HubError::rejected(
                "vault_mismatch",
                "the hub serves a different vault",
            ));
        }
        let mut contexts = {
            let mut conn = acquire(&vault.pool).await?;
            local::space_contexts(&mut conn, &vault.vault_id)
                .await
                .map_err(|error| HubError::failed(format!("read sync spaces: {error}")))?
        };
        // A space whose join on this device ended waits for its purge, and is served like one
        // the hub does not hold.
        let ended = crate::service::join::load_ended_spaces(
            &vault.pool,
            &Engine::vault(),
            &vault.vault_id,
            &vault.device_id,
        )
        .await
        .map_err(HubError::failed)?;
        contexts.retain(|ctx| !ended.contains(&ctx.space));
        if contexts.is_empty() {
            return Err(HubError::unavailable(
                "the hub vault has no person identity",
            ));
        }
        if let ControlMessage::SyncSpaces {
            device_id, spaces, ..
        } = &request
        {
            return self
                .spaces(
                    &vault,
                    &contexts,
                    device_id,
                    enrolled_vault_id.is_some(),
                    spaces,
                )
                .await;
        }
        let Some((space_id, device_id)) = request.sync_peer() else {
            return Err(HubError::rejected(
                "unsupported_message",
                "the hub only answers sync requests",
            ));
        };
        let device_id = device_id.to_string();
        let vault_id = vault.vault_id.clone();
        // A space the hub does not hold is answered like one that does not enroll the device,
        // so a request cannot probe which spaces exist here.
        let Some(ctx) = SpaceId::from_hex(space_id)
            .and_then(|space| contexts.iter().find(|ctx| ctx.space == space).cloned())
        else {
            return Err(not_enrolled());
        };
        let shared = ctx.space != SpaceId::personal(&vault_id);
        // Record exchange of the personal space reaches every paired device, removed, held, or
        // not enrolled, so a branch this log does not select can still reach it, see the R7.3 A5
        // rule. A shared space reaches devices of other people, so its records go only to the
        // devices its selected log enrolls or enrolled.
        if request.is_record_exchange() {
            let mut conn = acquire(&vault.pool).await?;
            let engine = Engine::vault();
            if shared {
                let view = engine
                    .authorization(&mut conn, &ctx)
                    .await
                    .map_err(|error| {
                        HubError::failed(format!("read sync authorization: {error}"))
                    })?;
                if !view.is_some_and(|view| names_device(&view, &device_id)) {
                    return Err(not_enrolled());
                }
            }
            let answer =
                records::respond(&self.records, &engine, &mut conn, &ctx, &device_id, request)
                    .await;
            return match answer {
                Ok((response, stored)) => {
                    if stored {
                        self.changes.send_modify(|generation| *generation += 1);
                    }
                    Ok(response)
                }
                Err(records::RecordRefusal::Busy) => Err(HubError {
                    code: records::RECORDS_BUSY,
                    message: "the record window of this device is spent".to_string(),
                    retryable: true,
                }),
                Err(records::RecordRefusal::Invalid(message)) => {
                    Err(HubError::rejected("invalid_sync_request", message))
                }
                Err(records::RecordRefusal::Failed(message)) => Err(HubError::failed(message)),
            };
        }
        let held = {
            let mut conn = acquire(&vault.pool).await?;
            serving_gate(&mut conn, &ctx, shared, &vault.device_id, &device_id).await?
        };
        let asset_request = matches!(
            request,
            ControlMessage::SyncAssetQuery { .. }
                | ControlMessage::SyncAssetGet { .. }
                | ControlMessage::SyncAssetPut { .. }
        );
        let checkpoint_request = matches!(
            request,
            ControlMessage::SyncCheckpointGet { .. }
                | ControlMessage::SyncChildEnroll { .. }
                | ControlMessage::SyncAdoptedChildren { .. }
        );
        if held.is_some() && (asset_request || checkpoint_request) {
            let held = super::peers::admission::MemberRefusal::Held;
            return Err(HubError::rejected(held.code(), held.describe()));
        }
        if let ControlMessage::SyncCheckpointGet { offset, .. } = request {
            if !shared {
                return Err(HubError::rejected(
                    CHECKPOINT_UNAVAILABLE,
                    "the personal space has no checkpoint",
                ));
            }
            // A child checkpoint goes only to a device its parent still holds, so a device the
            // parent let go gets nothing before the anchor carries the removal into the child.
            let mut conn = acquire(&vault.pool).await?;
            if child_enroll::parent_lets_go(
                &Engine::vault(),
                &mut conn,
                &ctx,
                &contexts,
                &device_id,
            )
            .await
            .map_err(HubError::failed)?
            {
                let removed = super::peers::admission::MemberRefusal::Removed;
                return Err(HubError::rejected(removed.code(), removed.describe()));
            }
            drop(conn);
            return self.checkpoint(&vault, &ctx, &device_id, offset).await;
        }
        if let ControlMessage::SyncAdoptedChildren { .. } = request {
            if !shared {
                return Err(invalid(
                    "an adopted space list names a shared parent space".to_string(),
                ));
            }
            let mut conn = acquire(&vault.pool).await?;
            let children = child_enroll::adopted_list(&mut conn, &ctx, &contexts, &vault.device_id)
                .await
                .map_err(HubError::failed)?;
            return Ok(ControlMessage::SyncAdoptedChildList { children });
        }
        if let ControlMessage::SyncChildEnroll { proposal, .. } = request {
            if !shared {
                return Err(invalid(
                    "a child enrollment names a shared parent space".to_string(),
                ));
            }
            return self
                .child_enroll(&vault, &ctx, &contexts, &device_id, &proposal)
                .await;
        }
        let space = ctx.space;
        let assets = vault.assets;
        let hub = HubSession {
            engine: Engine::vault(),
            pool: vault.pool,
            ctx,
            quarantined: vault.quarantined,
            held,
        };
        let manifest = hub.engine.manifest();
        match request {
            ControlMessage::SyncAssetQuery {
                assets: queried, ..
            } => {
                let references = queried
                    .iter()
                    .map(|asset| asset_from_wire(asset, manifest))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(invalid)?;
                let visible = self.visible(&hub, &(space, device_id), references).await?;
                asset_presence(&assets, visible).await
            }
            ControlMessage::SyncAssetGet { asset, offset, .. } => {
                let asset = asset_from_wire(&asset, manifest).map_err(invalid)?;
                if hub.reachable(vec![asset.clone()]).await?.is_empty() {
                    return Err(unavailable_asset());
                }
                asset_chunk(&assets, asset, offset).await
            }
            ControlMessage::SyncAssetPut {
                asset,
                offset,
                data,
                ..
            } => {
                let asset = asset_from_wire(&asset, manifest).map_err(invalid)?;
                let data = bytes_from_wire(&data).map_err(invalid)?;
                if shared && !hub.writes(&device_id).await? {
                    return Err(HubError::rejected(
                        ASSET_REFUSED,
                        "only a writer of the space uploads its assets",
                    ));
                }
                let peer = (space, device_id);
                let known = !self
                    .visible(&hub, &peer, vec![asset.clone()])
                    .await?
                    .is_empty();
                self.receive(&assets, &peer, &asset, known, offset, data)
                    .await
            }
            ControlMessage::SyncHello {
                probe,
                stored,
                listening,
                build,
                ..
            } => {
                if !shared && let Some(hints) = self.peer_hints.as_ref() {
                    hints(&vault_id, &device_id, &listening);
                }
                if !shared {
                    let received_ms = crate::now_ms().map_err(HubError::failed)?;
                    self.contact_notes.note(&device_id, received_ms);
                    if let Some(build) = build {
                        self.build_notes.note(&device_id, build, received_ms);
                    }
                }
                if shared && hub.held.is_none() {
                    let received_ms = crate::now_ms().map_err(HubError::failed)?;
                    let mut conn = acquire(&hub.pool).await?;
                    self.child_anchors
                        .observe(&mut conn, space, &device_id, &listening, received_ms)
                        .await
                        .map_err(HubError::failed)?;
                }
                let probe = match probe {
                    Some(probe) => {
                        Some((writer_from_wire(&probe.writer).map_err(invalid)?, probe.seq))
                    }
                    None => None,
                };
                let peer = vector_from_wire(&stored).map_err(invalid)?;
                let requester = hub.held.is_none().then_some(device_id.as_str());
                let report = self.report(&vault_id, &space, requester)?;
                let mut state = hub.state(&peer, probe, report).await?;
                if !shared && let ControlMessage::SyncState { build, .. } = &mut state {
                    build.clone_from(&self.own_build);
                }
                Ok(state)
            }
            ControlMessage::SyncPush { ops, .. } => {
                let ops = ops_from_wire(&ops).map_err(invalid)?;
                let (response, stored_any) = hub.push(&device_id, &ops, self.relay_geneses).await?;
                if stored_any {
                    self.changes.send_modify(|generation| *generation += 1);
                }
                Ok(response)
            }
            ControlMessage::SyncPull {
                known, max_bytes, ..
            } => {
                let known = vector_from_wire(&known).map_err(invalid)?;
                hub.pull(&known, max_bytes as usize).await
            }
            ControlMessage::SyncWait { known, .. } => {
                let known = vector_from_wire(&known).map_err(invalid)?;
                if !shared {
                    let received_ms = crate::now_ms().map_err(HubError::failed)?;
                    self.contact_notes.note(&device_id, received_ms);
                }
                let requester = hub.held.is_none().then_some(device_id.as_str());
                let report = self.report(&vault_id, &space, requester)?;
                self.wait(&hub, (space, device_id), &known, report).await
            }
            ControlMessage::SyncHashes {
                writer,
                from_seq,
                limit,
                ..
            } => {
                let writer = writer_from_wire(&writer).map_err(invalid)?;
                hub.hashes(writer, from_seq, limit).await
            }
            ControlMessage::SyncWriterHead { writer, .. } => {
                let writer = writer_from_wire(&writer).map_err(invalid)?;
                hub.writer_head(writer).await
            }
            ControlMessage::SyncPropose { proposal, .. } => {
                // A proposal encoded by a newer build waits for this one to update.
                if sync_proposal_is_newer(&proposal) {
                    return Ok(proposed_to_wire(Err(ProposalRejection::NewerEntry)));
                }
                let proposal = decode_sync_proposal(&proposal).map_err(invalid)?;
                // The pass sequences a proposal in the space it names, so it must be the space
                // the request was checked against.
                if proposal.proposal.space != space {
                    return Err(invalid(
                        "the sync proposal names another space than the request".to_string(),
                    ));
                }
                let outcome = match self.proposals.as_ref() {
                    Some(sequence) => sequence(device_id, proposal)
                        .await
                        .map_err(HubError::unavailable)?,
                    None => Err(ProposalRejection::NotAnchor),
                };
                if outcome.is_ok() {
                    self.changes.send_modify(|generation| *generation += 1);
                }
                Ok(proposed_to_wire(outcome))
            }
            ControlMessage::SyncForward { settled, .. } => {
                let settled = settled
                    .iter()
                    .map(|entry| {
                        let rejection = ProposalRejection::from_u8(entry.rejection)
                            .ok_or_else(|| "sync proposal rejection is invalid".to_string())?;
                        Ok((hash_from_wire(&entry.proposal)?, rejection))
                    })
                    .collect::<Result<Vec<_>, String>>()
                    .map_err(invalid)?;
                let proposals = match self.forwards.as_ref().filter(|_| !shared) {
                    Some(forward) => forward(device_id, settled)
                        .await
                        .map_err(HubError::unavailable)?,
                    None => Vec::new(),
                };
                Ok(ControlMessage::SyncForwarded {
                    proposals: proposals.iter().map(encode_sync_proposal).collect(),
                })
            }
            ControlMessage::SyncForkEvidence {
                writer, evidence, ..
            } => {
                let writer = writer_from_wire(&writer).map_err(invalid)?;
                let offered = ops_from_wire(&evidence).map_err(invalid)?;
                let (response, stored) = hub.fork_evidence(writer, &offered).await?;
                if stored {
                    self.changes.send_modify(|generation| *generation += 1);
                }
                Ok(response)
            }
            _ => Err(HubError::rejected(
                "unsupported_message",
                "the hub only answers sync requests",
            )),
        }
    }

    /// Answers the space handshake of `device_id`: of the spaces it named, the ones the hub
    /// holds and answers the device in, each with the head digest when the hub would answer
    /// its sync states. A space the device did not name is never named, and neither is one
    /// the hub does not hold or whose log never enrolled the device, so the answer tells a
    /// device nothing about spaces it is not part of. A `paired` device is one the hub enrolled
    /// to this vault, which the personal space answers for record exchange before its log
    /// names the device.
    async fn spaces(
        &self,
        vault: &HubVault,
        contexts: &[SpaceContext],
        device_id: &str,
        paired: bool,
        named: &[SyncSpaceHead],
    ) -> Result<ControlMessage, HubError> {
        let read = |error: SyncError| HubError::failed(format!("read sync authorization: {error}"));
        let engine = Engine::vault();
        let personal = SpaceId::personal(&vault.vault_id);
        let mut conn = acquire(&vault.pool).await?;
        let mut spaces = Vec::new();
        for head in named {
            let Some(ctx) = SpaceId::from_hex(&head.space_id)
                .and_then(|space| contexts.iter().find(|ctx| ctx.space == space))
            else {
                continue;
            };
            let view = engine.authorization(&mut conn, ctx).await.map_err(read)?;
            let mut enrolled = match view.as_ref() {
                Some(view) => {
                    log_refusal(view, device_id).is_none()
                        && !removes_device(view, &vault.device_id)
                }
                None => ctx.space == personal,
            };
            if enrolled && ctx.space != personal {
                enrolled = departing_refusal(&mut conn, ctx, device_id)
                    .await?
                    .is_none();
            }
            // Record exchange alone still answers an enrolled device in the personal space, and a
            // device a space removed.
            let records_only = (paired && ctx.space == personal)
                || view
                    .as_ref()
                    .is_some_and(|view| names_device(view, device_id));
            if !enrolled && !records_only {
                continue;
            }
            let digest = if enrolled
                && !engine
                    .device_held(&mut conn, ctx, device_id)
                    .await
                    .map_err(read)?
            {
                let stored = engine.stored_vector(&mut conn, ctx).await.map_err(read)?;
                Some(super::spaces::head_digest(
                    &ctx.space,
                    view.as_ref(),
                    &stored,
                ))
            } else {
                None
            };
            spaces.push(SyncSpaceHead {
                space_id: head.space_id.clone(),
                digest,
            });
        }
        Ok(ControlMessage::SyncSpaceList { spaces })
    }

    /// Holds the request until the hub stores operations past `known`, a newer wait of the same
    /// peer in the same space arrives, or the wait times out.
    async fn wait(
        &self,
        hub: &HubSession,
        peer: (SpaceId, String),
        known: &VersionVector,
        report: StateReport,
    ) -> Result<ControlMessage, HubError> {
        let token = {
            let mut waits = self
                .waits
                .lock()
                .map_err(|_| HubError::failed("sync wait lock is unavailable"))?;
            let token = waits.get(&peer).map_or(0, |token| token + 1);
            waits.insert(peer.clone(), token);
            token
        };
        let mut changes = self.changes.subscribe();
        self.changes.send_modify(|generation| *generation += 1);
        changes.borrow_and_update();
        let deadline = tokio::time::Instant::now() + WAIT_TIMEOUT;
        let bootstrap_required = hub.bootstrap_required(known).await?;
        let result = loop {
            let stored = hub.stored().await?;
            let superseded = self
                .waits
                .lock()
                .map_err(|_| HubError::failed("sync wait lock is unavailable"))?
                .get(&peer)
                != Some(&token);
            if superseded || hub.servable(known, &stored).await? {
                break hub
                    .state_message(&stored, known, None, bootstrap_required, report)
                    .await;
            }
            match tokio::time::timeout_at(deadline, changes.changed()).await {
                Ok(Ok(())) => {}
                Ok(Err(_)) | Err(_) => {
                    break hub
                        .state_message(&stored, known, None, bootstrap_required, report)
                        .await;
                }
            }
        };
        if let Ok(mut waits) = self.waits.lock()
            && waits.get(&peer) == Some(&token)
        {
            waits.remove(&peer);
        }
        result
    }

    /// Adds an upload chunk of a peer in a space. A chunk at offset 0 starts the upload over; a
    /// chunk that does not continue the pending upload is answered with where it does continue.
    /// The complete asset is verified against its reference before it is stored, and stays
    /// collectable like any unreferenced file until a row names it.
    async fn receive(
        &self,
        store: &Arc<dyn AssetStore>,
        peer: &(SpaceId, String),
        asset: &AssetRef,
        known: bool,
        offset: u32,
        data: Vec<u8>,
    ) -> Result<ControlMessage, HubError> {
        let size = asset.byte_size();
        let key = asset_key(asset);
        let pending = self.take_upload(peer)?;
        let pending = if offset == 0 {
            drop(pending);
            // A held file the peer may not know of is received again like an absent one, so
            // an upload cannot probe the files of other spaces.
            if known {
                let held = {
                    let asset = asset.clone();
                    blocking(store, move |store| store.holds(&asset)).await
                }
                .map_err(store_failure)?;
                if held {
                    return Ok(ControlMessage::SyncAssetReceived { received: size });
                }
            }
            let staged = {
                let asset = asset.clone();
                blocking(store, move |store| store.stage(&asset)).await
            }
            .map_err(|error| match error {
                AssetStoreError::NoSpace => HubError::rejected(ASSET_REFUSED, error.describe()),
                error => store_failure(error),
            })?;
            PendingUpload {
                key,
                staged,
                touched: Instant::now(),
            }
        } else {
            match pending {
                Some(pending) if pending.key == key && pending.staged.received() == offset => {
                    pending
                }
                Some(pending) => {
                    let received = if pending.key == key {
                        pending.staged.received()
                    } else {
                        0
                    };
                    self.keep_upload(peer, pending)?;
                    return Ok(ControlMessage::SyncAssetReceived { received });
                }
                None => return Ok(ControlMessage::SyncAssetReceived { received: 0 }),
            }
        };
        let staged = match write_staged(pending.staged, data).await {
            Ok(staged) => staged,
            Err(AssetStoreError::Mismatch(message)) => return Err(invalid(message)),
            Err(error) => return Err(store_failure(error)),
        };
        if !staged.is_complete() {
            let received = staged.received();
            self.keep_upload(
                peer,
                PendingUpload {
                    key: pending.key,
                    staged,
                    touched: Instant::now(),
                },
            )?;
            return Ok(ControlMessage::SyncAssetReceived { received });
        }
        match blocking(store, move |store| store.commit(staged)).await {
            Ok(()) => {
                self.remember_delivered(peer, pending.key)?;
                Ok(ControlMessage::SyncAssetReceived { received: size })
            }
            Err(AssetStoreError::Mismatch(message)) => {
                Err(HubError::rejected(INVALID_ASSET, message))
            }
            Err(error) => Err(store_failure(error)),
        }
    }

    /// The assets of `references` the hub may tell `peer` about: those its space reaches and
    /// those the peer delivered there itself.
    async fn visible(
        &self,
        hub: &HubSession,
        peer: &(SpaceId, String),
        references: Vec<AssetRef>,
    ) -> Result<Vec<AssetRef>, HubError> {
        let (delivered, unknown): (Vec<_>, Vec<_>) = {
            let remembered = self
                .delivered
                .lock()
                .map_err(|_| HubError::failed("sync delivered asset lock is unavailable"))?;
            let keys = remembered.get(peer);
            references
                .into_iter()
                .partition(|asset| keys.is_some_and(|keys| keys.contains(&asset_key(asset))))
        };
        let mut visible = delivered;
        visible.extend(hub.reachable(unknown).await?);
        Ok(visible)
    }

    /// Remembers that `peer` delivered the asset of `key` in its space, forgetting the oldest
    /// one past [`MAX_DELIVERED_ASSETS`].
    fn remember_delivered(
        &self,
        peer: &(SpaceId, String),
        key: SyncAssetKey,
    ) -> Result<(), HubError> {
        let mut remembered = self
            .delivered
            .lock()
            .map_err(|_| HubError::failed("sync delivered asset lock is unavailable"))?;
        let keys = remembered.entry(peer.clone()).or_default();
        keys.retain(|held| *held != key);
        keys.push_back(key);
        while keys.len() > MAX_DELIVERED_ASSETS {
            keys.pop_front();
        }
        Ok(())
    }

    /// Removes and returns the pending upload of a peer in a space, and removes uploads that
    /// went idle. Their temporary files are removed outside the lock.
    fn take_upload(&self, peer: &(SpaceId, String)) -> Result<Option<PendingUpload>, HubError> {
        let now = Instant::now();
        let (pending, idle) = {
            let mut uploads = self
                .uploads
                .lock()
                .map_err(|_| HubError::failed("sync upload lock is unavailable"))?;
            let idle_peers: Vec<(SpaceId, String)> = uploads
                .iter()
                .filter(|(_, pending)| now.duration_since(pending.touched) >= UPLOAD_IDLE_TIMEOUT)
                .map(|(peer, _)| peer.clone())
                .collect();
            let idle: Vec<PendingUpload> = idle_peers
                .iter()
                .filter_map(|peer| uploads.remove(peer))
                .collect();
            (uploads.remove(peer), idle)
        };
        drop(idle);
        Ok(pending)
    }

    /// Keeps the pending upload of a peer in a space for its next chunk. A newer upload the
    /// peer started there meanwhile wins, and this one is removed.
    fn keep_upload(
        &self,
        peer: &(SpaceId, String),
        pending: PendingUpload,
    ) -> Result<(), HubError> {
        let replaced = {
            let mut uploads = self
                .uploads
                .lock()
                .map_err(|_| HubError::failed("sync upload lock is unavailable"))?;
            if uploads.contains_key(peer) {
                Some(pending)
            } else {
                uploads.insert(peer.clone(), pending);
                None
            }
        };
        drop(replaced);
        Ok(())
    }
}

/// Which of `references`, all reachable in the requested space, the hub holds. Answering
/// records no transfer, so a query never renews the collection grace of a file nothing
/// references.
async fn asset_presence(
    store: &Arc<dyn AssetStore>,
    references: Vec<AssetRef>,
) -> Result<ControlMessage, HubError> {
    let held = partition_present(store, references)
        .await
        .map_err(store_failure)?;
    Ok(ControlMessage::SyncAssetPresence {
        held: held.iter().map(asset_key).collect(),
    })
}

/// A chunk of an asset the hub holds and the requested space reaches. The receiver verifies
/// the assembled bytes.
async fn asset_chunk(
    store: &Arc<dyn AssetStore>,
    asset: AssetRef,
    offset: u32,
) -> Result<ControlMessage, HubError> {
    let chunk = blocking(store, move |store| {
        store.read_chunk(&asset, offset, SYNC_ASSET_CHUNK_BYTES)
    })
    .await;
    match chunk {
        Ok(chunk) => Ok(ControlMessage::SyncAssetChunk {
            data: bytes_to_wire(&chunk),
        }),
        Err(AssetStoreError::Unavailable) => Err(unavailable_asset()),
        Err(error) => Err(store_failure(error)),
    }
}

/// The answer to an asset the hub does not hold or the requested space does not reach; the two
/// are not told apart, so a request cannot probe what other spaces reference.
fn unavailable_asset() -> HubError {
    HubError::rejected(ASSET_UNAVAILABLE, "the hub does not hold this asset")
}

fn store_failure(error: AssetStoreError) -> HubError {
    HubError::failed(format!("managed assets: {}", error.describe()))
}

/// One request against the hub vault.
struct HubSession {
    engine: Engine,
    pool: SqlitePool,
    ctx: SpaceContext,
    quarantined: BTreeSet<String>,
    /// The requesting peer's writers while the selected chain holds it for data. A held peer
    /// is then served authorization records only, no assets, and nothing about the writers of
    /// other devices.
    held: Option<BTreeSet<WriterId>>,
}

impl HubSession {
    /// The assets of `references` the session's space reaches, see [`Engine::asset_reachable`].
    /// Assets are stored by vault, so this is what keeps one space from serving another's.
    async fn reachable(&self, references: Vec<AssetRef>) -> Result<Vec<AssetRef>, HubError> {
        let mut conn = acquire(&self.pool).await?;
        let mut reachable = Vec::with_capacity(references.len());
        for asset in references {
            if self
                .engine
                .asset_reachable(&mut conn, self.ctx.space, &asset)
                .await
                .map_err(|error| HubError::failed(format!("read asset reach: {error}")))?
            {
                reachable.push(asset);
            }
        }
        Ok(reachable)
    }

    /// Whether `device_id` holds an active writer of the session's space.
    async fn writes(&self, device_id: &str) -> Result<bool, HubError> {
        let mut conn = acquire(&self.pool).await?;
        self.engine
            .device_writes(&mut conn, &self.ctx, device_id)
            .await
            .map_err(|error| HubError::failed(format!("read sync writers: {error}")))
    }

    /// Whether the peer is held and `writer` is not one of its own.
    fn hidden(&self, writer: &WriterId) -> bool {
        self.held.as_ref().is_some_and(|own| !own.contains(writer))
    }

    /// The stored vector a peer may read: all of `stored` unless it is held, and then its own
    /// writers at the hub's value and every other writer the hub stores at the value of
    /// `claimed`, so the answer tells it nothing it did not say. Those echoed values are not
    /// what the hub stores, so a held device records no anchor marks from them, see
    /// `client::record_anchor_marks`. A writer the hub stores
    /// nothing of reads as absent, so a new writer of the peer, whose genesis the hub has not
    /// stored yet, is pushed from its start; which writers exist travels in the authorization
    /// records a held peer is served anyway.
    fn visible_stored(&self, stored: &VersionVector, claimed: &VersionVector) -> VersionVector {
        let Some(own) = self.held.as_ref() else {
            return stored.clone();
        };
        let mut visible = VersionVector::new();
        for (writer, seq) in claimed.iter() {
            if stored.get(&writer) > 0 {
                visible.set(writer, seq);
            }
        }
        for writer in own {
            visible.set(*writer, stored.get(writer));
        }
        visible
    }

    /// Whether a pull from `known` would return any operation: anything the hub stored past it,
    /// or for a held peer an operation before the first row change of some writer's chain.
    async fn servable(
        &self,
        known: &VersionVector,
        stored: &VersionVector,
    ) -> Result<bool, HubError> {
        if self.held.is_none() || known.dominates(stored) {
            return Ok(!known.dominates(stored));
        }
        let known = &self.held_claim(known).await?;
        let mut conn = acquire(&self.pool).await?;
        let page = self
            .engine
            .authorization_ops_after(&mut conn, &self.ctx, known, 1)
            .await
            .map_err(|error| HubError::failed(format!("read sync operations: {error}")))?;
        Ok(!page.ops.is_empty())
    }

    async fn stored(&self) -> Result<VersionVector, HubError> {
        let mut conn = acquire(&self.pool).await?;
        self.engine
            .stored_vector(&mut conn, &self.ctx)
            .await
            .map_err(|error| HubError::failed(format!("read sync log: {error}")))
    }

    /// Whether the hub compacted operations that a peer holding `peer` still lacks, which no
    /// pull can deliver any more.
    async fn bootstrap_required(&self, peer: &VersionVector) -> Result<bool, HubError> {
        Ok(!peer.dominates(&self.compacted_vector().await?))
    }

    async fn compacted_vector(&self) -> Result<VersionVector, HubError> {
        let mut conn = acquire(&self.pool).await?;
        self.engine
            .compacted_vector(&mut conn, &self.ctx)
            .await
            .map_err(|error| HubError::failed(format!("read sync log: {error}")))
    }

    /// The state answer for a peer that claimed to store `claimed`. A held peer reads only its
    /// own writers: no stability, no fresh copy it would be refused, and no foreign fork.
    async fn state_message(
        &self,
        stored: &VersionVector,
        claimed: &VersionVector,
        probe_hash: Option<String>,
        bootstrap_required: bool,
        report: StateReport,
    ) -> Result<ControlMessage, HubError> {
        let held = self.held.is_some();
        let mut stable = if held {
            VersionVector::new()
        } else {
            report.stable
        };
        stable.meet(stored);
        let mut forked = {
            let mut conn = acquire(&self.pool).await?;
            self.engine
                .forked_writers(&mut conn, &self.ctx)
                .await
                .map_err(|error| HubError::failed(format!("read fork evidence: {error}")))?
        };
        forked.retain(|(writer, _)| !self.hidden(writer));
        Ok(ControlMessage::SyncState {
            manifest_version: self.engine.manifest().version,
            stored: vector_to_wire(&self.visible_stored(stored, claimed)),
            probe_hash,
            members: report.contact.members,
            stable: vector_to_wire(&stable),
            bootstrap_required: bootstrap_required && !held,
            forked: forked_to_wire(&forked),
            build: None,
        })
    }

    /// Stores what a peer offers as fork evidence of `writer` and answers the pair the hub then
    /// holds. A single operation becomes evidence when the hub holds a different one at its
    /// sequence. A held peer's offer is stored too, since evidence is self-authenticating, but
    /// it is answered a pair only for its own writers. Returns whether the hub stored new
    /// evidence.
    async fn fork_evidence(
        &self,
        writer: WriterId,
        offered: &[Vec<u8>],
    ) -> Result<(ControlMessage, bool), HubError> {
        let failed = |error: SyncError| HubError::failed(format!("store fork evidence: {error}"));
        let mut conn = acquire(&self.pool).await?;
        let pair = match offered {
            [first, second] => Some((first.clone(), second.clone())),
            [operation] => {
                let envelope = Envelope::decode(operation)
                    .map_err(|_| invalid("the offered operation is malformed".to_string()))?;
                if envelope.writer != writer {
                    return Err(invalid(
                        "the offered operation names another writer".to_string(),
                    ));
                }
                self.engine
                    .operation_at(&mut conn, &self.ctx, writer, envelope.seq)
                    .await
                    .map_err(failed)?
                    .filter(|held| held != operation)
                    .map(|held| (held, operation.clone()))
            }
            _ => None,
        };
        let mut stored = false;
        if let Some((first, second)) = pair {
            let outcome = self
                .engine
                .store_fork_evidence(&mut conn, &self.ctx, &first, &second, now_ms()?)
                .await
                .map_err(failed)?;
            match outcome {
                EvidenceOutcome::Stored => stored = true,
                // The compacted branch stands here. A member that cut it falls behind the
                // compacted vector and its next `SyncState` asks for a fresh copy.
                EvidenceOutcome::Known
                | EvidenceOutcome::Refused(EvidenceRefusal::InsideCompactedRange) => {}
                EvidenceOutcome::Refused(refusal) => {
                    return Err(invalid(format!(
                        "the fork evidence is refused: {refusal:?}"
                    )));
                }
            }
        }
        let evidence = if self.hidden(&writer) {
            Vec::new()
        } else {
            self.engine
                .fork_evidence(&mut conn, &self.ctx, writer)
                .await
                .map_err(failed)?
                .map(|evidence| ops_to_wire(&[evidence.first, evidence.second]))
                .unwrap_or_default()
        };
        Ok((ControlMessage::SyncForkPair { evidence }, stored))
    }

    /// The hub's stored vector and its hash at the probed operation, when it holds it, for a
    /// peer holding `peer`.
    async fn state(
        &self,
        peer: &VersionVector,
        probe: Option<(WriterId, u64)>,
        report: StateReport,
    ) -> Result<ControlMessage, HubError> {
        let bootstrap_required = self.bootstrap_required(peer).await?;
        let stored = self.stored().await?;
        let probe_hash = match probe.filter(|(writer, _)| !self.hidden(writer)) {
            Some((writer, seq)) => {
                let mut conn = acquire(&self.pool).await?;
                self.engine
                    .op_hashes(&mut conn, &self.ctx, writer, seq, 1)
                    .await
                    .map_err(|error| HubError::failed(format!("read sync log: {error}")))?
                    .first()
                    .filter(|(found, _)| *found == seq)
                    .map(|(_, hash)| hash_to_wire(hash))
            }
            None => None,
        };
        self.state_message(&stored, peer, probe_hash, bootstrap_required, report)
            .await
    }

    /// Stores pushed operations up to the first refusal. Unless `relay_geneses`, a genesis of a
    /// writer the hub does not hold is accepted only when its certificate names the pushing
    /// device. A held peer reads back every writer of another device at the highest sequence of
    /// it in the page, so its next page moves on without learning what the hub stores. A
    /// refusal of such a writer's operation is answered the same way, without a refusal, since
    /// its code and sequence would tell the peer where the hub's chain of that writer stands.
    async fn push(
        &self,
        device_id: &str,
        ops: &[Vec<u8>],
        relay_geneses: bool,
    ) -> Result<(ControlMessage, bool), HubError> {
        let known = self.stored().await?;
        let (accepted, mut refusal) =
            admit_geneses(ops, &known, (!relay_geneses).then_some(device_id));
        if ops.get(accepted).is_some_and(|op| self.hides_refusal(op)) {
            refusal = None;
        }
        let outcomes = if accepted == 0 {
            Vec::new()
        } else {
            let mut conn = acquire(&self.pool).await?;
            self.engine
                .store_many_quarantined(
                    &mut conn,
                    &self.ctx,
                    &ops[..accepted],
                    &self.quarantined,
                    now_ms()?,
                )
                .await
                .map_err(|error| HubError::failed(format!("store sync operations: {error}")))?
        };
        let mut stored_any = false;
        for (op, outcome) in ops.iter().zip(&outcomes) {
            match outcome {
                StoreOutcome::Stored { .. } => stored_any = true,
                // A writer of a quarantined device: the rest of the page still applies.
                StoreOutcome::Duplicate | StoreOutcome::Refused(StoreRefusal::Quarantined) => {}
                StoreOutcome::Refused(_) if self.hides_refusal(op) => {
                    refusal = None;
                    break;
                }
                StoreOutcome::Refused(store_refusal) => {
                    refusal = Some(match Envelope::decode(op) {
                        Ok(envelope) => {
                            let compacted = self.compacted_vector().await?;
                            refusal_to_wire(
                                *store_refusal,
                                envelope.writer,
                                envelope.seq,
                                &compacted,
                            )
                        }
                        Err(_) => invalid_refusal(),
                    });
                    break;
                }
            }
        }
        let stored = self.stored().await?;
        let mut pushed = VersionVector::new();
        if self.held.is_some() {
            for op in ops {
                if let Ok(envelope) = Envelope::decode(op) {
                    pushed.advance(envelope.writer, envelope.seq);
                }
            }
        }
        Ok((
            ControlMessage::SyncPushResult {
                stored: vector_to_wire(&self.visible_stored(&stored, &pushed)),
                refusal,
            },
            stored_any,
        ))
    }

    /// Whether a refusal of `op` is withheld from the peer: it is held and the operation
    /// belongs to a writer of another device.
    fn hides_refusal(&self, op: &[u8]) -> bool {
        self.held.is_some()
            && Envelope::decode(op).is_ok_and(|envelope| self.hidden(&envelope.writer))
    }

    /// The claim a pull of a held peer reads from. Every writer of another device that the hub
    /// compacted reads as fully held, whatever the peer claimed, so the answer neither asks
    /// for a fresh copy the peer would be refused nor changes with the claim at the compacted
    /// sequence, which a peer could otherwise search for. Skipping only claims behind it would
    /// still serve the authorization operations past it, and so mark where it stands. The
    /// authorization records of those writers reach the peer through the record pages, and
    /// their lanes resume once the peer is no longer held.
    async fn held_claim(&self, known: &VersionVector) -> Result<VersionVector, HubError> {
        let mut claim = known.clone();
        if self.held.is_none() {
            return Ok(claim);
        }
        let compacted: Vec<WriterId> = self
            .compacted_vector()
            .await?
            .iter()
            .map(|(writer, _)| writer)
            .filter(|writer| self.hidden(writer))
            .collect();
        if compacted.is_empty() {
            return Ok(claim);
        }
        let stored = self.stored().await?;
        for writer in compacted {
            claim.advance(writer, stored.get(&writer));
        }
        Ok(claim)
    }

    async fn pull(
        &self,
        known: &VersionVector,
        max_bytes: usize,
    ) -> Result<ControlMessage, HubError> {
        let known = &self.held_claim(known).await?;
        let mut conn = acquire(&self.pool).await?;
        let page = if self.held.is_some() {
            self.engine
                .authorization_ops_after(&mut conn, &self.ctx, known, max_bytes)
                .await
        } else {
            self.engine
                .ops_after(&mut conn, &self.ctx, known, max_bytes)
                .await
        };
        let page = page.map_err(|error| match error {
            SyncError::Compacted { .. } => {
                HubError::rejected(BOOTSTRAP_REQUIRED, error.to_string())
            }
            error => HubError::failed(format!("read sync operations: {error}")),
        })?;
        Ok(ControlMessage::SyncOps {
            ops: ops_to_wire(&page.ops),
            more: page.more,
        })
    }

    /// Consecutive operation hashes of `writer` from `from_seq`, none for a held peer asking
    /// about a writer of another device.
    async fn hashes(
        &self,
        writer: WriterId,
        from_seq: u64,
        limit: u32,
    ) -> Result<ControlMessage, HubError> {
        if self.hidden(&writer) {
            return Ok(ControlMessage::SyncHashList { hashes: Vec::new() });
        }
        let mut conn = acquire(&self.pool).await?;
        let hashes = self
            .engine
            .op_hashes(&mut conn, &self.ctx, writer, from_seq, limit)
            .await
            .map_err(|error| HubError::failed(format!("read sync log: {error}")))?;
        let consecutive = hashes
            .iter()
            .zip(from_seq..)
            .take_while(|((seq, _), expected)| seq == expected)
            .map(|((_, hash), _)| hash_to_wire(hash))
            .collect();
        Ok(ControlMessage::SyncHashList {
            hashes: consecutive,
        })
    }

    /// The signed operation of `writer` at the hub's stored head, none for a held peer asking
    /// about a writer of another device or when compaction dropped its body.
    async fn writer_head(&self, writer: WriterId) -> Result<ControlMessage, HubError> {
        if self.hidden(&writer) {
            return Ok(ControlMessage::SyncWriterHeadOp { op: None });
        }
        let head = self.stored().await?.get(&writer);
        if head == 0 {
            return Ok(ControlMessage::SyncWriterHeadOp { op: None });
        }
        let mut conn = acquire(&self.pool).await?;
        let op = self
            .engine
            .operation_at(&mut conn, &self.ctx, writer, head)
            .await
            .map_err(|error| HubError::failed(format!("read sync log: {error}")))?;
        Ok(ControlMessage::SyncWriterHeadOp {
            op: op.as_deref().map(bytes_to_wire),
        })
    }
}

/// How many leading operations may be stored, and the refusal of the first that may not: an
/// envelope that does not decode, or, when `pusher` is set, the genesis of an unknown writer
/// certified for another device. Later checks are the engine's.
fn admit_geneses(
    ops: &[Vec<u8>],
    known: &VersionVector,
    pusher: Option<&str>,
) -> (usize, Option<SyncRefusal>) {
    for (index, op) in ops.iter().enumerate() {
        let Ok(envelope) = Envelope::decode(op) else {
            return (index, Some(invalid_refusal()));
        };
        let Some(device_id) = pusher else {
            continue;
        };
        if envelope.seq != 1 || known.get(&envelope.writer) > 0 {
            continue;
        }
        let foreign = match envelope.genesis() {
            Ok((_, certificate)) => certificate.certificate.device_id != device_id,
            Err(_) => false,
        };
        if foreign {
            return (
                index,
                Some(SyncRefusal {
                    code: SyncRefusalCode::UnknownWriter,
                    writer: Some(envelope.writer.to_hex()),
                    seq: Some(envelope.seq),
                }),
            );
        }
    }
    (ops.len(), None)
}

fn invalid_refusal() -> SyncRefusal {
    SyncRefusal {
        code: SyncRefusalCode::Invalid,
        writer: None,
        seq: None,
    }
}

/// The wire refusal of a pushed operation. A fork inside the operations the hub compacted
/// cannot be re-sealed against bodies the hub dropped, so the peer is told to bootstrap.
pub(crate) fn refusal_to_wire(
    refusal: StoreRefusal,
    writer: WriterId,
    seq: Seq,
    compacted: &VersionVector,
) -> SyncRefusal {
    let (code, seq) = match refusal {
        StoreRefusal::Fork { seq } if compacted.covers(&writer, seq) => {
            (SyncRefusalCode::BootstrapRequired, seq)
        }
        StoreRefusal::Fork { seq } => (SyncRefusalCode::Fork, seq),
        StoreRefusal::Gap { expected } => (SyncRefusalCode::Gap, expected),
        StoreRefusal::Revoked | StoreRefusal::Quarantined => (SyncRefusalCode::Revoked, seq),
        StoreRefusal::UnknownWriter | StoreRefusal::Unenrolled => {
            (SyncRefusalCode::UnknownWriter, seq)
        }
        StoreRefusal::NewerFormatGenesis => (SyncRefusalCode::NewerFormat, seq),
        StoreRefusal::Malformed
        | StoreRefusal::WrongSpace
        | StoreRefusal::BadSignature
        | StoreRefusal::Untrusted => (SyncRefusalCode::Invalid, seq),
        StoreRefusal::WriterLimit => (SyncRefusalCode::WriterLimit, seq),
    };
    SyncRefusal {
        code,
        writer: Some(writer.to_hex()),
        seq: Some(seq),
    }
}

fn invalid(message: String) -> HubError {
    HubError::rejected("invalid_sync_request", message)
}

async fn acquire(pool: &SqlitePool) -> Result<sqlx::pool::PoolConnection<sqlx::Sqlite>, HubError> {
    pool.acquire()
        .await
        .map_err(|error| HubError::failed(format!("acquire sync connection: {error}")))
}

fn now_ms() -> Result<u64, HubError> {
    super::now_ms().map_err(HubError::failed)
}
