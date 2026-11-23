//! Containment at apply: an operation of a space changes only rows that live in that space.
//!
//! A write or tombstone needs the row's recorded home to be the operation's space. A create
//! needs any recorded home of its key to be that space, so a concurrent create of the same key
//! in the same space still applies, and its planned home, resolved with the operation's own
//! values read first, to be that space: its parents resolve there, or the row is the registered
//! root of that space. The parents of a registered root point above it and are never followed,
//! so outward references need not resolve in the space. A write that carries a value naming
//! the row's parent must leave the row's planned home in the space as well. Reference values
//! are not otherwise checked.
//!
//! A [`Parent::ReferencedBy`] parent allows one referrer. A change that names a row through
//! such a reference is refused when another row already names that row, and when the named row
//! already exists, unless the same operation creates it, the changed row named it before, or
//! the operation's writer created it. The last two are a group split over several operations of
//! one writer and a concurrent create of the same derived keys.
//!
//! An operation that breaks containment is held as invalid, see [`super::admitted_rows`].

use ganbaru_sync_contracts::{Change, ChangeAction, Field, GroupId, SpaceId, TableId, WriterId};
use sqlx::SqliteConnection;

use super::{Reach, Unknown};
use crate::Engine;
use crate::error::{SyncResult, corrupt};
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
    /// Its changes.
    pub(super) changes: &'a [Change],
}

/// Whether every change of `op` stays in the operation's space. Rows `unknown` lists are left to
/// the exclusion rules that admitted them.
pub(super) async fn contained(
    engine: &Engine,
    conn: &mut SqliteConnection,
    op: &Operation<'_>,
    unknown: &Unknown<'_>,
    reach: Reach,
) -> SyncResult<bool> {
    let personal = scope::personal_space(conn).await?;
    if scope::all_personal(engine, conn).await? {
        return Ok(personal == Some(op.space));
    }
    let check = Check {
        space: op.space,
        personal,
        reach,
    };
    let overlay = Overlay::from_changes(op.changes);
    let mut resolver = Resolver::new();
    for change in op.changes {
        let (table, key) = (change.table, change.row.as_str());
        if unknown.skipped.contains(&(table, key)) || unknown.deferred.contains(&(table, key)) {
            continue;
        }
        if merge::row_home(conn, table, key)
            .await?
            .is_some_and(|home| home != op.space)
        {
            return Ok(false);
        }
        let spec = engine
            .manifest()
            .table(table)
            .ok_or_else(|| corrupt("containment of an unknown table"))?;
        let places = match change.action {
            ChangeAction::Create => true,
            ChangeAction::Write => carries_parent(engine, spec, change)?,
            ChangeAction::Tombstone => false,
        };
        if places {
            let home = resolver
                .resolve_planned(engine, conn, &overlay, table, key)
                .await?;
            if !check.admits(home) {
                return Ok(false);
            }
        }
    }
    for change in op.changes {
        if change.action != ChangeAction::Tombstone
            && !sole_referrer(engine, conn, op, change).await?
        {
            return Ok(false);
        }
    }
    Ok(true)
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
    /// other replicas drop, which may have created that row.
    fn admits(&self, home: Home) -> bool {
        match home {
            Home::Personal => self.personal == Some(self.space),
            Home::Space(space) | Home::Pending(space) => space == self.space,
            Home::Unresolved(Unresolved::Missing) => self.reach.beyond || self.reach.past_fork,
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
        if named_by_another(conn, &claim, named, key).await? {
            return Ok(false);
        }
        let created_here = op.changes.iter().any(|other| {
            other.table == claim.child
                && other.action == ChangeAction::Create
                && other.row.as_str() == named.as_str()
        });
        if created_here {
            continue;
        }
        let Some(home) = merge::row_home(conn, claim.child, named).await? else {
            continue;
        };
        if home != op.space {
            return Ok(false);
        }
        if !named_before(conn, &claim, named, key).await?
            && !created_by(conn, claim.child, named, op.writer).await?
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether a retained version of a `claim.referrer` row other than `key` names `named`.
async fn named_by_another(
    conn: &mut SqliteConnection,
    claim: &Claim,
    named: &str,
    key: &str,
) -> SyncResult<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM sync_version_refs
            WHERE ref_key = ? AND table_id = ? AND group_id = ? AND field = ? AND row_key <> ?
         )",
    )
    .bind(named)
    .bind(table_param(claim.referrer.id))
    .bind(i64::from(claim.group.get()))
    .bind(field_param(claim.field)?)
    .bind(key)
    .fetch_one(&mut *conn)
    .await?)
}

/// Whether a retained version of row `key` of `claim.referrer` names `named`.
async fn named_before(
    conn: &mut SqliteConnection,
    claim: &Claim,
    named: &str,
    key: &str,
) -> SyncResult<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM sync_version_refs
            WHERE ref_key = ? AND table_id = ? AND group_id = ? AND field = ? AND row_key = ?
         )",
    )
    .bind(named)
    .bind(table_param(claim.referrer.id))
    .bind(i64::from(claim.group.get()))
    .bind(field_param(claim.field)?)
    .bind(key)
    .fetch_one(&mut *conn)
    .await?)
}

/// Whether an operation of `writer` created row `key` of `table`.
async fn created_by(
    conn: &mut SqliteConnection,
    table: TableId,
    key: &str,
    writer: WriterId,
) -> SyncResult<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM sync_row_creations WHERE table_id = ? AND row_key = ? AND writer_id = ?
         )",
    )
    .bind(table_param(table))
    .bind(key)
    .bind(writer.as_bytes().as_slice())
    .fetch_one(&mut *conn)
    .await?)
}

fn field_param(field: usize) -> SyncResult<i64> {
    i64::try_from(field).map_err(|_| corrupt("reference field out of range"))
}
