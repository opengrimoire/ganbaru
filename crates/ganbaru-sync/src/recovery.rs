//! Recovery of edits that outlived a deletion.
//!
//! A deleted row is flagged for recovery while it retains a version of a recoverable group that
//! its deletion did not see: an edit made concurrently with the deletion. What a deletion saw is
//! its coverage. A tombstone without a cause covers the context of its operation; a tombstone
//! naming a cause covers what the cause's deletion covers, because a repair tombstone sealed
//! later may have seen edits that the cause's deletion did not. A live row hidden by cascade
//! from a deleted root is checked against the root's coverage, and a removed derived-key row
//! covers the context of its winning removal.
//!
//! Only tombstoned rows carry the flag. A live row hidden by cascade holding an unseen edit
//! flags the tombstoned root it is grouped under instead. Rows are grouped under a root: a
//! row's own deletion when it has a tombstone without a cause, otherwise the root its causes
//! or its cascade reach. A group is offered while a member is flagged and the group still
//! holds an unseen edit. Restoring creates new rows from the retained values of the root and
//! its descendants; restoring or discarding then seals deletions that cover every retained
//! version of the root and of each row in the group holding an unseen edit, which closes the
//! offer on every replica.
//!
//! Coverage is one version vector, the join of every context a row's causes lead to, kept per row
//! so a chain of causes is walked once.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use ganbaru_sync_contracts::{
    Change, ChangeAction, GroupId, Hlc, RowKey, SpaceId, TableId, Value, VersionVector, WriterId,
};
use sqlx::{Connection, Row, SqliteConnection};

use crate::adapter::Presentation;
use crate::apply::{Constrained, finish_sealed};
use crate::error::{SyncResult, corrupt, failpoint};
use crate::manifest::TableSpec;
use crate::merge::{self, Batch, RowState, Version, table_param};
use crate::repair;
use crate::seal::{SealReport, SealSlot, existence_write};
use crate::visibility::{
    CascadeWalk, MAX_REDIRECT_DEPTH, RowRef, Visibility, removed, retention_parent,
};
use crate::{Engine, LocalWriter, SpaceContext, SyncError, log, sql};

/// A deleted row, with its deleted descendants, holding edits the deletion did not see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryEntry {
    /// Table of the row.
    pub table: TableId,
    /// Row key.
    pub row_key: String,
    /// Title and preview from the retained values, of the row itself or of the one its adapter names
    /// as presenting it.
    pub presentation: Presentation,
    /// Deleted descendants that restoring the row brings back with it.
    pub descendants: usize,
    /// Title and preview of each deleted descendant written or edited unseen by the deletion,
    /// nearest first and at most [`MAX_UNSEEN_PRESENTATIONS`], leaving out rows whose adapter presents nothing, brings back with the row, or finds
    /// superseded by another row of the offer. A restore does not bring these back, so their text
    /// stays readable before the offer is closed.
    pub unseen: Vec<Presentation>,
    /// Unseen descendants that would be presented but exceed [`MAX_UNSEEN_PRESENTATIONS`].
    pub unseen_omitted: usize,
    /// Writer of the newest unseen edit in the row or its descendants.
    pub writer: WriterId,
    /// Device of that writer.
    pub device_id: String,
    /// Clock of that edit.
    pub clock: Hlc,
}

/// A deleted descendant of a row offered for recovery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryDescendant {
    /// Table of the row.
    pub table: TableId,
    /// Row key.
    pub row_key: String,
    /// Winning retained value per group.
    pub values: Vec<(GroupId, Value)>,
}

/// Most unseen descendant presentations one recovery entry carries.
pub const MAX_UNSEEN_PRESENTATIONS: usize = 16;

/// One tombstone of a row: its operation and the row it names as its cause.
struct Tombstone {
    writer: WriterId,
    seq: u64,
    cause: Option<RowRef>,
}

/// Winning retained value per group.
fn retained_values(
    engine: &Engine,
    table: &TableSpec,
    versions: &[Version],
) -> Vec<(GroupId, Value)> {
    merge::winners(engine, table, versions)
        .into_iter()
        .map(|(group, version)| (group, version.value.clone()))
        .collect()
}

fn table_spec(engine: &Engine, table: TableId) -> SyncResult<&'static TableSpec> {
    engine
        .manifest()
        .table(table)
        .ok_or_else(|| corrupt("recovery row of an unknown table"))
}

fn stored_table(table: i64) -> SyncResult<TableId> {
    u16::try_from(table)
        .map(TableId)
        .map_err(|_| corrupt("table id out of range"))
}

async fn tombstones(
    conn: &mut SqliteConnection,
    table: TableId,
    key: &str,
) -> SyncResult<Vec<Tombstone>> {
    let rows = sqlx::query(
        "SELECT writer_id, seq, cause_table, cause_row FROM sync_tombstones
         WHERE table_id = ? AND row_key = ?",
    )
    .bind(table_param(table))
    .bind(key)
    .fetch_all(&mut *conn)
    .await?;
    rows.iter()
        .map(|row| {
            let writer: Vec<u8> = row.try_get(0)?;
            let cause_table: Option<i64> = row.try_get(2)?;
            let cause_row: Option<String> = row.try_get(3)?;
            Ok(Tombstone {
                writer: log::writer_id(&writer)?,
                seq: log::stored_u64(row.try_get(1)?, "tombstone sequence")?,
                cause: match (cause_table, cause_row) {
                    (Some(table), Some(row)) => Some((stored_table(table)?, row)),
                    _ => None,
                },
            })
        })
        .collect()
}

/// The context of an operation, advanced past the operation itself. The operation of a writer
/// of another space is read from that space's log: a version or tombstone that came with its
/// row through a bind, or one of a flagged row of another space that the call checks again.
pub(crate) async fn operation_context(
    conn: &mut SqliteConnection,
    batch: &mut Batch,
    writer: WriterId,
    seq: u64,
) -> SyncResult<VersionVector> {
    let space = if batch.writes_space(conn, writer).await? {
        batch.space
    } else {
        let space: Option<Vec<u8>> =
            sqlx::query_scalar("SELECT space_id FROM sync_writers WHERE writer_id = ?")
                .bind(writer.as_bytes().as_slice())
                .fetch_optional(&mut *conn)
                .await?;
        space
            .and_then(|bytes| SpaceId::from_slice(&bytes))
            .ok_or_else(|| corrupt("merge state of an unknown writer"))?
    };
    let mut context = batch.contexts.get(conn, space, writer, seq).await?.clone();
    context.advance(writer, seq);
    Ok(context)
}

/// The context of the winning removal of a removed derived-key row.
async fn removal_context(
    engine: &Engine,
    conn: &mut SqliteConnection,
    batch: &mut Batch,
    table: &TableSpec,
    key: &str,
) -> SyncResult<Option<VersionVector>> {
    let Some(exists) = table.exists_group() else {
        return Ok(None);
    };
    let versions = merge::versions(engine, conn, table.id, key).await?;
    let winner = merge::winner(
        engine,
        table,
        exists,
        versions.iter().filter(|version| version.group == exists.id),
    );
    match winner {
        Some(version) if merge::is_removal(Some(&version.value)) => Ok(Some(
            operation_context(conn, batch, version.writer, version.seq).await?,
        )),
        _ => Ok(None),
    }
}

/// Whether a row named as a cause is deleted: tombstoned and not retained, removed, or hidden by
/// cascade from a deleted root.
async fn deleted(
    engine: &Engine,
    conn: &mut SqliteConnection,
    visibility: &mut Visibility,
    (table, key): &RowRef,
) -> SyncResult<bool> {
    Ok(match visibility.state(engine, conn, *table, key).await? {
        None => false,
        Some(RowState::Tombstoned) => true,
        Some(RowState::Live) => {
            removed(engine, conn, *table, key).await?
                || visibility
                    .cascade_roots(engine, conn, *table, key)
                    .await?
                    .cause()
                    .is_some()
        }
    })
}

/// What a row covers itself, and the rows whose coverage it takes on: a tombstone with a deleted
/// cause follows that cause, any other tombstone covers its own context, and a live row covers
/// its winning removal and follows the cause of its cascade.
async fn direct_coverage(
    engine: &Engine,
    conn: &mut SqliteConnection,
    batch: &mut Batch,
    visibility: &mut Visibility,
    (table, key): &RowRef,
) -> SyncResult<(VersionVector, Vec<RowRef>)> {
    let mut own = VersionVector::new();
    let mut successors = Vec::new();
    match merge::row_state(conn, *table, key).await? {
        None => {}
        Some(RowState::Tombstoned) => {
            for tombstone in tombstones(conn, *table, key).await? {
                match tombstone.cause {
                    Some(cause) if deleted(engine, conn, visibility, &cause).await? => {
                        successors.push(cause);
                    }
                    _ => own.merge(
                        &operation_context(conn, batch, tombstone.writer, tombstone.seq).await?,
                    ),
                }
            }
        }
        Some(RowState::Live) => {
            let spec = table_spec(engine, *table)?;
            if let Some(context) = removal_context(engine, conn, batch, spec, key).await? {
                own.merge(&context);
            }
            let roots = visibility.cascade_roots(engine, conn, *table, key).await?;
            if let Some(root) = roots.cause() {
                successors.push((root.table, root.key.clone()));
            }
        }
    }
    Ok((own, successors))
}

/// The version vector that decides which retained versions of a deleted row its deletion saw: a
/// version is seen when a context the row's causes lead to covers it, and the join of those
/// contexts covers exactly what one of them does. A tombstone whose cause is no longer deleted
/// covers its own context. Each row is read once per [`Visibility`], so rows that share a chain of
/// causes share the walk.
pub(crate) async fn coverage(
    engine: &Engine,
    conn: &mut SqliteConnection,
    batch: &mut Batch,
    visibility: &mut Visibility,
    table: TableId,
    key: &str,
) -> SyncResult<Arc<VersionVector>> {
    let start = (table, key.to_string());
    if let Some(known) = visibility.known_coverage(&start) {
        return Ok(known);
    }
    let mut walk = CascadeWalk::new(start.clone());
    while let Some(row) = walk.next_row() {
        if let Some(known) = visibility.known_coverage(&row) {
            walk.supply_finished(row, known);
        } else {
            #[cfg(test)]
            {
                visibility.coverage_rows += 1;
            }
            let (own, successors) = direct_coverage(engine, conn, batch, visibility, &row).await?;
            walk.supply(row, own, successors);
        }
    }
    visibility.keep_coverage(walk.finish());
    visibility
        .known_coverage(&start)
        .ok_or_else(|| corrupt("coverage walk left its start row"))
}

/// Whether a version is outside the coverage.
pub(crate) fn uncovered(version: &Version, covering: &VersionVector) -> bool {
    !covering.covers(&version.writer, version.seq)
}

/// Each context of the walk [`coverage`] joins, listed one by one, to compare a verdict against.
#[cfg(test)]
pub(crate) async fn coverage_contexts(
    engine: &Engine,
    conn: &mut SqliteConnection,
    batch: &mut Batch,
    visibility: &mut Visibility,
    table: TableId,
    key: &str,
) -> SyncResult<Vec<VersionVector>> {
    let start = (table, key.to_string());
    let mut visited = BTreeSet::from([start.clone()]);
    let mut pending = vec![start];
    let mut contexts = Vec::new();
    while let Some((table, key)) = pending.pop() {
        match merge::row_state(conn, table, &key).await? {
            None => {}
            Some(RowState::Tombstoned) => {
                for tombstone in tombstones(conn, table, &key).await? {
                    match tombstone.cause {
                        Some(cause) if deleted(engine, conn, visibility, &cause).await? => {
                            if visited.insert(cause.clone()) {
                                pending.push(cause);
                            }
                        }
                        _ => contexts.push(
                            operation_context(conn, batch, tombstone.writer, tombstone.seq).await?,
                        ),
                    }
                }
            }
            Some(RowState::Live) => {
                let spec = table_spec(engine, table)?;
                if let Some(context) = removal_context(engine, conn, batch, spec, &key).await? {
                    contexts.push(context);
                }
                let roots = visibility.cascade_roots(engine, conn, table, &key).await?;
                if let Some(root) = roots.cause() {
                    let root = (root.table, root.key.clone());
                    if visited.insert(root.clone()) {
                        pending.push(root);
                    }
                }
            }
        }
    }
    Ok(contexts)
}

/// Retained versions of recoverable groups that the coverage does not cover.
fn unseen<'v>(
    table: &TableSpec,
    versions: &'v [Version],
    covering: &VersionVector,
) -> impl Iterator<Item = &'v Version> {
    versions.iter().filter(move |version| {
        table
            .group(version.group)
            .is_some_and(|group| group.recoverable)
            && uncovered(version, covering)
    })
}

/// The recovery flag of a tombstoned row: it, or a live descendant grouped under it, holds a
/// recoverable version its coverage does not cover. Live rows carry no flag; their root
/// carries it for them, and a retained row lost nothing to recover.
pub(crate) async fn flagged(
    engine: &Engine,
    conn: &mut SqliteConnection,
    batch: &mut Batch,
    visibility: &mut Visibility,
    table: TableId,
    key: &str,
) -> SyncResult<bool> {
    if visibility.retained(engine, conn, table, key).await? {
        return Ok(false);
    }
    let row = (table, key.to_string());
    if newest_unseen(engine, conn, batch, visibility, &row)
        .await?
        .is_some()
    {
        return Ok(true);
    }
    for descendant in descendants(engine, conn, visibility, &row).await? {
        if merge::row_state(conn, descendant.0, &descendant.1).await? == Some(RowState::Live)
            && newest_unseen(engine, conn, batch, visibility, &descendant)
                .await?
                .is_some()
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The tombstoned root whose flag a live row hidden by cascade from a deleted root feeds.
pub(crate) async fn flag_root(
    engine: &Engine,
    conn: &mut SqliteConnection,
    visibility: &mut Visibility,
    table: TableId,
    key: &str,
) -> SyncResult<Option<RowRef>> {
    let roots = visibility.cascade_roots(engine, conn, table, key).await?;
    if roots.cause().is_none() {
        return Ok(None);
    }
    let root = group_root(engine, conn, visibility, (table, key.to_string())).await?;
    Ok(
        (visibility.state(engine, conn, root.0, &root.1).await? == Some(RowState::Tombstoned))
            .then_some(root),
    )
}

/// The root a deleted row is grouped under for recovery, followed until a row has no further
/// cause. A tombstoned row its table's retention rule selects goes with its deleted parent,
/// whose restoration brings it back. Any other tombstoned row is its own root when one of its
/// tombstones has no cause or a cause that is not deleted, and otherwise follows the lowest
/// cause. A live row follows the cause of its cascade.
pub(crate) async fn group_root(
    engine: &Engine,
    conn: &mut SqliteConnection,
    visibility: &mut Visibility,
    row: RowRef,
) -> SyncResult<RowRef> {
    let mut current = row;
    for _ in 0..MAX_REDIRECT_DEPTH {
        let (table, key) = &current;
        let next = match visibility.state(engine, conn, *table, key).await? {
            None => None,
            Some(RowState::Tombstoned) => {
                if let Some(parent) =
                    deleted_retention_parent(engine, conn, visibility, &current).await?
                {
                    Some(parent)
                } else {
                    tombstoned_root_cause(engine, conn, visibility, &current).await?
                }
            }
            Some(RowState::Live) => visibility
                .cascade_roots(engine, conn, *table, key)
                .await?
                .cause()
                .map(|root| (root.table, root.key.clone())),
        };
        match next {
            Some(next) if next != current => current = next,
            _ => break,
        }
    }
    Ok(current)
}

/// The parent a tombstoned row goes with: the one its table's retention rule names from the
/// row's winning versions, when that parent is deleted.
async fn deleted_retention_parent(
    engine: &Engine,
    conn: &mut SqliteConnection,
    visibility: &mut Visibility,
    (table, key): &RowRef,
) -> SyncResult<Option<RowRef>> {
    let spec = table_spec(engine, *table)?;
    let Some(rule) = spec.retained else {
        return Ok(None);
    };
    let versions = merge::versions(engine, conn, *table, key).await?;
    let winners = merge::winners(engine, spec, &versions);
    let Some(parent) = winners
        .get(&rule.group)
        .and_then(|winner| retention_parent(spec, rule, winner.value.fields()))
    else {
        return Ok(None);
    };
    let parent = (rule.parent, parent);
    Ok(deleted(engine, conn, visibility, &parent)
        .await?
        .then_some(parent))
}

/// The lowest cause a tombstoned row follows toward its root, or `None` when one of its
/// tombstones has no cause or a cause that is not deleted, as its coverage reads them.
async fn tombstoned_root_cause(
    engine: &Engine,
    conn: &mut SqliteConnection,
    visibility: &mut Visibility,
    (table, key): &RowRef,
) -> SyncResult<Option<RowRef>> {
    let mut lowest: Option<RowRef> = None;
    for tombstone in tombstones(conn, *table, key).await? {
        let Some(cause) = tombstone.cause else {
            return Ok(None);
        };
        if !deleted(engine, conn, visibility, &cause).await? {
            return Ok(None);
        }
        lowest = Some(match lowest {
            Some(lowest) => lowest.min(cause),
            None => cause,
        });
    }
    Ok(lowest)
}

/// The root, its flagged members, and its descendants, each once.
fn group_rows(root: &RowRef, members: &[RowRef], descendants: &[RowRef]) -> BTreeSet<RowRef> {
    std::iter::once(root)
        .chain(members)
        .chain(descendants)
        .cloned()
        .collect()
}

/// Clock and writer of the newest recoverable version of a deleted row that its coverage does
/// not cover.
async fn newest_unseen(
    engine: &Engine,
    conn: &mut SqliteConnection,
    batch: &mut Batch,
    visibility: &mut Visibility,
    (table, key): &RowRef,
) -> SyncResult<Option<(Hlc, WriterId)>> {
    let spec = table_spec(engine, *table)?;
    let versions = merge::versions(engine, conn, *table, key).await?;
    let covering = coverage(engine, conn, batch, visibility, *table, key).await?;
    Ok(unseen(spec, &versions, &covering)
        .map(|version| (version.clock, version.writer))
        .max())
}

impl Engine {
    /// Presentations of the deleted descendants of `root` that hold a version of any group their
    /// coverage does not cover, such as a message revision posted while the deletion was unseen,
    /// nearest first and at most [`MAX_UNSEEN_PRESENTATIONS`], with the count of the ones past that cap. Rows that present nothing, that come back with
    /// the root, or that their adapter finds superseded by another row of the offer, are left out
    /// and not counted, and so is `presenter`, the row the offer itself already shows.
    async fn unseen_presentations(
        &self,
        conn: &mut SqliteConnection,
        batch: &mut Batch,
        visibility: &mut Visibility,
        root: &RowRef,
        presenter: &RowRef,
        descendants: &[RowRef],
    ) -> SyncResult<(Vec<Presentation>, usize)> {
        let root_domain = self.domain_name(root.0)?;
        let root_versions = merge::versions(self, conn, root.0, &root.1).await?;
        let mut offered = BTreeMap::from([(
            root.clone(),
            retained_values(self, table_spec(self, root.0)?, &root_versions),
        )]);
        let mut candidates = Vec::new();
        for row in descendants {
            let spec = table_spec(self, row.0)?;
            let same_domain = self.domain_name(row.0)? == root_domain;
            let restored = self
                .adapter(spec)
                .is_none_or(|adapter| adapter.restored_with_root(same_domain));
            if restored {
                continue;
            }
            let versions = merge::versions(self, conn, row.0, &row.1).await?;
            let covering = coverage(self, conn, batch, visibility, row.0, &row.1).await?;
            if row != presenter && versions.iter().any(|version| uncovered(version, &covering)) {
                candidates.push(row);
            }
            offered.insert(row.clone(), retained_values(self, spec, &versions));
        }
        let lookup =
            |table: TableId, key: &str| offered.get(&(table, key.to_string())).map(Vec::as_slice);
        let mut unseen = Vec::new();
        let mut omitted = 0;
        for row in candidates {
            let spec = table_spec(self, row.0)?;
            let Some(adapter) = self.adapter(spec) else {
                continue;
            };
            let Some(values) = offered.get(row) else {
                continue;
            };
            if adapter.superseded_in_offer(spec.id, &row.1, values, &lookup) {
                continue;
            }
            let presentation = adapter.presentation(spec.id, values);
            if presentation.title.is_empty() && presentation.preview.is_empty() {
                continue;
            }
            if unseen.len() < MAX_UNSEEN_PRESENTATIONS {
                unseen.push(presentation);
            } else {
                omitted += 1;
            }
        }
        Ok((unseen, omitted))
    }

    /// Name of the domain that declares `table`.
    fn domain_name(&self, table: TableId) -> SyncResult<&'static str> {
        let spec = table_spec(self, table)?;
        self.manifest()
            .domain_of(spec.name)
            .map(|domain| domain.name)
            .ok_or_else(|| corrupt("a replicated table belongs to no domain"))
    }
}

/// Visibility for reads outside an apply.
async fn read_visibility(engine: &Engine, conn: &mut SqliteConnection) -> SyncResult<Visibility> {
    Visibility::read(engine, conn).await
}

/// Whether any row carries the recovery flag.
async fn any_flagged(conn: &mut SqliteConnection) -> SyncResult<bool> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM sync_rows WHERE recovery = 1)")
            .fetch_one(conn)
            .await?,
    )
}

/// Every row carrying the recovery flag, by table and key.
pub(crate) async fn flagged_rows(conn: &mut SqliteConnection) -> SyncResult<Vec<RowRef>> {
    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT table_id, row_key FROM sync_rows WHERE recovery = 1 ORDER BY table_id, row_key",
    )
    .fetch_all(&mut *conn)
    .await?;
    rows.into_iter()
        .map(|(table, key)| Ok((stored_table(table)?, key)))
        .collect()
}

/// Flagged rows grouped by their root.
async fn recovery_groups(
    engine: &Engine,
    conn: &mut SqliteConnection,
    visibility: &mut Visibility,
) -> SyncResult<BTreeMap<RowRef, Vec<RowRef>>> {
    let mut groups: BTreeMap<RowRef, Vec<RowRef>> = BTreeMap::new();
    for row in flagged_rows(conn).await? {
        let root = group_root(engine, conn, visibility, row.clone()).await?;
        groups.entry(root).or_default().push(row);
    }
    Ok(groups)
}

/// Deleted rows grouped under a root, nearest first: the rows whose references, followed
/// through other members, reach it and whose own group root it is.
async fn descendants(
    engine: &Engine,
    conn: &mut SqliteConnection,
    visibility: &mut Visibility,
    root: &RowRef,
) -> SyncResult<Vec<RowRef>> {
    let mut seen = BTreeSet::from([root.clone()]);
    let mut queue = std::collections::VecDeque::from([root.clone()]);
    let mut found = Vec::new();
    while let Some((table, key)) = queue.pop_front() {
        for referrer in repair::referrers(engine, conn, table, &key).await? {
            if !seen.insert(referrer.clone())
                || !deleted(engine, conn, visibility, &referrer).await?
                || group_root(engine, conn, visibility, referrer.clone()).await? != *root
            {
                continue;
            }
            found.push(referrer.clone());
            queue.push_back(referrer);
        }
    }
    Ok(found)
}

impl Engine {
    /// Rows offered for recovery, by table and key, each with its descendants.
    pub async fn recovery_entries(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
    ) -> SyncResult<Vec<RecoveryEntry>> {
        if !any_flagged(conn).await? {
            return Ok(Vec::new());
        }
        let devices: HashMap<WriterId, String> = log::writers(conn, ctx.space)
            .await?
            .into_iter()
            .map(|writer| (writer.id, writer.device_id))
            .collect();
        let mut batch = Batch::load(conn, ctx.space).await?;
        let mut visibility = read_visibility(self, conn).await?;
        let groups = recovery_groups(self, conn, &mut visibility).await?;
        let mut entries = Vec::with_capacity(groups.len());
        for (root, members) in groups {
            let descendants = descendants(self, conn, &mut visibility, &root).await?;
            let mut newest: Option<(Hlc, WriterId)> = None;
            for row in group_rows(&root, &members, &descendants) {
                newest =
                    newest.max(newest_unseen(self, conn, &mut batch, &mut visibility, &row).await?);
            }
            // A flag left by a descendant that is no longer hidden offers nothing.
            let Some((clock, writer)) = newest else {
                continue;
            };
            let presenter = self
                .adapter(table_spec(self, root.0)?)
                .and_then(|adapter| adapter.presented_by(root.0))
                .and_then(|table| descendants.iter().find(|row| row.0 == table))
                .unwrap_or(&root);
            let (unseen, unseen_omitted) = self
                .unseen_presentations(
                    conn,
                    &mut batch,
                    &mut visibility,
                    &root,
                    presenter,
                    &descendants,
                )
                .await?;
            let spec = table_spec(self, presenter.0)?;
            let versions = merge::versions(self, conn, presenter.0, &presenter.1).await?;
            let values = retained_values(self, spec, &versions);
            let presentation = self
                .adapter(spec)
                .map(|adapter| adapter.presentation(spec.id, &values))
                .unwrap_or_default();
            let descendants = descendants.len();
            entries.push(RecoveryEntry {
                table: root.0,
                row_key: root.1,
                presentation,
                descendants,
                unseen,
                unseen_omitted,
                writer,
                device_id: devices
                    .get(&writer)
                    .cloned()
                    .ok_or_else(|| corrupt("version of an unknown writer"))?,
                clock,
            });
        }
        Ok(entries)
    }

    /// How many offers [`Engine::recovery_entries`] lists per table of their root row, in table
    /// order, without building them: a group counts once one of its rows holds an unseen edit.
    pub(crate) async fn recovery_counts(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
    ) -> SyncResult<BTreeMap<TableId, usize>> {
        let mut counts = BTreeMap::new();
        if !any_flagged(conn).await? {
            return Ok(counts);
        }
        let mut batch = Batch::load(conn, ctx.space).await?;
        let mut visibility = read_visibility(self, conn).await?;
        for (root, members) in recovery_groups(self, conn, &mut visibility).await? {
            let mut offered = false;
            for row in group_rows(&root, &members, &[]) {
                if newest_unseen(self, conn, &mut batch, &mut visibility, &row)
                    .await?
                    .is_some()
                {
                    offered = true;
                    break;
                }
            }
            if !offered {
                for row in descendants(self, conn, &mut visibility, &root).await? {
                    if newest_unseen(self, conn, &mut batch, &mut visibility, &row)
                        .await?
                        .is_some()
                    {
                        offered = true;
                        break;
                    }
                }
            }
            if offered {
                *counts.entry(root.0).or_default() += 1;
            }
        }
        Ok(counts)
    }

    /// Winning retained value of every group of a row offered for recovery, or `None` when the
    /// row is not offered.
    pub async fn recovery_values(
        &self,
        conn: &mut SqliteConnection,
        table: TableId,
        key: &str,
    ) -> SyncResult<Option<Vec<(GroupId, Value)>>> {
        let Some(spec) = self.manifest().table(table) else {
            return Err(SyncError::InvalidRequest("unknown table"));
        };
        let mut visibility = read_visibility(self, conn).await?;
        let root = (table, key.to_string());
        if !recovery_groups(self, conn, &mut visibility)
            .await?
            .contains_key(&root)
        {
            return Ok(None);
        }
        let versions = merge::versions(self, conn, table, key).await?;
        Ok(Some(retained_values(self, spec, &versions)))
    }

    /// Deleted descendants of a row offered for recovery with their retained values, nearest
    /// first, or `None` when the row is not offered. Restoring the row restores them too.
    pub async fn recovery_descendants(
        &self,
        conn: &mut SqliteConnection,
        table: TableId,
        key: &str,
    ) -> SyncResult<Option<Vec<RecoveryDescendant>>> {
        if self.manifest().table(table).is_none() {
            return Err(SyncError::InvalidRequest("unknown table"));
        }
        let mut visibility = read_visibility(self, conn).await?;
        let root = (table, key.to_string());
        if !recovery_groups(self, conn, &mut visibility)
            .await?
            .contains_key(&root)
        {
            return Ok(None);
        }
        let mut found = Vec::new();
        for (table, key) in descendants(self, conn, &mut visibility, &root).await? {
            let spec = table_spec(self, table)?;
            let versions = merge::versions(self, conn, table, &key).await?;
            found.push(RecoveryDescendant {
                table,
                values: retained_values(self, spec, &versions),
                row_key: key,
            });
        }
        Ok(Some(found))
    }

    /// Closes the recovery offer of a row after the caller restored it as a new row or chose
    /// to discard it: seals pending captures, then a deletion of the row and of each member or
    /// descendant holding an unseen edit, covering every retained version: a tombstone, or a
    /// removal for a derived-key row.
    pub async fn close_recovery(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        table: TableId,
        key: &str,
        writer: &mut LocalWriter<'_>,
        now_ms: u64,
    ) -> SyncResult<SealReport> {
        if self.manifest().table(table).is_none() {
            return Err(SyncError::InvalidRequest("unknown table"));
        }
        RowKey::new(key).map_err(|_| SyncError::InvalidRequest("row key"))?;
        let mut tx = conn.begin().await?;
        if crate::bind::suspended(&mut tx, ctx.space).await? {
            return Err(SyncError::InvalidRequest(crate::bind::SUSPENDED));
        }
        log::ensure_space(&mut tx, ctx.space).await?;
        let root = (table, key.to_string());
        let mut visibility = read_visibility(self, &mut tx).await?;
        let Some(members) = recovery_groups(self, &mut tx, &mut visibility)
            .await?
            .remove(&root)
        else {
            return Err(SyncError::InvalidRequest("row is not offered for recovery"));
        };
        let descendants = descendants(self, &mut tx, &mut visibility, &root).await?;
        sql::begin_engine_write(&mut tx).await?;
        let mut batch = Batch::load(&mut tx, ctx.space).await?;
        let mut targets = Vec::new();
        for row in group_rows(&root, &members, &descendants) {
            if row == root
                || newest_unseen(self, &mut tx, &mut batch, &mut visibility, &row)
                    .await?
                    .is_some()
            {
                targets.push(row);
            }
        }
        let mut slot = SealSlot::new(Some(writer));
        let (sealer, writer) = slot
            .open(self, &mut tx, ctx, &mut batch, now_ms)
            .await?
            .ok_or_else(|| corrupt("sealer slot has no writer"))?;
        let mut report = sealer
            .seal_captures(self, &mut tx, ctx, &mut batch, writer, now_ms)
            .await?;
        let mut changes = Vec::with_capacity(targets.len());
        for (table, key) in targets {
            let spec = table_spec(self, table)?;
            let live = merge::row_state(&mut tx, table, &key).await? == Some(RowState::Live);
            let row = RowKey::new(key).map_err(|_| corrupt("stored row key"))?;
            changes.push(match spec.exists_group() {
                Some(exists) if live => existence_write(spec, &row, exists.id, false),
                _ => Change {
                    table,
                    row,
                    action: ChangeAction::Tombstone,
                    groups: Vec::new(),
                    replaced_by: None,
                    cause: None,
                },
            });
        }
        sealer
            .seal_changes(
                self,
                &mut tx,
                ctx,
                &mut batch,
                writer,
                changes,
                None,
                now_ms,
                &mut report,
            )
            .await?;
        let materialized = finish_sealed(
            self,
            &mut tx,
            ctx,
            &mut batch,
            &mut slot,
            Constrained::Seal,
            now_ms,
            &mut report,
        )
        .await?;
        report.record(materialized);
        failpoint!("recovery.before_commit");
        sql::set_applying(&mut tx, false).await?;
        tx.commit().await?;
        Ok(report)
    }
}
