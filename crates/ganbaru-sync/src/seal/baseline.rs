//! Baseline operations: the restatement of content a bind moved into a shared space.
//!
//! A bind re-homes rows whose versions live in the parent's log, which a device that cannot
//! read that log never receives. A row homed in a shared space without a creation by a writer
//! of that space is therefore uncovered, and the space's own log restates it: one device, the
//! anchor of the parent that sequenced the bind, seals a Create of every live uncovered row
//! with the winning value of each group in merge state. The bind settled every replica at the
//! same cutoffs, so those values are the same wherever the parent's log applied. Receivers
//! judge a restatement as any Create of its writer, so a row whose write rules deny that
//! writer, such as one another person authored, stays uncovered and the space builds no
//! checkpoint while it does, see [`crate::CheckpointRefusal::ForeignVersions`]. On a replica
//! that holds the parent's versions, a Create supersedes them only when it carries exactly
//! their winners, so a writer that learned a key cannot take over a moved row.
//!
//! Until its baseline applies, no device seals a change of an uncovered row, or one that names
//! it, into the space: a receiver without the parent's log could not place it. Such a capture
//! stays, its domain row keeps the local edit, and it seals after the baseline, which it then
//! supersedes. A tombstoned row is never restated, so content deleted before the bind does not
//! reach new members.

use std::collections::{BTreeMap, BTreeSet};

use ganbaru_sync_contracts::{Change, ChangeAction, GroupValue, RowKey, SpaceId, TableId};
use sqlx::SqliteConnection;

use super::capture::PlannedCaptures;
use super::{SealReport, change_dependencies, fits_alone};
use crate::enforce::{Judge, Seen, Siblings};
use crate::error::{SyncResult, corrupt};
use crate::merge::{self, Batch, table_param};
use crate::visibility::RowRef;
use crate::{Engine, validate};

/// Rows `r` homed in a shared space that no writer of that space created. A row waiting for a
/// creation an exclusion dropped is not uncovered: its space's log holds that state too.
const UNCOVERED: &str = "r.creation_pending = 0
    AND EXISTS (SELECT 1 FROM sync_spaces s WHERE s.space_id = r.space_id AND s.kind = 'shared')
    AND NOT EXISTS (
        SELECT 1 FROM sync_row_creations c JOIN sync_writers w
            ON w.writer_id = c.writer_id AND w.space_id = r.space_id
        WHERE c.table_id = r.table_id AND c.row_key = r.row_key
    )";

/// Whether the row `(table, key)` is uncovered, live or tombstoned.
async fn uncovered(conn: &mut SqliteConnection, table: TableId, key: &str) -> SyncResult<bool> {
    let sql = format!(
        "SELECT EXISTS (SELECT 1 FROM sync_rows r
            WHERE r.table_id = ? AND r.row_key = ? AND {UNCOVERED})"
    );
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(table_param(table))
        .bind(key)
        .fetch_one(&mut *conn)
        .await?)
}

/// Answers [`uncovered`] once per row for one planning pass.
#[derive(Default)]
struct Uncovered(BTreeMap<RowRef, bool>);

impl Uncovered {
    async fn get(&mut self, conn: &mut SqliteConnection, row: &RowRef) -> SyncResult<bool> {
        if let Some(known) = self.0.get(row) {
            return Ok(*known);
        }
        let found = uncovered(conn, row.0, &row.1).await?;
        self.0.insert(row.clone(), found);
        Ok(found)
    }
}

/// Whether this replica restates the uncovered rows of `space`: the space is shared and the
/// local device anchors its parent, so it sequenced the bind and applied the parent through
/// its cutoffs. Exactly one device anchors a log, so a baseline has one writer and a local edit
/// on another device seals after it instead of competing with it.
pub(super) async fn emits(conn: &mut SqliteConnection, space: SpaceId) -> SyncResult<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM sync_spaces c JOIN sync_spaces p ON p.space_id = c.parent_space_id
            WHERE c.space_id = ? AND c.kind = 'shared'
                AND p.anchor_device_id IS NOT NULL AND p.anchor_device_id = p.local_device_id
         )",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_one(&mut *conn)
    .await?)
}

/// The Creates that restate the live uncovered rows of `space`, in manifest table order so a
/// parent precedes its children, each with the winning value of every group. A row the local
/// device may not write, whose restatement breaks the manifest, or whose Create the write
/// rules deny `device` at `revision` is left out and counted in
/// [`SealReport::unrestated_rows`]; a restatement that names a row left out waits with it, see
/// [`gate`].
pub(super) async fn restatements(
    engine: &Engine,
    conn: &mut SqliteConnection,
    space: SpaceId,
    device: &str,
    revision: u64,
    report: &mut SealReport,
) -> SyncResult<Vec<Change>> {
    let sql = format!(
        "SELECT r.table_id, r.row_key FROM sync_rows r
         WHERE r.space_id = ? AND r.state = 'live' AND {UNCOVERED}
         ORDER BY r.table_id, r.row_key"
    );
    let rows: Vec<(i64, String)> = sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(space.as_bytes().as_slice())
        .fetch_all(&mut *conn)
        .await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let order: BTreeMap<TableId, usize> = engine
        .manifest()
        .tables
        .iter()
        .enumerate()
        .map(|(index, table)| (table.id, index))
        .collect();
    let mut planned = Vec::with_capacity(rows.len());
    for (table, key) in rows {
        let table = u16::try_from(table)
            .ok()
            .and_then(|id| engine.manifest().table(TableId(id)))
            .ok_or_else(|| corrupt("an uncovered row of an unknown table"))?;
        let Ok(row) = RowKey::new(key.as_str()) else {
            return Err(corrupt("an uncovered row has an invalid key"));
        };
        if !validate::device_owns_row(table, &key, device) {
            report.unrestated_rows += 1;
            continue;
        }
        let versions = merge::versions(engine, conn, table.id, &key).await?;
        let groups: Vec<GroupValue> = merge::winners(engine, table, &versions)
            .into_values()
            .map(|version| GroupValue::new(table.id, version.group, version.value.clone()))
            .collect();
        let change = Change {
            table: table.id,
            row,
            action: ChangeAction::Create,
            groups,
            replaced_by: None,
            cause: None,
        };
        if change.groups.is_empty()
            || validate::change(engine, &change).is_err()
            || !fits_alone(&change)
        {
            report.unrestated_rows += 1;
            continue;
        }
        let position = order.get(&table.id).copied().unwrap_or(usize::MAX);
        planned.push((position, change));
    }
    planned.sort_by_key(|(position, _)| *position);
    let changes: Vec<Change> = planned.into_iter().map(|(_, change)| change).collect();
    let judge = Judge::load(conn, space, device, revision).await?;
    let mut permitted = Vec::with_capacity(changes.len());
    for change in &changes {
        let denied = judge
            .denies(
                engine,
                conn,
                change,
                Siblings::of(&changes),
                Seen::Local,
                true,
            )
            .await?;
        match denied {
            Some(_) => report.unrestated_rows += 1,
            None => permitted.push(change.clone()),
        }
    }
    Ok(permitted)
}

/// Keeps out of `planned` every change that would reach receivers before the baseline it
/// needs: a captured change of an uncovered row, a change that names an uncovered row no
/// restatement among `planned` carries, and a change that names a new row kept out this way.
/// A captured change keeps its capture and its domain row, counted in
/// [`SealReport::baseline_rows`]. Only the first Create of each row of `restating`, the rows
/// of [`restatements`] in `planned`, restates its row; any other Create of an uncovered row waits
/// like any other change.
pub(super) async fn gate(
    engine: &Engine,
    conn: &mut SqliteConnection,
    batch: &mut Batch,
    planned: &mut PlannedCaptures,
    restating: &BTreeSet<RowRef>,
    report: &mut SealReport,
) -> SyncResult<()> {
    if planned.changes.is_empty() {
        return Ok(());
    }
    let mut uncovered = Uncovered::default();
    let mut restated = BTreeSet::new();
    let mut kept = Vec::with_capacity(planned.changes.len());
    let mut held = Vec::new();
    for change in std::mem::take(&mut planned.changes) {
        let row = (change.table, change.row.as_str().to_string());
        let passes = !uncovered.get(conn, &row).await?
            || (change.action == ChangeAction::Create
                && restating.contains(&row)
                && restated.insert(row));
        if passes {
            kept.push(change);
        } else {
            held.push(change);
        }
    }
    // Rows without sync state that are kept out: changes naming them wait as well.
    let mut waiting: BTreeSet<RowRef> = BTreeSet::new();
    for change in &held {
        let row = (change.table, change.row.as_str().to_string());
        if merge::row_state(conn, row.0, &row.1).await?.is_none() {
            waiting.insert(row);
        }
    }
    loop {
        let mut blocked = Vec::new();
        for (index, change) in kept.iter().enumerate() {
            for dependency in change_dependencies(engine, change) {
                if waiting.contains(&dependency)
                    || (!restated.contains(&dependency) && uncovered.get(conn, &dependency).await?)
                {
                    blocked.push(index);
                    break;
                }
            }
        }
        if blocked.is_empty() {
            break;
        }
        for index in blocked.into_iter().rev() {
            let change = kept.remove(index);
            let row = (change.table, change.row.as_str().to_string());
            if restated.remove(&row) {
                continue;
            }
            if merge::row_state(conn, row.0, &row.1).await?.is_none() {
                waiting.insert(row);
            }
            held.push(change);
        }
    }
    for change in &held {
        let key = change.row.as_str();
        let table = i64::from(change.table.0);
        planned
            .consumed
            .retain(|(captured, row)| !(*captured == table && row == key));
        batch.held_local.insert((change.table, key.to_string()));
    }
    report.baseline_rows += held.len();
    // The baseline seals with this call, so the captures it held back seal with the next.
    report.more |= !held.is_empty() && !restated.is_empty();
    planned.changes = kept;
    Ok(())
}
