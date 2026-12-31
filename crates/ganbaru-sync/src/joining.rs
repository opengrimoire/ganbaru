//! The join gate of a shared space a guest imported from a checkpoint.
//!
//! The device that builds a checkpoint may hold a prefix of the log that a later entry ends, so
//! an import alone never makes the space usable. The import records the head of the log it
//! committed; the space stays joining until the anchor that log names reports a head this
//! device holds that extends the imported one. While it is joining the replica gives the space
//! no writer and serves it to no device for anything but record exchange.

use crate::error::corrupt;
use crate::{Engine, SyncResult};
use ganbaru_sync_contracts::{Digest32, HeadNonce, SpaceId};
use sqlx::SqliteConnection;

/// How long a joining device waits for the answer to one nonce. A nonce drawn since gives the
/// head it names an age bound that no clock of the anchor takes part in.
pub const JOIN_NONCE_LIFETIME_MS: i64 = 24 * 60 * 60 * 1000;

/// The head of a selected authorization log: its last revision and the hash of that entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectedHead {
    /// Revision of the last selected entry.
    pub revision: u64,
    /// Hash of the entry at that revision.
    pub entry_hash: Digest32,
}

/// What a join confirmation found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinConfirmation {
    /// The reported head extends the imported one on the log this device selects; the gate is
    /// gone.
    Confirmed,
    /// The reported head is behind the imported one, or this device does not select it yet,
    /// or the imported entry left the selected chain. The space stays joining.
    NotExtended,
    /// The space is not joining here.
    NotJoining,
}

/// The selected head of `space`, or `None` while it selects no entry.
pub(crate) async fn selected_head(
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<Option<SelectedHead>> {
    let row: Option<(i64, Vec<u8>)> = sqlx::query_as(
        "SELECT revision, entry_hash FROM sync_auth_selected WHERE space_id = ?
         ORDER BY revision DESC LIMIT 1",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_optional(&mut *conn)
    .await?;
    row.map(head_from_row).transpose()
}

fn head_from_row((revision, hash): (i64, Vec<u8>)) -> SyncResult<SelectedHead> {
    Ok(SelectedHead {
        revision: u64::try_from(revision).map_err(|_| corrupt("selected revision"))?,
        entry_hash: hash
            .try_into()
            .map_err(|_| corrupt("selected entry hash length"))?,
    })
}

/// Whether the selected log of `space` holds `hash` at `revision`.
async fn selects(
    conn: &mut SqliteConnection,
    space: SpaceId,
    revision: u64,
    hash: &Digest32,
) -> SyncResult<bool> {
    let Ok(revision) = i64::try_from(revision) else {
        return Ok(false);
    };
    let found: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM sync_auth_selected
         WHERE space_id = ? AND revision = ? AND entry_hash = ?",
    )
    .bind(space.as_bytes().as_slice())
    .bind(revision)
    .bind(hash.as_slice())
    .fetch_optional(&mut *conn)
    .await?;
    Ok(found.is_some())
}

/// Records `space` as joining from the head its import committed.
pub(crate) async fn record_joining(conn: &mut SqliteConnection, space: SpaceId) -> SyncResult<()> {
    let head = selected_head(conn, space)
        .await?
        .ok_or_else(|| corrupt("an imported space selects no entry"))?;
    sqlx::query(
        "INSERT INTO sync_space_joins (space_id, revision, entry_hash) VALUES (?, ?, ?)
         ON CONFLICT (space_id) DO UPDATE
         SET revision = excluded.revision, entry_hash = excluded.entry_hash,
             head_nonce = NULL, head_nonce_at_ms = NULL",
    )
    .bind(space.as_bytes().as_slice())
    .bind(i64::try_from(head.revision).map_err(|_| corrupt("selected revision"))?)
    .bind(head.entry_hash.as_slice())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Whether `space` is joining: imported from a checkpoint and not yet confirmed.
pub(crate) async fn joining(conn: &mut SqliteConnection, space: SpaceId) -> SyncResult<bool> {
    Ok(
        sqlx::query_scalar::<_, i64>("SELECT 1 FROM sync_space_joins WHERE space_id = ?")
            .bind(space.as_bytes().as_slice())
            .fetch_optional(&mut *conn)
            .await?
            .is_some(),
    )
}

impl Engine {
    /// The head of the log the import of `space` committed while the space is joining, or
    /// `None` once it is confirmed or for a space no checkpoint brought.
    pub async fn joining_head(
        &self,
        conn: &mut SqliteConnection,
        space: SpaceId,
    ) -> SyncResult<Option<SelectedHead>> {
        let row: Option<(i64, Vec<u8>)> =
            sqlx::query_as("SELECT revision, entry_hash FROM sync_space_joins WHERE space_id = ?")
                .bind(space.as_bytes().as_slice())
                .fetch_optional(&mut *conn)
                .await?;
        row.map(head_from_row).transpose()
    }

    /// The nonce a log head this device asked for must name while `space` is joining, with none
    /// drawn yet or the drawn one past [`JOIN_NONCE_LIFETIME_MS`] as `None`. A nonce from ahead
    /// of the clock is past it too.
    pub async fn join_nonce(
        &self,
        conn: &mut SqliteConnection,
        space: SpaceId,
        now_ms: i64,
    ) -> SyncResult<Option<HeadNonce>> {
        let row: Option<(Vec<u8>, i64)> = sqlx::query_as(
            "SELECT head_nonce, head_nonce_at_ms FROM sync_space_joins
             WHERE space_id = ? AND head_nonce IS NOT NULL",
        )
        .bind(space.as_bytes().as_slice())
        .fetch_optional(&mut *conn)
        .await?;
        let Some((nonce, drawn)) = row else {
            return Ok(None);
        };
        if drawn > now_ms || now_ms.saturating_sub(drawn) >= JOIN_NONCE_LIFETIME_MS {
            return Ok(None);
        }
        let nonce = nonce.try_into().map_err(|_| corrupt("join nonce length"))?;
        Ok(Some(HeadNonce::from_bytes(nonce)))
    }

    /// [`Engine::join_nonce`], drawing and storing a new one when none is usable. `None` for a
    /// space that is not joining. The confirmation deletes the nonce, so it serves one join.
    pub async fn draw_join_nonce(
        &self,
        conn: &mut SqliteConnection,
        space: SpaceId,
        now_ms: i64,
    ) -> SyncResult<Option<HeadNonce>> {
        if let Some(nonce) = self.join_nonce(conn, space, now_ms).await? {
            return Ok(Some(nonce));
        }
        let nonce = HeadNonce::generate().map_err(|error| corrupt(error.to_string()))?;
        let stored = sqlx::query(
            "UPDATE sync_space_joins SET head_nonce = ?, head_nonce_at_ms = ? WHERE space_id = ?",
        )
        .bind(nonce.as_bytes().as_slice())
        .bind(now_ms)
        .bind(space.as_bytes().as_slice())
        .execute(&mut *conn)
        .await?;
        Ok((stored.rows_affected() == 1).then_some(nonce))
    }

    /// The selected head of `space`, or `None` while it selects no entry.
    pub async fn selected_head(
        &self,
        conn: &mut SqliteConnection,
        space: SpaceId,
    ) -> SyncResult<Option<SelectedHead>> {
        selected_head(conn, space).await
    }

    /// Whether the log this device selects for `space` holds `head`. A device that joins again
    /// over the confirmed copy of an earlier join checks the head its anchor reported with this,
    /// since that copy has no gate left for [`Engine::confirm_join`] to lift.
    pub async fn selects_head(
        &self,
        conn: &mut SqliteConnection,
        space: SpaceId,
        head: &SelectedHead,
    ) -> SyncResult<bool> {
        selects(conn, space, head.revision, &head.entry_hash).await
    }

    /// Confirms the join of `space` once the head `reported` by the anchor the imported log
    /// names extends the imported head: this device selects `reported`, at a revision no lower
    /// than the imported one, and still selects the imported entry at its revision, so both lie
    /// on one chain. The caller runs this in the transaction that records the join as joined.
    pub async fn confirm_join(
        &self,
        conn: &mut SqliteConnection,
        space: SpaceId,
        reported: &SelectedHead,
    ) -> SyncResult<JoinConfirmation> {
        let Some(imported) = self.joining_head(conn, space).await? else {
            return Ok(JoinConfirmation::NotJoining);
        };
        if reported.revision < imported.revision
            || !selects(conn, space, imported.revision, &imported.entry_hash).await?
            || !selects(conn, space, reported.revision, &reported.entry_hash).await?
        {
            return Ok(JoinConfirmation::NotExtended);
        }
        sqlx::query("DELETE FROM sync_space_joins WHERE space_id = ?")
            .bind(space.as_bytes().as_slice())
            .execute(&mut *conn)
            .await?;
        Ok(JoinConfirmation::Confirmed)
    }
}
