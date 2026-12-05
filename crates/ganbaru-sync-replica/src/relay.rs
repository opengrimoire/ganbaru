//! The device side of the encrypted relay. One pass connects to the relay the space's server
//! configuration names, authenticates with the access key of the newest key epoch this
//! replica holds, keeps the relay's epochs and admin set in step with the verified
//! authorization chain, and moves sealed records and asset chunks both ways.
//!
//! The relay is untrusted. Every pulled frame is bounded before it is decoded, every record and
//! chunk authenticates under a key this replica opened from its own envelope before it is used,
//! and opened operations reach the store only through the verified operation path. Epoch
//! entries the relay serves are offered to the record store, which keeps only what verifies.

mod assets;
pub(crate) mod authorization;
mod checkpoint;
mod connection;
pub(crate) mod epoch;
pub mod head;
mod hold;
pub mod mailbox;
pub(crate) mod proposal;
mod settle;

pub use proposal::{MAX_RELAYED_PROPOSAL_AGE_MS, ProposalRole, RelayedProposal, relay_timely};

pub use checkpoint::{RelayCheckpoint, fetch_relay_checkpoint};
pub use connection::{
    Claimant, Connection, claim_space, claim_space_authorized, probe, remove_space,
};
pub use hold::{INCOMPATIBLE_HOLD_MS, RelayHold};

use self::epoch::{CatchUpRead, CaughtUp, Registrable, RelayAdmins};
use self::settle::{Settled, Unexplained};
use crate::assets::AssetStore;
use crate::records::RecordExchange;
use ganbaru_sync::assets::AssetRef;
use ganbaru_sync::{
    AuthorizationView, Engine, RelayKeys, SpaceContext, SpaceKeyHolder, StoreOutcome, StoreRefusal,
    SyncError,
};
use ganbaru_sync_contracts::bounds::MAX_RELAY_ASSET_BYTES;
use ganbaru_sync_contracts::ids::parse_hex;
use ganbaru_sync_contracts::relay::MAX_RELAY_RECORD_BYTES;
use ganbaru_sync_contracts::{
    AdminKeyPair, AdminPublicKey, DeviceRole, Envelope, OlderSide, RelayAccessKeyPair,
    RelayAssetId, ServerMode, SignedCertificate, SpaceId, VersionVector, WriterId,
};
use ganbaru_sync_network::dial::LoopbackPolicy;
use ganbaru_sync_network::protocol::SyncSeq;
use ganbaru_sync_network::protocol::relay::{
    MAX_RELAY_ADMIN_KEYS, MAX_RELAY_EPOCH_ENTRY_BYTES, MAX_RELAY_PAGE_RECORDS, RELAY_AUTH_DOMAIN,
    RELAY_EPOCH_DOMAIN, RELAY_PAGE_BYTES, RelayAdminCommand, RelayPushOutcome, RelayRefusalCode,
    RelayRequest, RelayResponse, RelayVersions, RelayWriterRange, check_relay_version,
    decode_relay_bytes, encode_relay_bytes, relay_refusal_side,
};
use serde::Serialize;
use sqlx::{Connection as _, SqliteConnection, SqlitePool};
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Epoch steps one pass takes before it stops, so a relay that keeps moving cannot hold a pass.
const MAX_EPOCH_STEPS: usize = 16;
/// Operation bytes requested from the log for one push page. Sealing adds the certificate and
/// framing to each operation, and the page splits again at the relay's text bound.
const PUSH_READ_BYTES: usize = RELAY_PAGE_BYTES / 2;
/// Asset size a metered connection still moves; larger files wait for an unmetered one.
pub const METERED_MAX_ASSET_BYTES: u32 = 1024 * 1024;
/// Asset size an unmetered connection moves, the relay's own bound.
pub const UNMETERED_MAX_ASSET_BYTES: u32 = {
    assert!(MAX_RELAY_ASSET_BYTES <= u32::MAX as usize);
    MAX_RELAY_ASSET_BYTES as u32
};

/// The base64url length of `bytes` bytes, as the relay bounds record text.
const fn base64_length(bytes: usize) -> usize {
    (bytes * 4).div_ceil(3)
}

const MAX_PUSH_TEXT_BYTES: usize = base64_length(RELAY_PAGE_BYTES);

/// Where the space's relay listens and the certificate it must present.
#[derive(Clone, PartialEq, Eq)]
pub struct RelayTarget {
    /// Addresses as `host:port`, tried in order.
    pub endpoints: Vec<String>,
    /// SHA-256 of the relay's DER certificate.
    pub certificate_fingerprint: [u8; 32],
}

impl std::fmt::Debug for RelayTarget {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RelayTarget")
            .field("endpoints", &self.endpoints)
            .finish_non_exhaustive()
    }
}

impl RelayTarget {
    /// The relay the selected server configuration names, `None` when the space has no server
    /// or its server runs as an anchor.
    pub fn of(view: &AuthorizationView) -> Option<Self> {
        let server = view.server.as_ref()?;
        (server.mode == ServerMode::Relay).then(|| Self {
            endpoints: server.endpoints.clone(),
            certificate_fingerprint: server.certificate_fingerprint,
        })
    }
}

/// Bounds of one relay pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RelayLimits {
    /// Bytes after which a direction stops, normally [`crate::client::MAX_EXCHANGE_BYTES`].
    pub max_bytes: usize,
    /// Largest asset this pass moves; larger ones wait, see [`METERED_MAX_ASSET_BYTES`].
    pub max_asset_bytes: u32,
    /// Whether loopback relay addresses are dialed; release builds refuse them.
    pub loopback: LoopbackPolicy,
}

/// What one relay pass did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RelayPass {
    /// Operations the relay stored from this pass.
    pub pushed: usize,
    /// Operations this replica stored from the relay.
    pub pulled: usize,
    /// Authorization records this replica stored from the relay's authorization lane.
    pub records: usize,
    /// Proposals the relay stored from this pass.
    pub deposited: usize,
    /// Log heads the relay stored from this pass, each an answer to a joining device.
    pub heads: usize,
    /// Proposals the relay served the anchor, in arrival order, which the pass of the space
    /// sequences.
    pub proposals: Vec<RelayedProposal>,
    /// Operations this replica holds that the relay refused to take, which wait for a direct
    /// connection or a later pass. `None` when the pass stopped before the relay reported what
    /// it holds, so nothing is known about delivery.
    pub undelivered: Option<u64>,
    /// Asset files the relay stored from this pass.
    pub uploaded: usize,
    /// Asset files this replica stored from the relay.
    pub downloaded: usize,
    /// Asset files left for an unmetered connection.
    pub deferred_assets: usize,
    /// Epochs this pass registered on the relay.
    pub registered: Vec<u32>,
    /// The epoch an admin repair restored on the relay, when this pass repaired one.
    pub repaired: Option<u32>,
    /// Epoch the pass authenticated with last.
    pub epoch: u32,
    /// Encrypted bytes the relay stores for the space, and its quota.
    pub stored_bytes: u64,
    pub quota_bytes: u64,
    /// A direction stopped at its bound with more to move, pulled records may reference assets
    /// that become downloadable only after they apply, or a rotation registered during the pass
    /// left its session behind the relay's epoch.
    pub more: bool,
    /// Why part of the pass stopped.
    pub problem: Option<RelayProblem>,
    /// The log text behind [`Self::problem`].
    pub detail: Option<String>,
    /// The release version the relay reported when it accepted this pass, when it reported one.
    pub server_version: Option<String>,
}

impl RelayPass {
    fn note(&mut self, problem: RelayProblem, detail: String) {
        if self.problem.is_none() {
            self.problem = Some(problem);
            self.detail = Some(detail);
        }
    }
}

/// Why a relay pass, or part of it, stopped. The interface shows each as localized text; the
/// detail behind it stays in the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RelayProblem {
    /// No relay address answered, the pinned certificate did not match, or the relay did not
    /// answer in time.
    Unreachable,
    /// The relay speaks an older protocol version than this build reads, so the relay needs an
    /// update.
    RelayNeedsUpdate,
    /// The relay speaks a newer protocol version than this build reads, so this device needs an
    /// update.
    DeviceNeedsUpdate,
    /// The relay holds no space or mailbox with this id: it was never claimed or created, or it
    /// was removed.
    NotClaimed,
    /// The relay already holds this space or mailbox, so a setup code cannot claim it again.
    AlreadyClaimed,
    /// The setup code is unknown, expired, or already used.
    SetupCodeRefused,
    /// The relay refused this device's access key.
    AccessRefused,
    /// The relay refused an admin command of this device.
    AdminRefused,
    /// The relay is at its connection budget or rate limit.
    Busy,
    /// The space holds the most writers the relay allows.
    WriterLimit,
    /// The space that answers for a claim already claimed the most spaces the relay allows.
    /// Only a claim reports it, so it never reaches a delivery status.
    ClaimLimit,
    /// The mailbox, or this network address's share of it, is at its quota. Only a mailbox
    /// deposit reports it, so it never reaches a delivery status.
    MailboxFull,
    /// The relay refused a request for another reason.
    Refused,
    /// This device holds no key epoch of the space yet.
    NoKeys,
    /// The relay's epoch did not settle within one pass.
    EpochUnsettled,
    /// The relay is at a key epoch this device cannot open yet.
    EpochAhead,
    /// The relay's key epoch or the record of one is not the chain's, which the anchor repairs.
    EpochDisputed,
    /// The relay lacks the records before a key epoch, so members behind it wait for a direct
    /// connection.
    RelayBehind,
    /// The relay's admin set is full.
    AdminSetFull,
    /// The relay holds a gap before this device's operations.
    Gap,
    /// The relay trimmed operations this device lacks.
    Trimmed,
    /// This device refused a record or key epoch record the relay served.
    RecordRefused,
    /// The relay holds a fork of this device's writer.
    Fork,
    /// The relay reported more to pull but sent nothing new.
    NoProgress,
    /// The relay or this device refused an asset file.
    AssetRefused,
    /// A local fault on this device.
    Failed,
}

impl RelayProblem {
    /// The problem a relay refusal reports. A version refusal that names no window is read as
    /// one from a relay older than the window field, see [`relay_refusal_side`].
    fn of_refusal(code: RelayRefusalCode) -> Self {
        match code {
            RelayRefusalCode::Version => Self::of_version_refusal(None),
            RelayRefusalCode::UnknownSpace | RelayRefusalCode::UnknownMailbox => Self::NotClaimed,
            RelayRefusalCode::SpaceExists | RelayRefusalCode::MailboxExists => Self::AlreadyClaimed,
            RelayRefusalCode::Token => Self::SetupCodeRefused,
            RelayRefusalCode::StaleEpoch => Self::EpochUnsettled,
            RelayRefusalCode::Unauthenticated
            | RelayRefusalCode::UnknownEpoch
            | RelayRefusalCode::Authentication => Self::AccessRefused,
            RelayRefusalCode::AdminSignature
            | RelayRefusalCode::AdminCounter
            | RelayRefusalCode::AdminSet => Self::AdminRefused,
            RelayRefusalCode::Busy | RelayRefusalCode::RateLimited => Self::Busy,
            RelayRefusalCode::WriterLimit => Self::WriterLimit,
            RelayRefusalCode::ClaimLimit => Self::ClaimLimit,
            RelayRefusalCode::BadRequest
            | RelayRefusalCode::BadRecord
            | RelayRefusalCode::NotFound
            | RelayRefusalCode::AssetMismatch
            | RelayRefusalCode::MailboxFull
            | RelayRefusalCode::AuthorizationFull
            | RelayRefusalCode::ProposalsFull
            | RelayRefusalCode::UnknownCheckpoint
            | RelayRefusalCode::CheckpointFull => Self::Refused,
        }
    }

    /// The problem of a version refusal from a relay that reads `supported`.
    pub fn of_version_refusal(supported: Option<RelayVersions>) -> Self {
        match relay_refusal_side(supported) {
            OlderSide::Local => Self::DeviceNeedsUpdate,
            OlderSide::Remote => Self::RelayNeedsUpdate,
        }
    }

    /// The problem of a relay that answered with `version`, `None` when this build reads it.
    pub fn of_answered_version(version: u16) -> Option<Self> {
        check_relay_version(version)
            .err()
            .map(|gap| match gap.older() {
                OlderSide::Local => Self::DeviceNeedsUpdate,
                OlderSide::Remote => Self::RelayNeedsUpdate,
            })
    }

    /// Which side a version problem asks to update, `None` for any other problem.
    pub fn older_side(self) -> Option<OlderSide> {
        match self {
            Self::DeviceNeedsUpdate => Some(OlderSide::Local),
            Self::RelayNeedsUpdate => Some(OlderSide::Remote),
            _ => None,
        }
    }

    /// Whether a fault reporting this problem means the relay answered, so it counts as
    /// contact with the relay.
    pub fn relay_answered(self) -> bool {
        matches!(
            self,
            Self::RelayNeedsUpdate
                | Self::DeviceNeedsUpdate
                | Self::NotClaimed
                | Self::AlreadyClaimed
                | Self::SetupCodeRefused
                | Self::AccessRefused
                | Self::EpochUnsettled
                | Self::AdminRefused
                | Self::Busy
                | Self::WriterLimit
                | Self::ClaimLimit
                | Self::MailboxFull
                | Self::Refused
        )
    }
}

/// A relay fault: the problem the interface reports and the detail the log keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayError {
    pub problem: RelayProblem,
    pub detail: String,
}

impl RelayError {
    /// A fault reporting `problem`.
    pub fn new(problem: RelayProblem, detail: impl Into<String>) -> Self {
        Self {
            problem,
            detail: detail.into(),
        }
    }
}

/// A local fault, known only by its text.
impl From<String> for RelayError {
    fn from(detail: String) -> Self {
        Self::new(RelayProblem::Failed, detail)
    }
}

impl std::fmt::Display for RelayError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.detail)
    }
}

impl std::error::Error for RelayError {}

/// One replica's view for a relay pass.
pub struct RelaySession<'a> {
    pub engine: &'a Engine,
    pub pool: &'a SqlitePool,
    pub ctx: &'a SpaceContext,
    /// The device this installation is in the space.
    pub own_device_id: &'a str,
    /// The record exchange of the vault, whose budgets and storage backstop bound the records
    /// the relay serves and which remembers what this device read of the relay's lane.
    pub records: &'a RecordExchange,
    /// The installation's keys, which open its envelopes of each key epoch.
    pub holder: &'a dyn SpaceKeyHolder,
    /// The installation's admin key, which keeps the relay's admin set and repairs a wrong
    /// epoch registration while this device is a live admin.
    pub admin: Option<&'a AdminKeyPair>,
    /// Every writer this installation sealed with.
    pub own_writers: &'a BTreeSet<WriterId>,
    /// Devices this installation quarantined, whose writers' operations it does not store.
    pub quarantined: &'a BTreeSet<String>,
    /// The vault's managed asset files; without it only records move.
    pub assets: Option<&'a Arc<dyn AssetStore>>,
    /// What the pass does with the proposal lane.
    pub proposals: ProposalRole,
    pub limits: RelayLimits,
}

/// How an authentication attempt ended.
enum Authenticated {
    /// The relay accepted the credential. `current` is its current epoch, or for a credential
    /// that only catches up the epoch after its own, whose entry is all it reads.
    Session {
        connection: Box<Connection>,
        current: u32,
    },
    /// The relay is at an older epoch than the one offered.
    UnknownEpoch,
    /// The relay moved past the epoch offered and its catch-up window ended or was revoked.
    Closed,
    /// The relay holds another access key for the epoch.
    KeyMismatch,
}

impl RelaySession<'_> {
    /// Runs one pass against `target`. Errors are transport or local faults; refusals of
    /// particular records or assets are reported in [`RelayPass::problem`]. What the pass did is
    /// in `pass` even when it ends in an error: the proposals it read spent the lane's window, so
    /// a caller that dropped them would wait for the next one.
    pub async fn pass(&self, target: &RelayTarget, pass: &mut RelayPass) -> Result<(), RelayError> {
        let relay = self.relay_peer(target);
        let mut keys = self.open_keys().await?;
        let Some(mut epoch) = keys.newest_epoch() else {
            return Err(RelayError::new(
                RelayProblem::NoKeys,
                "this device holds no key epoch of the space yet",
            ));
        };
        let mut steps = 0usize;
        let mut healed = false;
        let (mut connection, current) = loop {
            steps += 1;
            if steps > MAX_EPOCH_STEPS {
                return Err(RelayError::new(
                    RelayProblem::EpochUnsettled,
                    "the relay's epoch did not settle within one pass",
                ));
            }
            let met = match self.authenticate(target, &keys, epoch).await? {
                Authenticated::Session {
                    mut connection,
                    current,
                } if current == epoch => {
                    if !healed
                        && self
                            .heal_epoch_entry(&mut connection, (&keys, epoch), pass)
                            .await?
                    {
                        // Once per pass, so a relay that keeps losing the record holds no pass.
                        healed = true;
                        continue;
                    }
                    break (connection, current);
                }
                Authenticated::Session { connection, .. } => {
                    // The relay is at a newer epoch than any key this replica holds.
                    let at = (connection, epoch);
                    match self
                        .catch_up(target, &relay, at, CatchUpRead::Records, pass)
                        .await?
                    {
                        CaughtUp::Advanced => {
                            keys = self.open_keys().await?;
                            epoch = keys.newest_epoch().unwrap_or(epoch);
                            continue;
                        }
                        CaughtUp::Disputed => Unexplained::Disputed,
                        CaughtUp::Stopped => Unexplained::Ahead,
                    }
                }
                Authenticated::Closed => Unexplained::Ahead,
                Authenticated::UnknownEpoch => {
                    match self.catch_up_relay(target, &keys, epoch, pass).await? {
                        Settled::Retry => continue,
                        Settled::Stop => return Ok(()),
                    }
                }
                Authenticated::KeyMismatch => Unexplained::KeyMismatch,
            };
            match self.settle(target, (&keys, epoch), met, pass).await? {
                Settled::Retry => {}
                Settled::Stop => return Ok(()),
            }
        };
        pass.epoch = current;
        pass.server_version = connection.server_version().map(str::to_string);
        self.pull_authorization(&mut connection, &keys, &relay, pass)
            .await?;
        // A removed device still holds the current credential until the rotation, so nothing new
        // reaches the relay before it.
        let compacted = if self.view().await?.pending_removal.is_some() {
            VersionVector::new()
        } else {
            if let Some(store) = self.assets {
                self.upload_assets(&mut connection, &keys, store, current, pass)
                    .await?;
            }
            self.push(&mut connection, &keys, current, pass).await?
        };
        let drained = self.pull(&mut connection, &keys, pass).await?;
        if pass.pulled > 0 && self.assets.is_some() {
            pass.more = true;
        }
        // Before the admin set, so an admin whose key the relay does not hold yet still proposes.
        self.move_proposals(&mut connection, &keys, current, &relay, pass)
            .await?;
        // Taking a key away only narrows the set, so every live admin pass retires the keys
        // its chain removed or demoted, drained or not. Adding keys waits until this replica
        // holds everything the relay holds for it, so an admin that lags behind a demotion
        // never restores the demoted key.
        self.keep_authority(&mut connection, pass).await?;
        if let Some(admin) = self.admin
            && drained
            && self.is_live_admin().await?
        {
            self.keep_admin_set(&mut connection, admin, pass).await?;
        }
        self.push_authorization(&mut connection, &keys, current, &relay, pass)
            .await?;
        if let Some(store) = self.assets {
            self.download_assets(&mut connection, &keys, store, pass)
                .await?;
        }
        match connection.request(&RelayRequest::State).await? {
            RelayResponse::State {
                writers,
                stored_bytes,
                quota_bytes,
                ..
            } => {
                pass.stored_bytes = stored_bytes;
                pass.quota_bytes = quota_bytes;
                let reached = relay_ranges(&writers)?;
                pass.undelivered = Some(self.undelivered(&reached, &compacted).await?);
            }
            // A rotation registered during this pass left the session stale: delivery stays
            // unknown and the next pass runs at the new epoch.
            RelayResponse::Refused {
                code: RelayRefusalCode::StaleEpoch,
                ..
            } => pass.more = true,
            other => return Err(unexpected("State", &other)),
        }
        Ok(())
    }

    /// Long poll after a pass: whether the relay holds records past this replica's log before
    /// its bounded wait ends. Authenticates at the newest epoch this replica holds.
    pub async fn wait(&self, target: &RelayTarget) -> Result<bool, RelayError> {
        let keys = self.open_keys().await?;
        let epoch = keys
            .newest_epoch()
            .ok_or_else(|| "this device holds no key epoch of the space yet".to_string())?;
        let Authenticated::Session { mut connection, .. } =
            self.authenticate(target, &keys, epoch).await?
        else {
            return Ok(true);
        };
        let have = vector_to_relay(&self.stored().await?);
        let relay = self.relay_peer(target);
        let request = RelayRequest::Wait {
            have,
            authorization_after: self.records.lane_cursor(&relay),
            proposals_after: match self.proposals {
                ProposalRole::Sequence => self.records.proposal_wait(&relay),
                ProposalRole::Idle | ProposalRole::Deposit(_) => None,
            },
        };
        match connection.request(&request).await? {
            RelayResponse::Waited { ready } => Ok(ready),
            // The relay is past this session's epoch, which the next pass catches up with.
            RelayResponse::Refused {
                code: RelayRefusalCode::StaleEpoch,
                ..
            } => Ok(true),
            other => Err(unexpected("Waited", &other)),
        }
    }

    async fn open_keys(&self) -> Result<RelayKeys, RelayError> {
        let mut conn = acquire(self.pool).await?;
        self.engine
            .relay_keys(&mut conn, self.ctx, self.holder)
            .await
            .map_err(|error| format!("read sync space keys: {error}").into())
    }

    async fn view(&self) -> Result<AuthorizationView, RelayError> {
        let mut conn = acquire(self.pool).await?;
        self.engine
            .authorization(&mut conn, self.ctx)
            .await
            .map_err(|error| format!("read authorization state: {error}"))?
            .ok_or_else(|| RelayError::from("the space has no authorization state".to_string()))
    }

    /// Whether this installation's admin key belongs to an admin device the selected chain has
    /// not removed.
    async fn is_live_admin(&self) -> Result<bool, RelayError> {
        let Some(admin) = self.admin else {
            return Ok(false);
        };
        let view = self.view().await?;
        let key = admin.public_key();
        Ok(live_admin_keys(&view).contains(&key))
    }

    async fn stored(&self) -> Result<VersionVector, RelayError> {
        let mut conn = acquire(self.pool).await?;
        self.engine
            .stored_vector(&mut conn, self.ctx)
            .await
            .map_err(|error| format!("read sync log: {error}").into())
    }

    /// Operations of this installation's own writers the relay does not hold: past what the
    /// relay reached and past the floor the log compacted, which no relay can take any more.
    async fn undelivered(
        &self,
        reached: &VersionVector,
        compacted: &VersionVector,
    ) -> Result<u64, RelayError> {
        let stored = self.stored().await?;
        Ok(undelivered_count(
            self.own_writers,
            &stored,
            reached,
            compacted,
        ))
    }

    /// Connects and authenticates at `epoch` on a fresh connection.
    async fn authenticate(
        &self,
        target: &RelayTarget,
        keys: &RelayKeys,
        epoch: u32,
    ) -> Result<Authenticated, RelayError> {
        authenticate(target, keys, epoch, self.limits.loopback).await
    }

    /// Brings a relay that lags behind `newest` up to it: finds the relay's current epoch, then
    /// registers each following epoch with the record that opened it. Nothing is pushed under
    /// the epochs in between, whose credentials a rotation may have left with a removed device.
    /// The caller authenticates again afterwards.
    async fn catch_up_relay(
        &self,
        target: &RelayTarget,
        keys: &RelayKeys,
        newest: u32,
        pass: &mut RelayPass,
    ) -> Result<Settled, RelayError> {
        let mut probe = newest;
        let (mut connection, current) = loop {
            probe = probe
                .checked_sub(1)
                .filter(|epoch| *epoch > 0 && keys.key(*epoch).is_some())
                .ok_or_else(|| {
                    "the relay holds none of the key epochs this device holds".to_string()
                })?;
            match self.authenticate(target, keys, probe).await? {
                Authenticated::Session {
                    connection,
                    current,
                } if current == probe => break (connection, current),
                // Another device moved the relay meanwhile; the next attempt starts over.
                Authenticated::Session { .. } | Authenticated::Closed => return Ok(Settled::Retry),
                Authenticated::UnknownEpoch => continue,
                Authenticated::KeyMismatch => {
                    return self
                        .settle(target, (keys, probe), Unexplained::KeyMismatch, pass)
                        .await;
                }
            }
        };
        let mut at = current;
        while at < newest {
            match self.registrable(&mut connection, (keys, at), pass).await? {
                Registrable::Yes => {}
                Registrable::Healed | Registrable::Stale => return Ok(Settled::Retry),
                Registrable::Disputed => {
                    pass.epoch = newest;
                    pass.note(
                        RelayProblem::EpochDisputed,
                        format!("the relay holds another record of key epoch {at}"),
                    );
                    return Ok(Settled::Stop);
                }
                Registrable::Superseded => {
                    pass.epoch = newest;
                    pass.note(
                        RelayProblem::EpochUnsettled,
                        "the relay waits for the anchor to take its epochs".to_string(),
                    );
                    return Ok(Settled::Stop);
                }
            }
            let next = at + 1;
            self.register(&mut connection, keys, next).await?;
            pass.registered.push(next);
            connection = match self.authenticate(target, keys, next).await? {
                Authenticated::Session { connection, .. } => connection,
                _ => return Ok(Settled::Retry),
            };
            at = next;
        }
        Ok(Settled::Retry)
    }

    async fn own_epoch_entry(&self, epoch: u32) -> Result<Option<Vec<u8>>, RelayError> {
        let mut conn = acquire(self.pool).await?;
        self.engine
            .key_epoch_entry(&mut conn, self.ctx, epoch)
            .await
            .map_err(|error| format!("read key epoch record: {error}").into())
    }

    async fn epoch_entry(&self, epoch: u32) -> Result<Vec<u8>, RelayError> {
        self.own_epoch_entry(epoch).await?.ok_or_else(|| {
            RelayError::from(format!("this device holds no record of key epoch {epoch}"))
        })
    }

    /// Registers `next` with its access key and the record that introduced it, on a connection
    /// authenticated at the epoch before.
    async fn register(
        &self,
        connection: &mut Connection,
        keys: &RelayKeys,
        next: u32,
    ) -> Result<(), RelayError> {
        let entry = self.epoch_entry(next).await?;
        if entry.len() > MAX_RELAY_EPOCH_ENTRY_BYTES {
            return Err(format!("the record of key epoch {next} is too large").into());
        }
        let access = access_key(keys, next)?;
        let signature = access.sign(
            RELAY_EPOCH_DOMAIN,
            &connection.binding().epoch_payload(next),
        );
        let request = RelayRequest::RegisterEpoch {
            epoch: next,
            access_key: encode_relay_bytes(access.public_key().as_bytes()),
            entry: encode_relay_bytes(&entry),
            signature: encode_relay_bytes(&signature),
        };
        match connection.request(&request).await? {
            RelayResponse::EpochRegistered { epoch } if epoch == next => Ok(()),
            other => Err(unexpected("EpochRegistered", &other)),
        }
    }

    /// Adds the keys of live admin devices and the recovery key to the relay's admin set and
    /// removes every other key, so a removed or demoted admin loses relay authority too.
    async fn keep_admin_set(
        &self,
        connection: &mut Connection,
        admin: &AdminKeyPair,
        pass: &mut RelayPass,
    ) -> Result<(), RelayError> {
        let view = self.view().await?;
        let wanted = relay_admin_set(&view);
        let Some(RelayAdmins {
            held, mut counter, ..
        }) = relay_admins(connection, pass).await?
        else {
            return Ok(());
        };
        for key in wanted.difference(&held) {
            if held.len() + 1 > MAX_RELAY_ADMIN_KEYS {
                pass.note(
                    RelayProblem::AdminSetFull,
                    "the relay's admin set is full".to_string(),
                );
                break;
            }
            counter = connection
                .admin(admin, counter + 1, &RelayAdminCommand::AddKey(key))
                .await?;
        }
        for key in held.difference(&wanted) {
            counter = connection
                .admin(admin, counter + 1, &RelayAdminCommand::RemoveKey(key))
                .await?;
        }
        Ok(())
    }

    /// Seals operations under `epoch` with their writers' certificates.
    async fn seal(
        &self,
        keys: &RelayKeys,
        epoch: u32,
        ops: &[Vec<u8>],
        certificates: &mut BTreeMap<WriterId, SignedCertificate>,
    ) -> Result<Vec<(WriterId, String)>, RelayError> {
        let mut sealed = Vec::with_capacity(ops.len());
        for op in ops {
            let envelope = Envelope::decode(op)
                .map_err(|_| "this device holds a malformed operation".to_string())?;
            let certificate = match certificates.entry(envelope.writer) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => {
                    let mut conn = acquire(self.pool).await?;
                    let certificate = self
                        .engine
                        .writer_certificate(&mut conn, self.ctx, envelope.writer)
                        .await
                        .map_err(|error| format!("read writer certificate: {error}"))?
                        .ok_or_else(|| "a stored operation has no stored writer".to_string())?;
                    entry.insert(certificate)
                }
            };
            let record = keys
                .seal_record_at(epoch, op, certificate)
                .map_err(|error| format!("seal relay record: {error}"))?;
            sealed.push((envelope.writer, encode_relay_bytes(&record.encode())));
        }
        Ok(sealed)
    }

    /// Pushes sealed records in pages within the relay's bounds. A writer whose record the
    /// relay refused as a gap stalls: none of its later records in the batch are sent.
    async fn send_records(
        &self,
        connection: &mut Connection,
        sealed: Vec<(WriterId, String)>,
        pass: &mut RelayPass,
    ) -> Result<Sent, RelayError> {
        let mut sent = Sent::default();
        let mut page: Vec<(WriterId, String)> = Vec::new();
        let mut text = 0usize;
        for (writer, record) in sealed {
            if !page.is_empty()
                && (page.len() >= MAX_RELAY_PAGE_RECORDS
                    || text.saturating_add(record.len()) > MAX_PUSH_TEXT_BYTES)
            {
                self.push_page(connection, std::mem::take(&mut page), &mut sent, pass)
                    .await?;
                text = 0;
            }
            text = text.saturating_add(record.len());
            page.push((writer, record));
        }
        if !page.is_empty() {
            self.push_page(connection, page, &mut sent, pass).await?;
        }
        Ok(sent)
    }

    async fn push_page(
        &self,
        connection: &mut Connection,
        page: Vec<(WriterId, String)>,
        sent: &mut Sent,
        pass: &mut RelayPass,
    ) -> Result<(), RelayError> {
        let (writers, records): (Vec<WriterId>, Vec<String>) = page
            .into_iter()
            .filter(|(writer, _)| !sent.stalled.contains(writer))
            .unzip();
        if records.is_empty() {
            return Ok(());
        }
        let outcomes = match connection.request(&RelayRequest::Push { records }).await? {
            RelayResponse::Pushed { outcomes } if outcomes.len() == writers.len() => outcomes,
            other => return Err(unexpected("Pushed", &other)),
        };
        for (writer, outcome) in writers.into_iter().zip(outcomes) {
            match outcome {
                RelayPushOutcome::Stored => pass.pushed += 1,
                RelayPushOutcome::Duplicate
                | RelayPushOutcome::SlotTaken
                | RelayPushOutcome::Trimmed => {}
                RelayPushOutcome::Gap => {
                    sent.stalled.insert(writer);
                }
            }
        }
        Ok(())
    }

    /// [`Self::seals_in`] outside a transaction of the caller.
    async fn seals(&self, keys: &RelayKeys, epoch: u32) -> Result<bool, RelayError> {
        let mut conn = acquire(self.pool).await?;
        self.seals_in(&mut conn, keys, epoch).await
    }

    /// Whether content is sealed for the relay under `epoch`: the selected chain names it as the
    /// newest key epoch, `keys` hold nothing newer, and no removal waits for the next one. A pass
    /// asks again for everything it seals, because a rotation may commit while it runs and the
    /// device the rotation leaves out still reads the relay at `epoch` until it registers.
    async fn seals_in(
        &self,
        conn: &mut SqliteConnection,
        keys: &RelayKeys,
        epoch: u32,
    ) -> Result<bool, RelayError> {
        let view = self
            .engine
            .authorization(conn, self.ctx)
            .await
            .map_err(|error| format!("read authorization state: {error}"))?
            .ok_or_else(|| RelayError::from("the space has no authorization state".to_string()))?;
        Ok(view.pending_removal.is_none()
            && view.key_epoch == epoch
            && keys.newest_epoch() == Some(epoch))
    }

    /// Pushes every operation the relay lacks under the current epoch, from the writer ranges
    /// the relay reports. Returns the floors the log compacted past the relay's ranges, whose
    /// operations no relay can take any more.
    async fn push(
        &self,
        connection: &mut Connection,
        keys: &RelayKeys,
        epoch: u32,
        pass: &mut RelayPass,
    ) -> Result<VersionVector, RelayError> {
        let mut compacted = VersionVector::new();
        if !self.seals(keys, epoch).await? {
            return Ok(compacted);
        }
        let ranges = connection.ranges().await?;
        let stored = self.stored().await?;
        let mut cursor = ranges.clone();
        let mut certificates = BTreeMap::new();
        let mut stalled = false;
        let mut moved = 0usize;
        loop {
            let page = {
                // One snapshot for the fence and the page: a removal committed meanwhile either
                // precedes both, and the page is not read, or follows them, and the page holds
                // nothing written after it.
                let mut conn = acquire(self.pool).await?;
                let mut tx = begin(&mut conn).await?;
                if !self.seals_in(&mut tx, keys, epoch).await? {
                    pass.more = true;
                    break;
                }
                match self
                    .engine
                    .ops_after(&mut tx, self.ctx, &cursor, PUSH_READ_BYTES)
                    .await
                {
                    Ok(page) => page,
                    Err(SyncError::Compacted { writer, seq }) => {
                        cursor.set(writer, seq);
                        compacted.set(writer, seq);
                        continue;
                    }
                    Err(error) => return Err(format!("read sync operations: {error}").into()),
                }
            };
            if page.ops.is_empty() {
                break;
            }
            let sealed = self.seal(keys, epoch, &page.ops, &mut certificates).await?;
            let sent = self.send_records(connection, sealed, pass).await?;
            for op in &page.ops {
                if let Ok(envelope) = Envelope::decode(op) {
                    cursor.advance(envelope.writer, envelope.seq);
                }
            }
            for writer in sent.stalled {
                cursor.set(writer, stored.get(&writer).max(cursor.get(&writer)));
                stalled = true;
            }
            moved += page.ops.iter().map(Vec::len).sum::<usize>();
            if !page.more {
                break;
            }
            if moved >= self.limits.max_bytes {
                pass.more = true;
                break;
            }
        }
        if stalled {
            pass.note(
                RelayProblem::Gap,
                "the relay holds a gap before operations this device holds; they wait for a \
                 direct connection"
                    .to_string(),
            );
        }
        Ok(compacted)
    }

    /// Pulls the records the relay holds at or below the session's epoch that this replica
    /// lacks, and stores the operations they carry through the verified operation path.
    ///
    /// Returns whether the pull drained the relay: the relay reported nothing more to pull,
    /// never reported operations trimmed below its floor, and this replica refused no record.
    /// A stop at the byte bound, a refusal, or a trimmed range means this replica cannot know
    /// what the relay still holds for it, even for a writer it never met.
    async fn pull(
        &self,
        connection: &mut Connection,
        keys: &RelayKeys,
        pass: &mut RelayPass,
    ) -> Result<bool, RelayError> {
        let mut skipped = VersionVector::new();
        let mut moved = 0usize;
        let mut trimmed = false;
        loop {
            let mut known = self.stored().await?;
            known.merge(&skipped);
            let request = RelayRequest::Pull {
                have: vector_to_relay(&known),
            };
            let (records, behind_floor, more) = match connection.request(&request).await? {
                RelayResponse::Records {
                    records,
                    behind_floor,
                    more,
                } => (records, behind_floor, more),
                other => return Err(unexpected("Records", &other)),
            };
            if !behind_floor.is_empty() {
                trimmed = true;
                pass.note(
                    RelayProblem::Trimmed,
                    "the relay trimmed operations this device lacks; link directly with a \
                     device that holds them"
                        .to_string(),
                );
            }
            if records.is_empty() {
                return Ok(!more && !trimmed);
            }
            let mut opened = Vec::with_capacity(records.len());
            for text in &records {
                let bytes = decode_relay_bytes("relay record", text, MAX_RELAY_RECORD_BYTES)?;
                moved += bytes.len();
                match keys.open_record(&bytes) {
                    Ok(record) => opened.push((record.operation, record.certificate)),
                    Err(error) => {
                        pass.note(
                            RelayProblem::RecordRefused,
                            format!("this device refused a relay record: {error}"),
                        );
                        return Ok(false);
                    }
                }
            }
            let outcomes = {
                let mut conn = acquire(self.pool).await?;
                self.engine
                    .store_relay_records(
                        &mut conn,
                        self.ctx,
                        &opened,
                        self.quarantined,
                        crate::now_ms()?,
                    )
                    .await
                    .map_err(|error| format!("store relay operations: {error}"))?
            };
            for ((operation, _), outcome) in opened.iter().zip(&outcomes) {
                match outcome {
                    StoreOutcome::Stored { .. } => pass.pulled += 1,
                    StoreOutcome::Duplicate => {}
                    StoreOutcome::Refused(StoreRefusal::Revoked | StoreRefusal::Quarantined) => {
                        if let Ok(envelope) = Envelope::decode(operation) {
                            skipped.advance(envelope.writer, envelope.seq);
                        }
                    }
                    StoreOutcome::Refused(refusal) => {
                        let writer = Envelope::decode(operation)
                            .map(|envelope| envelope.writer)
                            .map_err(|_| "the relay sent a malformed operation".to_string())?;
                        let own = matches!(refusal, StoreRefusal::Fork { .. })
                            && self.own_writers.contains(&writer);
                        let problem = if own {
                            RelayProblem::Fork
                        } else {
                            RelayProblem::RecordRefused
                        };
                        pass.note(
                            problem,
                            if own {
                                format!(
                                    "the relay holds a fork of this device's writer {}; link \
                                 directly so the device can re-seal it",
                                    writer.to_hex()
                                )
                            } else {
                                format!(
                                    "this device refused a relay operation of writer {}: \
                                 {refusal:?}",
                                    writer.to_hex()
                                )
                            },
                        );
                        return Ok(false);
                    }
                }
            }
            if !more {
                return Ok(!trimmed);
            }
            let mut reached = self.stored().await?;
            reached.merge(&skipped);
            if known.dominates(&reached) {
                pass.note(
                    RelayProblem::NoProgress,
                    "the relay sent no new operations".to_string(),
                );
                return Ok(false);
            }
            if moved >= self.limits.max_bytes {
                pass.more = true;
                return Ok(false);
            }
        }
    }
}

/// Writers whose records the relay refused as a gap in one push.
#[derive(Default)]
struct Sent {
    stalled: BTreeSet<WriterId>,
}

/// Connects to `target` for the space of `keys` and authenticates at `epoch`.
async fn authenticate(
    target: &RelayTarget,
    keys: &RelayKeys,
    epoch: u32,
    loopback: LoopbackPolicy,
) -> Result<Authenticated, RelayError> {
    let access = access_key(keys, epoch)?;
    let mut connection = Connection::open(target, keys.space(), loopback).await?;
    connection.hello().await?;
    let signature = access.sign(RELAY_AUTH_DOMAIN, &connection.binding().auth_payload(epoch));
    let response = connection
        .request(&RelayRequest::Auth {
            epoch,
            signature: encode_relay_bytes(&signature),
        })
        .await?;
    match response {
        RelayResponse::Authenticated {
            epoch: accepted,
            current_epoch,
            server_version,
            ..
        } if accepted == epoch => {
            connection.server_version = server_version;
            Ok(Authenticated::Session {
                connection: Box::new(connection),
                current: current_epoch,
            })
        }
        RelayResponse::Refused {
            code: RelayRefusalCode::UnknownEpoch,
            ..
        } => Ok(Authenticated::UnknownEpoch),
        RelayResponse::Refused {
            code: RelayRefusalCode::StaleEpoch,
            ..
        } => Ok(Authenticated::Closed),
        RelayResponse::Refused {
            code: RelayRefusalCode::Authentication,
            ..
        } => Ok(Authenticated::KeyMismatch),
        other => Err(unexpected("Authenticated", &other)),
    }
}

/// Whether the relay holds the space of `keys` under a claim of this device's: it accepts the
/// access key of an epoch `keys` holds, and its admin set names `admin`.
pub async fn holds_claim(
    target: &RelayTarget,
    keys: &RelayKeys,
    loopback: LoopbackPolicy,
    admin: &AdminPublicKey,
) -> Result<bool, RelayError> {
    let newest = keys.newest_epoch().unwrap_or(0);
    // A relay claimed before a rotation is still at the epoch of the claim.
    let held = (1..=newest)
        .rev()
        .filter(|epoch| keys.key(*epoch).is_some())
        .take(MAX_EPOCH_STEPS);
    for epoch in held {
        match authenticate(target, keys, epoch, loopback).await? {
            Authenticated::Session { mut connection, .. } => {
                let admins = relay_admins(&mut connection, &mut RelayPass::default()).await?;
                return match admins {
                    Some(admins) => Ok(admins.held.contains(admin)),
                    None => Err(past_claim()),
                };
            }
            Authenticated::UnknownEpoch => {}
            Authenticated::Closed => return Err(past_claim()),
            Authenticated::KeyMismatch => return Ok(false),
        }
    }
    Ok(false)
}

/// Another device rotated the space on the relay, so nothing is known about who claimed it until
/// this device holds the newer epoch.
fn past_claim() -> RelayError {
    RelayError::new(
        RelayProblem::EpochUnsettled,
        "the relay is past this device's newest key epoch",
    )
}

/// The relay's admins, or `None` when a rotation registered during this pass left the session
/// stale, in which case the next pass keeps the set.
async fn relay_admins(
    connection: &mut Connection,
    pass: &mut RelayPass,
) -> Result<Option<RelayAdmins>, RelayError> {
    match connection.request(&RelayRequest::State).await? {
        RelayResponse::State {
            admins,
            admin_counter,
            epoch_holder,
            ..
        } => RelayAdmins::of(&admins, admin_counter, epoch_holder.as_deref()).map(Some),
        RelayResponse::Refused {
            code: RelayRefusalCode::StaleEpoch,
            ..
        } => {
            pass.more = true;
            Ok(None)
        }
        other => Err(unexpected("State", &other)),
    }
}

/// The admin set the relay keeps for the space: every live admin device's key, the recovery
/// kit's admin key, and the keys Chat channel desktops offered for a take.
pub fn relay_admin_set(view: &AuthorizationView) -> BTreeSet<AdminPublicKey> {
    let mut keys = live_admin_keys(view);
    keys.insert(view.recovery_admin_key);
    keys.extend(view.offered_admin_keys.iter().copied());
    keys
}

/// The admin keys of enrolled admin devices the selected chain has not removed.
pub fn live_admin_keys(view: &AuthorizationView) -> BTreeSet<AdminPublicKey> {
    view.devices
        .iter()
        .filter(|device| device.removed_revision.is_none())
        .filter_map(|device| match device.role {
            DeviceRole::Admin(key) => Some(key),
            DeviceRole::Member => None,
        })
        .collect()
}

fn access_key(keys: &RelayKeys, epoch: u32) -> Result<RelayAccessKeyPair, RelayError> {
    keys.key(epoch)
        .ok_or_else(|| format!("this device holds no key of epoch {epoch}"))?
        .relay_access_key(&keys_space(keys))
        .map_err(|error| format!("derive relay access key: {error}").into())
}

fn keys_space(keys: &RelayKeys) -> SpaceId {
    keys.space()
}

fn sha256_of(asset: &AssetRef) -> Result<[u8; 32], RelayError> {
    parse_hex::<32>(asset.sha256())
        .ok_or_else(|| RelayError::from("an asset reference is malformed".to_string()))
}

fn relay_asset_id(keys: &RelayKeys, asset: &AssetRef) -> Result<RelayAssetId, RelayError> {
    keys.asset_id(&sha256_of(asset)?)
        .map_err(|error| format!("derive relay asset id: {error}").into())
}

fn vector_to_relay(vector: &VersionVector) -> Vec<SyncSeq> {
    vector
        .iter()
        .map(|(writer, seq)| SyncSeq {
            writer: writer.to_hex(),
            seq,
        })
        .collect()
}

fn unexpected(expected: &str, response: &RelayResponse) -> RelayError {
    match response {
        RelayResponse::Refused {
            code: RelayRefusalCode::Version,
            message,
            supported,
            ..
        } => RelayError::new(
            RelayProblem::of_version_refusal(*supported),
            format!("the relay refused this build's protocol version: {message}"),
        ),
        RelayResponse::Refused { code, message, .. } => RelayError::new(
            RelayProblem::of_refusal(*code),
            format!("the relay refused the request ({code:?}): {message}"),
        ),
        _ => RelayError::new(
            RelayProblem::Refused,
            format!("the relay did not answer with {expected}"),
        ),
    }
}

/// Operations of `own_writers` this installation stores past both what the relay `reached` and
/// the floor its log `compacted`, which no relay can take any more. Other writers' operations
/// never count: they are not this device's to deliver.
fn undelivered_count(
    own_writers: &BTreeSet<WriterId>,
    stored: &VersionVector,
    reached: &VersionVector,
    compacted: &VersionVector,
) -> u64 {
    own_writers
        .iter()
        .map(|writer| {
            stored
                .get(writer)
                .saturating_sub(reached.get(writer).max(compacted.get(writer)))
        })
        .sum()
}

/// The last sequence of each writer in the relay's ranges.
fn relay_ranges(writers: &[RelayWriterRange]) -> Result<VersionVector, RelayError> {
    let mut ranges = VersionVector::new();
    for range in writers {
        let writer = WriterId::from_hex(&range.writer)
            .ok_or_else(|| "the relay named an invalid writer".to_string())?;
        ranges.set(writer, range.next.saturating_sub(1));
    }
    Ok(ranges)
}

async fn acquire(
    pool: &SqlitePool,
) -> Result<sqlx::pool::PoolConnection<sqlx::Sqlite>, RelayError> {
    pool.acquire()
        .await
        .map_err(|error| format!("acquire sync connection: {error}").into())
}

async fn begin(
    conn: &mut SqliteConnection,
) -> Result<sqlx::Transaction<'_, sqlx::Sqlite>, RelayError> {
    conn.begin()
        .await
        .map_err(|error| format!("begin sync read: {error}").into())
}

#[cfg(test)]
mod unit_tests {
    use super::*;
    use ganbaru_sync_network::protocol::relay::RELAY_PROTOCOL_VERSION;

    fn writer(byte: u8) -> WriterId {
        WriterId::from_bytes([byte; ganbaru_sync_contracts::ids::ID_BYTES])
    }

    fn vector(entries: &[(u8, u64)]) -> VersionVector {
        let mut vector = VersionVector::new();
        for &(byte, seq) in entries {
            vector.set(writer(byte), seq);
        }
        vector
    }

    #[test]
    fn undelivered_counts_only_own_operations_the_relay_lacks() {
        let own = BTreeSet::from([writer(1), writer(2)]);
        let stored = vector(&[(1, 10), (2, 4), (3, 50)]);
        let reached = vector(&[(1, 7), (3, 1)]);
        assert_eq!(
            undelivered_count(&own, &stored, &reached, &VersionVector::new()),
            3 + 4
        );
        let compacted = vector(&[(2, 4)]);
        assert_eq!(undelivered_count(&own, &stored, &reached, &compacted), 3);
        let ahead = vector(&[(1, 12), (2, 9)]);
        assert_eq!(
            undelivered_count(&own, &stored, &ahead, &VersionVector::new()),
            0
        );
        assert_eq!(
            undelivered_count(&BTreeSet::new(), &stored, &reached, &compacted),
            0
        );
    }

    #[test]
    fn relay_refusals_map_to_problems_and_count_as_contact() {
        assert_eq!(
            RelayProblem::of_refusal(RelayRefusalCode::Version),
            RelayProblem::RelayNeedsUpdate
        );
        let newer_relay = RelayVersions {
            minimum: RELAY_PROTOCOL_VERSION + 1,
            current: RELAY_PROTOCOL_VERSION + 1,
        };
        assert_eq!(
            RelayProblem::of_version_refusal(Some(newer_relay)),
            RelayProblem::DeviceNeedsUpdate
        );
        let older_relay = RelayVersions {
            minimum: RELAY_PROTOCOL_VERSION - 1,
            current: RELAY_PROTOCOL_VERSION - 1,
        };
        assert_eq!(
            RelayProblem::of_version_refusal(Some(older_relay)),
            RelayProblem::RelayNeedsUpdate
        );
        assert_eq!(
            RelayProblem::of_answered_version(RELAY_PROTOCOL_VERSION + 1),
            Some(RelayProblem::DeviceNeedsUpdate)
        );
        assert_eq!(
            RelayProblem::of_answered_version(RELAY_PROTOCOL_VERSION),
            None
        );
        assert_eq!(
            RelayProblem::of_refusal(RelayRefusalCode::Token),
            RelayProblem::SetupCodeRefused
        );
        assert_eq!(
            RelayProblem::of_refusal(RelayRefusalCode::StaleEpoch),
            RelayProblem::EpochUnsettled
        );
        assert_eq!(
            RelayProblem::of_refusal(RelayRefusalCode::AdminCounter),
            RelayProblem::AdminRefused
        );
        assert_eq!(
            RelayProblem::of_refusal(RelayRefusalCode::ClaimLimit),
            RelayProblem::ClaimLimit
        );
        assert!(RelayProblem::ClaimLimit.relay_answered());
        assert!(RelayProblem::of_refusal(RelayRefusalCode::Busy).relay_answered());
        assert!(!RelayProblem::Unreachable.relay_answered());
        assert!(!RelayProblem::Failed.relay_answered());
        assert_eq!(
            RelayError::from("disk full".to_string()).problem,
            RelayProblem::Failed
        );
    }
}
