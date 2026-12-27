//! What a credential of an epoch may do. A credential below the current epoch reads no content
//! and writes nothing: for a bounded window after the next epoch registered it reads that epoch's
//! key epoch entry, from which a device the rotation kept opens its own envelope, and afterwards,
//! or once an admin revokes it, it does not authenticate.

use super::{EpochPage, RelayStore, StoreResult, epoch_from_sql, refuse, space_row};
use ganbaru_sync_contracts::SpaceId;
use ganbaru_sync_network::protocol::relay::RelayRefusalCode;
use sqlx::sqlite::SqliteConnection;
use std::time::Duration;

/// Default time a credential of an epoch stays good for reading the next epoch's entry.
pub const DEFAULT_CATCH_UP_WINDOW: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// Longest catch-up window a relay accepts.
pub const MAX_CATCH_UP_WINDOW: Duration = Duration::from_secs(365 * 24 * 60 * 60);

/// Most bytes of key epoch entries a space keeps: 16 of the largest size. The entries of ended
/// windows are dropped, so this bounds the ones registered within one window.
pub const MAX_SPACE_EPOCH_ENTRY_BYTES: i64 = 8 * 1024 * 1024;

/// How long a credential outlives its epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EpochPolicy {
    /// Time after the next epoch registered in which a credential reads that epoch's entry. Zero
    /// closes an epoch as the next one registers.
    pub catch_up_window: Duration,
}

impl Default for EpochPolicy {
    fn default() -> Self {
        Self {
            catch_up_window: DEFAULT_CATCH_UP_WINDOW,
        }
    }
}

/// What a credential of an epoch may do now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EpochStanding {
    /// Everything a device of the space does.
    Current,
    /// Reading the entry of the next epoch.
    CatchUp,
    /// Nothing.
    Closed,
}

impl RelayStore {
    /// The store with the catch-up window of `policy` instead of the default.
    pub fn with_epoch_policy(mut self, policy: EpochPolicy) -> Self {
        self.epochs = policy;
        self
    }

    /// What a credential for `epoch` of `space` may do at `now_ms`. An epoch the window closed
    /// stays closed when the clock goes back, and a clock before the next registration closes it
    /// until the clock passes that time.
    pub async fn standing(
        &self,
        space: &SpaceId,
        epoch: u32,
        now_ms: i64,
    ) -> StoreResult<EpochStanding> {
        let mut connection = self.pool.acquire().await?;
        self.standing_in(&mut connection, space, epoch, now_ms)
            .await
    }

    async fn standing_in(
        &self,
        connection: &mut SqliteConnection,
        space: &SpaceId,
        epoch: u32,
        now_ms: i64,
    ) -> StoreResult<EpochStanding> {
        let Some(row) = space_row(connection, space).await? else {
            return refuse(RelayRefusalCode::UnknownSpace, "space is not on this relay");
        };
        if epoch == row.current_epoch {
            return Ok(EpochStanding::Current);
        }
        if epoch > row.current_epoch || epoch <= row.closed_through {
            return Ok(EpochStanding::Closed);
        }
        let registered: Option<i64> = sqlx::query_scalar(
            "SELECT registered_at_ms FROM relay_epochs WHERE space_id = ? AND epoch = ?",
        )
        .bind(space.as_bytes().as_slice())
        .bind(i64::from(epoch) + 1)
        .fetch_optional(&mut *connection)
        .await?;
        let Some(registered) = registered else {
            return Ok(EpochStanding::Closed);
        };
        if now_ms >= registered.saturating_add(self.window_ms()) {
            close_through(connection, space, epoch).await?;
            return Ok(EpochStanding::Closed);
        }
        Ok(if now_ms < registered {
            EpochStanding::Closed
        } else {
            EpochStanding::CatchUp
        })
    }

    /// The page a credential for `epoch`, which is catching up, reads after `after`: the entry of
    /// the next epoch alone, reported as the newest.
    pub async fn catch_up_entry(
        &self,
        space: &SpaceId,
        epoch: u32,
        after: u32,
    ) -> StoreResult<EpochPage> {
        let next = epoch.saturating_add(1);
        let entry: Option<Vec<u8>> = sqlx::query_scalar(
            "SELECT entry FROM relay_epochs \
             WHERE space_id = ? AND epoch = ? AND epoch > ? AND entry IS NOT NULL",
        )
        .bind(space.as_bytes().as_slice())
        .bind(i64::from(next))
        .bind(i64::from(after))
        .fetch_optional(&self.pool)
        .await?;
        Ok(EpochPage {
            current_epoch: next,
            entries: entry.into_iter().map(|entry| (next, entry)).collect(),
            more: false,
        })
    }

    /// Closes every epoch of `space` whose catch-up window ended by `now_ms`, and drops the
    /// entries only those epochs read.
    pub(super) async fn close_ended_epochs(&self, space: &SpaceId, now_ms: i64) -> StoreResult<()> {
        let mut connection = self.pool.acquire().await?;
        self.close_ended_epochs_in(&mut connection, space, now_ms)
            .await
    }

    /// [`Self::close_ended_epochs`] on `connection`.
    pub(super) async fn close_ended_epochs_in(
        &self,
        connection: &mut SqliteConnection,
        space: &SpaceId,
        now_ms: i64,
    ) -> StoreResult<()> {
        let ended: Option<i64> = sqlx::query_scalar(
            "SELECT MAX(epoch) - 1 FROM relay_epochs WHERE space_id = ? AND epoch > 1 \
             AND registered_at_ms <= ?",
        )
        .bind(space.as_bytes().as_slice())
        .bind(now_ms.saturating_sub(self.window_ms()))
        .fetch_one(&mut *connection)
        .await?;
        if let Some(ended) = ended {
            close_through(connection, space, epoch_from_sql(ended)).await?;
        }
        drop_unread_entries(connection, space).await
    }

    fn window_ms(&self) -> i64 {
        i64::try_from(self.epochs.catch_up_window.as_millis()).unwrap_or(i64::MAX)
    }
}

/// Drops the entries of `space` that no credential reads: those of epochs before the current one
/// whose previous epoch is closed. The current entry stays, because the anchor compares it with
/// its own. The access keys stay.
async fn drop_unread_entries(
    connection: &mut SqliteConnection,
    space: &SpaceId,
) -> StoreResult<()> {
    sqlx::query(
        "UPDATE relay_epochs SET entry = NULL \
         WHERE space_id = ?1 AND entry IS NOT NULL \
           AND epoch < (SELECT current_epoch FROM relay_spaces WHERE space_id = ?1) \
           AND epoch <= (SELECT closed_through FROM relay_spaces WHERE space_id = ?1) + 1",
    )
    .bind(space.as_bytes().as_slice())
    .execute(&mut *connection)
    .await?;
    Ok(())
}

/// Refuses when the entries of `space` take more than [`MAX_SPACE_EPOCH_ENTRY_BYTES`].
pub(super) async fn require_entry_room(
    connection: &mut SqliteConnection,
    space: &SpaceId,
) -> StoreResult<()> {
    let stored: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(length(entry)), 0) FROM relay_epochs WHERE space_id = ?",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_one(&mut *connection)
    .await?;
    if stored > MAX_SPACE_EPOCH_ENTRY_BYTES {
        return refuse(
            RelayRefusalCode::AuthorizationFull,
            "key epoch entries are full",
        );
    }
    Ok(())
}

async fn close_through(
    connection: &mut SqliteConnection,
    space: &SpaceId,
    epoch: u32,
) -> StoreResult<()> {
    sqlx::query(
        "UPDATE relay_spaces SET closed_through = MAX(closed_through, ?) WHERE space_id = ?",
    )
    .bind(i64::from(epoch))
    .bind(space.as_bytes().as_slice())
    .execute(&mut *connection)
    .await?;
    Ok(())
}
