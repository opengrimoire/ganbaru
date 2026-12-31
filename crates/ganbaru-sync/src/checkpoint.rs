//! Checkpoint bootstrap for people: a device of a person who manages the members of a shared
//! space, or its anchor, packs the space for one invited device, which imports it in one
//! transaction.
//!
//! A checkpoint carries the charter and the full signed operation log of the space: every
//! writer's chain from its genesis through its applied head, authorization entries included.
//! The `GBCP` format seals it to the joiner's device encryption key and the builder's device key
//! signs it. Import never trusts a row or a derived table the builder could forge: it installs
//! the charter only when its hash is the one the invitation names, then stores and applies every
//! operation through the same paths an exchange takes, so signatures, chain links, enrollment,
//! containment in the space's scope, write rules, and removal cutoffs all hold as they do for
//! operations from any peer. Only then does it accept the result: the selected log must enroll
//! the builder as its anchor or as a device of a person holding
//! [`Capabilities::MANAGE_MEMBERS`] with the key that signed the checkpoint, must enroll the
//! local device with its own key, and every operation must have applied or been held by those
//! rules. The payload is decoded only after its charter verifies, and its operations are sorted
//! into writer chains that must run from genesis without a gap before any is stored. A key that
//! already lives in another local space, or a domain row the joiner holds with that key, aborts
//! the import with [`CheckpointRefusal::KeyCollision`], and so does the charter's scope root when
//! the joiner already holds it, whether or not the payload creates it. Any failure rolls the
//! whole import back.
//!
//! The history boundary is [`HistoryBoundary::Full`]: a source that compacted an operation of
//! the space cannot build a checkpoint and fails with [`SyncError::Compacted`], since an
//! operation without its body proves nothing about who wrote it. A space bound over rows that
//! already lived in its parent carries them once its baseline restates them in its own log, see
//! [`crate::seal::baseline`]; while a live row holds versions only the parent's log carries, it
//! builds none and fails with [`CheckpointRefusal::ForeignVersions`]. A row the baseline judged
//! unrestatable stays out of the checkpoint, as it stays out of the space log. A private channel
//! made from a channel of its project carries only what its own log wrote since: the joiner
//! reads the rest from the project's log, which it holds, see [`crate::bind::kept_base`].
//!
//! A child space comes as its own checkpoint, which [`CheckpointImport::child_spaces`] lists
//! from the imported log.
//!
//! It also carries the space key of the log's current epoch, which lets a joiner no direct link
//! reaches use the space's relay, see [`key`].

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use ganbaru_sync_contracts::bounds::{MAX_CHARTER_BYTES, MAX_OPERATION_BYTES};
use ganbaru_sync_contracts::checkpoint::{CheckpointError, open_checkpoint, seal_checkpoint};
use ganbaru_sync_contracts::{
    Capabilities, Content, DeviceKeyPair, DevicePublicKey, Digest32, EncryptionKeyPair,
    EncryptionPublicKey, Envelope, Seq, SignedCertificate, SignedCharter, SpaceId, SpaceKey,
    SpaceKind, TableId, VersionVector, WriterId,
};
use sqlx::{Connection, SqliteConnection};

use crate::authorization::{self, Selection};
use crate::bind::{JoinedRootRefusal, Restored};
use crate::error::{SyncError, SyncResult, corrupt};
use crate::log;
use crate::merge;
use crate::seal::baseline;
use crate::{
    DomainChanges, Engine, SpaceContext, StoreOutcome, StoreRefusal, bind, joining, local,
    materialize,
};

mod key;
pub(crate) use key::CarriedKey;

/// Bytes of the length prefix of the charter, the space key, the operation count, and each operation.
const LENGTH_PREFIX_BYTES: usize = 4;

/// Most operations one checkpoint carries. It keeps the slice list a forged payload of tiny
/// operations makes small next to the plaintext cap; a log past it needs compacted history,
/// which anchor-signed checkpoints are to carry.
pub(crate) const MAX_CHECKPOINT_OPERATIONS: usize = 1 << 20;

/// Envelope bytes one page of the source log reads while a checkpoint is built.
const BUILD_PAGE_BYTES: usize = 4 * 1024 * 1024;

/// Store rounds an import takes before it refuses the rest. An honest payload only waits a round
/// on an enrollment the previous round applied, so the rounds it takes follow the depth of
/// enrollments, not the count of operations.
pub(crate) const MAX_STORE_ROUNDS: usize = 64;

/// How much history a checkpoint carries. Every operation of the space, from each writer's
/// genesis, is the only boundary this format defines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryBoundary {
    /// Every operation of every writer through its applied head.
    Full,
}

/// Why a checkpoint was not built or imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckpointRefusal {
    /// The protection layer refused the bytes: see [`CheckpointError`].
    Protection(CheckpointError),
    /// The opened payload does not decode within its bounds.
    Malformed,
    /// The charter is not the one the invitation names, is not a shared space charter, or its
    /// founder did not sign it.
    Charter,
    /// This installation already holds the space.
    Exists,
    /// A row the checkpoint creates already lives here: in another space, or as a domain row.
    KeyCollision {
        /// Table of the row.
        table: TableId,
        /// Key of the row.
        key: String,
    },
    /// Another local space already holds the scope root the charter names.
    ScopeTaken,
    /// A row of the space holds a version no operation of the space wrote, as a bind over rows
    /// of the parent space leaves: a checkpoint of the space log alone would arrive without it.
    ForeignVersions {
        /// Table of the row.
        table: TableId,
        /// Key of the row.
        key: String,
    },
    /// The parent's log binds the space and has not settled that here: rows of the space still
    /// live in the parent, and the space's operations write over them. The import succeeds once
    /// this device applied the parent's log through the bind.
    BindPending,
    /// Edits of this device that are not sealed yet stand where the rows of the space return
    /// from the parent's log. The import succeeds once they seal.
    EditsPending,
    /// An operation was refused as a peer's would be.
    Store(StoreRefusal),
    /// Operations remain that could not apply: the checkpoint left out what they depend on.
    Incomplete,
    /// The selected log does not let the device that signed the checkpoint build one.
    Builder,
    /// The selected log does not enroll this device with its key.
    NotAdmitted,
    /// The space key the checkpoint carries does not open for this device, or is not the one
    /// the selected log announces for its current epoch.
    Key,
}

impl fmt::Display for CheckpointRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Protection(error) => write!(formatter, "checkpoint does not open: {error:?}"),
            Self::Malformed => formatter.write_str("checkpoint contents are malformed"),
            Self::Charter => formatter.write_str("checkpoint charter is not the invited one"),
            Self::Exists => formatter.write_str("this device already holds the space"),
            Self::KeyCollision { table, key } => write!(
                formatter,
                "checkpoint row {key} of table {} already exists on this device",
                table.0
            ),
            Self::ScopeTaken => {
                formatter.write_str("another space here holds the checkpoint scope")
            }
            Self::ForeignVersions { table, key } => write!(
                formatter,
                "row {key} of table {} holds versions the space log does not carry",
                table.0
            ),
            Self::BindPending => {
                formatter.write_str("the parent space has not settled the checkpoint's bind here")
            }
            Self::EditsPending => {
                formatter.write_str("edits of this device wait to be sealed before the import")
            }
            Self::Store(refusal) => write!(formatter, "checkpoint operation refused: {refusal:?}"),
            Self::Incomplete => formatter.write_str("checkpoint operations could not all apply"),
            Self::Builder => formatter.write_str("checkpoint builder may not build checkpoints"),
            Self::NotAdmitted => formatter.write_str("the space does not admit this device"),
            Self::Key => formatter.write_str("checkpoint space key is not the one the log opens"),
        }
    }
}

impl From<CheckpointRefusal> for SyncError {
    fn from(refusal: CheckpointRefusal) -> Self {
        Self::Checkpoint(refusal)
    }
}

/// What an import installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckpointImport {
    /// The context engine calls in the imported space take.
    pub ctx: SpaceContext,
    /// Applied sequence per writer, the vector later exchange continues from.
    pub applied: VersionVector,
    /// Child spaces the imported log binds, with the charter digest each one's checkpoint must
    /// carry.
    pub child_spaces: Vec<(SpaceId, Digest32)>,
    /// Domain tables the import wrote rows of, and what the registered hooks reported.
    pub changes: DomainChanges,
}

/// The local device that imports a checkpoint: its id and the device key its certificate names.
#[derive(Debug, Clone, Copy)]
pub struct Joiner<'a> {
    /// Device id the log enrolls.
    pub device_id: &'a str,
    /// Device key the log enrolls with that id.
    pub device_key: &'a DevicePublicKey,
}

/// The local device that builds a checkpoint.
#[derive(Clone, Copy)]
pub struct CheckpointBuilder<'a> {
    /// Device id the log enrolls.
    pub device_id: &'a str,
    /// Device key the log enrolls with that id, which signs the checkpoint.
    pub device_key: &'a DeviceKeyPair,
    /// The newest space key this device holds, which the checkpoint carries while it is the key
    /// of the selected log's current epoch. A caller reads it before the recipient, so a removal
    /// in between never hands the recipient a later key.
    pub space_key: Option<&'a SpaceKey>,
}

/// The parent space id and the charter of a recorded space row.
type SpaceRow = (Option<Vec<u8>>, Option<Vec<u8>>);

pub(crate) fn encode_payload(
    charter: &[u8],
    key: Option<&CarriedKey>,
    ops: &[Vec<u8>],
) -> SyncResult<Vec<u8>> {
    let too_large = || SyncError::from(CheckpointRefusal::Protection(CheckpointError::TooLarge));
    if ops.len() > MAX_CHECKPOINT_OPERATIONS {
        return Err(too_large());
    }
    let length = |bytes: usize| u32::try_from(bytes).map_err(|_| too_large());
    let mut payload = Vec::new();
    payload.extend_from_slice(&length(charter.len())?.to_be_bytes());
    payload.extend_from_slice(charter);
    let key = key.map(CarriedKey::encode).unwrap_or_default();
    payload.extend_from_slice(&length(key.len())?.to_be_bytes());
    payload.extend_from_slice(&key);
    payload.extend_from_slice(&length(ops.len())?.to_be_bytes());
    for op in ops {
        payload.extend_from_slice(&length(op.len())?.to_be_bytes());
        payload.extend_from_slice(op);
    }
    Ok(payload)
}

/// Splits off a big-endian `u32` length.
fn take_length(bytes: &mut &[u8]) -> Option<usize> {
    let (prefix, rest) = bytes.split_first_chunk::<LENGTH_PREFIX_BYTES>()?;
    *bytes = rest;
    usize::try_from(u32::from_be_bytes(*prefix)).ok()
}

/// Splits off `length` bytes.
fn take<'a>(bytes: &mut &'a [u8], length: usize) -> Option<&'a [u8]> {
    if length > bytes.len() {
        return None;
    }
    let (taken, rest) = bytes.split_at(length);
    *bytes = rest;
    Some(taken)
}

/// Splits the space key, absent at length zero, from the operation part after it.
fn split_key(mut bytes: &[u8]) -> Option<(Option<CarriedKey>, &[u8])> {
    let length = take_length(&mut bytes)?;
    let key = take(&mut bytes, length)?;
    let key = match key.is_empty() {
        true => None,
        false => Some(CarriedKey::decode(key)?),
    };
    Some((key, bytes))
}

/// Splits a payload into its charter, bounded by [`MAX_CHARTER_BYTES`], and the part after it, so the charter is checked before any operation is read.
fn split_charter(mut bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let charter_length = take_length(&mut bytes)?;
    if charter_length > MAX_CHARTER_BYTES {
        return None;
    }
    let charter = take(&mut bytes, charter_length)?;
    Some((charter, bytes))
}

/// Decodes the operation part of a payload. The count is bounded by
/// [`MAX_CHECKPOINT_OPERATIONS`] and by the bytes that remain before any operation is read, each
/// operation is bounded as a stored one is, and trailing bytes are refused.
pub(crate) fn decode_operations(mut bytes: &[u8]) -> Option<Vec<&[u8]>> {
    let count = take_length(&mut bytes)?;
    if count > MAX_CHECKPOINT_OPERATIONS || count > bytes.len() / LENGTH_PREFIX_BYTES {
        return None;
    }
    let mut ops = Vec::with_capacity(count);
    for _ in 0..count {
        let length = take_length(&mut bytes)?;
        if length == 0 || length > MAX_OPERATION_BYTES {
            return None;
        }
        ops.push(take(&mut bytes, length)?);
    }
    bytes.is_empty().then_some(ops)
}

/// The first live row homed in `space` that the space log does not carry whole: no writer the
/// space enrolls created it, or it keeps a register version of a writer the space does not
/// enroll. Writer ids are per space, so such a version came from another log, the parent's when
/// a bind re-homed the row, until the space's baseline restates the row, see
/// [`crate::seal::baseline`]. A row the bind re-homed already tombstoned stays behind, since
/// the space log never carries it and no change of the space may name it, and so does a row
/// the baseline judged unrestatable. A version of the log that keeps the space's base, see
/// [`crate::bind::kept_base`], reaches the joiner from that log.
async fn foreign_version(
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<Option<(TableId, String)>> {
    let row: Option<(i64, String)> = sqlx::query_as(
        "WITH carried AS (
            SELECT writer_id FROM sync_writers WHERE space_id = ?1
            UNION SELECT w.writer_id FROM sync_binds b JOIN sync_writers w ON w.space_id = b.space_id
             WHERE b.child_space_id = ?1 AND b.outcome = 'applied' AND b.base = 'kept'
         )
         SELECT r.table_id, r.row_key FROM sync_rows r
         WHERE r.space_id = ?1 AND r.state = 'live'
           AND NOT EXISTS (SELECT 1 FROM sync_baseline_verdicts b
             WHERE b.space_id = ?1 AND b.table_id = r.table_id AND b.row_key = r.row_key
               AND b.reason IS NOT NULL)
           AND (
           (r.creation_pending = 0 AND NOT EXISTS (SELECT 1 FROM sync_row_creations c
             WHERE c.table_id = r.table_id AND c.row_key = r.row_key AND c.writer_id IN
               (SELECT writer_id FROM carried)))
           OR EXISTS (SELECT 1 FROM sync_register_versions v
             WHERE v.table_id = r.table_id AND v.row_key = r.row_key AND v.writer_id NOT IN
               (SELECT writer_id FROM carried))
         )
         ORDER BY r.table_id, r.row_key LIMIT 1",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_optional(&mut *conn)
    .await?;
    row.map(|(table, key)| {
        u16::try_from(table)
            .map(|table| (TableId(table), key))
            .map_err(|_| corrupt("a row of a table id out of range"))
    })
    .transpose()
}

/// One writer's operations of a payload in chain order, and how far they stored.
struct Chain<'a> {
    ops: Vec<&'a [u8]>,
    stored: usize,
    waiting: bool,
}

impl Chain<'_> {
    /// How many operations the next store round offers: only the next one while the chain
    /// waits for its writer's enrollment, every remaining one otherwise.
    fn offer(&self) -> usize {
        let remaining = self.ops.len() - self.stored;
        match self.waiting {
            true => remaining.min(1),
            false => remaining,
        }
    }
}

/// Sorts the operations of a payload into writer chains before anything is stored, so a gap
/// fails at once instead of costing a signature check a round. Every operation must belong to
/// `space`, no writer and sequence may repeat, and each chain must run from its genesis
/// without a gap, since the payload carries the full history.
fn chains<'a>(space: SpaceId, ops: &[&'a [u8]]) -> Result<Vec<Chain<'a>>, CheckpointRefusal> {
    let mut writers: BTreeMap<WriterId, BTreeMap<Seq, &'a [u8]>> = BTreeMap::new();
    for &bytes in ops {
        let envelope = Envelope::decode(bytes)
            .map_err(|_| CheckpointRefusal::Store(StoreRefusal::Malformed))?;
        if envelope.space != space {
            return Err(CheckpointRefusal::Store(StoreRefusal::WrongSpace));
        }
        let chain = writers.entry(envelope.writer).or_default();
        if chain.insert(envelope.seq, bytes).is_some() {
            return Err(CheckpointRefusal::Malformed);
        }
    }
    writers
        .into_values()
        .map(|chain| {
            for (expected, &seq) in (1..).zip(chain.keys()) {
                if seq != expected {
                    return Err(CheckpointRefusal::Store(StoreRefusal::Gap { expected }));
                }
            }
            Ok(Chain {
                ops: chain.into_values().collect(),
                stored: 0,
                waiting: false,
            })
        })
        .collect()
}

/// The verified charter of a checkpoint: its founder signed it, it founds a shared space with
/// the id it derives, its anchor device id derives from its certificate, the checkpoint names
/// that space, and its hash is the invited one.
fn verified_charter(
    bytes: &[u8],
    space: SpaceId,
    invited: &Digest32,
) -> Result<SignedCharter, CheckpointRefusal> {
    let charter = SignedCharter::decode(bytes).map_err(|_| CheckpointRefusal::Charter)?;
    let founded = &charter.charter;
    if charter.hash() != *invited
        || founded.space != space
        || !matches!(founded.kind, SpaceKind::Shared { .. })
        || founded.shared_space_id() != Some(space)
        || charter.verify(&founded.founder).is_err()
        || !authorization::names_derived_anchor(&charter)
    {
        return Err(CheckpointRefusal::Charter);
    }
    Ok(charter)
}

/// Whether the selected log lets `device_id`, holding `key`, build checkpoints: it is the
/// anchor, or a live device of a person holding [`Capabilities::MANAGE_MEMBERS`], and not held
/// by a contest.
fn may_build(selection: &Selection, device_id: &str, key: &DevicePublicKey) -> bool {
    let state = &selection.state;
    let Some((enrolled_key, person)) = state.enrolled_device(device_id) else {
        return false;
    };
    enrolled_key == *key
        && !selection.held.contains(device_id)
        && (state.anchor_device_id() == device_id
            || state
                .capabilities_of(&person)
                .grants(Capabilities::MANAGE_MEMBERS))
}

impl Engine {
    /// Builds a checkpoint of the shared space of `ctx` for the device whose encryption key is
    /// `recipient`, signed by this device, the `builder`.
    ///
    /// Fails with [`CheckpointRefusal::Builder`] when the selected log does not let this device
    /// build one, and with [`SyncError::Compacted`] when an operation the boundary includes lost
    /// its body.
    pub async fn build_checkpoint(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        boundary: HistoryBoundary,
        builder: CheckpointBuilder<'_>,
        recipient: &EncryptionPublicKey,
    ) -> SyncResult<Vec<u8>> {
        let HistoryBoundary::Full = boundary;
        let CheckpointBuilder {
            device_id,
            device_key,
            space_key,
        } = builder;
        let mut tx = conn.begin().await?;
        log::ensure_space(&mut tx, ctx.space).await?;
        let charter = authorization::load_charter(&mut tx, ctx.space)
            .await?
            .filter(|charter| matches!(charter.charter.kind, SpaceKind::Shared { .. }))
            .ok_or(CheckpointRefusal::Charter)?;
        let selection = authorization::select(&mut tx, ctx.space)
            .await?
            .ok_or(CheckpointRefusal::Charter)?;
        if !may_build(&selection, device_id, &device_key.public_key()) {
            return Err(CheckpointRefusal::Builder.into());
        }
        baseline::judge(self, &mut tx, ctx.space).await?;
        if let Some((table, key)) = foreign_version(&mut tx, ctx.space).await? {
            return Err(CheckpointRefusal::ForeignVersions { table, key }.into());
        }
        let applied = log::applied_vector(&mut tx, ctx.space).await?;
        let mut known = VersionVector::new();
        let mut ops = Vec::new();
        loop {
            let page = self
                .ops_after(&mut tx, ctx, &known, BUILD_PAGE_BYTES)
                .await?;
            for bytes in page.ops {
                let envelope = Envelope::decode(&bytes)
                    .map_err(|_| corrupt("a stored operation does not decode"))?;
                known.advance(envelope.writer, envelope.seq);
                if applied.covers(&envelope.writer, envelope.seq) {
                    ops.push(bytes);
                }
            }
            if !page.more {
                break;
            }
        }
        let carried = key::carry(self, &mut tx, ctx, space_key, recipient).await?;
        tx.commit().await?;
        let payload = encode_payload(&charter.encode(), carried.as_ref(), &ops)?;
        seal_checkpoint(&ctx.space, recipient, device_id, device_key, &payload)
            .map_err(|error| CheckpointRefusal::Protection(error).into())
    }

    /// Imports a checkpoint sealed to `recipient` for the shared space whose charter hash the
    /// invitation names as `invited`, onto the local device `joiner`.
    ///
    /// The whole import is one transaction: on any error nothing of it stays. See the module
    /// documentation for what is checked.
    pub async fn import_checkpoint(
        &self,
        conn: &mut SqliteConnection,
        bytes: &[u8],
        recipient: &EncryptionKeyPair,
        invited: &Digest32,
        joiner: Joiner<'_>,
        now_ms: u64,
    ) -> SyncResult<CheckpointImport> {
        let opened = open_checkpoint(bytes, recipient).map_err(CheckpointRefusal::Protection)?;
        let space = opened.header.space;
        let (charter, rest) = split_charter(&opened.payload).ok_or(CheckpointRefusal::Malformed)?;
        let charter = verified_charter(charter, space, invited)?;
        let (carried, operations) = split_key(rest).ok_or(CheckpointRefusal::Malformed)?;
        let ops = decode_operations(operations).ok_or(CheckpointRefusal::Malformed)?;
        let chains = chains(space, &ops)?;
        let ctx = SpaceContext {
            space,
            person_key: charter.charter.founder,
        };
        let mut tx = conn.begin().await?;
        record_space(&mut tx, &charter, invited).await?;
        let mut changes = self.settle_base(&mut tx, space, now_ms).await?;
        self.refuse_collisions(&mut tx, &ops).await?;
        authorization::record_charter(&mut tx, space, &charter).await?;
        let SpaceKind::Shared { root, .. } = &charter.charter.kind else {
            return Err(CheckpointRefusal::Charter.into());
        };
        if bind::waits(&mut tx, space).await? {
            bind::record_joined_root(self, &mut tx, space, root)
                .await?
                .map_err(|refusal| match refusal {
                    JoinedRootRefusal::Unrooted => CheckpointRefusal::Charter,
                    JoinedRootRefusal::Held { table } => CheckpointRefusal::KeyCollision {
                        table,
                        key: root.key.as_str().to_owned(),
                    },
                    JoinedRootRefusal::Taken => CheckpointRefusal::ScopeTaken,
                })?;
        }
        changes.merge(self.store_and_apply(&mut tx, &ctx, chains, now_ms).await?);
        self.accept(&mut tx, &ctx, &opened, joiner).await?;
        if let Some(carried) = &carried {
            key::receive(self, &mut tx, &ctx, carried, recipient).await?;
        }
        joining::record_joining(&mut tx, space).await?;
        // The log brought every row a private channel took from the project. This device belongs
        // to none of those channels yet: joining one restores its rows. A row that something
        // here still names keeps the drop for later, which the enrollment of the channel does.
        for child in bind::uncharted_kept(&mut tx, space).await? {
            if let Some(Ok(report)) = self.drop_kept_base(&mut tx, child).await? {
                changes.tables.extend(report.tables);
            }
        }
        let applied = log::applied_vector(&mut tx, space).await?;
        let child_spaces = child_spaces(&mut tx, space).await?;
        tx.commit().await?;
        Ok(CheckpointImport {
            ctx,
            applied,
            child_spaces,
            changes,
        })
    }

    /// Brings the rows `space` keeps from its parent's log into it before its own operations
    /// apply over them, see [`bind::restore_dropped`].
    async fn settle_base(
        &self,
        conn: &mut SqliteConnection,
        space: SpaceId,
        now_ms: u64,
    ) -> SyncResult<DomainChanges> {
        if bind::has_pending_bind(conn, space).await? {
            return Err(CheckpointRefusal::BindPending.into());
        }
        match bind::restore_dropped(self, conn, space, now_ms).await? {
            Restored::Done(materialized) => Ok(DomainChanges {
                tables: materialized.tables.into_iter().collect(),
                notices: materialized.notices.into_iter().collect(),
            }),
            Restored::EditsPending => Err(CheckpointRefusal::EditsPending.into()),
            Restored::ScopeTaken => Err(CheckpointRefusal::ScopeTaken.into()),
        }
    }

    /// Refuses the import when an operation names a row that already lives here: under another
    /// space's sync state, or as a domain row without sync state.
    async fn refuse_collisions(
        &self,
        conn: &mut SqliteConnection,
        ops: &[&[u8]],
    ) -> SyncResult<()> {
        for bytes in ops {
            // An operation that does not decode is refused when it is stored.
            let Ok(envelope) = Envelope::decode(bytes) else {
                continue;
            };
            let Some(operation) = self.open(&envelope) else {
                continue;
            };
            let Content::Changes(changes) = &operation.content else {
                continue;
            };
            for change in changes {
                let key = change.row.as_str();
                let collides = match merge::row_home(conn, change.table, key).await? {
                    Some(home) => home != envelope.space,
                    None => match self.manifest().table(change.table) {
                        Some(table) => materialize::domain_exists(conn, table, key).await?,
                        None => false,
                    },
                };
                if collides {
                    return Err(CheckpointRefusal::KeyCollision {
                        table: change.table,
                        key: key.to_owned(),
                    }
                    .into());
                }
            }
        }
        Ok(())
    }

    /// Stores every chain as an exchange would and applies until nothing is ready. A genesis of
    /// a device a later entry enrolls is refused until that entry applies, so its chain waits
    /// and only its next operation is offered again after each apply. Any other refusal, a
    /// round that stores nothing, or operations left after [`MAX_STORE_ROUNDS`] fail the import.
    /// Returns what the applies changed.
    async fn store_and_apply(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        mut chains: Vec<Chain<'_>>,
        now_ms: u64,
    ) -> SyncResult<DomainChanges> {
        let mut changes = DomainChanges::default();
        let no_quarantine = BTreeSet::new();
        for _ in 0..MAX_STORE_ROUNDS {
            let offers: Vec<usize> = chains.iter().map(Chain::offer).collect();
            let page: Vec<(&[u8], Option<&SignedCertificate>)> = chains
                .iter()
                .zip(&offers)
                .flat_map(|(chain, &offer)| {
                    chain.ops[chain.stored..chain.stored + offer]
                        .iter()
                        .map(|&bytes| (bytes, None))
                })
                .collect();
            if page.is_empty() {
                return Ok(changes);
            }
            let outcomes = self
                .store_page(conn, ctx, &page, &no_quarantine, now_ms)
                .await?;
            if outcomes.len() != page.len() {
                // Storing stops at a fork, which a single honest log never holds.
                return Err(match outcomes.last() {
                    Some(StoreOutcome::Refused(refusal)) => CheckpointRefusal::Store(*refusal),
                    _ => CheckpointRefusal::Malformed,
                }
                .into());
            }
            let mut outcomes = outcomes.into_iter();
            let mut stored_any = false;
            let mut waiting = None;
            for (chain, offer) in chains.iter_mut().zip(offers) {
                let mut waits = false;
                for outcome in outcomes.by_ref().take(offer) {
                    if waits {
                        // Later operations of a waiting chain read as gaps or unknown writers.
                        continue;
                    }
                    match outcome {
                        StoreOutcome::Stored { .. } => {
                            chain.stored += 1;
                            chain.waiting = false;
                            stored_any = true;
                        }
                        StoreOutcome::Duplicate => {
                            return Err(CheckpointRefusal::Malformed.into());
                        }
                        StoreOutcome::Refused(refusal @ StoreRefusal::Unenrolled) => {
                            chain.waiting = true;
                            waits = true;
                            waiting.get_or_insert(refusal);
                        }
                        StoreOutcome::Refused(refusal) => {
                            return Err(CheckpointRefusal::Store(refusal).into());
                        }
                    }
                }
            }
            changes.merge(self.apply_ready(conn, ctx, now_ms).await?);
            if let Some(refusal) = waiting
                && !stored_any
            {
                return Err(CheckpointRefusal::Store(refusal).into());
            }
        }
        match chains.iter().any(|chain| chain.stored < chain.ops.len()) {
            true => Err(CheckpointRefusal::Store(StoreRefusal::Unenrolled).into()),
            false => Ok(changes),
        }
    }

    /// Applies until no ready operation remains, and returns what the applies changed.
    async fn apply_ready(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        now_ms: u64,
    ) -> SyncResult<DomainChanges> {
        let mut changes = DomainChanges::default();
        loop {
            let report = self.apply(conn, ctx, None, now_ms).await?;
            if report.pending_captures {
                return Err(corrupt("a new space holds captures"));
            }
            changes.tables.extend(report.changed_tables);
            changes.notices.extend(report.notices);
            if !report.more {
                return Ok(changes);
            }
        }
    }

    /// Accepts the applied import: nothing waits, no key collided, the selected log lets the
    /// signer build checkpoints with the key that signed this one, and it enrolls this device
    /// with its own key.
    async fn accept(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        opened: &ganbaru_sync_contracts::checkpoint::OpenedCheckpoint,
        joiner: Joiner<'_>,
    ) -> SyncResult<()> {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM sync_ops WHERE space_id = ? AND state = 'waiting'",
        )
        .bind(ctx.space.as_bytes().as_slice())
        .fetch_one(&mut *conn)
        .await?;
        if waiting > 0 {
            return Err(CheckpointRefusal::Incomplete.into());
        }
        let collided: Option<(i64, String)> = sqlx::query_as(
            "SELECT table_id, row_key FROM sync_key_collisions WHERE space_id = ?
             ORDER BY table_id, row_key LIMIT 1",
        )
        .bind(ctx.space.as_bytes().as_slice())
        .fetch_optional(&mut *conn)
        .await?;
        if let Some((table, key)) = collided {
            let table = u16::try_from(table).map_err(|_| corrupt("collided table id"))?;
            return Err(CheckpointRefusal::KeyCollision {
                table: TableId(table),
                key,
            }
            .into());
        }
        let selection = authorization::select(conn, ctx.space)
            .await?
            .ok_or_else(|| corrupt("an imported space has no charter"))?;
        let signer = selection
            .state
            .enrolled_device(&opened.signer_device_id)
            .map(|(key, _)| key);
        if !signer.is_some_and(|key| {
            opened.verify_signer(&key) && may_build(&selection, &opened.signer_device_id, &key)
        }) {
            return Err(CheckpointRefusal::Builder.into());
        }
        let admitted = selection
            .state
            .enrolled_device(joiner.device_id)
            .is_some_and(|(key, _)| {
                key == *joiner.device_key && !selection.held.contains(joiner.device_id)
            });
        if !admitted {
            return Err(CheckpointRefusal::NotAdmitted.into());
        }
        Ok(())
    }
}

/// Records the space row of an imported charter. A space whose parent this installation holds
/// must be bound there with this charter, and its row then exists; any other space must be new
/// here.
async fn record_space(
    conn: &mut SqliteConnection,
    charter: &SignedCharter,
    invited: &Digest32,
) -> SyncResult<()> {
    let founded = &charter.charter;
    let SpaceKind::Shared { parent, .. } = &founded.kind else {
        return Err(CheckpointRefusal::Charter.into());
    };
    let row: Option<SpaceRow> =
        sqlx::query_as("SELECT parent_space_id, charter FROM sync_spaces WHERE space_id = ?")
            .bind(founded.space.as_bytes().as_slice())
            .fetch_optional(&mut *conn)
            .await?;
    let parent_held: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM sync_spaces WHERE space_id = ?)")
            .bind(parent.as_bytes().as_slice())
            .fetch_one(&mut *conn)
            .await?;
    if parent_held {
        let bound = local::bound_charter_digests(conn, *parent, founded.space).await?;
        return match row {
            Some((Some(recorded), None))
                if recorded == parent.as_bytes() && bound.contains(invited) =>
            {
                Ok(())
            }
            Some((_, Some(_))) => Err(CheckpointRefusal::Exists.into()),
            _ => Err(CheckpointRefusal::Charter.into()),
        };
    }
    if row.is_some() {
        return Err(CheckpointRefusal::Exists.into());
    }
    let vault_id: String = sqlx::query_scalar(
        "SELECT vault_id FROM sync_spaces WHERE kind = 'personal' ORDER BY created_at_ms LIMIT 1",
    )
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(SyncError::UnknownSpace)?;
    sqlx::query(
        "INSERT INTO sync_spaces (space_id, vault_id, kind, parent_space_id, created_at_ms)
         VALUES (?, ?, 'shared', ?, ?)",
    )
    .bind(founded.space.as_bytes().as_slice())
    .bind(vault_id)
    .bind(parent.as_bytes().as_slice())
    .bind(founded.created_at_ms.max(0))
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Child spaces the log of `space` binds, with their charter digests.
async fn child_spaces(
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<Vec<(SpaceId, Digest32)>> {
    let rows: Vec<(Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "SELECT child_space_id, charter_digest FROM sync_binds
         WHERE space_id = ? AND charter_digest IS NOT NULL ORDER BY revision",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_all(&mut *conn)
    .await?;
    rows.into_iter()
        .map(|(child, digest)| {
            let child =
                SpaceId::from_slice(&child).ok_or_else(|| corrupt("bound child space id"))?;
            let digest = Digest32::try_from(digest.as_slice())
                .map_err(|_| corrupt("bound child charter digest"))?;
            Ok((child, digest))
        })
        .collect()
}
