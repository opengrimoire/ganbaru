//! The seal firewall: a change seals into a space only when its row's home is that space.
//!
//! Routing resolves the home of every planned change twice, once with the resolver over merge
//! state and once by a separate walk that reads the recorded homes in `sync_rows.space_id` and
//! the roots in `sync_scopes` directly. Both read the values the seal is about to publish, so
//! new rows and their new parents resolve. A change seals when both walks agree on the space
//! being sealed and the row's recorded home, if any, is that space too. A change under a
//! pending scope waits for its bind, a change of another space waits for that space's seal,
//! and a change whose walks disagree, do not resolve, or move its row across spaces is refused
//! and reported. Every refused or waiting change keeps its capture.
//!
//! Before any operation is signed, [`Firewall::verify`] checks the finished change list again
//! with the separate walk alone, so a change that reaches a seal by any path and does not live
//! in the sealed space aborts the seal.

use std::collections::BTreeSet;

use ganbaru_sync_contracts::{Change, Field, SpaceId, TableId};
use sqlx::SqliteConnection;

use super::{InvalidRow, SealReport, change_dependencies};
use crate::error::{SyncResult, corrupt};
use crate::manifest::scopes::{MAX_SCOPE_DEPTH, Parent, ScopeRule};
use crate::scope::{Home, Overlay, Resolver, Unresolved, column_position};
use crate::visibility::RowRef;
use crate::{Engine, SpaceContext, SyncError};

/// Where one resolved home places a change, from the point of view of a seal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// An active space, the personal space included.
    Space(SpaceId),
    /// A recorded scope root that is not bound yet.
    Pending(SpaceId),
    /// No home: the walk is malformed, or the personal space is not recorded.
    Unresolved,
}

/// The homes a seal checks its changes against.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Firewall {
    /// The space being sealed.
    space: SpaceId,
    /// The personal space of the vault the sealed space belongs to.
    personal: Option<SpaceId>,
    /// No scope root is recorded and no table names its space, so every home is personal.
    open: bool,
}

impl Firewall {
    /// The firewall of a seal into `ctx.space`.
    pub(crate) async fn load(
        engine: &Engine,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
    ) -> SyncResult<Self> {
        let personal: Option<Vec<u8>> = sqlx::query_scalar(
            "SELECT space_id FROM sync_spaces WHERE kind = 'personal' AND vault_id =
               (SELECT vault_id FROM sync_spaces WHERE space_id = ?)",
        )
        .bind(ctx.space.as_bytes().as_slice())
        .fetch_optional(&mut *conn)
        .await?;
        let personal = personal
            .map(|bytes| SpaceId::from_slice(&bytes).ok_or_else(|| corrupt("stored space id")))
            .transpose()?;
        let any_scope: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM sync_scopes)")
            .fetch_one(&mut *conn)
            .await?;
        let names_space = engine
            .manifest()
            .scopes
            .iter()
            .any(|scope| matches!(scope.rule, ScopeRule::InSpace(_)));
        Ok(Self {
            space: ctx.space,
            personal,
            open: !any_scope && !names_space,
        })
    }

    /// Whether the sealed space is the personal space.
    fn seals_personal(&self) -> bool {
        self.personal == Some(self.space)
    }

    fn place(&self, home: Home) -> Place {
        match home {
            Home::Personal => self.personal.map_or(Place::Unresolved, Place::Space),
            Home::Space(space) => Place::Space(space),
            Home::Pending(space) => Place::Pending(space),
            Home::Unresolved(_) => Place::Unresolved,
        }
    }

    /// Keeps the planned changes that live in the sealed space. The captures of the others stay
    /// out of `consumed`, so they are kept, and the report counts or lists them.
    pub(crate) async fn route(
        &self,
        engine: &Engine,
        conn: &mut SqliteConnection,
        changes: Vec<Change>,
        consumed: &mut Vec<(i64, String)>,
        report: &mut SealReport,
    ) -> SyncResult<Vec<Change>> {
        if self.open {
            if self.seals_personal() {
                return Ok(changes);
            }
            report.other_space_rows += changes.len();
            keep_captures(consumed, &changes);
            return Ok(Vec::new());
        }
        let overlay = Overlay::from_changes(&changes);
        let mut resolver = Resolver::new();
        let mut sealed = Vec::with_capacity(changes.len());
        let mut left = Vec::new();
        for change in changes {
            let key = change.row.as_str();
            let resolved = self.place(
                resolver
                    .resolve_planned(engine, conn, &overlay, change.table, key)
                    .await?,
            );
            let walked = self.place(walk(engine, conn, Some(&overlay), change.table, key).await?);
            let recorded = recorded_home(conn, change.table, key).await?;
            let refusal = match (resolved, walked) {
                (Place::Pending(_), _) | (_, Place::Pending(_)) => {
                    report.pending_scope_rows += 1;
                    left.push(change);
                    continue;
                }
                (Place::Unresolved, _) | (_, Place::Unresolved) => Some("home does not resolve"),
                (resolved, _) if recorded.is_some_and(|space| Place::Space(space) != resolved) => {
                    Some("row moves across spaces")
                }
                (resolved, walked) if resolved != walked => Some("home walks disagree"),
                _ => None,
            };
            if let Some(reason) = refusal {
                report.invalid_rows.push(InvalidRow {
                    table: change.table,
                    row_key: key.to_string(),
                    reason,
                });
                left.push(change);
            } else if resolved == Place::Space(self.space) {
                sealed.push(change);
            } else {
                report.other_space_rows += 1;
                left.push(change);
            }
        }
        // A change that names a row whose creation stays captured waits with it, so no
        // operation carries a reference to a row its space has not received.
        let mut waiting: BTreeSet<RowRef> = left
            .iter()
            .map(|change| (change.table, change.row.as_str().to_string()))
            .collect();
        loop {
            let (blocked, kept): (Vec<Change>, Vec<Change>) =
                sealed.into_iter().partition(|change| {
                    change_dependencies(engine, change)
                        .iter()
                        .any(|row| waiting.contains(row))
                });
            sealed = kept;
            if blocked.is_empty() {
                break;
            }
            report.other_space_rows += blocked.len();
            waiting.extend(
                blocked
                    .iter()
                    .map(|change| (change.table, change.row.as_str().to_string())),
            );
            left.extend(blocked);
        }
        keep_captures(consumed, &left);
        Ok(sealed)
    }

    /// Refuses, before anything is signed, a change list that holds a change whose row does not
    /// live in the sealed space by the recorded homes and scope roots.
    pub(crate) async fn verify(
        &self,
        engine: &Engine,
        conn: &mut SqliteConnection,
        changes: &[Change],
    ) -> SyncResult<()> {
        if self.open {
            if self.seals_personal() || changes.is_empty() {
                return Ok(());
            }
            let change = &changes[0];
            return Err(SyncError::SealFirewall {
                table: change.table,
                row_key: change.row.as_str().to_string(),
            });
        }
        let overlay = Overlay::from_changes(changes);
        for change in changes {
            let key = change.row.as_str();
            let walked = self.place(walk(engine, conn, Some(&overlay), change.table, key).await?);
            let recorded = recorded_home(conn, change.table, key).await?;
            let home = Place::Space(self.space);
            if walked != home || recorded.is_some_and(|space| Place::Space(space) != home) {
                return Err(SyncError::SealFirewall {
                    table: change.table,
                    row_key: key.to_string(),
                });
            }
        }
        Ok(())
    }
}

/// Removes the captures of `changes` from `consumed`, so they are kept.
fn keep_captures(consumed: &mut Vec<(i64, String)>, changes: &[Change]) {
    if changes.is_empty() {
        return;
    }
    let kept: BTreeSet<(i64, &str)> = changes
        .iter()
        .map(|change| (i64::from(change.table.0), change.row.as_str()))
        .collect();
    consumed.retain(|(table, key)| !kept.contains(&(*table, key.as_str())));
}

/// The recorded home of a row with sync state.
async fn recorded_home(
    conn: &mut SqliteConnection,
    table: TableId,
    key: &str,
) -> SyncResult<Option<SpaceId>> {
    let space: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT space_id FROM sync_rows WHERE table_id = ? AND row_key = ?")
            .bind(i64::from(table.0))
            .bind(key)
            .fetch_optional(&mut *conn)
            .await?;
    space
        .map(|bytes| SpaceId::from_slice(&bytes).ok_or_else(|| corrupt("stored row space id")))
        .transpose()
}

/// The home of a row by the separate walk: a recorded scope root first, then the row's
/// recorded home, and for a row the seal creates, the parent its planned values name. It reads
/// no retained version, so it does not share the resolver's reading of merge state.
async fn walk(
    engine: &Engine,
    conn: &mut SqliteConnection,
    overlay: Option<&Overlay>,
    table: TableId,
    key: &str,
) -> SyncResult<Home> {
    let manifest = engine.manifest();
    let mut passed = BTreeSet::new();
    let mut at: RowRef = (table, key.to_string());
    for _ in 0..MAX_SCOPE_DEPTH {
        if !passed.insert(at.clone()) {
            return Ok(Home::Unresolved(Unresolved::Cycle));
        }
        let (table, key) = (at.0, at.1.as_str());
        let spec = manifest
            .table(table)
            .ok_or_else(|| corrupt("home of an unknown table"))?;
        let scope = manifest
            .scope(table)
            .ok_or_else(|| corrupt(format!("{} has no scope rule", spec.name)))?;
        if let ScopeRule::Root { kind, .. } = scope.rule {
            let root: Option<(Vec<u8>, String)> = sqlx::query_as(
                "SELECT space_id, state FROM sync_scopes WHERE scope_kind = ? AND root_key = ?",
            )
            .bind(kind.as_str())
            .bind(key)
            .fetch_optional(&mut *conn)
            .await?;
            if let Some((space, state)) = root {
                let space =
                    SpaceId::from_slice(&space).ok_or_else(|| corrupt("stored scope space id"))?;
                return Ok(match state.as_str() {
                    "active" => Home::Space(space),
                    "pending" => Home::Pending(space),
                    _ => return Err(corrupt("stored scope state")),
                });
            }
        }
        if let Some(space) = recorded_home(conn, table, key).await? {
            return Ok(Home::Space(space));
        }
        let Some(overlay) = overlay.filter(|overlay| overlay.contains(table, key)) else {
            return Ok(Home::Unresolved(Unresolved::Missing));
        };
        let planned = |column: &str| {
            column_position(spec, column)
                .and_then(|(group, index)| overlay.field(table, key, group.id, index))
                .flatten()
        };
        let parents = match scope.rule {
            ScopeRule::Personal => return Ok(Home::Personal),
            ScopeRule::InSpace(column) => {
                return Ok(match planned(column) {
                    Some(Field::Blob(bytes)) => SpaceId::from_slice(&bytes)
                        .map_or(Home::Unresolved(Unresolved::Missing), Home::Space),
                    _ => Home::Personal,
                });
            }
            ScopeRule::Root { parents, .. } | ScopeRule::Under { parents, .. } => parents,
        };
        let mut next = None;
        for parent in parents {
            next = match *parent {
                Parent::Column(column) => {
                    let target = spec
                        .references()
                        .find(|(_, _, reference)| reference.column == column)
                        .map(|(_, _, reference)| reference.table)
                        .ok_or_else(|| {
                            corrupt(format!("{}.{column} is not a reference", spec.name))
                        })?;
                    match planned(column) {
                        Some(Field::Text(parent)) => Some((target, parent)),
                        _ => None,
                    }
                }
                Parent::Key => Some((
                    spec.key_parent
                        .ok_or_else(|| corrupt(format!("{} has no key parent", spec.name)))?,
                    key.to_string(),
                )),
                Parent::ReferencedBy {
                    table: referrer,
                    column,
                } => match planned_referrers(engine, overlay, referrer, column, key)?.as_slice() {
                    [] => None,
                    [row] => Some((referrer, row.clone())),
                    _ => return Ok(Home::Unresolved(Unresolved::Contested)),
                },
            };
            if next.is_some() {
                break;
            }
        }
        match next {
            Some(parent) => at = parent,
            None => return Ok(Home::Personal),
        }
    }
    Ok(Home::Unresolved(Unresolved::TooDeep))
}

/// The planned rows of `referrer` whose `column` names `key`. The walk reads only planned
/// referrers: a stored referrer of a row the seal creates makes the resolver find another
/// parent, and the walks then disagree.
fn planned_referrers(
    engine: &Engine,
    overlay: &Overlay,
    referrer: TableId,
    column: &str,
    key: &str,
) -> SyncResult<Vec<String>> {
    let spec = engine
        .manifest()
        .table(referrer)
        .ok_or_else(|| corrupt("a parent in an unknown table"))?;
    let (group, index) = column_position(spec, column)
        .ok_or_else(|| corrupt(format!("{}.{column} is not a column", spec.name)))?;
    let names = Some(Field::Text(key.to_string()));
    Ok(overlay
        .rows_with(referrer, group.id)
        .into_iter()
        .filter(|row| overlay.field(referrer, row, group.id, index).as_ref() == Some(&names))
        .collect())
}
