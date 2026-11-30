//! The authorization record lane of each space. An admin of the space stores sealed records under
//! blind ids, and a credential reads the records sealed at or below its epoch in arrival order.
//! The lane counts toward the space's stored bytes but is never trimmed: a trimmed record would
//! only be pushed again, so the lane has its own bounds and refuses a push past them.

use super::{RelayStore, StoreResult, add_stored_bytes, from_sql, refuse, space_row, to_sql};
use ganbaru_handoff::protocol::relay::{
    MAX_RELAY_AUTHORIZATION_PAGE, MAX_RELAY_AUTHORIZATION_RECORDS, RELAY_PAGE_BYTES,
    RelayRefusalCode,
};
use ganbaru_sync_contracts::{AdminPublicKey, RelayAuthorizationHeader, SpaceId};
use sqlx::{Connection, Row};

/// Default bytes of authorization records one space's lane holds.
pub const DEFAULT_MAX_AUTHORIZATION_BYTES: u64 = 16 * 1024 * 1024;

/// How much one space's authorization record lane holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuthorizationPolicy {
    /// Records one lane holds, at most [`MAX_RELAY_AUTHORIZATION_RECORDS`].
    pub max_records: u64,
    /// Bytes one lane holds.
    pub max_bytes: u64,
}

impl Default for AuthorizationPolicy {
    fn default() -> Self {
        Self {
            max_records: MAX_RELAY_AUTHORIZATION_RECORDS,
            max_bytes: DEFAULT_MAX_AUTHORIZATION_BYTES,
        }
    }
}

/// One page of a lane as a credential of some epoch reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuthorizationPage {
    /// Sealed records after the asked position, in arrival order.
    pub records: Vec<Vec<u8>>,
    /// Position of the last record of the page, or the asked position when the page is empty.
    pub cursor: u64,
    /// Highest readable position, 0 for an empty lane.
    pub head: u64,
    /// Readable records.
    pub count: u64,
    /// Whether more readable records follow the page.
    pub more: bool,
}

impl RelayStore {
    /// The store with authorization lane limits `policy` instead of the defaults.
    pub fn with_authorization_policy(mut self, policy: AuthorizationPolicy) -> Self {
        self.authorization = AuthorizationPolicy {
            max_records: policy.max_records.min(MAX_RELAY_AUTHORIZATION_RECORDS),
            ..policy
        };
        self
    }

    /// Stores `records`, sealed at the current `epoch` and pushed by `signer`, whose signature
    /// the caller verified and who must be an admin of the space. A record whose id is stored
    /// with the same bytes is kept; other bytes replace it at a new position, so a record that
    /// does not open never blocks the one its id names.
    pub async fn push_authorization(
        &self,
        space: &SpaceId,
        epoch: u32,
        signer: &AdminPublicKey,
        records: &[(RelayAuthorizationHeader, Vec<u8>)],
        now_ms: i64,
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
        let space_bytes = space.as_bytes().as_slice();
        let mut added_bytes = 0i64;
        for (header, bytes) in records {
            if header.space != *space || header.epoch != epoch {
                return refuse(
                    RelayRefusalCode::BadRecord,
                    "authorization record names another space or epoch",
                );
            }
            let stored: Option<Vec<u8>> = sqlx::query_scalar(
                "DELETE FROM relay_authorization \
                 WHERE space_id = ? AND record_id = ? AND record <> ? RETURNING record",
            )
            .bind(space_bytes)
            .bind(header.id.as_bytes().as_slice())
            .bind(bytes)
            .fetch_optional(&mut *transaction)
            .await?;
            let replaced = stored.map_or(0, |record| record.len());
            let inserted = sqlx::query(
                "INSERT INTO relay_authorization (space_id, record_id, epoch, record) \
                 VALUES (?, ?, ?, ?) ON CONFLICT (space_id, record_id) DO NOTHING",
            )
            .bind(space_bytes)
            .bind(header.id.as_bytes().as_slice())
            .bind(i64::from(epoch))
            .bind(bytes)
            .execute(&mut *transaction)
            .await?
            .rows_affected();
            if inserted > 0 {
                added_bytes += to_sql(bytes.len() as u64, "authorization record is too large")?
                    - to_sql(replaced as u64, "authorization record is too large")?;
            }
        }
        let (count, total): (i64, i64) = sqlx::query_as(
            "SELECT COUNT(*), COALESCE(SUM(length(record)), 0) FROM relay_authorization \
             WHERE space_id = ?",
        )
        .bind(space_bytes)
        .fetch_one(&mut *transaction)
        .await?;
        if from_sql(count) > self.authorization.max_records
            || from_sql(total) > self.authorization.max_bytes
        {
            return refuse(
                RelayRefusalCode::AuthorizationFull,
                "authorization lane is full",
            );
        }
        add_stored_bytes(&mut transaction, space, added_bytes).await?;
        transaction.commit().await?;
        // The pool holds one connection, which retention takes next.
        drop(connection);
        self.enforce_retention(space, now_ms).await
    }

    /// The page of the lane after `after` that a credential for `epoch` reads.
    pub async fn pull_authorization(
        &self,
        space: &SpaceId,
        epoch: u32,
        after: u64,
    ) -> StoreResult<AuthorizationPage> {
        let mut connection = self.pool.acquire().await?;
        let mut transaction = connection.begin().await?;
        let space_bytes = space.as_bytes().as_slice();
        let (head, count): (i64, i64) = sqlx::query_as(
            "SELECT COALESCE(MAX(position), 0), COUNT(*) FROM relay_authorization \
             WHERE space_id = ? AND epoch <= ?",
        )
        .bind(space_bytes)
        .bind(i64::from(epoch))
        .fetch_one(&mut *transaction)
        .await?;
        let mut page = AuthorizationPage {
            cursor: after,
            head: from_sql(head),
            count: from_sql(count),
            ..AuthorizationPage::default()
        };
        let mut total = 0usize;
        loop {
            let row = sqlx::query(
                "SELECT position, record FROM relay_authorization \
                 WHERE space_id = ? AND epoch <= ? AND position > ? ORDER BY position LIMIT 1",
            )
            .bind(space_bytes)
            .bind(i64::from(epoch))
            .bind(to_sql(page.cursor, "authorization position is too large")?)
            .fetch_optional(&mut *transaction)
            .await?;
            let Some(row) = row else {
                break;
            };
            let record: Vec<u8> = row.try_get("record")?;
            total = total.saturating_add(record.len());
            if page.records.len() >= MAX_RELAY_AUTHORIZATION_PAGE
                || (total > RELAY_PAGE_BYTES && !page.records.is_empty())
            {
                page.more = true;
                break;
            }
            page.cursor = from_sql(row.try_get("position")?);
            page.records.push(record);
        }
        Ok(page)
    }

    /// Whether a credential for `epoch` reads a record after `after`.
    pub async fn has_authorization_after(
        &self,
        space: &SpaceId,
        epoch: u32,
        after: u64,
    ) -> StoreResult<bool> {
        let mut connection = self.pool.acquire().await?;
        let found: Option<i64> = sqlx::query_scalar(
            "SELECT 1 FROM relay_authorization \
             WHERE space_id = ? AND epoch <= ? AND position > ? LIMIT 1",
        )
        .bind(space.as_bytes().as_slice())
        .bind(i64::from(epoch))
        .bind(to_sql(after, "authorization position is too large")?)
        .fetch_optional(&mut *connection)
        .await?;
        Ok(found.is_some())
    }
}
