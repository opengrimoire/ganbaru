//! Baseline operations: the restatement of content a bind moved into a shared space.
//!
//! A bind re-homes rows whose versions live in the parent's log, which a device that cannot
//! read that log never receives. A row homed in a shared space without a creation by a writer
//! of that space is therefore uncovered, and the space's own log restates it: the emitter, the
//! device that anchors the space while the space's founder owns it, seals a Create of every
//! restatable uncovered row with the winning value of each group in merge state. The bind
//! settled every replica at the same cutoffs, so those values are the same wherever the
//! parent's log applied.
//!
//! A row is restatable only when every writer that created it in the base is a device of the
//! founder and the write rules let the founder create it as the restatement would: a device
//! row, a row another person created or authored, an agent's row, and a row naming an
//! unrestatable one are excluded. Every replica that holds the base judges each row once, from
//! that frozen base, the founder, and the people the base logs map its writers to, and records
//! the verdict, so all of them exclude the same rows. An excluded row stays on the devices
//! that held it before the bind and never reaches the space's log or its checkpoints; a change
//! of it from the space is skipped there as a key collision. [`Engine::check_shareable`] names
//! these rows before a share is proposed, so the sharer is told instead of finding them
//! missing later.
//!
//! On a replica that holds the base, only an exact restatement of a restatable row by a device
//! of the founder supersedes the base, and a change of an uncovered row by anyone else waits
//! until the restatement lands. Until then no device seals a change of an uncovered row, or one
//! that names it, into the space: a receiver without the parent's log could not place it. Such
//! a capture stays, its domain row keeps the local edit, and it seals after the baseline, which
//! it then supersedes. The exception is a device of the founder deleting a restatable row: the
//! deletion seals at once and the row is never restated, so content deleted after the bind does
//! not reach new members, and receivers that never knew the row skip the deletion. A row
//! tombstoned before the bind is never restated either.

use std::collections::{BTreeMap, BTreeSet};

use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::{
    Change, ChangeAction, GroupValue, RowKey, ScopeRoot, SpaceId, SpaceKind, TableId, WriterId,
};
use sqlx::SqliteConnection;

use super::capture::PlannedCaptures;
use super::{SealReport, change_dependencies, fits_alone};
use crate::enforce::{self, Denial, Judge, Seen, Siblings};
use crate::error::{SyncError, SyncResult, corrupt};
use crate::manifest::{MergeKind, TableSpec};
use crate::merge::{self, Batch, RowState, table_param};
use crate::scope::Overlay;
use crate::visibility::RowRef;
use crate::{Engine, authorization, bind, log, validate, withheld};

/// A row of a table whose rows each device owns, which no other device may restate.
const DEVICE_ROW: Denial = "device row";
/// A row whose base names no creating writer, or one no person stands behind.
const CREATOR_UNKNOWN: Denial = "creator unknown";
/// A row a device of another person created in the base.
const ANOTHER_PERSON: Denial = "row of another person";
/// A row whose restatement breaks the manifest or does not fit one operation.
const INVALID: Denial = "invalid restatement";
/// A row that names an unrestatable row, which receivers could not place.
const NAMES_EXCLUDED: Denial = "names an unrestatable row";
/// A row of a derived-key table whose existence group records a removal, which the baseline may
/// not restate for any other reason. It holds nothing anyone sees, so leaving it on the devices
/// that held it loses nothing: a share is not refused for it and no recovery entry names it.
/// Such a row is never tombstoned, so without this an entry removed long before the share, such
/// as a task person naming an agent only its person resolves, would refuse the share forever.
pub(crate) const REMOVED_MEMBER: Denial = "removed set member";

/// A row a share would move into a shared space that its baseline may not restate, and why.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct UnrestatableRow {
    /// Table of the row.
    pub table: TableId,
    /// Key of the row.
    pub row_key: String,
    /// Why the founder may not restate it.
    pub reason: String,
}

/// How many rows of the root's space [`Engine::scope_contents`] walks. The walk reads every
/// live row homed where the root lives, usually the personal space, so a summary stops here
/// and says so instead of reading a whole vault.
pub const MAX_SCOPE_CONTENTS_WALK: usize = 20_000;

/// What a scope holds: the live rows whose walk passes its root, and the managed assets those
/// rows reference. A share of the scope moves exactly these rows, unless the walk was capped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScopeContents {
    /// Every live row of the scope the walk reached, the root included, as table name and key,
    /// ordered by table id and key.
    pub rows: Vec<(&'static str, String)>,
    /// Every distinct managed asset the rows reference, ordered by class name, digest, content
    /// type, and size. Empty while the reach index is not built under the engine's asset
    /// groups.
    pub assets: Vec<crate::assets::AssetRef>,
    /// Whether the walk stopped at its limit with rows of the space left unread, so `rows` and
    /// `assets` are a lower bound.
    pub capped: bool,
}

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

/// The founder of `space` when it is a shared space whose charter this replica stores.
async fn founder(
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<Option<PersonPublicKey>> {
    Ok(authorization::load_charter(conn, space)
        .await?
        .filter(|charter| matches!(charter.charter.kind, SpaceKind::Shared { .. }))
        .map(|charter| charter.charter.founder))
}

/// Whether the selected chain of the shared `space` maps `device` to the space's founder.
async fn founder_device(
    conn: &mut SqliteConnection,
    space: SpaceId,
    device: &str,
) -> SyncResult<bool> {
    let Some(founder) = founder(conn, space).await? else {
        return Ok(false);
    };
    Ok(enforce::device_person(conn, space, device)
        .await?
        .is_some_and(|person| person.key == founder))
}

/// Whether `writer` of the shared `space` writes for a device of the space's founder.
pub(crate) async fn founder_writes(
    conn: &mut SqliteConnection,
    space: SpaceId,
    writer: WriterId,
) -> SyncResult<bool> {
    let Some(row) = log::writer(conn, space, writer).await? else {
        return Ok(false);
    };
    founder_device(conn, space, &row.device_id).await
}

/// Whether `writer` writes the log of `space`.
async fn home_writer(
    conn: &mut SqliteConnection,
    space: SpaceId,
    writer: WriterId,
) -> SyncResult<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sync_writers WHERE space_id = ? AND writer_id = ?)",
    )
    .bind(space.as_bytes().as_slice())
    .bind(writer.as_bytes().as_slice())
    .fetch_one(&mut *conn)
    .await?)
}

/// The person the log `writer` writes maps its device to, outside `home`. Writer ids are per
/// space, so the writer belongs to one base log.
async fn base_person(
    conn: &mut SqliteConnection,
    home: Option<SpaceId>,
    writer: WriterId,
) -> SyncResult<Option<PersonPublicKey>> {
    let rows: Vec<(Vec<u8>, String)> = sqlx::query_as(
        "SELECT space_id, device_id FROM sync_writers WHERE writer_id = ? ORDER BY space_id",
    )
    .bind(writer.as_bytes().as_slice())
    .fetch_all(&mut *conn)
    .await?;
    for (space, device) in rows {
        let space = SpaceId::from_slice(&space).ok_or_else(|| corrupt("stored writer space"))?;
        if Some(space) == home {
            continue;
        }
        return Ok(enforce::device_person(conn, space, &device)
            .await?
            .map(|person| person.key));
    }
    Ok(None)
}

/// The base versions of row `key` of `table`: those no writer of `home` wrote.
async fn base_versions(
    engine: &Engine,
    conn: &mut SqliteConnection,
    home: Option<SpaceId>,
    table: TableId,
    key: &str,
) -> SyncResult<Vec<merge::Version>> {
    let mut base = Vec::new();
    for version in merge::versions(engine, conn, table, key).await? {
        if let Some(home) = home
            && home_writer(conn, home, version.writer).await?
        {
            continue;
        }
        base.push(version);
    }
    Ok(base)
}

/// Whether row `key` of `table` is a derived-key row whose winning base existence version, as
/// [`base_versions`] reads it outside `home`, records a removal, so it names a member of a set
/// that no longer holds it.
async fn removed_member(
    engine: &Engine,
    conn: &mut SqliteConnection,
    home: Option<SpaceId>,
    table: TableId,
    key: &str,
) -> SyncResult<bool> {
    let table = table_spec(engine, table_param(table))?;
    let Some(exists) = table.exists_group() else {
        return Ok(false);
    };
    let base = base_versions(engine, conn, home, table.id, key).await?;
    Ok(merge::winners(engine, table, &base)
        .get(&exists.id)
        .is_some_and(|version| merge::is_removal(Some(&version.value))))
}

/// The Create that restates row `key` of `table` with the winning base version of every group,
/// or why `founder` may not seal it: the table's rows belong to devices, or a base writer of a
/// group fixed at creation, or of a recorded creation, is not a device of the founder.
async fn restatement(
    engine: &Engine,
    conn: &mut SqliteConnection,
    home: Option<SpaceId>,
    founder: &PersonPublicKey,
    table: &'static TableSpec,
    key: &str,
) -> SyncResult<Result<Change, Denial>> {
    if table.owner.is_some() {
        return Ok(Err(DEVICE_ROW));
    }
    let row = RowKey::new(key).map_err(|_| corrupt("a moved row has an invalid key"))?;
    let base = base_versions(engine, conn, home, table.id, key).await?;
    let mut creators: BTreeSet<WriterId> = base
        .iter()
        .filter(|version| {
            table
                .group(version.group)
                .is_some_and(|spec| spec.kind == MergeKind::Immutable)
        })
        .map(|version| version.writer)
        .collect();
    let creations: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT writer_id FROM sync_row_creations WHERE table_id = ? AND row_key = ?",
    )
    .bind(table_param(table.id))
    .bind(key)
    .fetch_all(&mut *conn)
    .await?;
    for writer in creations {
        let writer = log::writer_id(&writer)?;
        if let Some(home) = home
            && home_writer(conn, home, writer).await?
        {
            continue;
        }
        creators.insert(writer);
    }
    if creators.is_empty() {
        return Ok(Err(CREATOR_UNKNOWN));
    }
    for writer in creators {
        match base_person(conn, home, writer).await? {
            None => return Ok(Err(CREATOR_UNKNOWN)),
            Some(person) if person != *founder => return Ok(Err(ANOTHER_PERSON)),
            Some(_) => {}
        }
    }
    let groups: Vec<GroupValue> = merge::winners(engine, table, &base)
        .into_values()
        .map(|version| {
            withheld::withhold_group(
                engine,
                table,
                GroupValue::new(table.id, version.group, version.value.clone()),
            )
        })
        .collect::<SyncResult<_>>()?;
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
        return Ok(Err(INVALID));
    }
    Ok(Ok(change))
}

/// The manifest position of every table, so a parent's restatement precedes its children's.
fn table_order(engine: &Engine) -> BTreeMap<TableId, usize> {
    engine
        .manifest()
        .tables
        .iter()
        .enumerate()
        .map(|(index, table)| (table.id, index))
        .collect()
}

fn table_spec(engine: &Engine, table: i64) -> SyncResult<&'static TableSpec> {
    u16::try_from(table)
        .ok()
        .and_then(|id| engine.manifest().table(TableId(id)))
        .ok_or_else(|| corrupt("a moved row of an unknown table"))
}

/// Judges `rows` for `founder` as the owner of `space`: each restatement, the write rules over
/// all of them at once, and then every row naming an excluded one, `excluded` included, until
/// none is left. Returns the reason of each excluded row, `None` for a restatable one.
async fn judge_rows(
    engine: &Engine,
    conn: &mut SqliteConnection,
    (home, space): (Option<SpaceId>, SpaceId),
    founder: &PersonPublicKey,
    rows: Vec<(i64, String)>,
    mut excluded: BTreeSet<RowRef>,
) -> SyncResult<BTreeMap<RowRef, Option<Denial>>> {
    let order = table_order(engine);
    let mut verdicts = BTreeMap::new();
    let mut planned = Vec::with_capacity(rows.len());
    for (table, key) in rows {
        let table = table_spec(engine, table)?;
        match restatement(engine, conn, home, founder, table, &key).await? {
            Ok(change) => {
                let position = order.get(&table.id).copied().unwrap_or(usize::MAX);
                planned.push((position, change));
            }
            Err(reason) => {
                excluded.insert((table.id, key.clone()));
                verdicts.insert((table.id, key), Some(reason));
            }
        }
    }
    planned.sort_by_key(|(position, _)| *position);
    let changes: Vec<Change> = planned.into_iter().map(|(_, change)| change).collect();
    let judge = Judge::owner(space, *founder)
        .with_ancestors(crate::scope::shared_ancestors(conn, space).await?);
    let mut restated = Vec::with_capacity(changes.len());
    for change in &changes {
        let row = (change.table, change.row.as_str().to_string());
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
        if let Some(reason) = denied {
            excluded.insert(row.clone());
            verdicts.insert(row, Some(reason));
        } else {
            restated.push(change);
        }
    }
    loop {
        let mut named = Vec::new();
        restated.retain(|change| {
            let names = change_dependencies(engine, change)
                .iter()
                .any(|dependency| excluded.contains(dependency));
            if names {
                named.push((change.table, change.row.as_str().to_string()));
            }
            !names
        });
        if named.is_empty() {
            break;
        }
        for row in named {
            excluded.insert(row.clone());
            verdicts.insert(row, Some(NAMES_EXCLUDED));
        }
    }
    for change in restated {
        verdicts.insert((change.table, change.row.as_str().to_string()), None);
    }
    for ((table, key), reason) in &mut verdicts {
        if reason.is_some() && removed_member(engine, conn, home, *table, key).await? {
            *reason = Some(REMOVED_MEMBER);
        }
    }
    Ok(verdicts)
}

/// Judges every live uncovered row of `space` without a verdict, see the module
/// documentation, and records the verdicts. Returns `false`, judging nothing, while such a row
/// exists and the space's charter is not stored, since the founder decides.
pub(crate) async fn judge(
    engine: &Engine,
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<bool> {
    let sql = format!(
        "SELECT r.table_id, r.row_key FROM sync_rows r
         WHERE r.space_id = ? AND r.state = 'live' AND {UNCOVERED}
            AND NOT EXISTS (SELECT 1 FROM sync_baseline_verdicts b
                WHERE b.space_id = r.space_id AND b.table_id = r.table_id
                    AND b.row_key = r.row_key)
         ORDER BY r.table_id, r.row_key"
    );
    let rows: Vec<(i64, String)> = sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(space.as_bytes().as_slice())
        .fetch_all(&mut *conn)
        .await?;
    if rows.is_empty() {
        return Ok(true);
    }
    let Some(founder) = founder(conn, space).await? else {
        return Ok(false);
    };
    let excluded: Vec<(i64, String)> = sqlx::query_as(
        "SELECT table_id, row_key FROM sync_baseline_verdicts
         WHERE space_id = ? AND reason IS NOT NULL",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_all(&mut *conn)
    .await?;
    let excluded = excluded
        .into_iter()
        .map(|(table, key)| Ok((table_spec(engine, table)?.id, key)))
        .collect::<SyncResult<BTreeSet<_>>>()?;
    let verdicts = judge_rows(engine, conn, (Some(space), space), &founder, rows, excluded).await?;
    for ((table, key), reason) in verdicts {
        sqlx::query(
            "INSERT INTO sync_baseline_verdicts (space_id, table_id, row_key, reason)
             VALUES (?, ?, ?, ?)",
        )
        .bind(space.as_bytes().as_slice())
        .bind(table_param(table))
        .bind(key)
        .bind(reason)
        .execute(&mut *conn)
        .await?;
    }
    Ok(true)
}

/// The recorded verdict on row `key` of `table` in `space`: `None` while unjudged, then the
/// reason it is excluded, `None` for a restatable row.
async fn verdict(
    conn: &mut SqliteConnection,
    space: SpaceId,
    table: TableId,
    key: &str,
) -> SyncResult<Option<Option<String>>> {
    Ok(sqlx::query_scalar(
        "SELECT reason FROM sync_baseline_verdicts
         WHERE space_id = ? AND table_id = ? AND row_key = ?",
    )
    .bind(space.as_bytes().as_slice())
    .bind(table_param(table))
    .bind(key)
    .fetch_optional(&mut *conn)
    .await?)
}

/// Whether a Create of `writer` of row `key` of `table` may supersede the row's base in
/// `space`: the row was judged restatable and the writer writes for a device of the founder.
pub(crate) async fn founder_restates(
    conn: &mut SqliteConnection,
    space: SpaceId,
    table: TableId,
    key: &str,
    writer: WriterId,
) -> SyncResult<bool> {
    Ok(verdict(conn, space, table, key).await? == Some(None)
        && founder_writes(conn, space, writer).await?)
}

/// Whether the local `device` emits the baseline of `space`: the space is shared, the selected
/// chain names the device as its anchor, and maps it to the space's founder. Exactly one
/// device anchors a log at a time, so a baseline has one writer and a local edit on another
/// device seals after it instead of competing with it. A restatement sealed by an earlier
/// anchor around a handover enters as a concurrent Create of the same values. While the anchor
/// is not a device of the founder, as an always-on anchor that does not hold the parent is
/// not, nothing restates.
pub(super) async fn emits(
    conn: &mut SqliteConnection,
    space: SpaceId,
    device: &str,
) -> SyncResult<bool> {
    let anchor: Option<Option<String>> = sqlx::query_scalar(
        "SELECT anchor_device_id FROM sync_spaces WHERE space_id = ? AND kind = 'shared'",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_optional(&mut *conn)
    .await?;
    if anchor.flatten().as_deref() != Some(device) {
        return Ok(false);
    }
    founder_device(conn, space, device).await
}

/// The Creates that restate the live restatable rows of `space`, in manifest table order so a
/// parent precedes its children. A row whose local delete is captured, held for undo or not,
/// is left out: its deletion seals instead, see [`gate`].
pub(super) async fn restatements(
    engine: &Engine,
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<Vec<Change>> {
    if !judge(engine, conn, space).await? {
        return Ok(Vec::new());
    }
    let Some(founder) = founder(conn, space).await? else {
        return Ok(Vec::new());
    };
    let sql = format!(
        "SELECT r.table_id, r.row_key FROM sync_rows r
         WHERE r.space_id = ? AND r.state = 'live' AND {UNCOVERED}
            AND EXISTS (SELECT 1 FROM sync_baseline_verdicts b
                WHERE b.space_id = r.space_id AND b.table_id = r.table_id
                    AND b.row_key = r.row_key AND b.reason IS NULL)
            AND NOT EXISTS (SELECT 1 FROM sync_capture k
                WHERE k.table_id = r.table_id AND k.row_key = r.row_key AND k.deleted = 1)
         ORDER BY r.table_id, r.row_key"
    );
    let rows: Vec<(i64, String)> = sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(space.as_bytes().as_slice())
        .fetch_all(&mut *conn)
        .await?;
    let order = table_order(engine);
    let mut planned = Vec::with_capacity(rows.len());
    for (table, key) in rows {
        let table = table_spec(engine, table)?;
        if let Ok(change) = restatement(engine, conn, Some(space), &founder, table, &key).await? {
            let position = order.get(&table.id).copied().unwrap_or(usize::MAX);
            planned.push((position, change));
        }
    }
    planned.sort_by_key(|(position, _)| *position);
    Ok(planned.into_iter().map(|(_, change)| change).collect())
}

/// Keeps out of `planned` every change that would reach receivers before the baseline it
/// needs: a captured change of an uncovered row, a change that names an uncovered row no
/// restatement among `planned` carries, and a change that names a new row kept out this way.
/// A captured change keeps its capture and its domain row, counted in
/// [`SealReport::baseline_rows`]. Only the first Create of each row of `restating`, the rows
/// of [`restatements`] in `planned`, restates its row; any other Create of an uncovered row
/// waits like any other change. A tombstone of a restatable row passes when `device` is a
/// device of the founder of `space`, since receivers without the row skip it.
#[allow(clippy::too_many_arguments)]
pub(super) async fn gate(
    engine: &Engine,
    conn: &mut SqliteConnection,
    (space, device): (SpaceId, &str),
    batch: &mut Batch,
    planned: &mut PlannedCaptures,
    restating: &BTreeSet<RowRef>,
    report: &mut SealReport,
) -> SyncResult<()> {
    if planned.changes.is_empty() {
        return Ok(());
    }
    let mut uncovered = Uncovered::default();
    let mut deletes: Option<bool> = None;
    let mut restated = BTreeSet::new();
    let mut kept = Vec::with_capacity(planned.changes.len());
    let mut held = Vec::new();
    for change in std::mem::take(&mut planned.changes) {
        let row = (change.table, change.row.as_str().to_string());
        let passes = if !uncovered.get(conn, &row).await? {
            true
        } else {
            match change.action {
                ChangeAction::Create => restating.contains(&row) && restated.insert(row),
                ChangeAction::Tombstone => {
                    let founder = match deletes {
                        Some(known) => known,
                        None => {
                            judge(engine, conn, space).await?;
                            let known = founder_device(conn, space, device).await?;
                            deletes = Some(known);
                            known
                        }
                    };
                    founder && verdict(conn, space, row.0, &row.1).await? == Some(None)
                }
                ChangeAction::Write => false,
            }
        };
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
            // A tombstone places nothing, so receivers need none of the rows it names.
            if change.action == ChangeAction::Tombstone {
                continue;
            }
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

/// Whether `change` carries exactly the winning base version of every group of its row, and
/// nothing else.
async fn restates_exactly(
    engine: &Engine,
    conn: &mut SqliteConnection,
    space: SpaceId,
    change: &Change,
) -> SyncResult<bool> {
    let table = engine
        .manifest()
        .table(change.table)
        .ok_or_else(|| corrupt("a restatement of an unknown table"))?;
    let base = base_versions(engine, conn, Some(space), table.id, change.row.as_str()).await?;
    restates_winners(engine, table, &base, change)
}

/// Whether `change` carries exactly the winning version of every group among `base`, with the
/// withheld columns a restatement empties, see [`crate::withheld`].
pub(crate) fn restates_winners(
    engine: &Engine,
    table: &TableSpec,
    base: &[merge::Version],
    change: &Change,
) -> SyncResult<bool> {
    let winners = merge::winners(engine, table, base);
    if winners.len() != change.groups.len() {
        return Ok(false);
    }
    for group in &change.groups {
        let Some(winner) = winners.get(&group.group) else {
            return Ok(false);
        };
        let restated = withheld::withhold_group(
            engine,
            table,
            GroupValue {
                group: winner.group,
                hash: winner.hash,
                value: winner.value.clone(),
            },
        )?;
        if restated.hash != group.hash {
            return Ok(false);
        }
    }
    Ok(true)
}

/// How an operation of `space` sealed by a writer of `device` meets the uncovered rows it
/// changes on a replica that holds their base. Returns the indexes of the changes to skip as
/// key collisions, or `None` while the operation must wait.
///
/// A change of a row judged unrestatable, or of a row tombstoned in the base other than a
/// tombstone by a device of the founder, is skipped: a receiver without the base never
/// meets the row and applies the change alone, which the collision records. A restatable row
/// takes only an exact restatement or a tombstone from a device of the founder, and every
/// other change of it waits until the restatement lands, so no writer takes over a moved row
/// or races the baseline into divergence. Rows restated earlier in the operation count as
/// covered. `skipped` holds the changes apply skips anyway.
pub(crate) async fn admit<'c>(
    engine: &Engine,
    conn: &mut SqliteConnection,
    (space, device): (SpaceId, &str),
    changes: &'c [Change],
    skipped: &BTreeSet<(TableId, &'c str)>,
) -> SyncResult<Option<Vec<usize>>> {
    let mut uncovered = Uncovered::default();
    let mut founder: Option<bool> = None;
    let mut restated: BTreeSet<RowRef> = BTreeSet::new();
    let mut collided = Vec::new();
    for (index, change) in changes.iter().enumerate() {
        if skipped.contains(&(change.table, change.row.as_str())) {
            continue;
        }
        let row = (change.table, change.row.as_str().to_string());
        if restated.contains(&row) || !uncovered.get(conn, &row).await? {
            continue;
        }
        let founder = match founder {
            Some(known) => known,
            None => {
                if !judge(engine, conn, space).await? {
                    return Ok(None);
                }
                let known = founder_device(conn, space, device).await?;
                founder = Some(known);
                known
            }
        };
        let tombstone = change.action == ChangeAction::Tombstone;
        if merge::row_state(conn, row.0, &row.1).await? == Some(RowState::Tombstoned) {
            if !(tombstone && founder) {
                collided.push(index);
            }
            continue;
        }
        match verdict(conn, space, row.0, &row.1).await? {
            Some(Some(_)) => collided.push(index),
            Some(None) if tombstone && founder => {}
            Some(None)
                if founder
                    && change.action == ChangeAction::Create
                    && restates_exactly(engine, conn, space, change).await? =>
            {
                restated.insert(row);
            }
            Some(None) | None => return Ok(None),
        }
    }
    Ok(Some(collided))
}

impl Engine {
    /// Whether the local `device` owes the baseline of `space`: it emits the space's baseline,
    /// see [`emits`], and a live uncovered row of the space is unjudged or judged restatable,
    /// and its local delete is not captured: such a row seals its deletion instead, as
    /// [`restatements`] leaves it out.
    /// A seal emits it even when no capture is pending, so the emitter seals while this holds.
    pub async fn baseline_due(
        &self,
        conn: &mut SqliteConnection,
        space: SpaceId,
        device: &str,
    ) -> SyncResult<bool> {
        if !emits(conn, space, device).await? {
            return Ok(false);
        }
        let sql = format!(
            "SELECT EXISTS (SELECT 1 FROM sync_rows r
                WHERE r.space_id = ? AND r.state = 'live' AND {UNCOVERED}
                    AND NOT EXISTS (SELECT 1 FROM sync_baseline_verdicts b
                        WHERE b.space_id = r.space_id AND b.table_id = r.table_id
                            AND b.row_key = r.row_key AND b.reason IS NOT NULL)
                    AND NOT EXISTS (SELECT 1 FROM sync_capture k
                        WHERE k.table_id = r.table_id AND k.row_key = r.row_key
                            AND k.deleted = 1))"
        );
        Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(space.as_bytes().as_slice())
            .fetch_one(&mut *conn)
            .await?)
    }

    /// Checks that the baseline of a share of `root` out of `parent` by the person `sharer`
    /// would restate every row the share moves, before the share is proposed. Fails with
    /// [`SyncError::Unrestatable`] naming each row it could not restate: a row another person
    /// created or authored, a device row, an agent's row, and a row naming such a row. Rows
    /// that reach `parent` after this check and before the bind's cutoff are judged the same
    /// way on every replica that holds them, and left out of the space.
    pub async fn check_shareable(
        &self,
        conn: &mut SqliteConnection,
        parent: SpaceId,
        root: &ScopeRoot,
        sharer: &PersonPublicKey,
    ) -> SyncResult<()> {
        let rows = self.unrestatable_rows(conn, parent, root, sharer).await?;
        if rows.is_empty() {
            return Ok(());
        }
        Err(SyncError::Unrestatable(rows))
    }

    /// The rows a share of `root` out of `parent` by `sharer` would move that its baseline could
    /// not restate, ordered by table and key, see [`Self::check_shareable`].
    ///
    /// A removed set member the baseline leaves out is not listed, see [`REMOVED_MEMBER`].
    pub async fn unrestatable_rows(
        &self,
        conn: &mut SqliteConnection,
        parent: SpaceId,
        root: &ScopeRoot,
        sharer: &PersonPublicKey,
    ) -> SyncResult<Vec<UnrestatableRow>> {
        let moved = self.rows_under(conn, parent, root).await?;
        let verdicts =
            judge_rows(self, conn, (None, parent), sharer, moved, BTreeSet::new()).await?;
        Ok(verdicts
            .into_iter()
            .filter_map(|((table, row_key), reason)| {
                reason
                    .filter(|reason| *reason != REMOVED_MEMBER)
                    .map(|reason| UnrestatableRow {
                        table,
                        row_key,
                        reason: reason.to_string(),
                    })
            })
            .collect())
    }

    /// What the scope of `root` holds, read from the space the merge state records its root
    /// row in, so the same rows whether the scope is shared yet or not. `None` when the root
    /// row is not homed on this replica. Rows of a space founded below the scope are not
    /// counted: they live in that space. The walk reads at most [`MAX_SCOPE_CONTENTS_WALK`]
    /// rows of that space and reports [`ScopeContents::capped`] when it stopped there.
    pub async fn scope_contents(
        &self,
        conn: &mut SqliteConnection,
        root: &ScopeRoot,
    ) -> SyncResult<Option<ScopeContents>> {
        self.scope_contents_within(conn, root, MAX_SCOPE_CONTENTS_WALK)
            .await
    }

    /// [`Self::scope_contents`] with a walk of at most `walk_limit` rows of the root's space.
    pub async fn scope_contents_within(
        &self,
        conn: &mut SqliteConnection,
        root: &ScopeRoot,
        walk_limit: usize,
    ) -> SyncResult<Option<ScopeContents>> {
        let Some(space) = self.root_home(conn, root).await? else {
            return Ok(None);
        };
        let (rows, capped) = self
            .rows_under_within(conn, space, root, Some(walk_limit))
            .await?;
        let assets = self.row_assets(conn, &rows).await?;
        let mut named = Vec::with_capacity(rows.len());
        for (table, key) in rows {
            named.push((table_spec(self, table)?.name, key));
        }
        Ok(Some(ScopeContents {
            rows: named,
            assets,
            capped,
        }))
    }

    /// The live rows homed in `space` whose planned walk passes the root row of `root`, the
    /// root included, ordered by table and key. Every row of the space is walked: a share
    /// judges each row it moves.
    async fn rows_under(
        &self,
        conn: &mut SqliteConnection,
        space: SpaceId,
        root: &ScopeRoot,
    ) -> SyncResult<Vec<(i64, String)>> {
        let (rows, _) = self.rows_under_within(conn, space, root, None).await?;
        Ok(rows)
    }

    /// [`Self::rows_under`] over at most `walk_limit` rows of `space`, in table and key order,
    /// and whether rows of the space were left unwalked.
    async fn rows_under_within(
        &self,
        conn: &mut SqliteConnection,
        space: SpaceId,
        root: &ScopeRoot,
        walk_limit: Option<usize>,
    ) -> SyncResult<(Vec<(i64, String)>, bool)> {
        let Some(root_table) = bind::root_table(self, root.kind) else {
            return Err(SyncError::InvalidRequest(
                "a share of an unknown scope kind",
            ));
        };
        let root_row = (root_table, root.key.as_str().to_string());
        // One more row than the walk reads tells a capped walk from one that read everything.
        let fetch = match walk_limit {
            Some(limit) => i64::try_from(limit.saturating_add(1)).unwrap_or(i64::MAX),
            None => -1,
        };
        let mut homed: Vec<(i64, String)> = sqlx::query_as(
            "SELECT table_id, row_key FROM sync_rows WHERE space_id = ? AND state = 'live'
             ORDER BY table_id, row_key LIMIT ?",
        )
        .bind(space.as_bytes().as_slice())
        .bind(fetch)
        .fetch_all(&mut *conn)
        .await?;
        let capped = walk_limit.is_some_and(|limit| homed.len() > limit);
        if let Some(limit) = walk_limit {
            homed.truncate(limit);
        }
        let overlay = Overlay::from_changes(std::iter::empty());
        let mut under = Vec::new();
        for (table, key) in homed {
            let id = table_spec(self, table)?.id;
            let path = crate::scope::planned_path(self, conn, &overlay, id, &key).await?;
            if path.contains(&root_row) {
                under.push((table, key));
            }
        }
        Ok((under, capped))
    }
}
