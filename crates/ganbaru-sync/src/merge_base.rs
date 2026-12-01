//! Retained merge bases: superseded versions of the groups [`Manifest::retains_bases`] names,
//! kept on this device so concurrent versions can be merged against what they started from.
//!
//! The retained set is bounded per row and group and per space. Every version it drops to stay
//! within those bounds advances the row and group's evicted frontier, so a reader can tell a
//! complete history from one a base may be missing from. Only versions of writers of the row's
//! home space are retained, so every member of the space can hold the same ones.
//!
//! Rolling back operations removes their retained versions and leaves the frontier, which can
//! only make a reader find no base.
//!
//! [`Manifest::retains_bases`]: crate::manifest::Manifest::retains_bases

use ganbaru_sync_contracts::{GroupId, SpaceId, TableId, Value};
use sqlx::SqliteConnection;

use crate::error::{SyncResult, corrupt};
use crate::log::{self, seq_i64};
use crate::merge::{Stored, table_param};

/// Versions retained per row and group at most.
pub(crate) const VERSIONS_PER_GROUP: i64 = 8;

/// Bytes the retained versions of one space are charged at most.
pub(crate) const BYTES_PER_SPACE: i64 = 4 * 1024 * 1024;

/// Bytes a retained version is charged besides its value, which also bounds how many a space
/// holds.
pub(crate) const VERSION_OVERHEAD_BYTES: i64 = 512;

/// Retains `stored` with `value`, a version the operations of `space` superseded, and evicts
/// the oldest retained versions past the caps. A row homed in another space retains nothing.
pub(crate) async fn retain(
    conn: &mut SqliteConnection,
    space: SpaceId,
    table: TableId,
    key: &str,
    stored: &Stored,
    value: &Value,
) -> SyncResult<()> {
    let encoded = value.encode();
    let bytes =
        i64::try_from(encoded.len()).map_err(|_| corrupt("a version value length out of range"))?;
    let retained = sqlx::query(
        "INSERT INTO sync_merge_bases
            (table_id, row_key, group_id, writer_id, seq, space_id, clock, value_hash,
             value_bytes, value)
         SELECT table_id, row_key, ?, ?, ?, space_id, ?, ?, ?, ?
         FROM sync_rows WHERE table_id = ? AND row_key = ? AND space_id = ?
         ON CONFLICT DO NOTHING",
    )
    .bind(i64::from(stored.group.get()))
    .bind(stored.writer.as_bytes().as_slice())
    .bind(seq_i64(stored.seq)?)
    .bind(log::clamp_ms(stored.clock.as_u64()))
    .bind(stored.hash.as_slice())
    .bind(bytes)
    .bind(encoded)
    .bind(table_param(table))
    .bind(key)
    .bind(space.as_bytes().as_slice())
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if retained == 0 {
        return Ok(());
    }
    trim_group(conn, table, key, stored.group).await?;
    trim_space(conn, space).await
}

/// Evicts the oldest versions of a row and group past [`VERSIONS_PER_GROUP`].
async fn trim_group(
    conn: &mut SqliteConnection,
    table: TableId,
    key: &str,
    group: GroupId,
) -> SyncResult<()> {
    let past: Vec<i64> = sqlx::query_scalar(
        "SELECT retained_order FROM sync_merge_bases
         WHERE table_id = ? AND row_key = ? AND group_id = ?
         ORDER BY retained_order DESC LIMIT -1 OFFSET ?",
    )
    .bind(table_param(table))
    .bind(key)
    .bind(i64::from(group.get()))
    .bind(VERSIONS_PER_GROUP)
    .fetch_all(&mut *conn)
    .await?;
    for order in past {
        evict(conn, order).await?;
    }
    Ok(())
}

/// Evicts the oldest versions of a space past [`BYTES_PER_SPACE`].
async fn trim_space(conn: &mut SqliteConnection, space: SpaceId) -> SyncResult<()> {
    let mut charged: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(value_bytes + ?), 0) FROM sync_merge_bases WHERE space_id = ?",
    )
    .bind(VERSION_OVERHEAD_BYTES)
    .bind(space.as_bytes().as_slice())
    .fetch_one(&mut *conn)
    .await?;
    while charged > BYTES_PER_SPACE {
        let (order, bytes): (i64, i64) = sqlx::query_as(
            "SELECT retained_order, value_bytes FROM sync_merge_bases
             WHERE space_id = ? ORDER BY retained_order LIMIT 1",
        )
        .bind(space.as_bytes().as_slice())
        .fetch_one(&mut *conn)
        .await?;
        evict(conn, order).await?;
        charged -= bytes + VERSION_OVERHEAD_BYTES;
    }
    Ok(())
}

/// Drops a retained version and advances the evicted frontier of its row and group past it.
async fn evict(conn: &mut SqliteConnection, order: i64) -> SyncResult<()> {
    sqlx::query(
        "INSERT INTO sync_merge_base_frontier (table_id, row_key, group_id, writer_id, seq)
         SELECT table_id, row_key, group_id, writer_id, seq
         FROM sync_merge_bases WHERE retained_order = ?
         ON CONFLICT (table_id, row_key, group_id, writer_id)
            DO UPDATE SET seq = MAX(seq, excluded.seq)",
    )
    .bind(order)
    .execute(&mut *conn)
    .await?;
    sqlx::query("DELETE FROM sync_merge_bases WHERE retained_order = ?")
        .bind(order)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Forgets the retained versions and the evicted frontier of a row a bind moves to another
/// space, whose writers start from its restated values.
pub(crate) async fn clear_row(
    conn: &mut SqliteConnection,
    table: TableId,
    key: &str,
) -> SyncResult<()> {
    for retention in ["sync_merge_bases", "sync_merge_base_frontier"] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM {retention} WHERE table_id = ? AND row_key = ?"
        )))
        .bind(table_param(table))
        .bind(key)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}
