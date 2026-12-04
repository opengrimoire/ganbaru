//! Recovery entries of spaces: states that differ between replicas, or that no selected entry
//! orders, which an admin resolves.
//!
//! A key collision is a creation one space carried for a row key that lives in another space,
//! or for a row resolving through such a key, which apply skipped (see the containment rules of
//! [`crate::apply`]). Replicas that met the creations in different orders keep the row in
//! different spaces, so the entry names the one row that may differ. A superseded bind is an
//! applied bind a later chain selection dropped; its bound space stays closed, see
//! [`Engine::space_suspended`]. A denied edit is a local edit the write rules did not let the
//! local writer seal, see [`crate::enforce`]; it never left this device. An unrestatable row is a
//! row a bind moved into a shared space that its baseline may not restate, see
//! [`crate::seal::baseline`]; it stays on the devices that held it and out of the space.

use ganbaru_sync_contracts::{
    Change, RowKey, ScopeKind, ScopeRoot, Seq, SpaceId, TableId, WriterId,
};
use sqlx::{Row, SqliteConnection};

use crate::error::{SyncResult, corrupt};
use crate::{Engine, bind, log};

/// One recovery entry of a space.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum SpaceRecovery {
    /// An operation of `space` created row `row_key` of `table` although the key lived in
    /// another space here, or the row resolved through such a key; apply skipped the creation.
    KeyCollision {
        /// The space whose creation was skipped.
        space: SpaceId,
        /// Table of the row.
        table: TableId,
        /// Key of the row.
        row_key: String,
        /// Writer of the skipped creation.
        writer: WriterId,
        /// Sequence of the skipped creation.
        seq: Seq,
    },
    /// The chain selection of `space` dropped the applied bind at `revision`, which had moved
    /// the rows under `root` into `child`.
    SupersededBind {
        /// The space whose authorization log held the bind.
        space: SpaceId,
        /// Revision of the dropped entry.
        revision: u64,
        /// The bound space, closed until the bind is resolved.
        child: SpaceId,
        /// The root the bind moved.
        root: ScopeRoot,
    },
    /// The write rules of `space` denied the local writer's latest edit of row `row_key` of
    /// `table`, so it was not sealed and the domain row holds it only on this device.
    DeniedEdit {
        /// The space the edit was sealed for.
        space: SpaceId,
        /// Table of the row.
        table: TableId,
        /// Key of the row.
        row_key: String,
        /// Why the rules denied it.
        reason: String,
    },
    /// A bind moved row `row_key` of `table` into the shared `space`, and its baseline may not
    /// restate it, so the row stays on this device and never reaches the space.
    Unrestatable {
        /// The shared space the row was moved into.
        space: SpaceId,
        /// Table of the row.
        table: TableId,
        /// Key of the row.
        row_key: String,
        /// Why the baseline may not restate it.
        reason: String,
    },
}

/// Records that the write rules of `space` denied the local `change`, replacing an earlier
/// denial of the same row.
pub(crate) async fn record_denied(
    conn: &mut SqliteConnection,
    space: SpaceId,
    change: &Change,
    reason: &str,
) -> SyncResult<()> {
    sqlx::query(
        "INSERT OR REPLACE INTO sync_denied_edits (space_id, table_id, row_key, reason)
         VALUES (?, ?, ?, ?)",
    )
    .bind(space.as_bytes().as_slice())
    .bind(i64::from(change.table.0))
    .bind(change.row.as_str())
    .bind(reason)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

impl Engine {
    /// Every recovery entry of every space, ordered by kind, space, and position.
    pub async fn space_recoveries(
        &self,
        conn: &mut SqliteConnection,
    ) -> SyncResult<Vec<SpaceRecovery>> {
        let mut entries = Vec::new();
        let rows = sqlx::query(
            "SELECT space_id, table_id, row_key, writer_id, seq FROM sync_key_collisions
             ORDER BY space_id, table_id, row_key, writer_id, seq",
        )
        .fetch_all(&mut *conn)
        .await?;
        for row in rows {
            entries.push(SpaceRecovery::KeyCollision {
                space: space_id(&row.try_get::<Vec<u8>, _>(0)?)?,
                table: u16::try_from(row.try_get::<i64, _>(1)?)
                    .map(TableId)
                    .map_err(|_| corrupt("a key collision of a table id out of range"))?,
                row_key: row.try_get(2)?,
                writer: log::writer_id(&row.try_get::<Vec<u8>, _>(3)?)?,
                seq: log::stored_u64(row.try_get(4)?, "key collision sequence")?,
            });
        }
        let rows = sqlx::query(
            "SELECT space_id, revision, child_space_id, scope_kind, root_key
             FROM sync_superseded_binds ORDER BY space_id, revision, child_space_id",
        )
        .fetch_all(&mut *conn)
        .await?;
        for row in rows {
            let kind: String = row.try_get(3)?;
            let key: String = row.try_get(4)?;
            entries.push(SpaceRecovery::SupersededBind {
                space: space_id(&row.try_get::<Vec<u8>, _>(0)?)?,
                revision: log::stored_u64(row.try_get(1)?, "superseded bind revision")?,
                child: space_id(&row.try_get::<Vec<u8>, _>(2)?)?,
                root: ScopeRoot {
                    kind: ScopeKind::from_name(&kind)
                        .ok_or_else(|| corrupt("a superseded bind of an unknown scope kind"))?,
                    key: RowKey::new(key).map_err(|_| corrupt("a superseded bind root key"))?,
                },
            });
        }
        let rows = sqlx::query(
            "SELECT space_id, table_id, row_key, reason FROM sync_denied_edits
             ORDER BY space_id, table_id, row_key",
        )
        .fetch_all(&mut *conn)
        .await?;
        for row in rows {
            entries.push(SpaceRecovery::DeniedEdit {
                space: space_id(&row.try_get::<Vec<u8>, _>(0)?)?,
                table: u16::try_from(row.try_get::<i64, _>(1)?)
                    .map(TableId)
                    .map_err(|_| corrupt("a denied edit of a table id out of range"))?,
                row_key: row.try_get(2)?,
                reason: row.try_get(3)?,
            });
        }
        let rows = sqlx::query(
            "SELECT space_id, table_id, row_key, reason FROM sync_baseline_verdicts
             WHERE reason IS NOT NULL AND reason <> ?
             ORDER BY space_id, table_id, row_key",
        )
        .bind(crate::seal::baseline::REMOVED_MEMBER)
        .fetch_all(&mut *conn)
        .await?;
        for row in rows {
            entries.push(SpaceRecovery::Unrestatable {
                space: space_id(&row.try_get::<Vec<u8>, _>(0)?)?,
                table: u16::try_from(row.try_get::<i64, _>(1)?)
                    .map(TableId)
                    .map_err(|_| corrupt("an unrestatable row of a table id out of range"))?,
                row_key: row.try_get(2)?,
                reason: row.try_get(3)?,
            });
        }
        Ok(entries)
    }

    /// Whether `space` is closed: its selected log closed it, or it or a space it was carved out
    /// of is the bound space of an applied bind a later chain selection dropped. A closed space seals nothing, applies as if
    /// without a local writer, refuses row restores and late change decisions, and is not
    /// served to other devices.
    pub async fn space_suspended(
        &self,
        conn: &mut SqliteConnection,
        space: SpaceId,
    ) -> SyncResult<bool> {
        bind::suspended(conn, space).await
    }
}

fn space_id(bytes: &[u8]) -> SyncResult<SpaceId> {
    SpaceId::from_slice(bytes).ok_or_else(|| corrupt("space id length"))
}
