//! The recipient a checkpoint for a joining device is sealed to, read from the selected log.

use ganbaru_sync_contracts::EncryptionPublicKey;
use sqlx::SqliteConnection;

use crate::error::SyncResult;
use crate::{Engine, SpaceContext, log};

use super::select;

impl Engine {
    /// The encryption key a checkpoint of the space of `ctx` for `device_id` is sealed to, from
    /// the selected log alone: the device's latest device key entry, else the key its person
    /// certificate names. `None` when the log does not enroll the device, removed it, names it
    /// in a pending removal, or a contest holds it, so no caller ever picks the key.
    pub async fn checkpoint_recipient(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        device_id: &str,
    ) -> SyncResult<Option<EncryptionPublicKey>> {
        log::ensure_space(conn, ctx.space).await?;
        Ok(select(conn, ctx.space).await?.and_then(|selection| {
            if selection.held.contains(device_id) {
                return None;
            }
            selection.state.checkpoint_recipient(device_id)
        }))
    }
}
