//! Purging a shared space from a device that left it.
//!
//! The rows a space holds are the ones `sync_rows` homes in it. A purge deletes each of them
//! from its domain table through the manifest, with every owned row, while capture is off, so
//! nothing it deletes becomes an operation of any space and the remaining members keep every
//! row. It clears the merge state and local bookkeeping of those rows, then deletes the
//! space's `sync_spaces` row, which takes its log, writers, authorization records, people,
//! keys, scopes, and binds with it. The personal space is never purged, the anchor ends a
//! space by stopping sharing instead, apart from a Chat channel whose owner left the project,
//! which its admins take over, and a space that still parents another is purged only
//! after its children.
//!
//! A domain foreign key into a purged row would cascade or clear a row the space does not
//! home, a change no operation records. Rows of personal tables that would cascade, such as a
//! person's read cursors and scheduled messages for a conversation of the space, are deleted
//! first as ordinary captured edits of the personal space, so the person's other devices drop
//! them too. The purge refuses while any other such row exists, naming its table; the caller
//! clears those references as ordinary captured edits and purges again.
//! Edits of the space's rows not sealed yet, and its rows offered for recovery, are discarded
//! with the space today and counted in the report.

use std::collections::BTreeSet;

use ganbaru_sync_contracts::TableId;
use sqlx::{Connection, SqliteConnection};

use crate::authorization::{orphaned_channel, select};
use crate::error::{SyncResult, corrupt};
use crate::manifest::scopes::ScopeRule;
use crate::manifest::{Manifest, OnDelete};
use crate::merge::table_param;
use crate::sql::ident;
use crate::{Engine, SpaceContext, log, materialize, sql};

/// Local bookkeeping keyed by row, without a space column or a cascade from `sync_rows`.
const ROW_BOOKKEEPING: [&str; 11] = [
    "sync_version_refs",
    "sync_version_assets",
    "sync_register_versions",
    "sync_tombstones",
    "sync_displaced_versions",
    "sync_capture",
    "sync_late_changes",
    "sync_refused_rows",
    "sync_stale_rows",
    "sync_restated_groups",
    "sync_unique_classes",
];

/// What a purge removed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PurgeReport {
    /// Rows the space homed, deleted from their domain tables with their owned rows.
    pub rows: usize,
    /// Rows the space homed in tables this build's manifest does not name, whose merge state
    /// was cleared without a domain delete.
    pub unknown_table_rows: usize,
    /// Homed rows that held local edits not sealed yet, discarded with the space.
    pub unsealed_rows: usize,
    /// Homed rows offered for recovery, discarded with the space.
    pub recovery_rows: usize,
    /// Rows of personal tables that referenced a homed row through a cascading foreign key,
    /// deleted as captured edits of the personal space.
    pub cleared_personal_rows: usize,
    /// Domain tables the purge deleted rows of.
    pub tables: BTreeSet<&'static str>,
}

/// Why a space is not purged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PurgeRefusal {
    /// The space is the vault's personal space, which is never purged.
    Personal,
    /// The local device anchors the space; its owner stops sharing instead.
    Anchor,
    /// Another space names the space as its parent; that space is purged first.
    HasChildren,
    /// A row of the named domain table that the space does not home references a row it
    /// homes, so the purge would cascade into it or clear it without an operation.
    ReferencedFrom(&'static str),
}

/// A domain foreign key column into a replicated table, with the row that homes the child.
struct Inbound {
    /// Table holding the column.
    table: &'static str,
    /// Referencing column.
    column: &'static str,
    /// Referenced replicated table.
    target: TableId,
    /// Replicated table whose `sync_rows` entry homes the child row.
    home: TableId,
    /// Column of the child holding the homing row's key.
    home_column: &'static str,
    /// Whether deleting the referenced row deletes the child through the domain foreign key.
    cascades: bool,
}

/// Every domain foreign key into a replicated table, as the manifest pins it to the schema:
/// group references, key parents, and references of owned rows, which are homed by their
/// owner row. Local tables are device state and are left to their own foreign keys.
fn inbound_references(manifest: &Manifest) -> Vec<Inbound> {
    let mut inbound = Vec::new();
    for spec in manifest.tables {
        for (_, _, reference) in spec.references() {
            inbound.push(Inbound {
                table: spec.name,
                column: reference.column,
                target: reference.table,
                home: spec.id,
                home_column: spec.key_column,
                cascades: reference.on_delete == OnDelete::Cascade,
            });
        }
        if let Some(parent) = spec.key_parent {
            inbound.push(Inbound {
                table: spec.name,
                column: spec.key_column,
                target: parent,
                home: spec.id,
                home_column: spec.key_column,
                cascades: true,
            });
        }
        for (_, owned) in spec.owned_children() {
            for reference in owned.references {
                inbound.push(Inbound {
                    table: owned.table,
                    column: reference.column,
                    target: reference.table,
                    home: spec.id,
                    home_column: owned.parent_column,
                    cascades: true,
                });
            }
        }
    }
    inbound
}

/// The first domain table holding a row outside `space`, or not homed at all, that references
/// a row `space` homes.
async fn referenced_from(
    conn: &mut SqliteConnection,
    manifest: &Manifest,
    space: &[u8],
) -> SyncResult<Option<&'static str>> {
    for inbound in inbound_references(manifest) {
        let outside: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT EXISTS (
                 SELECT 1 FROM {table} AS child
                 WHERE child.{column} IN (
                         SELECT row_key FROM sync_rows WHERE space_id = ?1 AND table_id = ?2)
                     AND NOT EXISTS (
                         SELECT 1 FROM sync_rows AS home
                         WHERE home.table_id = ?3 AND home.row_key = child.{home_column}
                             AND home.space_id = ?1))",
            table = ident(inbound.table),
            column = ident(inbound.column),
            home_column = ident(inbound.home_column),
        )))
        .bind(space)
        .bind(table_param(inbound.target))
        .bind(table_param(inbound.home))
        .fetch_one(&mut *conn)
        .await?;
        if outside {
            return Ok(Some(inbound.table));
        }
    }
    Ok(None)
}

/// Whether every row of `table` lives in the personal space.
fn always_personal(manifest: &Manifest, table: TableId) -> bool {
    manifest
        .scope(table)
        .is_some_and(|scope| scope.rule == ScopeRule::Personal)
}

/// Deletes, with capture on, the rows of personal tables that reference a row `space` homes
/// through a cascading foreign key, and returns how many it deleted. Each delete is an ordinary
/// edit of the personal space; rows it cascades into are captured alike.
async fn clear_personal_cascades(
    conn: &mut SqliteConnection,
    manifest: &Manifest,
    space: &[u8],
) -> SyncResult<usize> {
    let mut cleared = 0_usize;
    for inbound in inbound_references(manifest) {
        if !inbound.cascades || !always_personal(manifest, inbound.home) {
            continue;
        }
        let deleted = sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM {table} WHERE {column} IN (
                 SELECT row_key FROM sync_rows WHERE space_id = ?1 AND table_id = ?2)",
            table = ident(inbound.table),
            column = ident(inbound.column),
        )))
        .bind(space)
        .bind(table_param(inbound.target))
        .execute(&mut *conn)
        .await?
        .rows_affected();
        cleared += usize::try_from(deleted).map_err(|_| corrupt("cleared row count"))?;
    }
    Ok(cleared)
}

impl Engine {
    /// Purges the shared space of `ctx` from this vault, on the device `own_device_id` of a
    /// person who left it, in one transaction. Capture stays off, so the purge writes no
    /// operation and every other member keeps the space's rows. Personal rows that would cascade
    /// from a purged row are deleted first as captured edits. While any other row the space does
    /// not home references a row it homes, the purge is refused and the space stays whole.
    pub async fn purge_space(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        own_device_id: &str,
    ) -> SyncResult<Result<PurgeReport, PurgeRefusal>> {
        let mut tx = conn.begin().await?;
        log::ensure_space(&mut tx, ctx.space).await?;
        let space = ctx.space.as_bytes().as_slice();
        let kind: String = sqlx::query_scalar("SELECT kind FROM sync_spaces WHERE space_id = ?")
            .bind(space)
            .fetch_one(&mut *tx)
            .await?;
        if kind != "shared" {
            return Ok(Err(PurgeRefusal::Personal));
        }
        // The anchor's device of a Chat channel whose owner left the project holds no authority
        // there any more: the channel's admins take the anchor from their own replicas.
        if let Some(selection) = select(&mut tx, ctx.space).await?
            && selection.state.anchor_device_id() == own_device_id
            && !orphaned_channel(&mut tx, ctx.space).await?
        {
            return Ok(Err(PurgeRefusal::Anchor));
        }
        let children: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM sync_spaces WHERE parent_space_id = ?")
                .bind(space)
                .fetch_one(&mut *tx)
                .await?;
        if children > 0 {
            return Ok(Err(PurgeRefusal::HasChildren));
        }
        let cleared = clear_personal_cascades(&mut tx, self.manifest, space).await?;
        if let Some(table) = referenced_from(&mut tx, self.manifest, space).await? {
            return Ok(Err(PurgeRefusal::ReferencedFrom(table)));
        }
        let (unsealed, recovery): (i64, i64) = sqlx::query_as(
            "SELECT
                 (SELECT COUNT(*) FROM sync_rows AS homed
                  WHERE homed.space_id = ?1 AND EXISTS (
                      SELECT 1 FROM sync_capture AS capture
                      WHERE capture.table_id = homed.table_id
                          AND capture.row_key = homed.row_key)),
                 (SELECT COUNT(*) FROM sync_rows WHERE space_id = ?1 AND recovery = 1)",
        )
        .bind(space)
        .fetch_one(&mut *tx)
        .await?;
        let homed: Vec<(i64, String)> = sqlx::query_as(
            "SELECT table_id, row_key FROM sync_rows WHERE space_id = ? ORDER BY table_id, row_key",
        )
        .bind(space)
        .fetch_all(&mut *tx)
        .await?;
        sql::begin_engine_write(&mut tx).await?;
        let mut report = PurgeReport {
            unsealed_rows: usize::try_from(unsealed).map_err(|_| corrupt("unsealed row count"))?,
            recovery_rows: usize::try_from(recovery).map_err(|_| corrupt("recovery row count"))?,
            cleared_personal_rows: cleared,
            ..PurgeReport::default()
        };
        for (table_id, key) in &homed {
            let table = u16::try_from(*table_id)
                .map(TableId)
                .map_err(|_| corrupt("stored row table id"))?;
            match self.manifest.table(table) {
                Some(spec) => {
                    materialize::delete_row(&mut tx, spec, key).await?;
                    report.rows += 1;
                    report.tables.insert(spec.name);
                }
                None => report.unknown_table_rows += 1,
            }
            for bookkeeping in ROW_BOOKKEEPING {
                sqlx::query(sqlx::AssertSqlSafe(format!(
                    "DELETE FROM {bookkeeping} WHERE table_id = ? AND row_key = ?"
                )))
                .bind(table_param(table))
                .bind(key)
                .execute(&mut *tx)
                .await?;
            }
        }
        sqlx::query("DELETE FROM sync_spaces WHERE space_id = ?")
            .bind(space)
            .execute(&mut *tx)
            .await?;
        sql::set_applying(&mut tx, false).await?;
        tx.commit().await?;
        Ok(Ok(report))
    }
}
