//! Purging a shared space from a device that left it.
//!
//! The rows a space holds are the ones `sync_rows` homes in it. A purge deletes each of them
//! from its domain table through the manifest, with every owned row, while capture is off, so
//! nothing it deletes becomes an operation of any space and the remaining members keep every
//! row. It clears the merge state and local bookkeeping of those rows, then deletes the
//! space's `sync_spaces` row, which takes its log, writers, authorization records, people,
//! keys, scopes, and binds with it. The personal space is never purged, the anchor ends a
//! space by stopping sharing instead, and a space that still parents another is purged only
//! after its children.

use ganbaru_sync_contracts::TableId;
use sqlx::{Connection, SqliteConnection};

use crate::authorization::select;
use crate::error::{SyncResult, corrupt};
use crate::merge::table_param;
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
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PurgeReport {
    /// Rows the space homed, deleted from their domain tables with their owned rows.
    pub rows: usize,
    /// Rows the space homed in tables this build's manifest does not name, whose merge state
    /// was cleared without a domain delete.
    pub unknown_table_rows: usize,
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
}

impl Engine {
    /// Purges the shared space of `ctx` from this vault, on the device `own_device_id` of a
    /// person who left it, in one transaction. Capture stays off, so the purge writes no
    /// operation and every other member keeps the space's rows. A row of another space that a
    /// foreign key ties to a purged row fails the commit, and the space stays whole.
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
        if let Some(selection) = select(&mut tx, ctx.space).await?
            && selection.state.anchor_device_id() == own_device_id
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
        let homed: Vec<(i64, String)> = sqlx::query_as(
            "SELECT table_id, row_key FROM sync_rows WHERE space_id = ? ORDER BY table_id, row_key",
        )
        .bind(space)
        .fetch_all(&mut *tx)
        .await?;
        sql::begin_engine_write(&mut tx).await?;
        let mut report = PurgeReport::default();
        for (table_id, key) in &homed {
            let table = u16::try_from(*table_id)
                .map(TableId)
                .map_err(|_| corrupt("stored row table id"))?;
            match self.manifest.table(table) {
                Some(spec) => {
                    materialize::delete_row(&mut tx, spec, key).await?;
                    report.rows += 1;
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
