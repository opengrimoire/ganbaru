//! The stored operation log: writers, causal contexts, version vectors, and incremental reads.
//!
//! The causal context of an operation is every operation it was sealed after:
//! `context(n) = context(n - 1) ∪ dependencies(n) ∪ {(writer, n - 1)}`, empty for a genesis. It
//! is stored as an encoded version vector; a zero-length blob means it is not known yet because
//! the previous operation's context was unknown when the operation was stored.

use std::collections::hash_map::Entry;
use std::collections::{BTreeSet, HashMap, VecDeque};

use ganbaru_sync_contracts::{
    Digest32, OperationKind, Seq, SpaceId, VersionVector, WriterId, WriterPublicKey,
};
use sqlx::{AssertSqlSafe, Row, SqliteConnection};

use crate::error::{SyncResult, corrupt};
use crate::{Engine, SpaceContext, SyncError};

/// Lifecycle state of a writer in a space, derived by [`Self::derive`] from replicated facts only,
/// so every replica holding the same facts holds the same state. Replacing a writer on its own
/// device is installation-local and leaves the state as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WriterState {
    /// The writer may seal.
    Active,
    /// The selected chain removed the writer's device; operations above `cutoff`, the removal
    /// cutoff, are excluded.
    Revoked {
        /// The removal cutoff of the writer.
        cutoff: Seq,
    },
    /// The writer forked; operations above `cutoff`, the last sequence both branches share, are
    /// refused, whether or not its device was also removed.
    Forked {
        /// The last sequence before the earliest known fork.
        cutoff: Seq,
    },
}

/// A writer state change [`WriterState::transition`] refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IllegalWriterMove {
    /// Fork evidence is never dropped, so a forked writer stays forked.
    LeavesForked,
    /// Evidence of an earlier fork replaces a later one, so the fork cutoff only falls.
    RaisesForkCutoff,
}

impl WriterState {
    /// The state of a writer whose earliest known fork leaves `fork_cutoff` as the last shared
    /// sequence and whose device the selected chain removed with `removal_cutoff`. A fork wins
    /// over a removal, whose cutoff stays apart in the removal cutoff column.
    pub const fn derive(fork_cutoff: Option<Seq>, removal_cutoff: Option<Seq>) -> Self {
        match (fork_cutoff, removal_cutoff) {
            (Some(cutoff), _) => Self::Forked { cutoff },
            (None, Some(cutoff)) => Self::Revoked { cutoff },
            (None, None) => Self::Active,
        }
    }

    /// Checks that a stored writer may move from `self` to `next`, returning `next`.
    pub(crate) fn transition(self, next: Self) -> Result<Self, IllegalWriterMove> {
        match (self, next) {
            (Self::Forked { cutoff: from }, Self::Forked { cutoff: to }) if to > from => {
                Err(IllegalWriterMove::RaisesForkCutoff)
            }
            (Self::Forked { .. }, Self::Active | Self::Revoked { .. }) => {
                Err(IllegalWriterMove::LeavesForked)
            }
            _ => Ok(next),
        }
    }

    /// Sequences above this one never apply, for a revoked or forked writer.
    pub const fn cutoff(self) -> Option<Seq> {
        match self {
            Self::Active => None,
            Self::Revoked { cutoff } | Self::Forked { cutoff } => Some(cutoff),
        }
    }

    /// Whether the writer may seal.
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Active)
    }

    /// Whether the writer forked.
    pub const fn is_forked(self) -> bool {
        matches!(self, Self::Forked { .. })
    }

    /// Stored name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Revoked { .. } => "revoked",
            Self::Forked { .. } => "forked",
        }
    }

    /// The `state` and `cutoff_seq` columns.
    pub(crate) fn columns(self) -> SyncResult<(&'static str, Option<i64>)> {
        Ok((self.as_str(), self.cutoff().map(seq_i64).transpose()?))
    }

    /// Reads the `state`, `cutoff_seq`, and `removal_cutoff_seq` columns, which must agree.
    pub(crate) fn from_columns(
        state: &str,
        cutoff: Option<Seq>,
        removal_cutoff: Option<Seq>,
    ) -> SyncResult<Self> {
        let read = match (state, cutoff) {
            ("active", None) => Self::Active,
            ("revoked", Some(cutoff)) => Self::Revoked { cutoff },
            ("forked", Some(cutoff)) => Self::Forked { cutoff },
            _ => {
                return Err(corrupt(format!(
                    "writer state {state} with cutoff {cutoff:?}"
                )));
            }
        };
        let agrees = match read {
            Self::Active => removal_cutoff.is_none(),
            Self::Revoked { cutoff } => removal_cutoff == Some(cutoff),
            Self::Forked { .. } => true,
        };
        if !agrees {
            return Err(corrupt(format!(
                "writer state {state} with removal cutoff {removal_cutoff:?}"
            )));
        }
        Ok(read)
    }
}

/// A writer row.
#[derive(Debug, Clone)]
pub(crate) struct WriterRow {
    pub(crate) id: WriterId,
    pub(crate) public_key: WriterPublicKey,
    pub(crate) device_id: String,
    pub(crate) state: WriterState,
    pub(crate) stored: Seq,
    pub(crate) applied: Seq,
    pub(crate) head_hash: Digest32,
    pub(crate) head_clock: u64,
    /// Highest sequence whose body compaction may have dropped.
    pub(crate) compacted: Seq,
    /// Where the selected chain ends the writer, see [`Cut`]; later operations are excluded.
    pub(crate) removal_cutoff: Option<Seq>,
    /// Revision of the entry that fixed `removal_cutoff`.
    pub(crate) removal_revision: Option<u64>,
}

impl WriterRow {
    /// Where the selected chain ends the writer, when it does.
    pub(crate) fn cut(&self) -> Option<Cut> {
        Some(Cut {
            seq: self.removal_cutoff?,
            revision: self.removal_revision?,
        })
    }
}

/// Where the selected chain ends a writer: operations past `seq` are excluded with `revision`.
/// A removal of its device ends it at the cutoff the removal lists, a narrowing of its person's
/// access at the cutoff the narrowing lists, and the first operation of a person device's writer
/// that claims a revision older than its floor just before that operation. The lowest cutoff
/// wins, moved before a split cascade that continues across it, see [`run_aligned`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Cut {
    /// Last sequence of the writer that stays.
    pub(crate) seq: Seq,
    /// Revision of the entry the exclusion comes from.
    pub(crate) revision: u64,
}

/// An operation of a writer as [`run_aligned`] reads it: whether it continues into the next,
/// and whether it deletes a row as following another row's deletion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RunStep {
    pub(crate) continues: bool,
    pub(crate) follows: bool,
}

impl RunStep {
    /// The step of a stored or arriving operation.
    pub(crate) fn of(envelope: &ganbaru_sync_contracts::Envelope<'_>, continues: bool) -> Self {
        Self {
            continues,
            follows: follows_deletion(envelope),
        }
    }
}

/// [`follows_deletion`] of the envelope `bytes`, false when they do not decode.
pub(crate) fn follows_deletion_in(bytes: &[u8]) -> bool {
    ganbaru_sync_contracts::Envelope::decode(bytes)
        .is_ok_and(|envelope| follows_deletion(&envelope))
}

/// Whether the operation deletes a row naming a cause other than that row, the one judgment
/// that reads the writer's later operations, see [`crate::apply::MAX_CASCADE_LOOKAHEAD`]. An
/// operation that does not decode never applies, so it reads none. It is stored with the
/// operation as `sync_ops.follows_deletion`, since compaction later empties the body.
pub(crate) fn follows_deletion(envelope: &ganbaru_sync_contracts::Envelope<'_>) -> bool {
    let Ok(operation) = envelope.operation() else {
        return false;
    };
    let ganbaru_sync_contracts::Content::Changes(changes) = operation.content else {
        return false;
    };
    changes.iter().any(|change| {
        change.action == ganbaru_sync_contracts::ChangeAction::Tombstone
            && change
                .cause
                .as_ref()
                .is_some_and(|cause| cause.table != change.table || cause.row != change.row)
    })
}

/// `cut` moved before every deletion of `writer` whose judgment would read an operation past
/// it: when the operation at the cut continues into the next, a deletion at most
/// [`crate::apply::MAX_CASCADE_LOOKAHEAD`] operations before the first excluded one, in the run
/// that continues across it, is judged with operations past the cut by a replica that applied
/// it before learning the cut and without them by one that learned the cut first. Excluding
/// from the earliest such deletion, again until none reaches past, leaves what applies a
/// function of the log and the operations alone. Other operations of the run keep the part
/// before the cut, as their judgment reads nothing later. Operations are stored contiguously,
/// so every one below a stored operation is stored, the result is final once the operation at
/// the cut is, and aligning an aligned cut leaves it. `pending` is the arriving operation, not
/// stored yet, with its sequence.
pub(crate) async fn run_aligned(
    conn: &mut SqliteConnection,
    space: SpaceId,
    writer: WriterId,
    cut: Option<Cut>,
    pending: Option<(Seq, RunStep)>,
) -> SyncResult<Option<Cut>> {
    let Some(cut) = cut else {
        return Ok(None);
    };
    let mut first_excluded = cut.seq + 1;
    let mut seq = cut.seq;
    while seq > 0 && seq + crate::apply::MAX_CASCADE_LOOKAHEAD as u64 >= first_excluded {
        let step = match pending {
            Some((pending, step)) if pending == seq => Some(step),
            _ => stored_step(conn, space, writer, seq).await?,
        };
        let Some(step) = step.filter(|step| step.continues) else {
            break;
        };
        if step.follows {
            first_excluded = seq;
        }
        seq -= 1;
    }
    Ok(Some(Cut {
        seq: first_excluded - 1,
        revision: cut.revision,
    }))
}

/// The stored operation `seq` of `writer` as [`run_aligned`] reads it, `None` when it is not
/// stored.
async fn stored_step(
    conn: &mut SqliteConnection,
    space: SpaceId,
    writer: WriterId,
    seq: Seq,
) -> SyncResult<Option<RunStep>> {
    let row: Option<(bool, bool)> = sqlx::query_as(
        "SELECT group_continues, follows_deletion FROM sync_ops
         WHERE space_id = ? AND writer_id = ? AND seq = ?",
    )
    .bind(space.as_bytes().as_slice())
    .bind(writer.as_bytes().as_slice())
    .bind(seq_i64(seq)?)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.map(|(continues, follows)| RunStep { continues, follows }))
}

/// Operations a peer does not have, in an order that keeps every writer's chain contiguous.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpsPage {
    /// Envelope bytes.
    pub ops: Vec<Vec<u8>>,
    /// Whether more operations remain beyond the byte budget.
    pub more: bool,
}

/// Clamps Unix milliseconds into the stored integer range.
pub(crate) fn clamp_ms(ms: u64) -> i64 {
    i64::try_from(ms).unwrap_or(i64::MAX)
}

/// Storage order of the next operation a space stores, one past the latest.
///
/// Chain opening follows storage order, which a wall clock step backward cannot reorder, while
/// stored time stays the wall clock that acknowledgement intervals and dormancy measure.
pub(crate) async fn next_stored_order(
    conn: &mut SqliteConnection,
    space: &SpaceId,
) -> SyncResult<i64> {
    let latest: Option<i64> =
        sqlx::query_scalar("SELECT max(stored_order) FROM sync_ops WHERE space_id = ?")
            .bind(space.as_bytes().as_slice())
            .fetch_one(&mut *conn)
            .await?;
    Ok(latest.unwrap_or(0).saturating_add(1))
}

/// Converts a stored non-negative integer.
pub(crate) fn stored_u64(value: i64, what: &str) -> SyncResult<u64> {
    u64::try_from(value).map_err(|_| corrupt(format!("negative {what}")))
}

/// Converts a sequence for storage.
pub(crate) fn seq_i64(seq: Seq) -> SyncResult<i64> {
    i64::try_from(seq).map_err(|_| corrupt("sequence out of range"))
}

pub(crate) fn writer_id(bytes: &[u8]) -> SyncResult<WriterId> {
    WriterId::from_slice(bytes).ok_or_else(|| corrupt("writer id length"))
}

pub(crate) fn digest(bytes: &[u8]) -> SyncResult<Digest32> {
    bytes.try_into().map_err(|_| corrupt("digest length"))
}

/// Encoded context; unknown contexts are the empty blob.
pub(crate) fn encode_context(context: Option<&VersionVector>) -> Vec<u8> {
    context.map(VersionVector::encode).unwrap_or_default()
}

pub(crate) fn decode_context(bytes: &[u8]) -> SyncResult<Option<VersionVector>> {
    if bytes.is_empty() {
        return Ok(None);
    }
    VersionVector::decode(bytes)
        .map(Some)
        .map_err(|_| corrupt("stored context does not decode"))
}

/// The context of operation `seq` given its predecessor's context and its dependencies.
pub(crate) fn next_context(
    previous: &VersionVector,
    writer: WriterId,
    seq: Seq,
    dependencies: &[(WriterId, Seq)],
) -> VersionVector {
    let mut context = previous.clone();
    for (dependency, dependency_seq) in dependencies {
        context.advance(*dependency, *dependency_seq);
    }
    context.advance(writer, seq - 1);
    context
}

/// Fails unless the space is initialized.
pub(crate) async fn ensure_space(conn: &mut SqliteConnection, space: SpaceId) -> SyncResult<()> {
    let exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM sync_spaces WHERE space_id = ?")
        .bind(space.as_bytes().as_slice())
        .fetch_optional(&mut *conn)
        .await?;
    exists.map(|_| ()).ok_or(SyncError::UnknownSpace)
}

const WRITER_COLUMNS: &str = "writer_id, public_key, device_id, state, cutoff_seq, stored_seq, \
     applied_seq, head_hash, head_clock, compacted_seq, removal_cutoff_seq, removal_revision";

fn writer_row(row: &sqlx::sqlite::SqliteRow) -> SyncResult<WriterRow> {
    let id: Vec<u8> = row.try_get(0)?;
    let public_key: Vec<u8> = row.try_get(1)?;
    let state: String = row.try_get(3)?;
    let cutoff = row
        .try_get::<Option<i64>, _>(4)?
        .map(|seq| stored_u64(seq, "cutoff"))
        .transpose()?;
    let removal_cutoff = row
        .try_get::<Option<i64>, _>(10)?
        .map(|seq| stored_u64(seq, "removal cutoff"))
        .transpose()?;
    let removal_revision = row
        .try_get::<Option<i64>, _>(11)?
        .map(|revision| stored_u64(revision, "removal revision"))
        .transpose()?;
    let head_hash: Vec<u8> = row.try_get(7)?;
    Ok(WriterRow {
        id: writer_id(&id)?,
        public_key: WriterPublicKey::from_slice(&public_key)
            .map_err(|_| corrupt("writer public key"))?,
        device_id: row.try_get(2)?,
        state: WriterState::from_columns(&state, cutoff, removal_cutoff)?,
        stored: stored_u64(row.try_get(5)?, "stored sequence")?,
        applied: stored_u64(row.try_get(6)?, "applied sequence")?,
        head_hash: digest(&head_hash)?,
        head_clock: stored_u64(row.try_get(8)?, "head clock")?,
        compacted: stored_u64(row.try_get(9)?, "compacted sequence")?,
        removal_cutoff,
        removal_revision,
    })
}

pub(crate) async fn writer(
    conn: &mut SqliteConnection,
    space: SpaceId,
    id: WriterId,
) -> SyncResult<Option<WriterRow>> {
    let sql =
        format!("SELECT {WRITER_COLUMNS} FROM sync_writers WHERE space_id = ? AND writer_id = ?");
    let row = sqlx::query(AssertSqlSafe(sql.as_str()))
        .bind(space.as_bytes().as_slice())
        .bind(id.as_bytes().as_slice())
        .fetch_optional(&mut *conn)
        .await?;
    row.as_ref().map(writer_row).transpose()
}

pub(crate) async fn writers(
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<Vec<WriterRow>> {
    let sql =
        format!("SELECT {WRITER_COLUMNS} FROM sync_writers WHERE space_id = ? ORDER BY writer_id");
    let rows = sqlx::query(AssertSqlSafe(sql.as_str()))
        .bind(space.as_bytes().as_slice())
        .fetch_all(&mut *conn)
        .await?;
    rows.iter().map(writer_row).collect()
}

/// The last sequence before the earliest fork of `writer` that stored evidence proves. Evidence
/// outlives a forgotten writer row, so a writer stored again is forked from the start.
pub(crate) async fn fork_cutoff(
    conn: &mut SqliteConnection,
    space: SpaceId,
    writer: WriterId,
) -> SyncResult<Option<Seq>> {
    let seq: Option<i64> = sqlx::query_scalar(
        "SELECT seq FROM sync_fork_evidence WHERE space_id = ? AND writer_id = ?",
    )
    .bind(space.as_bytes().as_slice())
    .bind(writer.as_bytes().as_slice())
    .fetch_optional(&mut *conn)
    .await?;
    seq.map(|seq| Ok(stored_u64(seq, "fork sequence")?.saturating_sub(1)))
        .transpose()
}

/// Writes the state the fork evidence of `writer` and `cut` derive, see
/// [`WriterState::derive`], with the cut, in one update guarded on the state read. This is the
/// only change of a stored writer's state. Returns the state.
pub(crate) async fn settle_state(
    conn: &mut SqliteConnection,
    space: SpaceId,
    writer: &WriterRow,
    cut: Option<Cut>,
) -> SyncResult<WriterState> {
    let fork = fork_cutoff(conn, space, writer.id).await?;
    let removal_cutoff = cut.map(|cut| cut.seq);
    let next = writer
        .state
        .transition(WriterState::derive(fork, removal_cutoff))
        .map_err(|illegal| corrupt(format!("writer state change refused: {illegal:?}")))?;
    if next == writer.state && cut == writer.cut() {
        return Ok(next);
    }
    let (state, cutoff) = next.columns()?;
    let (from_state, from_cutoff) = writer.state.columns()?;
    let affected = sqlx::query(
        "UPDATE sync_writers
         SET state = ?, cutoff_seq = ?, removal_cutoff_seq = ?, removal_revision = ?
         WHERE space_id = ? AND writer_id = ? AND state = ? AND cutoff_seq IS ?",
    )
    .bind(state)
    .bind(cutoff)
    .bind(removal_cutoff.map(seq_i64).transpose()?)
    .bind(cut.map(|cut| seq_i64(cut.revision)).transpose()?)
    .bind(space.as_bytes().as_slice())
    .bind(writer.id.as_bytes().as_slice())
    .bind(from_state)
    .bind(from_cutoff)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if affected != 1 {
        return Err(corrupt("writer state changed while it was derived"));
    }
    Ok(next)
}

/// Stored context of an operation: outer `None` when the operation is not stored, inner `None`
/// when its context is unknown.
pub(crate) async fn load_context(
    conn: &mut SqliteConnection,
    space: SpaceId,
    writer: WriterId,
    seq: Seq,
) -> SyncResult<Option<Option<VersionVector>>> {
    let bytes: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT context FROM sync_ops WHERE space_id = ? AND writer_id = ? AND seq = ?",
    )
    .bind(space.as_bytes().as_slice())
    .bind(writer.as_bytes().as_slice())
    .bind(seq_i64(seq)?)
    .fetch_optional(&mut *conn)
    .await?;
    bytes.map(|bytes| decode_context(&bytes)).transpose()
}

/// Contexts of operations, cached for one engine transaction.
#[derive(Debug, Default, Clone)]
pub(crate) struct ContextCache {
    contexts: HashMap<(WriterId, Seq), VersionVector>,
}

impl ContextCache {
    /// Known context of a stored operation.
    pub(crate) async fn get(
        &mut self,
        conn: &mut SqliteConnection,
        space: SpaceId,
        writer: WriterId,
        seq: Seq,
    ) -> SyncResult<&VersionVector> {
        if let Entry::Vacant(entry) = self.contexts.entry((writer, seq)) {
            let context = load_context(conn, space, writer, seq)
                .await?
                .flatten()
                .ok_or_else(|| corrupt("context of an applied operation is unknown"))?;
            entry.insert(context);
        }
        Ok(&self.contexts[&(writer, seq)])
    }

    pub(crate) fn insert(&mut self, writer: WriterId, seq: Seq, context: VersionVector) {
        self.contexts.insert((writer, seq), context);
    }

    pub(crate) fn clear(&mut self) {
        self.contexts.clear();
    }
}

async fn vector(
    conn: &mut SqliteConnection,
    space: SpaceId,
    column: &str,
) -> SyncResult<VersionVector> {
    let sql = format!("SELECT writer_id, {column} FROM sync_writers WHERE space_id = ?");
    let rows = sqlx::query(AssertSqlSafe(sql.as_str()))
        .bind(space.as_bytes().as_slice())
        .fetch_all(&mut *conn)
        .await?;
    let mut vector = VersionVector::new();
    for row in rows {
        let id: Vec<u8> = row.try_get(0)?;
        vector.set(writer_id(&id)?, stored_u64(row.try_get(1)?, column)?);
    }
    Ok(vector)
}

pub(crate) async fn applied_vector(
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<VersionVector> {
    vector(conn, space, "applied_seq").await
}

pub(crate) async fn stored_vector(
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<VersionVector> {
    vector(conn, space, "stored_seq").await
}

/// Highest compacted sequence per writer, without writers that compacted nothing.
pub(crate) async fn compacted_vector(
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<VersionVector> {
    vector(conn, space, "compacted_seq").await
}

/// One pending operation of a page with its arrival position.
struct PageEntry {
    rowid: i64,
    seq: Seq,
    bytes: usize,
}

/// Pending operations of one writer a page loads at a time, so a page never reads the
/// metadata of a whole log it will not send.
const PAGE_LANE_CHUNK: i64 = 64;

/// The loaded pending operations of one writer in sequence order.
struct PageLane {
    writer: WriterId,
    entries: VecDeque<PageEntry>,
    after: Seq,
    exhausted: bool,
    /// Whether the selection holds the writer's device for data, so the lane ends before its
    /// first row change.
    held: bool,
}

impl PageLane {
    /// Loads the next chunk when every loaded entry was taken and more may remain.
    async fn refill(&mut self, conn: &mut SqliteConnection, space: SpaceId) -> SyncResult<()> {
        if !self.entries.is_empty() || self.exhausted {
            return Ok(());
        }
        let rows = sqlx::query(
            "SELECT rowid, seq, length(envelope), kind FROM sync_ops
             WHERE space_id = ? AND writer_id = ? AND seq > ? ORDER BY seq LIMIT ?",
        )
        .bind(space.as_bytes().as_slice())
        .bind(self.writer.as_bytes().as_slice())
        .bind(seq_i64(self.after)?)
        .bind(PAGE_LANE_CHUNK)
        .fetch_all(&mut *conn)
        .await?;
        self.exhausted = rows.len() < PAGE_LANE_CHUNK as usize;
        for row in &rows {
            if self.held && row.try_get::<i64, _>(3)? == i64::from(OperationKind::Changes.as_u8()) {
                self.exhausted = true;
                break;
            }
            let entry = PageEntry {
                rowid: row.try_get(0)?,
                seq: stored_u64(row.try_get(1)?, "sequence")?,
                bytes: usize::try_from(row.try_get::<i64, _>(2)?).unwrap_or(usize::MAX),
            };
            self.after = entry.seq;
            self.entries.push_back(entry);
        }
        Ok(())
    }
}

impl Engine {
    /// Highest stored sequence per writer, the vector a peer pulls from.
    pub async fn stored_vector(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
    ) -> SyncResult<VersionVector> {
        ensure_space(conn, ctx.space).await?;
        stored_vector(conn, ctx.space).await
    }

    /// Highest applied sequence per writer.
    pub async fn applied_vector(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
    ) -> SyncResult<VersionVector> {
        ensure_space(conn, ctx.space).await?;
        applied_vector(conn, ctx.space).await
    }

    /// Stored operations that `known` does not include, held operations among them, ordered by
    /// arrival while keeping every writer's operations in sequence order. A writer of a device
    /// the selection holds for data is served only up to its first row change, since a chain
    /// admits no gap. Its authorization records before that row change spread on the lane, and
    /// later ones only through [`Self::record_page`]. The page holds at least one operation when
    /// any remains, then stops before `max_bytes`.
    ///
    /// Fails with [`SyncError::Compacted`] when `known` lacks an operation whose body
    /// compaction dropped, since the peer can then only bootstrap from a snapshot.
    pub async fn ops_after(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        known: &VersionVector,
        max_bytes: usize,
    ) -> SyncResult<OpsPage> {
        page_after(conn, ctx, known, max_bytes, false).await
    }

    /// [`Self::ops_after`] for a peer the selection holds for data: every writer's chain is
    /// served only up to its first row change, so the peer receives no data. The records that
    /// can resolve the contest reach it through [`Self::record_page`] wherever they sit in a
    /// chain.
    pub async fn authorization_ops_after(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        known: &VersionVector,
        max_bytes: usize,
    ) -> SyncResult<OpsPage> {
        page_after(conn, ctx, known, max_bytes, true).await
    }

    /// Whether `device_id` is held for data by the selected chain of the space.
    pub async fn device_held(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        device_id: &str,
    ) -> SyncResult<bool> {
        ensure_space(conn, ctx.space).await?;
        let held: Option<i64> = sqlx::query_scalar(
            "SELECT held FROM sync_devices WHERE space_id = ? AND device_id = ?",
        )
        .bind(ctx.space.as_bytes().as_slice())
        .bind(device_id)
        .fetch_optional(&mut *conn)
        .await?;
        Ok(held == Some(1))
    }

    /// The writers certified to `device_id` in `ctx`'s space.
    pub async fn device_writers(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        device_id: &str,
    ) -> SyncResult<BTreeSet<WriterId>> {
        ensure_space(conn, ctx.space).await?;
        let ids: Vec<Vec<u8>> = sqlx::query_scalar(
            "SELECT writer_id FROM sync_writers WHERE space_id = ? AND device_id = ?",
        )
        .bind(ctx.space.as_bytes().as_slice())
        .bind(device_id)
        .fetch_all(&mut *conn)
        .await?;
        ids.iter().map(|id| writer_id(id)).collect()
    }

    /// Whether `device_id` holds an active writer in `ctx`'s space, so it may still write there.
    pub async fn device_writes(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        device_id: &str,
    ) -> SyncResult<bool> {
        ensure_space(conn, ctx.space).await?;
        let writes: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM sync_writers
                WHERE space_id = ? AND device_id = ? AND state = 'active')",
        )
        .bind(ctx.space.as_bytes().as_slice())
        .bind(device_id)
        .fetch_one(&mut *conn)
        .await?;
        Ok(writes)
    }
}

/// The page of [`Engine::ops_after`], with every lane ending before its first row change when
/// `authorization_only` is set.
async fn page_after(
    conn: &mut SqliteConnection,
    ctx: &SpaceContext,
    known: &VersionVector,
    max_bytes: usize,
    authorization_only: bool,
) -> SyncResult<OpsPage> {
    ensure_space(conn, ctx.space).await?;
    let held: BTreeSet<String> =
        sqlx::query_scalar("SELECT device_id FROM sync_devices WHERE space_id = ? AND held = 1")
            .bind(ctx.space.as_bytes().as_slice())
            .fetch_all(&mut *conn)
            .await?
            .into_iter()
            .collect();
    let mut lanes = Vec::new();
    for writer in writers(conn, ctx.space).await? {
        let from = known.get(&writer.id);
        if writer.stored <= from {
            continue;
        }
        if from < writer.compacted {
            return Err(SyncError::Compacted {
                writer: writer.id,
                seq: writer.compacted,
            });
        }
        let mut lane = PageLane {
            writer: writer.id,
            entries: VecDeque::new(),
            after: from,
            exhausted: false,
            held: authorization_only || held.contains(&writer.device_id),
        };
        lane.refill(conn, ctx.space).await?;
        if !lane.entries.is_empty() {
            lanes.push(lane);
        }
    }
    let mut page = OpsPage::default();
    let mut total = 0usize;
    loop {
        let next = lanes
            .iter()
            .enumerate()
            .filter_map(|(index, lane)| lane.entries.front().map(|entry| (entry.rowid, index)))
            .min();
        let Some((_, index)) = next else {
            break;
        };
        let lane = &mut lanes[index];
        let Some(entry) = lane.entries.front() else {
            break;
        };
        if !page.ops.is_empty() && total.saturating_add(entry.bytes) > max_bytes {
            page.more = true;
            break;
        }
        let envelope: Vec<u8> = sqlx::query_scalar(
            "SELECT envelope FROM sync_ops WHERE space_id = ? AND writer_id = ? AND seq = ?",
        )
        .bind(ctx.space.as_bytes().as_slice())
        .bind(lane.writer.as_bytes().as_slice())
        .bind(seq_i64(entry.seq)?)
        .fetch_one(&mut *conn)
        .await?;
        if envelope.is_empty() {
            return Err(corrupt(
                "an operation above the compacted sequence has no body",
            ));
        }
        total = total.saturating_add(envelope.len());
        page.ops.push(envelope);
        lane.entries.pop_front();
        lane.refill(conn, ctx.space).await?;
    }
    Ok(page)
}

impl Engine {
    /// Hashes of a writer's stored operations from `from_seq`, at most `limit`, for locating
    /// where two copies of a chain diverge.
    pub async fn op_hashes(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        writer: WriterId,
        from_seq: Seq,
        limit: u32,
    ) -> SyncResult<Vec<(Seq, Digest32)>> {
        ensure_space(conn, ctx.space).await?;
        let rows = sqlx::query(
            "SELECT seq, hash FROM sync_ops WHERE space_id = ? AND writer_id = ? AND seq >= ?
             ORDER BY seq LIMIT ?",
        )
        .bind(ctx.space.as_bytes().as_slice())
        .bind(writer.as_bytes().as_slice())
        .bind(seq_i64(from_seq)?)
        .bind(i64::from(limit))
        .fetch_all(&mut *conn)
        .await?;
        rows.iter()
            .map(|row| {
                let hash: Vec<u8> = row.try_get(1)?;
                Ok((stored_u64(row.try_get(0)?, "sequence")?, digest(&hash)?))
            })
            .collect()
    }
}
