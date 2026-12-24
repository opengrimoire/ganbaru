//! The seal firewall: a change seals into a space only when its row's home is that space.
//!
//! Routing resolves the home of every planned change twice, once with the resolver over merge
//! state and once by a separate walk that reads the recorded homes in `sync_rows.space_id` and
//! the roots in `sync_scopes` directly. Both read the values the seal is about to publish, so
//! new rows and their new parents resolve. A change seals when both walks agree on the space
//! being sealed and the row's recorded home, if any, is that space too. A change under a
//! pending scope waits for its bind, a change under a root the device holds back waits for the
//! root's bind or release, see [`crate::Engine::hold_root`], a change of another space waits
//! for that space's seal, and a change whose walks disagree, do not resolve, or move its row across spaces is refused
//! and reported. Every refused or waiting change keeps its capture, except a change of a space
//! whose selected chain removed the local device: no seal can carry it, so its capture is
//! consumed and counted.
//!
//! Before any operation is signed, [`Firewall::verify`] checks the finished change list again
//! with the separate walk alone, also walking the parent a recorded row's planned values name,
//! so a change that reaches a seal by any path and does not live in the sealed space aborts the
//! seal.

use std::collections::BTreeSet;

use ganbaru_sync_contracts::{Change, Field, SpaceId, TableId};
use sqlx::SqliteConnection;

use super::{InvalidRow, SealReport, change_dependencies};
use crate::error::{SyncResult, corrupt};
use crate::manifest::scopes::{MAX_SCOPE_DEPTH, Parent, ScopeRule};
use crate::merge;
use crate::scope::{self, Home, Overlay, Resolver, Unresolved, column_position};
use crate::visibility::RowRef;
use crate::{Engine, SpaceContext, SyncError, bind, enforce};

/// Where one resolved home places a change, from the point of view of a seal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// An active space, the personal space included.
    Space(SpaceId),
    /// A recorded scope root that is not bound yet.
    Pending(SpaceId),
    /// A root the device holds back until its bind applies or it is released.
    Held,
    /// No home: the walk is malformed, or the personal space is not recorded.
    Unresolved,
}

/// The homes a seal checks its changes against.
#[derive(Debug, Clone)]
pub(crate) struct Firewall {
    /// The space being sealed.
    space: SpaceId,
    /// The personal space of the local vault.
    personal: Option<SpaceId>,
    /// No scope root is recorded and no shared space is held, so every row that does not name its
    /// space is personal.
    open: bool,
    /// Spaces whose selected chain removed the local device: their captures can never seal.
    removed: BTreeSet<SpaceId>,
    /// Rows of root tables the device holds back, see [`crate::Engine::hold_root`].
    held: BTreeSet<RowRef>,
}

impl Firewall {
    /// The firewall of a seal into `ctx.space`.
    pub(crate) async fn load(
        engine: &Engine,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
    ) -> SyncResult<Self> {
        let held = bind::held_rows(engine, conn).await?;
        Ok(Self {
            space: ctx.space,
            personal: scope::personal_space(conn).await?,
            open: held.is_empty() && scope::all_personal(conn).await?,
            removed: removed_spaces(conn).await?,
            held,
        })
    }

    /// Whether the sealed space is the personal space of a vault that shares nothing, so no
    /// recorded home, pending bind, or baseline decides what seals.
    pub(crate) fn seals_everything(&self) -> bool {
        self.open && self.seals_personal()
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
    /// out of `consumed`, so they are kept, and the report counts or lists them. The rows whose
    /// deletion waits for a seal of another space, a bind, or a row it names join `owed`: the
    /// deletion is still owed to a seal, unlike that of a refused row.
    pub(crate) async fn route(
        &self,
        engine: &Engine,
        conn: &mut SqliteConnection,
        changes: Vec<Change>,
        consumed: &mut Vec<(i64, String)>,
        owed: &mut BTreeSet<RowRef>,
        report: &mut SealReport,
    ) -> SyncResult<Vec<Change>> {
        // A row that names its space is always resolved, so it never seals into the personal
        // space of a vault that holds no shared space.
        let names_space = changes
            .iter()
            .any(|change| scope::names_space(engine.manifest(), change.table));
        if self.open && !names_space {
            if self.seals_personal() {
                return Ok(changes);
            }
            report.other_space_rows += changes.len();
            keep_captures(consumed, &changes);
            owed.extend(deletions(engine, &changes));
            return Ok(Vec::new());
        }
        let overlay = Overlay::from_changes(&changes);
        let mut resolver = Resolver::new();
        let mut sealed = Vec::with_capacity(changes.len());
        let mut left = Vec::new();
        let mut refused = BTreeSet::new();
        let mut discarded = BTreeSet::new();
        for change in changes {
            let key = change.row.as_str();
            let resolved = self.place(
                resolver
                    .resolve_planned(engine, conn, &overlay, change.table, key)
                    .await?,
            );
            let walked = self
                .walk(engine, conn, Some(&overlay), change.table, key)
                .await?;
            let recorded = merge::row_home(conn, change.table, key).await?;
            let refusal = match (resolved, walked) {
                (Place::Pending(_) | Place::Held, _) | (_, Place::Pending(_) | Place::Held) => {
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
                refused.insert(row_of(&change));
                left.push(change);
            } else if resolved == Place::Space(self.space) {
                sealed.push(change);
            } else if matches!(resolved, Place::Space(space) if self.removed.contains(&space)) {
                // Consumed, so edits in a space that removed the device or closed stop blocking
                // seals and idle detection; the local rows keep them.
                // A new row stays in `waiting`, so a change that names it is still kept.
                report.removed_space_rows += 1;
                let key = change.row.as_str();
                if merge::row_state(conn, change.table, key).await?.is_none() {
                    discarded.insert((change.table, key.to_string()));
                }
            } else {
                report.other_space_rows += 1;
                left.push(change);
            }
        }
        // A change that names a row whose creation stays captured waits with it, so no
        // operation carries a reference to a row its space has not received. A kept capture of
        // a row that already has sync state blocks nothing: receivers hold that row already.
        let mut waiting = discarded;
        for change in &left {
            let key = change.row.as_str();
            if merge::row_state(conn, change.table, key).await?.is_none() {
                waiting.insert((change.table, key.to_string()));
            }
        }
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
        owed.extend(deletions(engine, &left).filter(|row| !refused.contains(row)));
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
            let walked = self
                .walk(engine, conn, Some(&overlay), change.table, key)
                .await?;
            let recorded = merge::row_home(conn, change.table, key).await?;
            let home = Place::Space(self.space);
            // A row with sync state stops the walk at its recorded home, so the parent its
            // planned values name is walked as well: a change that moves the row under a parent
            // of another space aborts the seal too.
            let moved = match recorded {
                Some(_) => self.planned_home(engine, conn, &overlay, change).await?,
                None => None,
            };
            if walked != home
                || recorded.is_some_and(|space| Place::Space(space) != home)
                || moved.is_some_and(|planned| planned != home)
            {
                return Err(SyncError::SealFirewall {
                    table: change.table,
                    row_key: key.to_string(),
                });
            }
        }
        Ok(())
    }

    /// Where the planned values of `change` place its row, read past the row's recorded home;
    /// `None` when its scope root fixes the home or the change does not carry the values that
    /// name its parent.
    async fn planned_home(
        &self,
        engine: &Engine,
        conn: &mut SqliteConnection,
        overlay: &Overlay,
        change: &Change,
    ) -> SyncResult<Option<Place>> {
        let (table, key) = (change.table, change.row.as_str());
        if !overlay.contains(table, key) || scope_root(engine, conn, table, key).await?.is_some() {
            return Ok(None);
        }
        let home = match planned_step(engine, overlay, table, key, true)? {
            Step::Home(home) => home,
            Step::Parent((parent, parent_key)) => {
                return Ok(Some(
                    self.walk(engine, conn, Some(overlay), parent, &parent_key)
                        .await?,
                ));
            }
            Step::Unplanned => return Ok(None),
        };
        Ok(Some(self.place(home)))
    }
}

/// The next step of a walk from a row the seal writes, read from the row's planned values.
enum Step {
    /// The row's rule or values give its home.
    Home(Home),
    /// The row lives where this parent lives.
    Parent(RowRef),
    /// The planned change does not carry the values that name the row's parent.
    Unplanned,
}

/// The spaces whose selected chain removed the device the local writer recorded there, or
/// closed the space: no seal of either carries a capture again.
async fn removed_spaces(conn: &mut SqliteConnection) -> SyncResult<BTreeSet<SpaceId>> {
    let rows: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT s.space_id FROM sync_spaces s
         JOIN sync_devices d ON d.space_id = s.space_id AND d.device_id = s.local_device_id
         WHERE d.removed_revision IS NOT NULL
         UNION SELECT space_id FROM sync_space_closures",
    )
    .fetch_all(&mut *conn)
    .await?;
    rows.iter()
        .map(|space| SpaceId::from_slice(space).ok_or_else(|| corrupt("stored space id")))
        .collect()
}

/// The rows `changes` delete, see [`enforce::deletes`]. Only a deletion is owed to a later seal:
/// materializing merge state would write the row back, so that seal would find nothing to
/// delete. Any other edit stays captured and seals once merge state has applied over it.
fn deletions<'a>(engine: &'a Engine, changes: &'a [Change]) -> impl Iterator<Item = RowRef> + 'a {
    changes
        .iter()
        .filter(|change| {
            engine
                .manifest()
                .table(change.table)
                .is_some_and(|table| enforce::deletes(table, change))
        })
        .map(row_of)
}

/// The row a change writes.
fn row_of(change: &Change) -> RowRef {
    (change.table, change.row.as_str().to_string())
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

impl Firewall {
    /// Where a row lives by the separate walk: a recorded scope root first, then a root the
    /// device holds back, then the row's recorded home, and for a row the seal creates, the
    /// parent its planned values name. It reads no retained version, so it does not share the
    /// resolver's reading of merge state.
    async fn walk(
        &self,
        engine: &Engine,
        conn: &mut SqliteConnection,
        overlay: Option<&Overlay>,
        table: TableId,
        key: &str,
    ) -> SyncResult<Place> {
        let mut passed = BTreeSet::new();
        let mut at: RowRef = (table, key.to_string());
        for _ in 0..MAX_SCOPE_DEPTH {
            if !passed.insert(at.clone()) {
                return Ok(Place::Unresolved);
            }
            let (table, key) = (at.0, at.1.as_str());
            if let Some(home) = scope_root(engine, conn, table, key).await? {
                return Ok(self.place(home));
            }
            if self.held.contains(&at) {
                return Ok(Place::Held);
            }
            if let Some(space) = merge::row_home(conn, table, key).await? {
                return Ok(Place::Space(space));
            }
            let Some(overlay) = overlay.filter(|overlay| overlay.contains(table, key)) else {
                return Ok(Place::Unresolved);
            };
            match planned_step(engine, overlay, table, key, false)? {
                Step::Home(home) => return Ok(self.place(home)),
                Step::Parent(parent) => at = parent,
                Step::Unplanned => return Ok(self.place(Home::Personal)),
            }
        }
        Ok(Place::Unresolved)
    }
}

/// The home a recorded scope root gives a row of a root table, `None` for any other row.
async fn scope_root(
    engine: &Engine,
    conn: &mut SqliteConnection,
    table: TableId,
    key: &str,
) -> SyncResult<Option<Home>> {
    let scope = engine
        .manifest()
        .scope(table)
        .ok_or_else(|| corrupt("home of a table without a scope rule"))?;
    let ScopeRule::Root { kind, .. } = scope.rule else {
        return Ok(None);
    };
    let root: Option<(Vec<u8>, String)> = sqlx::query_as(
        "SELECT space_id, state FROM sync_scopes WHERE scope_kind = ? AND root_key = ?",
    )
    .bind(kind.as_str())
    .bind(key)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((space, state)) = root else {
        return Ok(None);
    };
    let space = SpaceId::from_slice(&space).ok_or_else(|| corrupt("stored scope space id"))?;
    match state.as_str() {
        "active" => Ok(Some(Home::Space(space))),
        "pending" => Ok(Some(Home::Pending(space))),
        _ => Err(corrupt("stored scope state")),
    }
}

/// The step from a planned row toward its home. For a row that `exists` with sync state, a
/// parent value the change does not carry may still name a stored parent, so the step is
/// [`Step::Unplanned`]; for a new row, a missing value names no parent.
fn planned_step(
    engine: &Engine,
    overlay: &Overlay,
    table: TableId,
    key: &str,
    exists: bool,
) -> SyncResult<Step> {
    let manifest = engine.manifest();
    let spec = manifest
        .table(table)
        .ok_or_else(|| corrupt("home of an unknown table"))?;
    let scope = manifest
        .scope(table)
        .ok_or_else(|| corrupt(format!("{} has no scope rule", spec.name)))?;
    let planned = |column: &str| {
        column_position(spec, column)
            .and_then(|(group, index)| overlay.field(table, key, group.id, index))
    };
    let parents = match scope.rule {
        ScopeRule::Personal => return Ok(Step::Home(Home::Personal)),
        ScopeRule::InSpace(column) => {
            return Ok(match planned(column) {
                None if exists => Step::Unplanned,
                Some(field) => Step::Home(scope::named_home(field.as_ref())),
                None => Step::Home(Home::Unresolved(Unresolved::Missing)),
            });
        }
        ScopeRule::Under {
            personal_when: Some(when),
            parents,
            ..
        } => match planned(when.column) {
            None if exists => return Ok(Step::Unplanned),
            Some(Some(Field::Text(value))) if value == when.value => {
                return Ok(Step::Home(Home::Personal));
            }
            _ => parents,
        },
        ScopeRule::Root { parents, .. } | ScopeRule::Under { parents, .. } => parents,
    };
    for parent in parents {
        let next = match *parent {
            Parent::Column(column) => {
                let target = spec
                    .references()
                    .find(|(_, _, reference)| reference.column == column)
                    .map(|(_, _, reference)| reference.table)
                    .ok_or_else(|| corrupt(format!("{}.{column} is not a reference", spec.name)))?;
                match planned(column) {
                    None if exists => return Ok(Step::Unplanned),
                    Some(Some(Field::Text(parent))) => Some((target, parent)),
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
                [] if exists => return Ok(Step::Unplanned),
                [] => None,
                [row] => Some((referrer, row.clone())),
                _ => return Ok(Step::Home(Home::Unresolved(Unresolved::Contested))),
            },
        };
        if let Some(next) = next {
            return Ok(Step::Parent(next));
        }
    }
    Ok(Step::Home(Home::Personal))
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

/// The changes among `changes` whose row's recorded home is `space`, or that have no recorded
/// home yet, which [`Firewall::verify`] decides. Repairs are planned over the rows of every
/// space; a repair of a row of another space is left for that space, whose apply plans it again.
pub(crate) async fn recorded_in(
    conn: &mut SqliteConnection,
    space: SpaceId,
    changes: Vec<Change>,
) -> SyncResult<Vec<Change>> {
    let mut kept = Vec::with_capacity(changes.len());
    for change in changes {
        if merge::row_home(conn, change.table, change.row.as_str())
            .await?
            .is_none_or(|home| home == space)
        {
            kept.push(change);
        }
    }
    Ok(kept)
}
