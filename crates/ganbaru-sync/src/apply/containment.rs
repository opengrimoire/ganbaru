//! Containment at apply: an operation of a space changes only rows that live in that space.
//!
//! A write or tombstone needs the row's recorded home to be the operation's space. A create
//! of a key whose recorded home is another space is a key collision: the first applied creation
//! keeps the row, and this one is recorded in `sync_key_collisions` and skipped, even when it
//! outranks the applied one, which apply reports (see [`crate::collision`]). So are later changes
//! of the space to that key, or to rows whose planned walk passes it, from the colliding writer
//! or from a context that covers the recorded creation. A write of another space's row with no
//! such recorded creation stays invalid. Otherwise a create needs any recorded home of its key to
//! be the operation's space, so a concurrent create of the same key in the same space still
//! applies, and its planned home, resolved with the operation's own values read first, to be that
//! space: its parents resolve there, or the row is the registered root of that space. The parents
//! of a registered root point above it and are never followed, so outward references need not
//! resolve in the space. A write that carries a value naming the row's parent must leave the
//! row's planned home in the space as well. Reference values are not otherwise checked.
//!
//! A [`Parent::ReferencedBy`] parent allows one referrer. A change that names a row through
//! such a reference is refused when another change of the operation names that row too, and
//! when the operation's causal context includes a version of another row that names it. It is
//! also refused when the context includes a creation of the named row and the row lives in
//! another space, or a creation came from another writer and no version of the changed row the
//! context includes named it. A creation by the operation's own writer is a group split over
//! several of its operations. Every replica decides from the same context, so the decision does
//! not depend on the order operations arrive in; a second referrer concurrent with the first is
//! admitted, and the resolver leaves the named row contested.
//!
//! An operation that breaks containment is held as invalid, see [`super::admitted_rows`].

use std::collections::BTreeSet;

use ganbaru_sync_contracts::{
    Change, ChangeAction, Field, GroupId, Seq, SpaceId, TableId, VersionVector, WriterId,
};
use sqlx::SqliteConnection;

use super::{Reach, Unknown};
use crate::Engine;
use crate::error::{SyncResult, corrupt};
use crate::log::writer_id;
use crate::manifest::TableSpec;
use crate::manifest::scopes::{Parent, ScopeRule};
use crate::merge::{self, table_param};
use crate::scope::{self, Home, Overlay, Resolver, Unresolved, column_position};

/// The operation whose changes containment checks.
pub(super) struct Operation<'a> {
    /// The space the operation was sealed into.
    pub(super) space: SpaceId,
    /// Its writer.
    pub(super) writer: WriterId,
    /// Its causal context.
    pub(super) context: &'a VersionVector,
    /// Its changes.
    pub(super) changes: &'a [Change],
}

impl Operation<'_> {
    /// Whether the operation's causal context includes the operation `(writer, seq)`.
    fn saw(&self, writer: WriterId, seq: Seq) -> bool {
        self.context.covers(&writer, seq)
    }
}

/// Whether every change of `op` stays in the operation's space, adding the rows a key collision
/// skips to `unknown`. Rows `unknown` lists are left to the exclusion and bind rules that
/// admitted them.
///
/// A key collision is a create of a key that lives in another space, or a create or a write
/// naming a parent whose planned walk passes a row the space collided on. Such a change is
/// skipped instead of held, and so is a write or tombstone of a row of another space when the
/// operation saw a collision of that row in its space (see [`covers_collision`]).
pub(super) async fn contained<'a>(
    engine: &Engine,
    conn: &mut SqliteConnection,
    op: &Operation<'a>,
    unknown: &mut Unknown<'a>,
    reach: Reach,
) -> SyncResult<bool> {
    let personal = scope::personal_space(conn).await?;
    let names_space = op
        .changes
        .iter()
        .any(|change| scope::names_space(engine.manifest(), change.table));
    if !names_space && scope::all_personal(conn).await? {
        return Ok(personal == Some(op.space));
    }
    let check = Check {
        space: op.space,
        personal,
        reach,
    };
    let passed = |unknown: &Unknown<'_>, row: &(TableId, &str)| {
        unknown.skipped.contains(row)
            || unknown.deferred.contains(row)
            || unknown.based.contains_key(row)
    };
    for change in op.changes {
        let row = (change.table, change.row.as_str());
        if passed(unknown, &row) {
            continue;
        }
        if merge::row_home(conn, row.0, row.1)
            .await?
            .is_some_and(|home| home != op.space)
        {
            if change.action == ChangeAction::Create
                || covers_collision(conn, op, unknown, row.0, row.1).await?
            {
                unknown.collide(row);
                continue;
            }
            return Ok(false);
        }
    }
    let overlay = Overlay::from_changes(op.changes.iter().filter(|change| {
        !unknown
            .collided
            .contains(&(change.table, change.row.as_str()))
    }));
    let mut resolver = Resolver::new();
    for change in op.changes {
        let row = (change.table, change.row.as_str());
        if passed(unknown, &row) {
            continue;
        }
        let spec = engine
            .manifest()
            .table(row.0)
            .ok_or_else(|| corrupt("containment of an unknown table"))?;
        let places = match change.action {
            ChangeAction::Create => true,
            ChangeAction::Write => carries_parent(engine, spec, change)?,
            ChangeAction::Tombstone => false,
        };
        if places {
            let home = resolver
                .resolve_planned(engine, conn, &overlay, row.0, row.1)
                .await?;
            if !check.admits(home) {
                let sealed = (op.space, op.writer, op.context);
                if walks_through_collision(engine, conn, sealed, &unknown.collided, &overlay, row)
                    .await?
                {
                    unknown.collide(row);
                    continue;
                }
                return Ok(false);
            }
        }
    }
    for change in op.changes {
        if change.action != ChangeAction::Tombstone
            && !unknown
                .collided
                .contains(&(change.table, change.row.as_str()))
            && !sole_referrer(engine, conn, op, change).await?
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether `op` saw a creation of row `key` of `table` that its space collided on: one
/// recorded in `sync_key_collisions` whose operation the context covers or that came from the
/// operation's own writer, or one collided earlier in the operation.
pub(super) async fn covers_collision(
    conn: &mut SqliteConnection,
    op: &Operation<'_>,
    unknown: &Unknown<'_>,
    table: TableId,
    key: &str,
) -> SyncResult<bool> {
    if unknown
        .collided
        .iter()
        .any(|(collided, row)| *collided == table && *row == key)
    {
        return Ok(true);
    }
    saw_collision(conn, op.space, op.writer, op.context, table, key).await
}

/// Whether an operation of `space` by `writer` with causal `context` saw a recorded creation
/// of row `key` of `table` that the space collided on: one its own writer made, or one the
/// context covers.
pub(crate) async fn saw_collision(
    conn: &mut SqliteConnection,
    space: SpaceId,
    writer: WriterId,
    context: &VersionVector,
    table: TableId,
    key: &str,
) -> SyncResult<bool> {
    let rows: Vec<(Vec<u8>, i64)> = sqlx::query_as(
        "SELECT writer_id, seq FROM sync_key_collisions
         WHERE table_id = ? AND row_key = ? AND space_id = ?",
    )
    .bind(table_param(table))
    .bind(key)
    .bind(space.as_bytes().as_slice())
    .fetch_all(&mut *conn)
    .await?;
    saw_any(&rows, writer, context)
}

/// Whether an operation of `space` by `writer` with causal `context` saw a creation of row
/// `key` of `table` that apply skipped, as a key collision or because of a bind.
pub(crate) async fn saw_claim(
    conn: &mut SqliteConnection,
    (space, writer, context): (SpaceId, WriterId, &VersionVector),
    table: TableId,
    key: &str,
) -> SyncResult<bool> {
    let rows: Vec<(Vec<u8>, i64)> = sqlx::query_as(
        "SELECT writer_id, seq FROM sync_row_claims
         WHERE table_id = ? AND row_key = ? AND space_id = ?",
    )
    .bind(table_param(table))
    .bind(key)
    .bind(space.as_bytes().as_slice())
    .fetch_all(&mut *conn)
    .await?;
    saw_any(&rows, writer, context)
}

/// Whether one of the stored creations came from `writer` or is covered by `context`.
fn saw_any(
    creations: &[(Vec<u8>, i64)],
    writer: WriterId,
    context: &VersionVector,
) -> SyncResult<bool> {
    for (creator, seq) in creations {
        let (creator, seq) = (writer_id(creator)?, seq_param(*seq)?);
        if creator == writer || context.covers(&creator, seq) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether the planned walk of `row` passes a row other than itself that an operation of
/// `space` by `writer` with causal `context` saw its space collide on, or that it collided on
/// itself, as `collided` lists.
pub(crate) async fn walks_through_collision(
    engine: &Engine,
    conn: &mut SqliteConnection,
    (space, writer, context): (SpaceId, WriterId, &VersionVector),
    collided: &BTreeSet<(TableId, &str)>,
    overlay: &Overlay,
    row: (TableId, &str),
) -> SyncResult<bool> {
    let path = scope::planned_path(engine, conn, overlay, row.0, row.1).await?;
    for (table, key) in path.iter().skip(1) {
        if collided.contains(&(*table, key.as_str()))
            || saw_collision(conn, space, writer, context, *table, key).await?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The homes an operation's rows may resolve to.
struct Check {
    space: SpaceId,
    personal: Option<SpaceId>,
    reach: Reach,
}

impl Check {
    /// Whether a resolved planned home is the operation's space. A walk that meets a row
    /// without merge state is admitted only for an operation whose context reaches operations
    /// other replicas drop, which may have created that row. A contested walk is admitted:
    /// [`sole_referrer`] refuses every referrer the operation saw, so a contest that remains
    /// comes from a concurrent referrer, which replicas meet in either order, and the contested
    /// row is never placed.
    fn admits(&self, home: Home) -> bool {
        match home {
            Home::Personal => self.personal == Some(self.space),
            Home::Space(space) | Home::Pending(space) => space == self.space,
            Home::Unresolved(Unresolved::Missing) => self.reach.beyond || self.reach.past_fork,
            Home::Unresolved(Unresolved::Contested) => true,
            Home::Unresolved(_) => false,
        }
    }
}

/// Whether `change` carries a value that names its row's parent or space.
fn carries_parent(engine: &Engine, spec: &TableSpec, change: &Change) -> SyncResult<bool> {
    let scope = engine
        .manifest()
        .scope(spec.id)
        .ok_or_else(|| corrupt(format!("{} has no scope rule", spec.name)))?;
    let columns: Vec<&str> = match scope.rule {
        ScopeRule::Personal => return Ok(false),
        ScopeRule::InSpace(column) => vec![column],
        ScopeRule::Root { parents, .. } | ScopeRule::Under { parents, .. } => parents
            .iter()
            .filter_map(|parent| match parent {
                Parent::Column(column) => Some(*column),
                Parent::Key | Parent::ReferencedBy { .. } => None,
            })
            .chain(match scope.rule {
                ScopeRule::Under {
                    personal_when: Some(when),
                    ..
                } => Some(when.column),
                _ => None,
            })
            .collect(),
    };
    Ok(columns.into_iter().any(|column| {
        column_position(spec, column).is_some_and(|(group, _)| {
            change
                .groups
                .iter()
                .any(|carried| carried.group == group.id)
        })
    }))
}

/// One `ReferencedBy` parent declared on `child`: rows of `referrer` name a child through the
/// reference at `field` of `group`.
struct Claim {
    child: TableId,
    referrer: &'static TableSpec,
    group: GroupId,
    field: usize,
}

/// The `ReferencedBy` parents whose referrer is the table of `change`.
fn claims(engine: &Engine, table: TableId) -> SyncResult<Vec<Claim>> {
    let manifest = engine.manifest();
    let mut claims = Vec::new();
    for scope in manifest.scopes {
        for parent in scope.rule.parents() {
            let Parent::ReferencedBy {
                table: referrer,
                column,
            } = *parent
            else {
                continue;
            };
            if referrer != table {
                continue;
            }
            let spec = manifest
                .table(referrer)
                .ok_or_else(|| corrupt("a parent in an unknown table"))?;
            let (group, field) = spec
                .groups
                .iter()
                .find_map(|group| {
                    group
                        .reference_columns()
                        .find(|(_, reference)| reference.column == column)
                        .map(|(index, _)| (group.id, index))
                })
                .ok_or_else(|| corrupt(format!("{}.{column} is not a reference", spec.name)))?;
            claims.push(Claim {
                child: scope.table,
                referrer: spec,
                group,
                field,
            });
        }
    }
    Ok(claims)
}

/// Whether every row `change` names through a `ReferencedBy` parent keeps it as its only
/// referrer.
async fn sole_referrer(
    engine: &Engine,
    conn: &mut SqliteConnection,
    op: &Operation<'_>,
    change: &Change,
) -> SyncResult<bool> {
    let key = change.row.as_str();
    for claim in claims(engine, change.table)? {
        let Some(carried) = change
            .groups
            .iter()
            .find(|group| group.group == claim.group)
        else {
            continue;
        };
        let Some(Field::Text(named)) = carried.value.fields().get(claim.field) else {
            continue;
        };
        let names = |other: &Change| {
            other.table == change.table
                && other.action != ChangeAction::Tombstone
                && other.row.as_str() != key
                && other.groups.iter().any(|group| {
                    group.group == claim.group
                        && group.value.fields().get(claim.field)
                            == Some(&Field::Text(named.clone()))
                })
        };
        if op.changes.iter().any(names) {
            return Ok(false);
        }
        let referrers = referrer_versions(conn, &claim, named).await?;
        if referrers
            .iter()
            .any(|(row, writer, seq)| row != key && op.saw(*writer, *seq))
        {
            return Ok(false);
        }
        let seen: Vec<WriterId> = creations(conn, claim.child, named)
            .await?
            .into_iter()
            .filter(|(writer, seq)| op.saw(*writer, *seq))
            .map(|(writer, _)| writer)
            .collect();
        if seen.is_empty() {
            continue;
        }
        let named_before = referrers
            .iter()
            .any(|(row, writer, seq)| row == key && op.saw(*writer, *seq));
        let home = merge::row_home(conn, claim.child, named).await?;
        let foreign = home.is_some_and(|home| home != op.space);
        let by_another = seen.iter().any(|writer| *writer != op.writer);
        if foreign || (by_another && !named_before) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The retained versions of `claim.referrer` rows that name `named`: each row and the version's
/// writer and sequence.
async fn referrer_versions(
    conn: &mut SqliteConnection,
    claim: &Claim,
    named: &str,
) -> SyncResult<Vec<(String, WriterId, Seq)>> {
    let rows: Vec<(String, Vec<u8>, i64)> = sqlx::query_as(
        "SELECT r.row_key, v.writer_id, v.seq
         FROM sync_version_refs r JOIN sync_register_versions v
            ON v.table_id = r.table_id AND v.row_key = r.row_key AND v.group_id = r.group_id
               AND v.writer_id = r.writer_id
         WHERE r.ref_key = ? AND r.table_id = ? AND r.group_id = ? AND r.field = ?",
    )
    .bind(named)
    .bind(table_param(claim.referrer.id))
    .bind(i64::from(claim.group.get()))
    .bind(field_param(claim.field)?)
    .fetch_all(&mut *conn)
    .await?;
    rows.into_iter()
        .map(|(row, writer, seq)| Ok((row, writer_id(&writer)?, seq_param(seq)?)))
        .collect()
}

/// The recorded creations of row `key` of `table`, as writers and sequences.
async fn creations(
    conn: &mut SqliteConnection,
    table: TableId,
    key: &str,
) -> SyncResult<Vec<(WriterId, Seq)>> {
    let rows: Vec<(Vec<u8>, i64)> = sqlx::query_as(
        "SELECT writer_id, seq FROM sync_row_creations WHERE table_id = ? AND row_key = ?",
    )
    .bind(table_param(table))
    .bind(key)
    .fetch_all(&mut *conn)
    .await?;
    rows.into_iter()
        .map(|(writer, seq)| Ok((writer_id(&writer)?, seq_param(seq)?)))
        .collect()
}

fn seq_param(seq: i64) -> SyncResult<Seq> {
    Seq::try_from(seq).map_err(|_| corrupt("stored sequence out of range"))
}

fn field_param(field: usize) -> SyncResult<i64> {
    i64::try_from(field).map_err(|_| corrupt("reference field out of range"))
}
