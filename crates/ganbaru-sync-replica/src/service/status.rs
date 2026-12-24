//! The sync status a device reports: its state, role, counts, connection, and degraded reasons,
//! in the wire names the frontend reads.

use crate::peer_builds::{BuildBook, RelayBuildNote};
use crate::peer_reach::ReachBook;
pub use crate::relay::RelayProblem;
use ganbaru_sync::stability::{DeviceAcknowledgement, DeviceStanding};
use ganbaru_sync::{ClockWarning, DeviceNames, DeviceRef, SyncStatus};
use ganbaru_sync_contracts::OlderSide;
use ganbaru_sync_network::dial::{DialAddressClass, validate_dial_endpoint};
use ganbaru_sync_network::protocol::{BuildPlatform, PeerBuild};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;

/// The wire name of a [`SyncPhase`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncState {
    /// The vault is not synced with other devices.
    #[default]
    Off,
    /// Current with the hub, or the hub with nothing to do.
    Idle,
    /// An exchange is running.
    Syncing,
    /// The hub cannot be reached; changes queue locally.
    Offline,
    /// Exchanges are paused on this device; sealing continues.
    Paused,
    /// The person key has not reached this device yet.
    WaitingForIdentity,
    /// The last exchange or pass failed.
    Error,
}

/// What the service is doing for the active vault, with the problem that stopped it, so a state
/// and an error that contradict each other cannot be reported.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SyncPhase {
    /// The vault is not synced with other devices.
    #[default]
    Off,
    /// Current with the hub, or the hub with nothing to do. The coordinator stays idle while
    /// paused, since it still serves its members; `paused` carries the switch.
    Idle,
    /// An exchange is running.
    Syncing,
    /// An enrolled device's exchanges are paused; sealing continues.
    Paused,
    /// The person key has not reached this device yet.
    WaitingForIdentity,
    /// The hub cannot be reached; changes queue locally.
    Offline {
        /// Why the hub was not reached.
        error: String,
    },
    /// The last exchange or pass failed.
    Error {
        /// The native error text.
        error: String,
        /// The problem the interface explains in its own words, if it is one of those.
        code: Option<SyncErrorCode>,
    },
}

impl SyncPhase {
    /// An offline phase.
    pub fn offline(error: impl Into<String>) -> Self {
        Self::Offline {
            error: error.into(),
        }
    }

    /// A failed phase.
    pub fn error(error: impl Into<String>, code: Option<SyncErrorCode>) -> Self {
        Self::Error {
            error: error.into(),
            code,
        }
    }

    /// The wire name.
    pub const fn state(&self) -> SyncState {
        match self {
            Self::Off => SyncState::Off,
            Self::Idle => SyncState::Idle,
            Self::Syncing => SyncState::Syncing,
            Self::Paused => SyncState::Paused,
            Self::WaitingForIdentity => SyncState::WaitingForIdentity,
            Self::Offline { .. } => SyncState::Offline,
            Self::Error { .. } => SyncState::Error,
        }
    }

    /// The native error text of an offline or failed phase.
    pub fn last_error(&self) -> Option<&str> {
        match self {
            Self::Offline { error } | Self::Error { error, .. } => Some(error),
            _ => None,
        }
    }

    /// The code of a failed phase.
    pub const fn code(&self) -> Option<SyncErrorCode> {
        match self {
            Self::Error { code, .. } => *code,
            _ => None,
        }
    }
}

/// The phase of a pass and whether the selected log removed the coordinator, which outlasts
/// every phase: the device keeps syncing with members and an anchor server, and the
/// interface keeps explaining the removal. On the wire it is `state`, `lastError`, and
/// `lastErrorCode`, where a failure's own code wins over the removal.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct SyncCondition {
    phase: SyncPhase,
    coordinator_removed: bool,
}

impl SyncCondition {
    fn last_error_code(&self) -> Option<SyncErrorCode> {
        self.phase.code().or(self
            .coordinator_removed
            .then_some(SyncErrorCode::CoordinatorRemoved))
    }
}

impl Serialize for SyncCondition {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(3))?;
        map.serialize_entry("state", &self.phase.state())?;
        map.serialize_entry("lastError", &self.phase.last_error())?;
        map.serialize_entry("lastErrorCode", &self.last_error_code())?;
        map.end()
    }
}

/// The side of the exchange this device takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncRole {
    /// The coordinator, which enrolled devices exchange with.
    Hub,
    /// An enrolled device.
    Client,
}

/// Stored operations that cannot be applied, by reason.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HeldView {
    pub newer_format: usize,
    pub newer_manifest: usize,
    pub invalid: usize,
}

/// A count for one replicated table, by name, so the frontend presents it through the
/// registration of the owning domain.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableCount {
    pub table: String,
    pub count: usize,
}

impl TableCount {
    fn list(counts: &[(&'static str, usize)]) -> Vec<Self> {
        counts
            .iter()
            .map(|(table, count)| Self {
                table: (*table).to_string(),
                count: *count,
            })
            .collect()
    }
}

/// A sync problem the interface explains in its own words rather than with `last_error`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncErrorCode {
    /// The hub refused a new writer of this device, which reached the writers a device or the
    /// vault may have.
    WriterLimit,
    /// The hub compacted operations this device lacks, so it pulls nothing until it receives
    /// a fresh copy of the vault. Local changes still reach the hub.
    BootstrapRequired,
    /// The selected log removed the coordinator this device syncs through, so it exchanges only
    /// authorization records with it and syncs with the other members until it syncs through
    /// another computer or its copy is recovered.
    CoordinatorRemoved,
    /// The anchor server speaks an older protocol, so it stopped answering this device.
    ServerNeedsUpdate,
    /// The anchor server speaks a newer protocol than this build reads, so this device needs an
    /// update before it exchanges with it again.
    DeviceNeedsUpdate,
    /// The coordinator claims a fork of this device's writer and shows no signed operation
    /// for it, so the writer stays in place and the device exchanges with the other members.
    ForkClaimUnproven,
}

/// Why the coordinator does not count an enrolled device toward stability.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DeviceStandingView {
    /// The device stored nothing for long enough that compaction no longer waits for it.
    Dormant,
    /// The enrollment record has no valid time; the device must be enrolled again.
    RelinkRequired,
}

/// An enrolled device the coordinator does not count, with the reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UncountedDevice {
    pub device: DeviceRef,
    pub standing: DeviceStandingView,
}

/// When the coordinator last stored an acknowledgement from an enrolled device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceAcknowledgementView {
    pub device: DeviceRef,
    /// When the operation the device last acknowledged with was stored, in Unix milliseconds,
    /// `None` when it has acknowledged nothing yet.
    pub last_acknowledged_at_ms: Option<u64>,
}

/// The kind of network an enrolled device reached its coordinator over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncConnectionNetwork {
    /// A private, link-local, or on-link address of the local network.
    Lan,
    /// The shared address space of overlay networks such as Tailscale.
    Overlay,
}

/// How this enrolled device reached its coordinator.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncConnectionView {
    pub network: SyncConnectionNetwork,
    /// The coordinator endpoint, as `address:port`.
    pub address: String,
}

impl SyncConnectionView {
    /// The connection through `endpoint`, or `None` for an endpoint no dial would reach.
    pub fn reached(endpoint: SocketAddr) -> Option<Self> {
        let network = match validate_dial_endpoint(endpoint).ok()? {
            DialAddressClass::Overlay => SyncConnectionNetwork::Overlay,
            DialAddressClass::PrivateLan
            | DialAddressClass::GlobalIpv6
            | DialAddressClass::Loopback => SyncConnectionNetwork::Lan,
        };
        Some(Self {
            network,
            address: endpoint.to_string(),
        })
    }
}

/// What the last relay pass of this app run moved, and what still waits.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayDeliveryView {
    /// When the pass finished, in Unix milliseconds.
    pub last_pass_at_ms: u64,
    /// Sealed records the pass delivered to the relay.
    pub sent: usize,
    /// Sealed records the pass received from the relay.
    pub received: usize,
    /// Operations of this installation's writers the relay does not hold yet. `None` when the
    /// pass ended before the relay reported what it holds, so delivery is unknown.
    pub undelivered: Option<u64>,
    pub uploaded_files: usize,
    pub downloaded_files: usize,
    /// Files left for a later pass on a metered network.
    pub deferred_files: usize,
    /// The relay's stored bytes and quota as it last reported them.
    pub stored_bytes: u64,
    pub quota_bytes: u64,
    /// When the relay last answered this device, in Unix milliseconds, `None` when it has not
    /// answered during this app run.
    pub last_contact_at_ms: Option<u64>,
    /// Why the pass stopped early or what the relay needs from an administrator.
    pub problem: Option<RelayProblem>,
}

impl RelayDeliveryView {
    /// The counts of `pass`, finished at `now_ms`, when the relay answered. A pass that stopped
    /// before the relay reported its state keeps the storage figures of `previous`.
    pub fn of(pass: &crate::relay::RelayPass, now_ms: u64, previous: Option<&Self>) -> Self {
        let (stored_bytes, quota_bytes) = if pass.undelivered.is_some() {
            (pass.stored_bytes, pass.quota_bytes)
        } else {
            Self::storage_of(previous)
        };
        Self {
            last_pass_at_ms: now_ms,
            last_contact_at_ms: Some(now_ms),
            sent: pass.pushed,
            received: pass.pulled,
            undelivered: pass.undelivered,
            uploaded_files: pass.uploaded,
            downloaded_files: pass.downloaded,
            deferred_files: pass.deferred_assets,
            stored_bytes,
            quota_bytes,
            problem: pass.problem,
        }
    }

    /// A pass that could not reach or use the relay at `now_ms`, which knows nothing about
    /// delivery. The last contact moves to `now_ms` when the relay answered with the refusal,
    /// and otherwise stays the one of `previous`, like the storage figures.
    pub fn failed(problem: RelayProblem, now_ms: u64, previous: Option<&Self>) -> Self {
        let (stored_bytes, quota_bytes) = Self::storage_of(previous);
        Self {
            last_pass_at_ms: now_ms,
            last_contact_at_ms: if problem.relay_answered() {
                Some(now_ms)
            } else {
                previous.and_then(|view| view.last_contact_at_ms)
            },
            stored_bytes,
            quota_bytes,
            problem: Some(problem),
            ..Self::default()
        }
    }

    fn storage_of(previous: Option<&Self>) -> (u64, u64) {
        previous.map_or((0, 0), |view| (view.stored_bytes, view.quota_bytes))
    }
}

/// Why this device may sync late or not at all, each with a recovery action the interface
/// offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncDegradedReason {
    /// Android restricts the app's background work.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    BackgroundRestricted,
    /// Android placed the app in the restricted standby bucket.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    StandbyRestricted,
    /// The system refused connections to the local network.
    LocalNetworkDenied,
    /// A firewall blocks peers or discovery until the user allows the local network.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    FirewallAuthorizationRequired,
    /// A firewall blocks other members from reaching this member desktop's listener until the
    /// user allows peers to connect.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    FirewallPeerListenerBlocked,
}

/// The degraded reasons of one pass, without repeats and in a fixed order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DegradedReasons(BTreeSet<SyncDegradedReason>);

impl DegradedReasons {
    /// Adds `reason` when `present` holds.
    pub fn note(&mut self, reason: SyncDegradedReason, present: bool) {
        if present {
            self.0.insert(reason);
        }
    }

    pub fn into_vec(self) -> Vec<SyncDegradedReason> {
        self.0.into_iter().collect()
    }
}

/// What reached this device in a version newer than it reads, so this device needs an update.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NewerSource {
    /// An enrolled device speaks a newer protocol.
    EnrolledDevice,
    /// The anchor server speaks a newer protocol.
    AnchorServer,
    /// The relay speaks a newer protocol.
    Relay,
    /// Stored operations in a newer format or of a newer vault schema wait for an update.
    HeldOperations,
    /// Contact mailbox messages of a newer version wait for an update.
    MailboxMessages,
}

/// Who needs an update because the two sides of an exchange speak versions the other does not
/// read. One projection serves the sync section, the sync button, and the updates button.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionProblemsView {
    /// What this device met in a newer version, in a fixed order; any entry means this device
    /// needs an update.
    pub this_device: Vec<NewerSource>,
    /// Enrolled devices older than this one, in device id order.
    pub older_devices: Vec<DeviceRef>,
    /// Whether the anchor server is older than this device.
    pub server_needs_update: bool,
    /// Whether the relay is older than this device.
    pub relay_needs_update: bool,
}

impl VersionProblemsView {
    /// Whether any side needs an update.
    pub fn any(&self) -> bool {
        !self.this_device.is_empty()
            || !self.older_devices.is_empty()
            || self.server_needs_update
            || self.relay_needs_update
    }
}

/// The builds the user's own devices and relay last reported, so the updates panel can name the
/// ones that run an older release even while they still sync.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerBuildsView {
    /// The build this device runs, when the host reports one.
    pub this_device: Option<BuildView>,
    /// Enrolled devices the selected log still holds whose build this device saw, in device id
    /// order. A device never seen is absent.
    pub devices: Vec<DeviceBuildView>,
    /// The vault's relay, when it reported a release version.
    pub relay: Option<RelayBuildView>,
}

/// An application version and the platform it runs on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildView {
    pub app_version: String,
    pub platform: BuildPlatform,
}

/// The build an enrolled device last reported.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceBuildView {
    pub device: DeviceRef,
    pub app_version: String,
    pub platform: BuildPlatform,
    /// When this device last heard from the device, in Unix milliseconds: the later of the
    /// recorded build and a contact during this app run.
    pub observed_at_ms: u64,
    /// Whether the device answers this one, or None when nothing was heard from it this app run.
    pub reachable: Option<bool>,
}

/// The release version the relay last reported.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayBuildView {
    pub version: String,
    /// When this device last saw the version, in Unix milliseconds.
    pub observed_at_ms: u64,
}

impl PeerBuildsView {
    /// The view of `book`, naming devices through `names`, with `this_device` the build this
    /// device runs and `reach` whether the others answered by `now_ms`.
    pub fn of(
        book: &BuildBook,
        names: &DeviceNames,
        this_device: Option<&PeerBuild>,
        reach: &ReachBook,
        now_ms: u64,
    ) -> Self {
        Self {
            this_device: this_device.map(|build| BuildView {
                app_version: build.app_version.clone(),
                platform: build.platform,
            }),
            devices: book
                .devices
                .iter()
                .map(|(device_id, build)| DeviceBuildView {
                    device: names.describe(device_id),
                    app_version: build.app_version.clone(),
                    platform: build.platform,
                    observed_at_ms: reach
                        .last_heard_ms(device_id)
                        .map_or(build.observed_ms, |heard| heard.max(build.observed_ms)),
                    reachable: reach.reachable(device_id, now_ms),
                })
                .collect(),
            relay: book.relay.as_ref().map(|relay| RelayBuildView {
                version: relay.version.clone(),
                observed_at_ms: relay.observed_ms,
            }),
        }
    }
}

/// The version gaps a pass met with enrolled devices and the anchor server, by device id, until
/// [`SyncStatusView::settle_versions`] names them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VersionNotes {
    devices: BTreeMap<String, OlderSide>,
    server: Option<OlderSide>,
    /// Builds hubs of the own vault answered this pass, by device id.
    builds: BTreeMap<String, PeerBuild>,
    /// Whether each enrolled device this pass dialed answered, by device id.
    reach: BTreeMap<String, bool>,
    /// What the relay pass of the own vault learned about the relay build.
    relay_build: RelayBuildNote,
}

impl VersionNotes {
    /// Records a gap with enrolled device `device_id`, where `side` is the older side from this
    /// device's view.
    pub fn note_device(&mut self, device_id: &str, side: OlderSide) {
        self.devices.insert(device_id.to_string(), side);
    }

    /// Records a gap with the anchor server.
    pub fn note_server(&mut self, side: OlderSide) {
        self.server = Some(side);
    }

    /// Records that the own vault hub `device_id` answered running `build`.
    pub fn note_build(&mut self, device_id: &str, build: PeerBuild) {
        self.builds.insert(device_id.to_string(), build);
    }

    /// Records whether dialing enrolled device `device_id` this pass reached it, even when it then
    /// refused the exchange.
    pub fn note_reach(&mut self, device_id: &str, answered: bool) {
        self.reach.insert(device_id.to_string(), answered);
    }

    /// The dial outcomes noted this pass, which the notes no longer hold afterwards.
    pub fn take_reach(&mut self) -> BTreeMap<String, bool> {
        std::mem::take(&mut self.reach)
    }

    /// Records what the relay pass of the own vault learned about the relay build.
    pub fn note_relay_build(&mut self, note: RelayBuildNote) {
        self.relay_build = note;
    }

    /// The builds noted this pass, which the notes no longer hold afterwards.
    pub fn take_builds(&mut self) -> (BTreeMap<String, PeerBuild>, RelayBuildNote) {
        (
            std::mem::take(&mut self.builds),
            std::mem::take(&mut self.relay_build),
        )
    }
}

/// The sync status of the active vault.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatusView {
    /// Changed only through [`SyncStatusView::set_phase`] and
    /// [`SyncStatusView::mark_coordinator_removed`].
    #[serde(flatten)]
    condition: SyncCondition,
    pub role: Option<SyncRole>,
    pub paused: bool,
    pub last_exchange_at_ms: Option<u64>,
    pub pending_local_changes: usize,
    pub waiting: usize,
    pub held: HeldView,
    /// Rows with open conflicts, per table.
    pub conflicts: Vec<TableCount>,
    /// Recovery offers, per table of their root row.
    pub recovery: Vec<TableCount>,
    /// Changes of this device the anchor has not confirmed storing. A removal sequenced before
    /// the anchor stores them excludes them, so the interface asks to reach the anchor.
    pub unconfirmed: usize,
    /// When the oldest unconfirmed change was stored, in Unix milliseconds.
    pub oldest_unconfirmed_at_ms: Option<u64>,
    /// Superseded versions this device keeps until the anchor confirms the changes that
    /// superseded them.
    pub displaced_versions: usize,
    /// On an enrolled device, since when no pass in this app run reached the anchor, directly or
    /// as the coordinator, in Unix milliseconds. `None` while the anchor answers, on the
    /// coordinator, and before the first pass.
    pub anchor_unreachable_since_ms: Option<u64>,
    /// Devices whose merged edits carry clocks far ahead of this device, so they win
    /// concurrent edits until the clocks agree.
    pub clock_ahead_devices: Vec<DeviceRef>,
    /// On the coordinator, enrolled devices it does not count toward stability, in device id
    /// order.
    pub uncounted_devices: Vec<UncountedDevice>,
    /// On the coordinator, the last acknowledgement of every other enrolled device, in device id
    /// order.
    pub device_acknowledgements: Vec<DeviceAcknowledgementView>,
    /// How an enrolled device last reached its coordinator in this app run. It stays after a
    /// failed dial, so the interface pairs it with `state`.
    pub connection: Option<SyncConnectionView>,
    /// Why connectivity is degraded, in a fixed order.
    pub degraded: Vec<SyncDegradedReason>,
    /// The last relay pass of this app run, while the sync space uses a relay.
    pub relay: Option<RelayDeliveryView>,
    /// Who needs an update, settled at the end of each pass.
    pub versions: VersionProblemsView,
    /// The builds of the user's own devices and relay, settled at the end of each pass.
    pub builds: PeerBuildsView,
    /// The gaps the pass met so far, which [`Self::settle_versions`] turns into `versions`.
    #[serde(skip)]
    pub version_notes: VersionNotes,
}

impl SyncStatusView {
    /// What the service is doing, with the problem that stopped it.
    pub fn phase(&self) -> &SyncPhase {
        &self.condition.phase
    }

    /// The wire name of the phase.
    pub fn state(&self) -> SyncState {
        self.condition.phase.state()
    }

    /// The native error text of an offline or failed phase.
    pub fn last_error(&self) -> Option<&str> {
        self.condition.phase.last_error()
    }

    /// The problem the interface explains in its own words.
    pub fn last_error_code(&self) -> Option<SyncErrorCode> {
        self.condition.last_error_code()
    }

    /// Whether the selected log removed the coordinator this device syncs through.
    pub fn coordinator_removed(&self) -> bool {
        self.condition.coordinator_removed
    }

    /// Moves to `phase`, replacing the state, the error, and its code together.
    pub fn set_phase(&mut self, phase: SyncPhase) {
        self.condition.phase = phase;
    }

    /// The status to publish while a pass exchanges: `current`, the view the pass is building,
    /// in the syncing phase, with every field the pass settles only at its end (counts,
    /// versions, builds, relay, and device lists) taken from `published`, so a running pass
    /// never blanks what the interface shows.
    pub fn syncing(published: &Self, current: &Self) -> Self {
        let mut syncing = published.clone();
        syncing.condition = SyncCondition {
            phase: SyncPhase::Syncing,
            coordinator_removed: current.condition.coordinator_removed,
        };
        syncing.role = current.role;
        syncing.paused = current.paused;
        syncing.last_exchange_at_ms = current.last_exchange_at_ms;
        syncing.anchor_unreachable_since_ms = current.anchor_unreachable_since_ms;
        syncing.connection = current.connection.clone();
        syncing.degraded = current.degraded.clone();
        syncing
    }

    /// Records that the selected log removed the coordinator, for the rest of the pass.
    pub fn mark_coordinator_removed(&mut self) {
        self.condition.coordinator_removed = true;
    }

    /// Copies the engine counts into the view.
    pub fn set_counts(&mut self, status: &SyncStatus) {
        self.pending_local_changes = status.pending_captures;
        self.waiting = status.waiting;
        self.held = HeldView {
            newer_format: status.held.newer_format,
            newer_manifest: status.held.newer_manifest,
            invalid: status.held.invalid,
        };
        self.conflicts = TableCount::list(&status.conflicts);
        self.recovery = TableCount::list(&status.recovery);
        self.unconfirmed = status.unconfirmed;
        self.oldest_unconfirmed_at_ms = status.oldest_unconfirmed_ms;
        self.displaced_versions = status.displaced;
    }

    /// Reports when each enrolled device last acknowledged, and names the ones the coordinator
    /// does not count, with why, both in device id order.
    pub fn set_device_standings(&mut self, devices: &[DeviceAcknowledgement], names: &DeviceNames) {
        let mut acknowledgements: Vec<(&str, Option<u64>)> = devices
            .iter()
            .map(|device| (device.device_id.as_str(), device.acknowledged_at_ms))
            .collect();
        acknowledgements.sort();
        self.device_acknowledgements = acknowledgements
            .into_iter()
            .map(
                |(device_id, last_acknowledged_at_ms)| DeviceAcknowledgementView {
                    device: names.describe(device_id),
                    last_acknowledged_at_ms,
                },
            )
            .collect();
        let mut uncounted: Vec<(&str, DeviceStandingView)> = devices
            .iter()
            .filter_map(|device| {
                let standing = match device.standing {
                    DeviceStanding::Counted => return None,
                    DeviceStanding::Dormant => DeviceStandingView::Dormant,
                    DeviceStanding::RelinkRequired => DeviceStandingView::RelinkRequired,
                };
                Some((device.device_id.as_str(), standing))
            })
            .collect();
        uncounted.sort();
        self.uncounted_devices = uncounted
            .into_iter()
            .map(|(device_id, standing)| UncountedDevice {
                device: names.describe(device_id),
                standing,
            })
            .collect();
    }

    /// Names the devices of writers with far-ahead clocks, once per device, in device id order.
    /// A writer missing from `status` has no known device and is skipped.
    pub fn set_clock_ahead(
        &mut self,
        status: &SyncStatus,
        warnings: &[ClockWarning],
        devices: &DeviceNames,
    ) {
        let device_ids: BTreeSet<&str> = warnings
            .iter()
            .filter_map(|warning| {
                status
                    .writers
                    .iter()
                    .find(|summary| summary.writer == warning.writer)
                    .map(|summary| summary.device_id.as_str())
            })
            .collect();
        self.clock_ahead_devices = device_ids
            .into_iter()
            .map(|device_id| devices.describe(device_id))
            .collect();
    }

    /// Turns the gaps noted during the pass, the relay problem, held operations, and whether
    /// contact mailbox messages wait for an update into `versions`, naming older devices
    /// through `devices`. The builds noted during the pass stay for the build book.
    pub fn settle_versions(&mut self, devices: &DeviceNames, mailbox_waiting: bool) {
        let gaps = std::mem::take(&mut self.version_notes.devices);
        let server = self.version_notes.server.take();
        let mut this_device = BTreeSet::new();
        let mut older_devices = Vec::new();
        for (device_id, side) in &gaps {
            match side {
                OlderSide::Local => {
                    this_device.insert(NewerSource::EnrolledDevice);
                }
                OlderSide::Remote => older_devices.push(devices.describe(device_id)),
            }
        }
        if server == Some(OlderSide::Local) {
            this_device.insert(NewerSource::AnchorServer);
        }
        let relay_side = self
            .relay
            .as_ref()
            .and_then(|relay| relay.problem)
            .and_then(|problem| problem.older_side());
        if relay_side == Some(OlderSide::Local) {
            this_device.insert(NewerSource::Relay);
        }
        if self.held.newer_format > 0 || self.held.newer_manifest > 0 {
            this_device.insert(NewerSource::HeldOperations);
        }
        if mailbox_waiting {
            this_device.insert(NewerSource::MailboxMessages);
        }
        self.versions = VersionProblemsView {
            this_device: this_device.into_iter().collect(),
            older_devices,
            server_needs_update: server == Some(OlderSide::Remote),
            relay_needs_update: relay_side == Some(OlderSide::Remote),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_sync::{WriterState, WriterSummary};
    use ganbaru_sync_contracts::{Hlc, WriterId};
    use std::collections::HashMap;

    fn phases() -> Vec<SyncPhase> {
        let mut phases = vec![
            SyncPhase::Off,
            SyncPhase::Idle,
            SyncPhase::Syncing,
            SyncPhase::Paused,
            SyncPhase::WaitingForIdentity,
            SyncPhase::offline("unreachable"),
            SyncPhase::error("failed", None),
        ];
        for code in [
            SyncErrorCode::WriterLimit,
            SyncErrorCode::BootstrapRequired,
            SyncErrorCode::CoordinatorRemoved,
            SyncErrorCode::ServerNeedsUpdate,
            SyncErrorCode::DeviceNeedsUpdate,
            SyncErrorCode::ForkClaimUnproven,
        ] {
            phases.push(SyncPhase::error("failed", Some(code)));
        }
        phases
    }

    fn condition_wire(view: &SyncStatusView) -> serde_json::Value {
        let wire = serde_json::to_value(view).expect("serialize status");
        serde_json::json!([wire["state"], wire["lastError"], wire["lastErrorCode"]])
    }

    #[test]
    fn only_an_offline_or_failed_phase_reports_an_error_and_only_a_failure_its_code() {
        for phase in phases() {
            let mut view = SyncStatusView::default();
            view.set_phase(phase.clone());
            let wire = serde_json::to_value(&view).expect("serialize status");
            let state = serde_json::to_value(phase.state()).expect("serialize state");
            assert_eq!(wire["state"], state, "{phase:?}");
            let erring = matches!(phase.state(), SyncState::Offline | SyncState::Error);
            assert_eq!(!wire["lastError"].is_null(), erring, "{phase:?}");
            assert_eq!(
                !wire["lastErrorCode"].is_null(),
                phase.code().is_some(),
                "{phase:?}"
            );
        }
    }

    #[test]
    fn a_new_phase_replaces_the_error_and_code_of_the_last_one() {
        for before in phases() {
            for after in phases() {
                let mut moved = SyncStatusView::default();
                moved.set_phase(before.clone());
                moved.set_phase(after.clone());
                let mut fresh = SyncStatusView::default();
                fresh.set_phase(after.clone());
                assert_eq!(
                    condition_wire(&moved),
                    condition_wire(&fresh),
                    "{before:?} then {after:?}"
                );
            }
        }
    }

    #[test]
    fn a_removed_coordinator_stays_reported_in_every_phase_unless_a_failure_names_its_own_code() {
        for phase in phases() {
            let mut view = SyncStatusView::default();
            view.mark_coordinator_removed();
            view.set_phase(phase.clone());
            let expected = phase.code().unwrap_or(SyncErrorCode::CoordinatorRemoved);
            assert_eq!(view.last_error_code(), Some(expected), "{phase:?}");
            assert_eq!(
                serde_json::to_value(&view).expect("serialize status")["lastErrorCode"],
                serde_json::to_value(expected).expect("serialize code"),
                "{phase:?}"
            );
        }
        // An anchor server that answers after the coordinator was found removed clears the
        // offline error but not the removal.
        let mut view = SyncStatusView::default();
        view.set_phase(SyncPhase::offline(
            "the selected log removed the coordinator",
        ));
        view.mark_coordinator_removed();
        view.set_phase(SyncPhase::Idle);
        assert_eq!(
            condition_wire(&view),
            serde_json::json!(["idle", null, "coordinatorRemoved"])
        );
    }

    fn summary(writer: WriterId, device_id: &str) -> WriterSummary {
        WriterSummary {
            writer,
            device_id: device_id.to_string(),
            state: WriterState::Active,
            stored: 1,
            applied: 1,
        }
    }

    #[test]
    fn far_ahead_writers_name_each_device_once() {
        let laptop_old = WriterId::from_bytes([1; 16]);
        let laptop_new = WriterId::from_bytes([2; 16]);
        let phone = WriterId::from_bytes([3; 16]);
        let unknown = WriterId::from_bytes([4; 16]);
        let status = SyncStatus {
            writers: vec![
                summary(laptop_old, "laptop"),
                summary(laptop_new, "laptop"),
                summary(phone, "phone"),
            ],
            ..SyncStatus::default()
        };
        let clock = Hlc::new(u64::MAX, 0);
        let warnings =
            [laptop_new, unknown, laptop_old].map(|writer| ClockWarning { writer, clock });
        let devices = DeviceNames::new(
            "phone",
            HashMap::from([("laptop".to_string(), "Work laptop".to_string())]),
        );
        let mut view = SyncStatusView::default();
        view.set_clock_ahead(&status, &warnings, &devices);
        assert_eq!(view.clock_ahead_devices, vec![devices.describe("laptop")]);
        assert_eq!(
            view.clock_ahead_devices[0].device_label.as_deref(),
            Some("Work laptop")
        );

        view.set_clock_ahead(&status, &[], &devices);
        assert!(view.clock_ahead_devices.is_empty());
    }

    #[test]
    fn version_gaps_name_who_needs_an_update_and_reach_the_frontend_in_its_wire_names() {
        let devices = DeviceNames::new(
            "phone",
            HashMap::from([("laptop".to_string(), "Work laptop".to_string())]),
        );
        let mut view = SyncStatusView::default();
        view.settle_versions(&devices, false);
        assert!(!view.versions.any());

        view.version_notes.note_device("tablet", OlderSide::Local);
        view.version_notes.note_device("laptop", OlderSide::Remote);
        view.version_notes.note_device("desktop", OlderSide::Local);
        view.version_notes.note_server(OlderSide::Remote);
        view.relay = Some(RelayDeliveryView::failed(
            RelayProblem::DeviceNeedsUpdate,
            1,
            None,
        ));
        view.held.newer_manifest = 2;
        view.settle_versions(&devices, true);
        let wire = serde_json::to_value(&view).expect("serialize status");
        assert!(wire.get("versionNotes").is_none());
        assert_eq!(
            wire["versions"],
            serde_json::json!({
                "thisDevice": ["enrolledDevice", "relay", "heldOperations", "mailboxMessages"],
                "olderDevices": [{
                    "deviceId": "laptop",
                    "deviceLabel": "Work laptop",
                    "ownDevice": false
                }],
                "serverNeedsUpdate": true,
                "relayNeedsUpdate": false
            })
        );

        // The notes are spent, so a pass that meets no gap clears the problems it named.
        view.relay = None;
        view.held.newer_manifest = 0;
        view.settle_versions(&devices, false);
        assert_eq!(view.versions, VersionProblemsView::default());

        view.version_notes.note_server(OlderSide::Local);
        view.relay = Some(RelayDeliveryView::failed(
            RelayProblem::RelayNeedsUpdate,
            1,
            None,
        ));
        view.settle_versions(&devices, false);
        assert_eq!(view.versions.this_device, vec![NewerSource::AnchorServer]);
        assert!(view.versions.relay_needs_update && !view.versions.server_needs_update);
    }

    #[test]
    fn builds_reach_the_frontend_in_their_wire_names_and_spend_their_notes() {
        use crate::peer_builds::{BuildBook, ObservedBuild, ObservedRelay};
        let devices = DeviceNames::new(
            "phone",
            HashMap::from([("laptop".to_string(), "Work laptop".to_string())]),
        );
        let mut book = BuildBook::default();
        book.devices.insert(
            "laptop".to_string(),
            ObservedBuild {
                app_version: "1.2.0".to_string(),
                platform: BuildPlatform::Desktop,
                observed_ms: 700,
            },
        );
        book.relay = Some(ObservedRelay {
            fingerprint: "ab".repeat(32),
            version: "1.3.0-beta.1".to_string(),
            observed_ms: 800,
        });
        let own = PeerBuild {
            app_version: "1.3.0".to_string(),
            platform: BuildPlatform::Android,
        };
        let mut reach = crate::peer_reach::ReachBook::default();
        reach.dialed("laptop", true, 900);
        let view = SyncStatusView {
            builds: PeerBuildsView::of(&book, &devices, Some(&own), &reach, 1_000),
            ..SyncStatusView::default()
        };
        let wire = serde_json::to_value(&view).expect("serialize status");
        assert_eq!(
            wire["builds"],
            serde_json::json!({
                "thisDevice": { "appVersion": "1.3.0", "platform": "android" },
                "devices": [{
                    "device": {
                        "deviceId": "laptop",
                        "deviceLabel": "Work laptop",
                        "ownDevice": false
                    },
                    "appVersion": "1.2.0",
                    "platform": "desktop",
                    "observedAtMs": 900,
                    "reachable": true
                }],
                "relay": { "version": "1.3.0-beta.1", "observedAtMs": 800 }
            })
        );

        let mut notes = VersionNotes::default();
        notes.note_build("laptop", own.clone());
        notes.note_relay_build(RelayBuildNote::Unconfigured);
        let (builds, relay) = notes.take_builds();
        assert_eq!(builds.get("laptop"), Some(&own));
        assert_eq!(relay, RelayBuildNote::Unconfigured);
        let (builds, relay) = notes.take_builds();
        assert!(builds.is_empty());
        assert_eq!(relay, RelayBuildNote::Unknown);
    }

    #[test]
    fn settling_versions_keeps_the_builds_hubs_answered() {
        let build = PeerBuild {
            app_version: "1.2.0".to_string(),
            platform: BuildPlatform::Desktop,
        };
        let mut view = SyncStatusView::default();
        view.version_notes.note_device("laptop", OlderSide::Remote);
        view.version_notes.note_build("laptop", build.clone());
        view.settle_versions(&DeviceNames::new("phone", HashMap::new()), false);

        assert_eq!(view.versions.older_devices.len(), 1);
        let (builds, _) = view.version_notes.take_builds();
        assert_eq!(builds.get("laptop"), Some(&build));
    }

    #[test]
    fn uncounted_devices_are_named_in_device_id_order_with_their_standing() {
        let device = |device_id: &str, standing| DeviceAcknowledgement {
            device_id: device_id.to_string(),
            acknowledged: ganbaru_sync_contracts::VersionVector::new(),
            acknowledged_at_ms: (device_id == "laptop").then_some(700),
            last_stored_ms: None,
            standing,
        };
        let devices = [
            device("tablet", DeviceStanding::RelinkRequired),
            device("laptop", DeviceStanding::Counted),
            device("phone", DeviceStanding::Dormant),
        ];
        let names = DeviceNames::new(
            "hub",
            HashMap::from([("phone".to_string(), "Old phone".to_string())]),
        );
        let mut view = SyncStatusView::default();
        view.set_device_standings(&devices, &names);
        let wire = serde_json::to_value(&view).expect("serialize status");
        let uncounted = wire["uncountedDevices"]
            .as_array()
            .expect("uncounted devices");
        assert_eq!(uncounted.len(), 2);
        assert_eq!(uncounted[0]["standing"], "dormant");
        assert_eq!(uncounted[0]["device"]["deviceLabel"], "Old phone");
        assert_eq!(uncounted[1]["standing"], "relinkRequired");
        let acknowledgements = wire["deviceAcknowledgements"]
            .as_array()
            .expect("device acknowledgements");
        assert_eq!(acknowledgements.len(), 3);
        assert_eq!(acknowledgements[0]["device"]["deviceId"], "laptop");
        assert_eq!(acknowledgements[0]["lastAcknowledgedAtMs"], 700);
        assert_eq!(acknowledgements[1]["device"]["deviceLabel"], "Old phone");
        assert_eq!(
            acknowledgements[1]["lastAcknowledgedAtMs"],
            serde_json::Value::Null
        );
        assert_eq!(
            serde_json::to_value(SyncErrorCode::BootstrapRequired).expect("serialize code"),
            "bootstrapRequired"
        );

        view.set_device_standings(&devices[1..2], &names);
        assert!(view.uncounted_devices.is_empty());
    }

    #[test]
    fn connection_and_degraded_reasons_reach_the_frontend_in_its_wire_names() {
        let mut reasons = DegradedReasons::default();
        reasons.note(SyncDegradedReason::FirewallPeerListenerBlocked, true);
        reasons.note(SyncDegradedReason::FirewallAuthorizationRequired, true);
        reasons.note(SyncDegradedReason::StandbyRestricted, false);
        reasons.note(SyncDegradedReason::LocalNetworkDenied, true);
        reasons.note(SyncDegradedReason::BackgroundRestricted, true);
        reasons.note(SyncDegradedReason::LocalNetworkDenied, true);
        let view = SyncStatusView {
            connection: SyncConnectionView::reached("100.64.0.7:43821".parse().expect("endpoint")),
            degraded: reasons.into_vec(),
            ..SyncStatusView::default()
        };
        let wire = serde_json::to_value(&view).expect("serialize status");
        assert_eq!(
            wire["connection"],
            serde_json::json!({ "network": "overlay", "address": "100.64.0.7:43821" })
        );
        assert_eq!(
            wire["degraded"],
            serde_json::json!([
                "backgroundRestricted",
                "localNetworkDenied",
                "firewallAuthorizationRequired",
                "firewallPeerListenerBlocked"
            ])
        );
        let empty = serde_json::to_value(SyncStatusView::default()).expect("serialize status");
        assert_eq!(empty["connection"], serde_json::Value::Null);
        assert_eq!(empty["degraded"], serde_json::json!([]));
        assert_eq!(empty["anchorUnreachableSinceMs"], serde_json::Value::Null);
        assert!(
            empty
                .as_object()
                .is_some_and(|fields| fields.contains_key("anchorUnreachableSinceMs"))
        );
    }

    #[test]
    fn relay_delivery_counts_reach_the_frontend_in_its_wire_names() {
        let pass = crate::relay::RelayPass {
            pushed: 4,
            pulled: 2,
            undelivered: Some(1),
            uploaded: 1,
            deferred_assets: 3,
            stored_bytes: 4_096,
            quota_bytes: 1_048_576,
            ..Default::default()
        };
        let view = SyncStatusView {
            relay: Some(RelayDeliveryView::of(&pass, 900, None)),
            ..SyncStatusView::default()
        };
        let wire = serde_json::to_value(&view).expect("serialize status");
        assert_eq!(
            wire["relay"],
            serde_json::json!({
                "lastPassAtMs": 900,
                "sent": 4,
                "received": 2,
                "undelivered": 1,
                "uploadedFiles": 1,
                "downloadedFiles": 0,
                "deferredFiles": 3,
                "storedBytes": 4_096,
                "quotaBytes": 1_048_576,
                "lastContactAtMs": 900,
                "problem": null,
            })
        );
        let previous = RelayDeliveryView {
            last_contact_at_ms: Some(3),
            ..RelayDeliveryView::of(&pass, 3, None)
        };
        let failed = RelayDeliveryView::failed(RelayProblem::Unreachable, 7, Some(&previous));
        assert_eq!(failed.problem, Some(RelayProblem::Unreachable));
        assert_eq!((failed.sent, failed.last_pass_at_ms), (0, 7));
        assert_eq!(failed.last_contact_at_ms, Some(3));
        assert_eq!(failed.undelivered, None);
        assert_eq!(
            (failed.stored_bytes, failed.quota_bytes),
            (4_096, 1_048_576)
        );
        let wire = serde_json::to_value(&failed).expect("serialize relay");
        assert_eq!(wire["problem"], "unreachable");
        assert_eq!(wire["undelivered"], serde_json::Value::Null);
        let refused = RelayDeliveryView::failed(RelayProblem::AccessRefused, 9, Some(&previous));
        assert_eq!(refused.last_contact_at_ms, Some(9));
        let wire = serde_json::to_value(&refused).expect("serialize relay");
        assert_eq!(wire["problem"], "accessRefused");
        let stopped =
            RelayDeliveryView::of(&crate::relay::RelayPass::default(), 11, Some(&previous));
        assert_eq!(stopped.undelivered, None);
        assert_eq!(
            (stopped.stored_bytes, stopped.quota_bytes),
            (4_096, 1_048_576)
        );
        let empty = serde_json::to_value(SyncStatusView::default()).expect("serialize status");
        assert_eq!(empty["relay"], serde_json::Value::Null);
    }

    #[test]
    fn sync_status_reports_conflict_and_recovery_counts_per_table() {
        let status = SyncStatus {
            conflicts: vec![("quick_notes", 2), ("quick_note_tags", 1)],
            recovery: vec![("quick_notes", 3)],
            ..SyncStatus::default()
        };
        let mut view = SyncStatusView::default();
        view.set_counts(&status);
        let count = |table: &str, count| TableCount {
            table: table.to_string(),
            count,
        };
        assert_eq!(
            view.conflicts,
            vec![count("quick_notes", 2), count("quick_note_tags", 1)]
        );
        assert_eq!(view.recovery, vec![count("quick_notes", 3)]);
        let wire = serde_json::to_value(&view).expect("serialize status");
        assert_eq!(
            wire["recovery"],
            serde_json::json!([{ "table": "quick_notes", "count": 3 }])
        );

        view.set_counts(&SyncStatus::default());
        assert!(view.conflicts.is_empty() && view.recovery.is_empty());
    }

    #[test]
    fn sync_status_reports_unconfirmed_changes_and_their_age() {
        let status = SyncStatus {
            unconfirmed: 4,
            oldest_unconfirmed_ms: Some(1_800_000_000_000),
            displaced: 3,
            ..SyncStatus::default()
        };
        let mut view = SyncStatusView::default();
        view.set_counts(&status);
        let wire = serde_json::to_value(&view).expect("serialize status");
        assert_eq!(wire["unconfirmed"], serde_json::json!(4));
        assert_eq!(wire["displacedVersions"], serde_json::json!(3));
        assert_eq!(
            wire["oldestUnconfirmedAtMs"],
            serde_json::json!(1_800_000_000_000_u64)
        );

        view.set_counts(&SyncStatus::default());
        let wire = serde_json::to_value(&view).expect("serialize status");
        assert_eq!(wire["unconfirmed"], serde_json::json!(0));
        assert_eq!(wire["oldestUnconfirmedAtMs"], serde_json::Value::Null);
    }

    #[test]
    fn syncing_status_keeps_what_the_last_pass_settled() {
        let mut published = SyncStatusView::default();
        published.set_phase(SyncPhase::Idle);
        published.waiting = 3;
        published.conflicts = vec![TableCount {
            table: "notes_pages".to_string(),
            count: 2,
        }];
        published.versions.server_needs_update = true;
        published.role = Some(SyncRole::Hub);
        let current = SyncStatusView {
            role: Some(SyncRole::Client),
            paused: false,
            last_exchange_at_ms: Some(42),
            ..SyncStatusView::default()
        };

        let syncing = SyncStatusView::syncing(&published, &current);

        assert_eq!(syncing.state(), SyncState::Syncing);
        assert_eq!(syncing.waiting, 3);
        assert_eq!(syncing.conflicts, published.conflicts);
        assert!(syncing.versions.server_needs_update);
        assert_eq!(syncing.builds, published.builds);
        assert_eq!(syncing.role, Some(SyncRole::Client));
        assert_eq!(syncing.last_exchange_at_ms, Some(42));
        assert!(!syncing.coordinator_removed());
    }
}
