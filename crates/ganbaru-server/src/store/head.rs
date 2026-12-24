//! The signed log heads of each space. An admin of the space stores the sealed answer to one
//! joining device's request under its blind id, and a credential of the current epoch fetches it
//! by that id. A space keeps a fixed number of heads: past it the oldest go, and a device whose
//! answer went asks again.

use super::{RelayStore, StoreResult, refuse, space_row};
use ganbaru_sync_contracts::{AdminPublicKey, RelayHeadHeader, RelayHeadId, SpaceId};
use ganbaru_sync_network::protocol::relay::RelayRefusalCode;
use sqlx::Connection;

/// Heads one space keeps.
pub const MAX_RELAY_HEADS: u32 = 64;

impl RelayStore {
    /// Stores the head `record`, sealed at the current `epoch` and put by `signer`, whose
    /// signature the caller verified and who must be an admin of the space. It replaces the head
    /// under the same id.
    pub async fn put_head(
        &self,
        space: &SpaceId,
        epoch: u32,
        signer: &AdminPublicKey,
        header: &RelayHeadHeader,
        record: &[u8],
    ) -> StoreResult<()> {
        let mut connection = self.pool.acquire().await?;
        let mut transaction = connection.begin().await?;
        let Some(row) = space_row(&mut transaction, space).await? else {
            return refuse(RelayRefusalCode::UnknownSpace, "space is not on this relay");
        };
        if epoch != row.current_epoch {
            return refuse(RelayRefusalCode::StaleEpoch, "a newer epoch is current");
        }
        if !row.admins.contains(signer) {
            return refuse(RelayRefusalCode::AdminSignature, "signer is not an admin");
        }
        if header.space != *space || header.epoch != epoch {
            return refuse(
                RelayRefusalCode::BadRecord,
                "head names another space or epoch",
            );
        }
        let space_bytes = space.as_bytes().as_slice();
        sqlx::query(
            "INSERT OR REPLACE INTO relay_heads (space_id, head_id, record) VALUES (?, ?, ?)",
        )
        .bind(space_bytes)
        .bind(header.id.as_bytes().as_slice())
        .bind(record)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "DELETE FROM relay_heads WHERE space_id = ?1 AND position NOT IN ( \
                 SELECT position FROM relay_heads WHERE space_id = ?1 \
                 ORDER BY position DESC LIMIT ?2)",
        )
        .bind(space_bytes)
        .bind(i64::from(MAX_RELAY_HEADS))
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(())
    }

    /// The head of `space` under `id`, for a credential of the current epoch.
    pub async fn head(
        &self,
        space: &SpaceId,
        epoch: u32,
        id: &RelayHeadId,
    ) -> StoreResult<Vec<u8>> {
        let mut connection = self.pool.acquire().await?;
        let mut transaction = connection.begin().await?;
        let Some(row) = space_row(&mut transaction, space).await? else {
            return refuse(RelayRefusalCode::UnknownSpace, "space is not on this relay");
        };
        if epoch != row.current_epoch {
            return refuse(RelayRefusalCode::StaleEpoch, "a newer epoch is current");
        }
        let record: Option<Vec<u8>> =
            sqlx::query_scalar("SELECT record FROM relay_heads WHERE space_id = ? AND head_id = ?")
                .bind(space.as_bytes().as_slice())
                .bind(id.as_bytes().as_slice())
                .fetch_optional(&mut *transaction)
                .await?;
        match record {
            Some(record) => Ok(record),
            None => refuse(RelayRefusalCode::NotFound, "head is not on this relay"),
        }
    }
}
