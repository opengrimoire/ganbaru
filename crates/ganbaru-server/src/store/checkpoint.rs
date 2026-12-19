//! One-time checkpoint fetch grants: a space connection stores a sealed checkpoint under a
//! random locator with the digest of a fetch secret, and one connection that presents the
//! secret reads it once. Checkpoints are bounded in count and bytes across the relay and in
//! count per space. Each expires after the policy's lifetime, and opening one shortens what is
//! left of it to [`CHECKPOINT_READ_WINDOW`], so a read that stops partway frees its slot soon.

use super::{RelayStore, StoreError, StoreResult, from_sql, refuse, to_sql};
use ganbaru_sync_contracts::SpaceId;
use ganbaru_sync_network::protocol::relay::{
    RELAY_CHECKPOINT_CHUNK_BYTES, RELAY_CHECKPOINT_DIGEST_BYTES, RelayCheckpointLocator,
    RelayCheckpointSecret, RelayRefusalCode, constant_time_equal,
};
use sha2::{Digest, Sha256};
use sqlx::sqlite::SqliteConnection;
use sqlx::{Connection, Row};
use std::time::Duration;

/// Default number of checkpoints one relay holds at once.
pub const DEFAULT_MAX_CHECKPOINTS: u64 = 8;
/// Default bytes of checkpoints one relay holds at once.
pub const DEFAULT_MAX_CHECKPOINT_BYTES: u64 = 1024 * 1024 * 1024;
/// Default number of checkpoints one space holds at once, so one space cannot take every slot.
pub const DEFAULT_MAX_CHECKPOINTS_PER_SPACE: u64 = 2;
/// Default time a checkpoint waits to be read.
pub const DEFAULT_CHECKPOINT_LIFETIME: Duration = Duration::from_secs(24 * 60 * 60);
/// Time an opened checkpoint stays readable, unless it expires sooner: long enough to read a
/// checkpoint at the size cap over a slow link, short enough that an abandoned read gives its
/// per-space slot back soon.
pub const CHECKPOINT_READ_WINDOW: Duration = Duration::from_secs(15 * 60);

/// How many checkpoints a relay holds and for how long.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckpointPolicy {
    /// Checkpoints the relay holds at once; zero turns checkpoint grants off.
    pub max_checkpoints: u64,
    /// Bytes of checkpoints the relay holds at once.
    pub max_bytes: u64,
    /// Checkpoints one space holds at once.
    pub max_per_space: u64,
    /// How long a checkpoint waits to be read before the relay deletes it; an opened one lasts
    /// at most [`CHECKPOINT_READ_WINDOW`] more.
    pub lifetime: Duration,
}

impl Default for CheckpointPolicy {
    fn default() -> Self {
        Self {
            max_checkpoints: DEFAULT_MAX_CHECKPOINTS,
            max_bytes: DEFAULT_MAX_CHECKPOINT_BYTES,
            max_per_space: DEFAULT_MAX_CHECKPOINTS_PER_SPACE,
            lifetime: DEFAULT_CHECKPOINT_LIFETIME,
        }
    }
}

/// What a fetch secret opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenedCheckpoint {
    /// Bytes of the checkpoint.
    pub size: u64,
    /// SHA-256 of the checkpoint bytes.
    pub digest: [u8; RELAY_CHECKPOINT_DIGEST_BYTES],
}

/// What a checkpoint offer announces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckpointOffer {
    /// Where the checkpoint is stored.
    pub locator: RelayCheckpointLocator,
    /// Digest of the fetch secret that reads it.
    pub secret_digest: [u8; RELAY_CHECKPOINT_DIGEST_BYTES],
    /// Bytes of the checkpoint.
    pub size: u64,
    /// SHA-256 of the checkpoint bytes.
    pub digest: [u8; RELAY_CHECKPOINT_DIGEST_BYTES],
}

fn unknown_checkpoint<T>() -> StoreResult<T> {
    refuse(
        RelayRefusalCode::UnknownCheckpoint,
        "no checkpoint is waiting under this locator",
    )
}

fn checkpoint_full<T>(reason: &'static str) -> StoreResult<T> {
    refuse(RelayRefusalCode::CheckpointFull, reason)
}

fn stored_digest(bytes: &[u8]) -> StoreResult<[u8; RELAY_CHECKPOINT_DIGEST_BYTES]> {
    <[u8; RELAY_CHECKPOINT_DIGEST_BYTES]>::try_from(bytes)
        .map_err(|_| StoreError::Database(sqlx::Error::Protocol("stored checkpoint digest".into())))
}

fn chunk_bytes() -> u64 {
    u64::try_from(RELAY_CHECKPOINT_CHUNK_BYTES).unwrap_or(u64::MAX)
}

async fn delete_expired(connection: &mut SqliteConnection, now_ms: i64) -> StoreResult<()> {
    sqlx::query("DELETE FROM relay_checkpoints WHERE expires_at_ms <= ?")
        .bind(now_ms)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

async fn delete_checkpoint(
    connection: &mut SqliteConnection,
    locator: &RelayCheckpointLocator,
) -> StoreResult<()> {
    sqlx::query("DELETE FROM relay_checkpoints WHERE locator = ?")
        .bind(locator.as_bytes().as_slice())
        .execute(&mut *connection)
        .await?;
    Ok(())
}

/// SHA-256 of the stored chunks of `locator`, read one chunk at a time.
async fn digest_of_chunks(
    connection: &mut SqliteConnection,
    locator: &RelayCheckpointLocator,
    chunks: i64,
) -> StoreResult<[u8; RELAY_CHECKPOINT_DIGEST_BYTES]> {
    let mut hasher = Sha256::new();
    for index in 0..chunks {
        let data: Vec<u8> = sqlx::query_scalar(
            "SELECT data FROM relay_checkpoint_chunks WHERE locator = ? AND chunk_index = ?",
        )
        .bind(locator.as_bytes().as_slice())
        .bind(index)
        .fetch_one(&mut *connection)
        .await?;
        hasher.update(&data);
    }
    Ok(hasher.finalize().into())
}

impl RelayStore {
    /// Checkpoint limits the store applies.
    pub fn checkpoint_policy(&self) -> CheckpointPolicy {
        self.checkpoints
    }

    /// Records a checkpoint `offer` of `space` from a session authenticated at `epoch`,
    /// refusing a session below the current epoch, a locator in use, or an offer past the
    /// relay's or the space's bounds.
    pub async fn offer_checkpoint(
        &self,
        space: &SpaceId,
        epoch: u32,
        offer: &CheckpointOffer,
        now_ms: i64,
    ) -> StoreResult<()> {
        let policy = self.checkpoints;
        if policy.max_checkpoints == 0 {
            return checkpoint_full("this relay does not hold checkpoints");
        }
        let size = to_sql(offer.size, "checkpoint size is too large")?;
        let lifetime = i64::try_from(policy.lifetime.as_millis()).unwrap_or(i64::MAX);
        let mut connection = self.pool.acquire().await?;
        let mut transaction = connection.begin().await?;
        let Some(space_row) = super::space_row(&mut transaction, space).await? else {
            return refuse(RelayRefusalCode::UnknownSpace, "space is not on this relay");
        };
        // A device removed from the space may still hold an older epoch key, and must not take
        // the space's checkpoint slots.
        if epoch < space_row.current_epoch {
            return refuse(
                RelayRefusalCode::StaleEpoch,
                "the space moved to a newer epoch; authenticate at it",
            );
        }
        delete_expired(&mut transaction, now_ms).await?;
        let row = sqlx::query(
            "SELECT COUNT(*) AS count, COALESCE(SUM(size), 0) AS bytes, \
             COALESCE(SUM(space_id = ?), 0) AS in_space FROM relay_checkpoints",
        )
        .bind(space.as_bytes().as_slice())
        .fetch_one(&mut *transaction)
        .await?;
        let count = from_sql(row.try_get("count")?);
        let bytes = from_sql(row.try_get("bytes")?);
        let in_space = from_sql(row.try_get("in_space")?);
        if count >= policy.max_checkpoints {
            return checkpoint_full("the relay holds as many checkpoints as it may");
        }
        if in_space >= policy.max_per_space {
            return checkpoint_full("the space holds as many checkpoints as it may");
        }
        if bytes.saturating_add(offer.size) > policy.max_bytes {
            return checkpoint_full("the relay holds as many checkpoint bytes as it may");
        }
        let inserted = sqlx::query(
            "INSERT INTO relay_checkpoints \
             (locator, space_id, secret_digest, digest, size, expires_at_ms) \
             VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT (locator) DO NOTHING",
        )
        .bind(offer.locator.as_bytes().as_slice())
        .bind(space.as_bytes().as_slice())
        .bind(offer.secret_digest.as_slice())
        .bind(offer.digest.as_slice())
        .bind(size)
        .bind(now_ms.saturating_add(lifetime))
        .execute(&mut *transaction)
        .await?;
        if inserted.rows_affected() == 0 {
            return refuse(RelayRefusalCode::BadRequest, "checkpoint locator is in use");
        }
        transaction.commit().await?;
        Ok(())
    }

    /// Stores `data` at `offset` of the checkpoint `locator` of `space` and returns whether
    /// every byte is stored. Every chunk but the last is full, chunks arrive in order, and the
    /// last one must complete the offered digest; a mismatch deletes the checkpoint.
    pub async fn put_checkpoint_chunk(
        &self,
        space: &SpaceId,
        locator: &RelayCheckpointLocator,
        offset: u64,
        data: &[u8],
        now_ms: i64,
    ) -> StoreResult<bool> {
        let mut connection = self.pool.acquire().await?;
        let mut transaction = connection.begin().await?;
        let Some(row) = sqlx::query(
            "SELECT size, received, digest FROM relay_checkpoints \
             WHERE locator = ? AND space_id = ? AND expires_at_ms > ? AND opened = 0",
        )
        .bind(locator.as_bytes().as_slice())
        .bind(space.as_bytes().as_slice())
        .bind(now_ms)
        .fetch_optional(&mut *transaction)
        .await?
        else {
            return unknown_checkpoint();
        };
        let size = from_sql(row.try_get("size")?);
        let received = from_sql(row.try_get("received")?);
        let digest = stored_digest(&row.try_get::<Vec<u8>, _>("digest")?)?;
        if received == size {
            return refuse(RelayRefusalCode::BadRequest, "checkpoint is already stored");
        }
        if offset != received {
            return refuse(
                RelayRefusalCode::BadRequest,
                "checkpoint chunk does not start where the stored bytes end",
            );
        }
        let length = u64::try_from(data.len()).unwrap_or(u64::MAX);
        let end = received.saturating_add(length);
        if data.is_empty() || end > size || (end < size && length != chunk_bytes()) {
            return refuse(
                RelayRefusalCode::BadRequest,
                "checkpoint chunk is not a full chunk or overruns the offered size",
            );
        }
        let index = to_sql(received / chunk_bytes(), "checkpoint offset is too large")?;
        sqlx::query(
            "INSERT INTO relay_checkpoint_chunks (locator, chunk_index, data) VALUES (?, ?, ?)",
        )
        .bind(locator.as_bytes().as_slice())
        .bind(index)
        .bind(data)
        .execute(&mut *transaction)
        .await?;
        sqlx::query("UPDATE relay_checkpoints SET received = ? WHERE locator = ?")
            .bind(to_sql(end, "checkpoint offset is too large")?)
            .bind(locator.as_bytes().as_slice())
            .execute(&mut *transaction)
            .await?;
        let complete = end == size;
        if complete {
            let stored = digest_of_chunks(&mut transaction, locator, index + 1).await?;
            if !constant_time_equal(&stored, &digest) {
                drop(transaction);
                delete_checkpoint(&mut connection, locator).await?;
                return refuse(
                    RelayRefusalCode::BadRecord,
                    "checkpoint bytes do not match the offered digest",
                );
            }
        }
        transaction.commit().await?;
        Ok(complete)
    }

    /// Opens the complete checkpoint `locator` for the holder of `secret`, once. What is left of
    /// its lifetime shrinks to [`CHECKPOINT_READ_WINDOW`]. A wrong secret,
    /// an incomplete, expired, or already opened checkpoint, and a missing one get the same
    /// refusal and change nothing.
    pub async fn open_checkpoint(
        &self,
        locator: &RelayCheckpointLocator,
        secret: &RelayCheckpointSecret,
        now_ms: i64,
    ) -> StoreResult<OpenedCheckpoint> {
        if self.checkpoints.max_checkpoints == 0 {
            return unknown_checkpoint();
        }
        let mut connection = self.pool.acquire().await?;
        let mut transaction = connection.begin().await?;
        delete_expired(&mut transaction, now_ms).await?;
        let Some(row) = sqlx::query(
            "SELECT secret_digest, digest, size, received, opened FROM relay_checkpoints \
             WHERE locator = ?",
        )
        .bind(locator.as_bytes().as_slice())
        .fetch_optional(&mut *transaction)
        .await?
        else {
            return unknown_checkpoint();
        };
        let secret_digest: Vec<u8> = row.try_get("secret_digest")?;
        let size = from_sql(row.try_get("size")?);
        let received = from_sql(row.try_get("received")?);
        let opened: i64 = row.try_get("opened")?;
        let matches = constant_time_equal(&secret_digest, &secret.digest());
        if !matches || received != size || opened != 0 {
            return unknown_checkpoint();
        }
        let digest = stored_digest(&row.try_get::<Vec<u8>, _>("digest")?)?;
        let read_by = now_ms
            .saturating_add(i64::try_from(CHECKPOINT_READ_WINDOW.as_millis()).unwrap_or(i64::MAX));
        sqlx::query(
            "UPDATE relay_checkpoints SET opened = 1, expires_at_ms = MIN(expires_at_ms, ?) \
             WHERE locator = ?",
        )
        .bind(read_by)
        .bind(locator.as_bytes().as_slice())
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(OpenedCheckpoint { size, digest })
    }

    /// The chunk at `offset` of the opened checkpoint `locator`. Reading the last chunk deletes
    /// the checkpoint.
    pub async fn checkpoint_chunk(
        &self,
        locator: &RelayCheckpointLocator,
        offset: u64,
        now_ms: i64,
    ) -> StoreResult<Vec<u8>> {
        let mut connection = self.pool.acquire().await?;
        let mut transaction = connection.begin().await?;
        let Some(size) = sqlx::query_scalar::<_, i64>(
            "SELECT size FROM relay_checkpoints \
             WHERE locator = ? AND opened = 1 AND expires_at_ms > ?",
        )
        .bind(locator.as_bytes().as_slice())
        .bind(now_ms)
        .fetch_optional(&mut *transaction)
        .await?
        else {
            return unknown_checkpoint();
        };
        let size = from_sql(size);
        if offset >= size || !offset.is_multiple_of(chunk_bytes()) {
            return refuse(
                RelayRefusalCode::BadRequest,
                "checkpoint offset is not the start of a chunk",
            );
        }
        let index = to_sql(offset / chunk_bytes(), "checkpoint offset is too large")?;
        let data: Vec<u8> = sqlx::query_scalar(
            "SELECT data FROM relay_checkpoint_chunks WHERE locator = ? AND chunk_index = ?",
        )
        .bind(locator.as_bytes().as_slice())
        .bind(index)
        .fetch_optional(&mut *transaction)
        .await?
        .ok_or_else(|| StoreError::Database(sqlx::Error::Protocol("checkpoint chunk".into())))?;
        let end = offset.saturating_add(u64::try_from(data.len()).unwrap_or(u64::MAX));
        if end >= size {
            delete_checkpoint(&mut transaction, locator).await?;
        }
        transaction.commit().await?;
        Ok(data)
    }

    /// Stored checkpoints and checkpoint chunks.
    #[cfg(test)]
    pub(crate) async fn checkpoint_rows(&self) -> StoreResult<(i64, i64)> {
        let checkpoints = sqlx::query_scalar("SELECT COUNT(*) FROM relay_checkpoints")
            .fetch_one(&self.pool)
            .await?;
        let chunks = sqlx::query_scalar("SELECT COUNT(*) FROM relay_checkpoint_chunks")
            .fetch_one(&self.pool)
            .await?;
        Ok((checkpoints, chunks))
    }

    /// Deletes every checkpoint whose grant expired.
    pub(super) async fn sweep_checkpoints(&self, now_ms: i64) -> StoreResult<()> {
        let mut connection = self.pool.acquire().await?;
        delete_expired(&mut connection, now_ms).await
    }
}
