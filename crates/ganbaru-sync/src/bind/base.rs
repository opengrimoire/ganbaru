//! The kept base of a bound space: rows that reach it from the log they left instead of a
//! restatement.
//!
//! An open chat channel its project's owner makes private keeps the rows people and agents
//! already wrote. Restating them would mean sealing them again as the founder, which their
//! author bindings forbid, so each stays as its writer signed it in the project's log. A device
//! of the channel holds that log through the cutoffs of the bind and moves the rows when the
//! bind settles.
//!
//! Every device of the project holds that log too, the channel's or not. A device outside the
//! channel drops the rows once it learns that it is outside, see [`Engine::drop_kept_base`], and
//! its bind records that, so the project's log never brings them back there. When the device
//! joins the channel later, [`restore_dropped`] applies the base again from the same operations,
//! before the channel's own operations apply over it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use ganbaru_sync_contracts::{
    ChangeAction, Content, Envelope, OperationKind, ScopeKind, ScopeRoot, Seq, SpaceId,
    SpaceMembership, TableId, VersionVector, WriterId,
};
use sqlx::{Connection, SqliteConnection};

use super::{Bound, binds};
use crate::apply::{self, Constrained};
use crate::authorization::{BindState, load_charter};
use crate::error::{SyncError, SyncResult, corrupt};
use crate::log::{self, seq_i64, stored_u64};
use crate::materialize::Materialized;
use crate::merge::{self, Batch, table_param};
use crate::purge::{self, PurgeRefusal, PurgeReport, Unsent};
use crate::scope::{Home, Resolver};
use crate::seal::{SealReport, SealSlot};
use crate::{Engine, SpaceContext, exclusion, merge_base, sql};

/// Whether the rows `bind` moves out of a shared space reach the bound space from the log they
/// leave instead of a restatement: a chat channel its project's owner makes private. Everyone a
/// private channel admits is a member of the project, so every device of the bound space holds
/// that log and keeps the rows of every person and agent as their writers signed them. A channel
/// its members inherit from the project also admits people who hold no project log, and a channel
/// shared straight from the personal space has only such people, so both are restated.
pub(super) fn keeps_base(bind: &BindState) -> bool {
    bind.charter_digest.is_some()
        && bind.founder.is_none()
        && bind
            .membership
            .is_some_and(|membership| shares_kept(bind.root.kind, membership))
}

/// The part of [`keeps_base`] a share knows before its bind exists.
fn shares_kept(kind: ScopeKind, membership: SpaceMembership) -> bool {
    kind == ScopeKind::ChatChannel && membership == SpaceMembership::Explicit
}

/// The space whose log keeps the base rows of `child`, `None` while no applied bind does.
pub(crate) async fn keeping_parent(
    conn: &mut SqliteConnection,
    child: SpaceId,
) -> SyncResult<Option<SpaceId>> {
    Ok(keeping_bind(conn, child).await?.map(|(parent, _)| parent))
}

async fn keeping_bind(
    conn: &mut SqliteConnection,
    child: SpaceId,
) -> SyncResult<Option<(SpaceId, i64)>> {
    let row: Option<(Vec<u8>, i64)> = sqlx::query_as(
        "SELECT space_id, revision FROM sync_binds
         WHERE child_space_id = ? AND outcome = 'applied' AND base = 'kept'",
    )
    .bind(child.as_bytes().as_slice())
    .fetch_optional(&mut *conn)
    .await?;
    row.map(|(parent, revision)| {
        SpaceId::from_slice(&parent)
            .map(|parent| (parent, revision))
            .ok_or_else(|| corrupt("stored bind space id"))
    })
    .transpose()
}

/// How far the parent's log carries the base rows of `child`, see [`keeps_base`]: the cutoffs of
/// the bind that moved them, empty when no log keeps them. Every operation of the space follows
/// them: a member applies nothing of the space before the bind, so it holds the parent's log
/// through the cutoffs whether or not the operation's context, which names writers of its own
/// space only, can say so.
pub(crate) async fn kept_base(
    conn: &mut SqliteConnection,
    child: SpaceId,
) -> SyncResult<VersionVector> {
    let mut cutoffs = VersionVector::new();
    let Some((parent, revision)) = keeping_bind(conn, child).await? else {
        return Ok(cutoffs);
    };
    let rows: Vec<(Vec<u8>, i64)> = sqlx::query_as(
        "SELECT writer_id, seq FROM sync_bind_cutoffs WHERE space_id = ? AND revision = ?",
    )
    .bind(parent.as_bytes().as_slice())
    .bind(revision)
    .fetch_all(&mut *conn)
    .await?;
    for (writer, seq) in rows {
        cutoffs.advance(log::writer_id(&writer)?, stored_u64(seq, "bind cutoff")?);
    }
    Ok(cutoffs)
}

/// Whether a bind of `child` that keeps its base has not settled here, so the rows its log
/// carries have not moved yet.
pub(crate) async fn has_pending_bind(
    conn: &mut SqliteConnection,
    child: SpaceId,
) -> SyncResult<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sync_binds
         WHERE child_space_id = ? AND outcome = 'pending' AND base = 'kept')",
    )
    .bind(child.as_bytes().as_slice())
    .fetch_one(&mut *conn)
    .await?)
}

/// The spaces bound in the log of `parent` whose kept base is here while their own log is not.
pub(crate) async fn uncharted_kept(
    conn: &mut SqliteConnection,
    parent: SpaceId,
) -> SyncResult<Vec<SpaceId>> {
    let children: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT b.child_space_id FROM sync_binds b
         JOIN sync_spaces s ON s.space_id = b.child_space_id
         WHERE b.space_id = ? AND b.outcome = 'applied' AND b.base = 'kept'
            AND s.charter IS NULL
         ORDER BY b.revision",
    )
    .bind(parent.as_bytes().as_slice())
    .fetch_all(&mut *conn)
    .await?;
    children
        .iter()
        .map(|child| SpaceId::from_slice(child).ok_or_else(|| corrupt("stored bound space id")))
        .collect()
}

/// Records that this device removed the base rows of `child`, so the log that carries them does
/// not bring them back.
pub(crate) async fn mark_dropped(conn: &mut SqliteConnection, child: SpaceId) -> SyncResult<()> {
    sqlx::query(
        "UPDATE sync_binds SET base = 'dropped'
         WHERE child_space_id = ? AND outcome = 'applied' AND base = 'kept'",
    )
    .bind(child.as_bytes().as_slice())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

impl Engine {
    /// Whether an owner's share of `root` out of `parent` with `membership` keeps the rows of
    /// every person and agent, as their writers signed them in the log of `parent`. The baseline
    /// of any other share restates each row it moves, which [`Engine::check_shareable`] checks
    /// first.
    pub async fn share_keeps_rows(
        &self,
        conn: &mut SqliteConnection,
        parent: SpaceId,
        root: &ScopeRoot,
        membership: SpaceMembership,
    ) -> SyncResult<bool> {
        if !shares_kept(root.kind, membership) {
            return Ok(false);
        }
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM sync_spaces WHERE space_id = ? AND kind = 'shared')",
        )
        .bind(parent.as_bytes().as_slice())
        .fetch_one(&mut *conn)
        .await?)
    }

    /// Removes from this device the rows that `child` keeps from its parent's log, on a device
    /// that does not belong to `child`: a channel made private without the person here. Nothing
    /// becomes an operation, and edits and new messages that were never sealed go with them. The
    /// bind and its scope stay, so the parent's log does not bring the rows back and the device
    /// can still join later.
    ///
    /// Returns `None` when there is nothing to drop: the space keeps no base, the device already
    /// dropped it, or it holds the space's own log, whose purge drops it. Runs in one transaction,
    /// or in a savepoint of the one that is open.
    pub async fn drop_kept_base(
        &self,
        conn: &mut SqliteConnection,
        child: SpaceId,
    ) -> SyncResult<Option<Result<PurgeReport, PurgeRefusal>>> {
        let mut tx = conn.begin().await?;
        let Some(parent) = keeping_parent(&mut tx, child).await? else {
            return Ok(None);
        };
        if !uncharted_kept(&mut tx, parent).await?.contains(&child) {
            return Ok(None);
        }
        let report = match purge::discard_rows(self, &mut tx, child, Unsent::Discard).await? {
            Ok(report) => report,
            Err(refusal) => return Ok(Some(Err(refusal))),
        };
        sqlx::query("DELETE FROM sync_baseline_verdicts WHERE space_id = ?")
            .bind(child.as_bytes().as_slice())
            .execute(&mut *tx)
            .await?;
        mark_dropped(&mut tx, child).await?;
        sql::set_applying(&mut tx, false).await?;
        tx.commit().await?;
        Ok(Some(Ok(report)))
    }
}

/// An applied operation of the log that carries a base.
struct Carried {
    writer: WriterId,
    seq: Seq,
    clock: u64,
    context: VersionVector,
}

/// The row change operations of `parent` through the cutoffs of `bound`, each after every
/// operation its context covers. A clock far ahead is adopted only in part, so clock order alone
/// can place an operation before one it follows; it breaks ties between ready operations.
async fn carried(
    conn: &mut SqliteConnection,
    parent: SpaceId,
    bound: &Bound,
) -> SyncResult<Vec<Carried>> {
    let rows: Vec<(Vec<u8>, i64, i64, Vec<u8>)> = sqlx::query_as(
        "SELECT writer_id, seq, clock, context FROM sync_ops
         WHERE space_id = ? AND state = 'applied' AND kind = ?
         ORDER BY writer_id, seq",
    )
    .bind(parent.as_bytes().as_slice())
    .bind(i64::from(OperationKind::Changes.as_u8()))
    .fetch_all(&mut *conn)
    .await?;
    let mut queues: BTreeMap<WriterId, VecDeque<Carried>> = BTreeMap::new();
    let mut count = 0_usize;
    for (writer, seq, clock, context) in rows {
        let writer = log::writer_id(&writer)?;
        let seq = stored_u64(seq, "operation sequence")?;
        if seq > bound.cutoff(writer) {
            continue;
        }
        count += 1;
        queues.entry(writer).or_default().push_back(Carried {
            writer,
            seq,
            clock: stored_u64(clock, "operation clock")?,
            context: log::decode_context(&context)?.unwrap_or_default(),
        });
    }
    let mut ordered = Vec::with_capacity(count);
    while !queues.is_empty() {
        let heads: Vec<&Carried> = queues.values().filter_map(VecDeque::front).collect();
        let ready = heads.iter().filter(|head| {
            heads.iter().all(|other| {
                other.writer == head.writer || !head.context.covers(&other.writer, other.seq)
            })
        });
        // Applied operations cover no cycle, so a head is always ready; the lowest clock keeps
        // the order total if stored contexts ever disagree.
        let next = ready
            .min_by_key(|head| (head.clock, head.writer))
            .or_else(|| heads.iter().min_by_key(|head| (head.clock, head.writer)))
            .map(|head| head.writer)
            .ok_or_else(|| corrupt("an operation queue is empty"))?;
        if let Some(queue) = queues.get_mut(&next) {
            ordered.extend(queue.pop_front());
            if queue.is_empty() {
                queues.remove(&next);
            }
        }
    }
    Ok(ordered)
}

/// Whether `space` skipped a creation of row `key` at or below the cutoffs of `bound` because
/// the row already lived in another space. Such a row was never part of the base.
async fn collided(
    conn: &mut SqliteConnection,
    space: SpaceId,
    bound: &Bound,
    table: TableId,
    key: &str,
) -> SyncResult<bool> {
    let records: Vec<(Vec<u8>, i64)> = sqlx::query_as(
        "SELECT writer_id, seq FROM sync_key_collisions
         WHERE table_id = ? AND row_key = ? AND space_id = ?",
    )
    .bind(table_param(table))
    .bind(key)
    .bind(space.as_bytes().as_slice())
    .fetch_all(&mut *conn)
    .await?;
    for (writer, seq) in records {
        if stored_u64(seq, "collision sequence")? <= bound.cutoff(log::writer_id(&writer)?) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// What [`restore_dropped`] did.
#[derive(Debug)]
pub(crate) enum Restored {
    /// The base of the space is here.
    Done(Materialized),
    /// Local edits that are not sealed yet stand where the rows go. Nothing is restored and the
    /// caller rolls back; the call succeeds once they seal.
    EditsPending,
    /// Another space holds the scope root of the bind.
    ScopeTaken,
}

/// Brings back the base rows of `child` that this device dropped, from the operations of the
/// log that carries them, in the caller's transaction. A space whose base was not dropped is
/// left as it is.
///
/// The operations apply again in their own log's space, as they did before the bind settled, so
/// concurrent versions settle as on a device that never dropped them. Only rows without merge
/// state take part: every other row of the parent already has the effects. The rows of the root
/// then move into `child`, and what else applied leaves no trace.
pub(crate) async fn restore_dropped(
    engine: &Engine,
    conn: &mut SqliteConnection,
    child: SpaceId,
    now_ms: u64,
) -> SyncResult<Restored> {
    let parent: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT space_id FROM sync_binds
         WHERE child_space_id = ? AND outcome = 'applied' AND base = 'dropped'",
    )
    .bind(child.as_bytes().as_slice())
    .fetch_optional(&mut *conn)
    .await?;
    let Some(parent) = parent else {
        return Ok(Restored::Done(Materialized::default()));
    };
    let parent = SpaceId::from_slice(&parent).ok_or_else(|| corrupt("stored bind space id"))?;
    let bound = binds(conn, parent)
        .await?
        .into_iter()
        .find(|bound| bound.child == child && bound.dropped)
        .ok_or_else(|| corrupt("a dropped bind is missing"))?;
    if !activate_scope(conn, &bound).await? {
        return Ok(Restored::ScopeTaken);
    }
    let person_key = load_charter(conn, parent)
        .await?
        .ok_or(SyncError::UnknownSpace)?
        .charter
        .founder;
    let ctx = SpaceContext {
        space: parent,
        person_key,
    };
    sql::begin_engine_write(conn).await?;
    let mut batch = Batch::load(conn, parent).await?;
    let rows = apply_again(engine, conn, &mut batch, &bound).await?;
    let mut resolver = Resolver::new();
    let mut homes = Vec::with_capacity(rows.len());
    for (table, key) in rows {
        let home = resolver.resolve(engine, conn, table, &key).await?;
        homes.push((table, key, home == Home::Space(child)));
    }
    for (table, key, ours) in homes {
        if ours {
            sqlx::query("UPDATE sync_rows SET space_id = ? WHERE table_id = ? AND row_key = ?")
                .bind(child.as_bytes().as_slice())
                .bind(table_param(table))
                .bind(&key)
                .execute(&mut *conn)
                .await?;
            merge_base::clear_row(conn, table, &key).await?;
            batch.dirty.insert((table, key));
        } else {
            sqlx::query("DELETE FROM sync_rows WHERE table_id = ? AND row_key = ?")
                .bind(table_param(table))
                .bind(&key)
                .execute(&mut *conn)
                .await?;
            purge::clear_bookkeeping(conn, table, &key).await?;
            batch.dirty.remove(&(table, key));
        }
    }
    merge_base::lose_history(conn, parent).await?;
    merge_base::lose_history(conn, child).await?;
    let Some(materialized) = apply::finish(
        engine,
        conn,
        &ctx,
        &mut batch,
        &mut SealSlot::bounded(None),
        Constrained::Seal,
        now_ms,
        &mut SealReport::default(),
    )
    .await?
    else {
        return Ok(Restored::EditsPending);
    };
    sqlx::query("UPDATE sync_binds SET base = 'kept' WHERE space_id = ? AND revision = ?")
        .bind(parent.as_bytes().as_slice())
        .bind(seq_i64(bound.revision)?)
        .execute(&mut *conn)
        .await?;
    sql::set_applying(conn, false).await?;
    Ok(Restored::Done(materialized))
}

/// Records the active scope of `bound` unless it is there, as after a purge. Returns whether
/// the space holds it.
async fn activate_scope(conn: &mut SqliteConnection, bound: &Bound) -> SyncResult<bool> {
    sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
         VALUES (?, ?, ?, 'active', ?) ON CONFLICT DO NOTHING",
    )
    .bind(bound.root.kind.as_str())
    .bind(bound.root.key.as_str())
    .bind(bound.child.as_bytes().as_slice())
    .bind(seq_i64(bound.revision)?)
    .execute(&mut *conn)
    .await?;
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sync_scopes
         WHERE scope_kind = ? AND root_key = ? AND space_id = ? AND state = 'active')",
    )
    .bind(bound.root.kind.as_str())
    .bind(bound.root.key.as_str())
    .bind(bound.child.as_bytes().as_slice())
    .fetch_one(&mut *conn)
    .await?)
}

/// Applies the operations of the batch's space through the cutoffs of `bound` again, for rows
/// that hold no merge state. Returns those rows, which all live in the batch's space.
async fn apply_again(
    engine: &Engine,
    conn: &mut SqliteConnection,
    batch: &mut Batch,
    bound: &Bound,
) -> SyncResult<BTreeSet<(TableId, String)>> {
    let space = batch.space;
    let retention = exclusion::Retention::load(conn, space).await?;
    let mut applied: BTreeSet<(TableId, String)> = BTreeSet::new();
    for op in carried(conn, space, bound).await? {
        let bytes: Vec<u8> = sqlx::query_scalar(
            "SELECT envelope FROM sync_ops WHERE space_id = ? AND writer_id = ? AND seq = ?",
        )
        .bind(space.as_bytes().as_slice())
        .bind(op.writer.as_bytes().as_slice())
        .bind(seq_i64(op.seq)?)
        .fetch_one(&mut *conn)
        .await?;
        let envelope = Envelope::decode(&bytes)
            .map_err(|_| corrupt("an applied operation does not decode"))?;
        let operation = engine
            .open(&envelope)
            .ok_or_else(|| corrupt("an applied operation does not decode"))?;
        let Content::Changes(changes) = &operation.content else {
            return Err(corrupt("a row change operation carries no row changes"));
        };
        for change in changes {
            let row = (change.table, change.row.as_str().to_owned());
            if !applied.contains(&row) {
                if merge::row_home(conn, row.0, &row.1).await?.is_some()
                    || collided(conn, space, bound, row.0, &row.1).await?
                {
                    continue;
                }
                applied.insert(row.clone());
            }
            let table = engine
                .manifest()
                .table(change.table)
                .ok_or_else(|| corrupt("change of an unknown table reached a bind"))?;
            if change.action != ChangeAction::Create
                && merge::row_state(conn, row.0, &row.1).await?.is_none()
                && !exclusion::created_late(conn, space, row.0, &row.1).await?
            {
                merge::defer_creation(conn, space, row.0, &row.1).await?;
            }
            merge::apply_change(
                engine,
                conn,
                batch,
                op.writer,
                op.seq,
                operation.header.clock,
                &op.context,
                table,
                change,
                retention.retains(op.writer, op.seq),
            )
            .await?;
        }
    }
    Ok(applied)
}
