//! Scope binds: a child space or scope bind entry of a space's authorization log moves the rows
//! under a scope root into another space.
//!
//! The anchor sequences a bind with the stored sequence of every writer of the log's space as
//! its cutoffs. Every replica records the bind and the root's scope as pending when it selects
//! the entry, and applies the bind once it has applied the log's operations through the
//! cutoffs: the scope becomes active at the bind's revision, and each row that resolves through
//! the root is re-homed into the bound space. The re-homed rows keep what the log's operations
//! through the cutoffs wrote, as base versions of the bound space, and lose what later ones
//! wrote. The local writer captures what it wrote past its cutoff again, so its next seal into
//! the bound space publishes it there. Every replica removes the same effects, whatever order
//! it met the bind and the later operations in, so the re-homed rows converge.
//!
//! At apply, a change of the log's space to a row a bind moves (see [`classify`]) is skipped
//! when its operation is past its writer's cutoff, and admitted as a base change otherwise. An
//! operation whose writer knew the bind when it sealed, and that still changes such a row,
//! is held as invalid. Operations of a bound space wait until its bind has applied, see
//! [`waits`].

use std::collections::{BTreeMap, BTreeSet};

use ganbaru_sync_contracts::{
    Change, ChangeAction, GroupMask, Seq, SpaceId, SpaceMembership, TableId, WriterId,
};
use sqlx::SqliteConnection;

use crate::authorization::AuthState;
use crate::error::{SyncResult, corrupt};
use crate::log::{self, seq_i64, stored_u64};
use crate::merge::{self, Batch, table_param};
use crate::scope::{Home, Overlay, Resolver, Unresolved};
use crate::{Engine, SpaceContext, exclusion, seal, sql};

/// Most spaces on the walk from a space to the personal space, the personal space excluded.
/// A log whose space is this deep binds nothing more.
pub(crate) const MAX_SPACE_DEPTH: usize = 4;

/// How many spaces lie between `space` and the personal space, `space` included: zero for the
/// personal space. A walk past [`MAX_SPACE_DEPTH`] stops there.
pub(crate) async fn space_depth(conn: &mut SqliteConnection, space: SpaceId) -> SyncResult<usize> {
    let mut depth = 0;
    let mut at = space;
    while depth <= MAX_SPACE_DEPTH {
        let parent: Option<Option<Vec<u8>>> =
            sqlx::query_scalar("SELECT parent_space_id FROM sync_spaces WHERE space_id = ?")
                .bind(at.as_bytes().as_slice())
                .fetch_optional(&mut *conn)
                .await?;
        let Some(Some(parent)) = parent else {
            return Ok(depth);
        };
        at = SpaceId::from_slice(&parent).ok_or_else(|| corrupt("stored parent space id"))?;
        depth += 1;
    }
    Ok(depth)
}

/// Rewrites `sync_binds` and `sync_bind_cutoffs` of `space` from the binds of `state`, and
/// records the bound space and the root's pending scope for each bind that has neither. A
/// space at [`MAX_SPACE_DEPTH`] records no bind. A bind a superseded chain made leaves its
/// scope as it is: a pending scope keeps waiting, and an applied bind is not undone.
pub(crate) async fn write_binds(
    conn: &mut SqliteConnection,
    space: SpaceId,
    state: &AuthState,
) -> SyncResult<()> {
    sqlx::query("DELETE FROM sync_binds WHERE space_id = ?")
        .bind(space.as_bytes().as_slice())
        .execute(&mut *conn)
        .await?;
    if state.binds().is_empty() || space_depth(conn, space).await? >= MAX_SPACE_DEPTH {
        return Ok(());
    }
    for (revision, bind) in state.binds() {
        let membership = bind.membership.unwrap_or(SpaceMembership::Explicit);
        sqlx::query(
            "INSERT OR IGNORE INTO sync_spaces
                (space_id, vault_id, kind, parent_space_id, membership, created_at_ms)
             SELECT ?, vault_id, 'shared', space_id, ?, ? FROM sync_spaces WHERE space_id = ?",
        )
        .bind(bind.space.as_bytes().as_slice())
        .bind(membership.as_str())
        .bind(bind.created_at_ms.max(0))
        .bind(space.as_bytes().as_slice())
        .execute(&mut *conn)
        .await?;
        sqlx::query(
            "INSERT OR IGNORE INTO sync_binds
                (space_id, revision, child_space_id, scope_kind, root_key)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(space.as_bytes().as_slice())
        .bind(seq_i64(*revision)?)
        .bind(bind.space.as_bytes().as_slice())
        .bind(bind.root.kind.as_str())
        .bind(bind.root.key.as_str())
        .execute(&mut *conn)
        .await?;
        for (writer, seq) in &bind.cutoffs {
            sqlx::query(
                "INSERT OR IGNORE INTO sync_bind_cutoffs (space_id, revision, writer_id, seq)
                 VALUES (?, ?, ?, ?)",
            )
            .bind(space.as_bytes().as_slice())
            .bind(seq_i64(*revision)?)
            .bind(writer.as_bytes().as_slice())
            .bind(seq_i64(*seq)?)
            .execute(&mut *conn)
            .await?;
        }
        sqlx::query(
            "INSERT OR IGNORE INTO sync_scopes (scope_kind, root_key, space_id, state)
             VALUES (?, ?, ?, 'pending')",
        )
        .bind(bind.root.kind.as_str())
        .bind(bind.root.key.as_str())
        .bind(bind.space.as_bytes().as_slice())
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Whether operations of `space` wait for a bind: a shared space waits until a root is bound
/// to it, since its rows resolve into it only then.
pub(crate) async fn waits(conn: &mut SqliteConnection, space: SpaceId) -> SyncResult<bool> {
    let waits: Option<bool> = sqlx::query_scalar(
        "SELECT s.kind = 'shared' AND NOT EXISTS (
            SELECT 1 FROM sync_scopes c WHERE c.space_id = s.space_id AND c.state = 'active'
         )
         FROM sync_spaces s WHERE s.space_id = ?",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_optional(&mut *conn)
    .await?;
    Ok(waits.unwrap_or(false))
}

/// A bind the log of a space records.
#[derive(Debug, Clone)]
pub(crate) struct Bound {
    /// Revision of the entry that binds the root.
    pub(crate) revision: u64,
    /// The cutoffs, by writer of the log's space.
    pub(crate) cutoffs: BTreeMap<WriterId, Seq>,
}

impl Bound {
    /// The cutoff of `writer`: zero for a writer the anchor had stored nothing of.
    fn cutoff(&self, writer: WriterId) -> Seq {
        self.cutoffs.get(&writer).copied().unwrap_or(0)
    }
}

/// The binds the log of `space` records, by bound space.
pub(crate) async fn binds(
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<BTreeMap<SpaceId, Bound>> {
    let rows: Vec<(i64, Vec<u8>)> = sqlx::query_as(
        "SELECT revision, child_space_id FROM sync_binds WHERE space_id = ? ORDER BY revision",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_all(&mut *conn)
    .await?;
    let mut binds = BTreeMap::new();
    for (revision, child) in rows {
        let child = SpaceId::from_slice(&child).ok_or_else(|| corrupt("stored bound space id"))?;
        let cutoffs: Vec<(Vec<u8>, i64)> = sqlx::query_as(
            "SELECT writer_id, seq FROM sync_bind_cutoffs WHERE space_id = ? AND revision = ?",
        )
        .bind(space.as_bytes().as_slice())
        .bind(revision)
        .fetch_all(&mut *conn)
        .await?;
        let cutoffs = cutoffs
            .iter()
            .map(|(writer, seq)| Ok((log::writer_id(writer)?, stored_u64(*seq, "bind cutoff")?)))
            .collect::<SyncResult<_>>()?;
        binds.insert(
            child,
            Bound {
                revision: stored_u64(revision, "bind revision")?,
                cutoffs,
            },
        );
    }
    Ok(binds)
}

/// The operation of a space whose changes [`classify`] sorts.
pub(crate) struct Operation<'a> {
    /// The space it was sealed into.
    pub(crate) space: SpaceId,
    /// Its writer.
    pub(crate) writer: WriterId,
    /// Its sequence.
    pub(crate) seq: Seq,
    /// The authorization revision its writer knew when it sealed.
    pub(crate) revision: u64,
    /// Its changes.
    pub(crate) changes: &'a [Change],
}

/// How a bind sorts the changes of an operation of the log's space.
#[derive(Debug, Default)]
pub(crate) struct Classes<'a> {
    /// Changes past their writer's cutoff to rows a bind moves, which never apply.
    pub(crate) skipped: BTreeSet<(TableId, &'a str)>,
    /// Changes through their writer's cutoff to rows a bind moves, which apply as base changes
    /// and need not resolve into the operation's space.
    pub(crate) based: BTreeSet<(TableId, &'a str)>,
}

/// Sorts the changes of `op` that touch rows a bind of its space moves: rows whose recorded home
/// is a bound space, and rows whose planned home resolves to one. A change past the operation
/// writer's cutoff of that bind is skipped, any other is based. A change past a cutoff to a row
/// without merge state, or whose walk meets a row without one, is skipped too: such a row was
/// created by an operation another bind skipped, which a replica that met the bind later
/// applied and then removed. Returns `None` when the operation's writer knew a bind whose
/// rows it changes, which holds the operation as invalid.
pub(crate) async fn classify<'a>(
    engine: &Engine,
    conn: &mut SqliteConnection,
    op: &Operation<'a>,
    reach_dropped: bool,
) -> SyncResult<Option<Classes<'a>>> {
    let mut classes = Classes::default();
    let binds = binds(conn, op.space).await?;
    if binds.is_empty() {
        return Ok(Some(classes));
    }
    let overlay = Overlay::from_changes(op.changes);
    let mut resolver = Resolver::new();
    let mut created: BTreeSet<(TableId, &str)> = BTreeSet::new();
    for change in op.changes {
        let key = (change.table, change.row.as_str());
        let recorded = merge::row_home(conn, change.table, key.1).await?;
        let mut bound = recorded.and_then(|home| binds.get(&home));
        let mut unknown = false;
        if bound.is_none() && recorded.is_none_or(|home| home == op.space) {
            match resolver
                .resolve_planned(engine, conn, &overlay, change.table, key.1)
                .await?
            {
                Home::Space(space) | Home::Pending(space) => bound = binds.get(&space),
                Home::Unresolved(Unresolved::Missing) => unknown = true,
                Home::Personal | Home::Unresolved(_) => {}
            }
        }
        if change.action == ChangeAction::Create {
            created.insert(key);
        } else if recorded.is_none() && !created.contains(&key) && !reach_dropped {
            unknown |= merge::row_state(conn, change.table, key.1).await?.is_none()
                && !exclusion::created_late(conn, change.table, key.1).await?;
        }
        match bound {
            Some(bound) if op.revision >= bound.revision => return Ok(None),
            Some(bound) if op.seq > bound.cutoff(op.writer) => {
                classes.skipped.insert(key);
            }
            Some(_) => {
                classes.based.insert(key);
            }
            None if unknown
                && binds.values().any(|bound| {
                    op.revision < bound.revision && op.seq > bound.cutoff(op.writer)
                }) =>
            {
                classes.skipped.insert(key);
            }
            None => {}
        }
    }
    Ok(Some(classes))
}

/// A bind of the log's space whose scope still waits.
struct Pending {
    revision: u64,
    space: SpaceId,
    bound: Bound,
}

/// Applies every bind of `ctx.space` whose cutoffs the replica has applied through: the bound
/// space's scope becomes active at the bind's revision and the rows under its root are
/// re-homed into it, see the module documentation.
pub(crate) async fn settle(
    engine: &Engine,
    conn: &mut SqliteConnection,
    ctx: &SpaceContext,
    batch: &mut Batch,
    now_ms: u64,
) -> SyncResult<()> {
    let binds = binds(conn, ctx.space).await?;
    let mut pending = Vec::new();
    for (space, bound) in binds {
        let waiting: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM sync_scopes WHERE space_id = ? AND state = 'pending')",
        )
        .bind(space.as_bytes().as_slice())
        .fetch_one(&mut *conn)
        .await?;
        if waiting && applied_through(conn, ctx.space, &bound).await? {
            pending.push(Pending {
                revision: bound.revision,
                space,
                bound,
            });
        }
    }
    for bind in pending {
        rehome(engine, conn, ctx, batch, &bind, now_ms).await?;
    }
    Ok(())
}

/// Whether every operation of `space` through the cutoffs of `bound` is stored and no longer
/// waits. A writer whose removal cutoff lies below its bind cutoff needs only that removal
/// cutoff, since replicas drop what it stored past it.
async fn applied_through(
    conn: &mut SqliteConnection,
    space: SpaceId,
    bound: &Bound,
) -> SyncResult<bool> {
    for (writer, cutoff) in &bound.cutoffs {
        let Some(row) = log::writer(conn, space, *writer).await? else {
            return Ok(false);
        };
        let needed = row
            .removal_cutoff
            .map_or(*cutoff, |removal| removal.min(*cutoff));
        if row.stored < needed {
            return Ok(false);
        }
        let waiting: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM sync_ops
             WHERE space_id = ? AND writer_id = ? AND seq <= ? AND state = 'waiting')",
        )
        .bind(space.as_bytes().as_slice())
        .bind(writer.as_bytes().as_slice())
        .bind(seq_i64(needed)?)
        .fetch_one(&mut *conn)
        .await?;
        if waiting {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Activates the scope of `bind` and moves the rows under its root out of `ctx.space`.
async fn rehome(
    engine: &Engine,
    conn: &mut SqliteConnection,
    ctx: &SpaceContext,
    batch: &mut Batch,
    bind: &Pending,
    now_ms: u64,
) -> SyncResult<()> {
    sqlx::query(
        "UPDATE sync_scopes SET state = 'active', bound_revision = ?
         WHERE space_id = ? AND state = 'pending'",
    )
    .bind(seq_i64(bind.revision)?)
    .bind(bind.space.as_bytes().as_slice())
    .execute(&mut *conn)
    .await?;
    let homed: Vec<(i64, String)> =
        sqlx::query_as("SELECT table_id, row_key FROM sync_rows WHERE space_id = ?")
            .bind(ctx.space.as_bytes().as_slice())
            .fetch_all(&mut *conn)
            .await?;
    let mut resolver = Resolver::new();
    let mut moved = Vec::new();
    for (table, key) in homed {
        let table = table_id(table)?;
        if resolver.resolve(engine, conn, table, &key).await? == Home::Space(bind.space) {
            moved.push((table, key));
        }
    }
    let local = local_writers(conn, ctx.space).await?;
    let mut rolled_back = Vec::new();
    for (table, key) in &moved {
        for writer in row_writers(conn, *table, key).await? {
            if !batch.writes_space(conn, writer).await? {
                continue;
            }
            let cutoff = bind.bound.cutoff(writer);
            if local.contains(&writer) {
                recapture(engine, conn, *table, key, writer, cutoff, now_ms).await?;
            }
            remove_row_effects(conn, *table, key, writer, cutoff).await?;
            rolled_back.push((*table, key.as_str(), writer, cutoff));
        }
        batch.dirty.insert((*table, key.clone()));
    }
    for (table, key, writer, cutoff) in &rolled_back {
        exclusion::restore_displaced(engine, conn, batch, *writer, *cutoff, Some((*table, key)))
            .await?;
    }
    // A restored version may come from another rolled back writer, past its own cutoff.
    for (table, key, writer, cutoff) in &rolled_back {
        remove_row_effects(conn, *table, key, *writer, *cutoff).await?;
    }
    if !rolled_back.is_empty() {
        merge::settle_kept(engine, conn, batch).await?;
        exclusion::drop_orphan_rows(conn, batch).await?;
    }
    for (table, key) in &moved {
        sqlx::query("UPDATE sync_rows SET space_id = ? WHERE table_id = ? AND row_key = ?")
            .bind(bind.space.as_bytes().as_slice())
            .bind(table_param(*table))
            .bind(key)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

/// The writers of `space` on the local device.
async fn local_writers(
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<BTreeSet<WriterId>> {
    let Some(device) = exclusion::local_device(conn, space).await? else {
        return Ok(BTreeSet::new());
    };
    let rows: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT writer_id FROM sync_writers WHERE space_id = ? AND device_id = ?",
    )
    .bind(space.as_bytes().as_slice())
    .bind(device)
    .fetch_all(&mut *conn)
    .await?;
    rows.iter().map(|writer| log::writer_id(writer)).collect()
}

/// The writers with a version, tombstone, creation, or held Create on a row.
async fn row_writers(
    conn: &mut SqliteConnection,
    table: TableId,
    key: &str,
) -> SyncResult<BTreeSet<WriterId>> {
    let rows: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT writer_id FROM sync_register_versions WHERE table_id = ?1 AND row_key = ?2
         UNION SELECT writer_id FROM sync_tombstones WHERE table_id = ?1 AND row_key = ?2
         UNION SELECT writer_id FROM sync_row_creations WHERE table_id = ?1 AND row_key = ?2
         UNION SELECT writer_id FROM sync_displaced_versions
            WHERE table_id = ?1 AND row_key = ?2 AND displaced_by_writer = writer_id
                AND displaced_by_seq = seq",
    )
    .bind(table_param(table))
    .bind(key)
    .fetch_all(&mut *conn)
    .await?;
    rows.iter().map(|writer| log::writer_id(writer)).collect()
}

/// Captures again what the local `writer` wrote to a row past `cutoff`, so the next seal into
/// the bound space publishes the domain row's current values: the groups its versions and held
/// Creates wrote, or the delete its tombstone made when the domain row is gone.
async fn recapture(
    engine: &Engine,
    conn: &mut SqliteConnection,
    table: TableId,
    key: &str,
    writer: WriterId,
    cutoff: Seq,
    now_ms: u64,
) -> SyncResult<()> {
    let Some(spec) = engine.manifest().table(table) else {
        return Err(corrupt("a re-homed row of an unknown table"));
    };
    let groups: Vec<i64> = sqlx::query_scalar(
        "SELECT group_id FROM sync_register_versions
         WHERE table_id = ?1 AND row_key = ?2 AND writer_id = ?3 AND seq > ?4
         UNION SELECT group_id FROM sync_displaced_versions
         WHERE table_id = ?1 AND row_key = ?2 AND writer_id = ?3 AND seq > ?4
            AND displaced_by_writer = writer_id AND displaced_by_seq = seq",
    )
    .bind(table_param(table))
    .bind(key)
    .bind(writer.as_bytes().as_slice())
    .bind(seq_i64(cutoff)?)
    .fetch_all(&mut *conn)
    .await?;
    let tombstoned: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sync_tombstones
         WHERE table_id = ? AND row_key = ? AND writer_id = ? AND seq > ?)",
    )
    .bind(table_param(table))
    .bind(key)
    .bind(writer.as_bytes().as_slice())
    .bind(seq_i64(cutoff)?)
    .fetch_one(&mut *conn)
    .await?;
    let present = sql::read_columns(conn, spec.name, spec.key_column, key, &[])
        .await?
        .is_some();
    if present {
        let mut mask = GroupMask(0);
        for group in groups {
            mask = GroupMask(mask.0 | GroupMask::of(merge::group_id(group)?).0);
        }
        if !mask.is_empty() {
            seal::force_capture(conn, table, key, mask, now_ms).await?;
        }
    } else if tombstoned {
        seal::delete_capture(conn, table, key, now_ms).await?;
    }
    Ok(())
}

/// Removes the versions, tombstones, creations, and held Creates the operations of `writer` past
/// `cutoff` left on one row, and revives the row when no tombstone remains.
async fn remove_row_effects(
    conn: &mut SqliteConnection,
    table: TableId,
    key: &str,
    writer: WriterId,
    cutoff: Seq,
) -> SyncResult<()> {
    for statement in [
        "DELETE FROM sync_register_versions
         WHERE table_id = ? AND row_key = ? AND writer_id = ? AND seq > ?",
        "DELETE FROM sync_tombstones WHERE table_id = ? AND row_key = ? AND writer_id = ? AND seq > ?",
        "DELETE FROM sync_row_creations
         WHERE table_id = ? AND row_key = ? AND writer_id = ? AND seq > ?",
        "DELETE FROM sync_displaced_versions
         WHERE table_id = ? AND row_key = ? AND writer_id = ? AND seq > ?
            AND displaced_by_writer = writer_id AND displaced_by_seq = seq",
    ] {
        sqlx::query(statement)
            .bind(table_param(table))
            .bind(key)
            .bind(writer.as_bytes().as_slice())
            .bind(seq_i64(cutoff)?)
            .execute(&mut *conn)
            .await?;
    }
    sqlx::query(
        "UPDATE sync_rows SET state = 'live', recovery = 0
         WHERE table_id = ?1 AND row_key = ?2 AND state = 'tombstoned'
            AND NOT EXISTS (SELECT 1 FROM sync_tombstones WHERE table_id = ?1 AND row_key = ?2)",
    )
    .bind(table_param(table))
    .bind(key)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

fn table_id(value: i64) -> SyncResult<TableId> {
    u16::try_from(value)
        .map(TableId)
        .map_err(|_| corrupt("merge state of a table id out of range"))
}
