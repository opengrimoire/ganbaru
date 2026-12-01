//! Relay checkpoint uploads for joining devices: the collaboration pass asks for one when an
//! invitee's enrolled device cannot fetch its checkpoint from the anchor, and the space pass of
//! the invitation's space builds the checkpoint and uploads it to the relay the space names.

use super::host::SyncHost;
use super::relay_pass::relay_target;
use super::{RuntimeState, Session, acquire, blocking};
use crate::checkpoint::{JoinerCheckpointRefusal, joiner_checkpoint};
use crate::records::RecordExchange;
use crate::relay::{
    METERED_MAX_ASSET_BYTES, ProposalRole, RelayCheckpoint, RelayLimits, RelaySession,
};
use crate::writer::ActiveWriter;
use ganbaru_sync_contracts::SpaceId;
use std::collections::BTreeSet;
use tokio::sync::oneshot;

/// Where the outcome of one checkpoint upload goes: the uploaded checkpoint, or why none was
/// uploaded.
pub type CheckpointUploadOutcome = Result<RelayCheckpoint, String>;

/// A request to upload the checkpoint of the joining device `device_id` in `space`.
pub(super) struct CheckpointUploadRequest {
    pub(super) space: SpaceId,
    pub(super) device_id: String,
    pub(super) reply: oneshot::Sender<CheckpointUploadOutcome>,
}

impl RuntimeState {
    /// Queues an upload of the checkpoint of `device_id`, a device the log of `space` enrolls,
    /// to the relay the space names, and wakes the service. The answer arrives once the pass of
    /// `space` runs; a space this device does not hold answers with an error.
    pub fn request_checkpoint_upload(
        &self,
        space: SpaceId,
        device_id: String,
    ) -> Result<oneshot::Receiver<CheckpointUploadOutcome>, String> {
        let (reply, receiver) = oneshot::channel();
        self.checkpoint_uploads
            .lock()
            .map_err(|_| "sync checkpoint upload lock is unavailable".to_string())?
            .push(CheckpointUploadRequest {
                space,
                device_id,
                reply,
            });
        self.now.notify_one();
        Ok(receiver)
    }

    /// Takes the queued uploads whose space `wanted` accepts and leaves the others queued.
    pub(super) fn take_checkpoint_uploads(
        &self,
        wanted: impl Fn(&SpaceId) -> bool,
    ) -> Vec<CheckpointUploadRequest> {
        self.checkpoint_uploads
            .lock()
            .map(|mut requests| {
                let (taken, kept) = std::mem::take(&mut *requests)
                    .into_iter()
                    .partition(|request| wanted(&request.space));
                *requests = kept;
                taken
            })
            .unwrap_or_default()
    }
}

/// Builds the checkpoint of the joining device `device_id` from the session's space as
/// `own_device_id` serves it and uploads it to the relay the space names. The log must enroll
/// the device and this device must hold the space keys.
pub(super) async fn upload_joiner_checkpoint<H: SyncHost>(
    session: &Session<'_, H>,
    writer: &Option<ActiveWriter>,
    own_device_id: &str,
    device_id: &str,
) -> CheckpointUploadOutcome {
    let target = relay_target(session)
        .await?
        .ok_or("the space names no relay")?;
    let holder = writer
        .as_ref()
        .and_then(ActiveWriter::space_keys)
        .ok_or("this device holds no space keys yet")?;
    let vault_id = session.files.vault_id.clone();
    let keys = session.keys.clone();
    let device_key = {
        let vault_id = vault_id.clone();
        blocking(move || crate::writer::ensure_device_key(keys.as_ref(), &vault_id)).await?
    };
    let bytes = {
        let mut conn = acquire(&session.pool).await?;
        joiner_checkpoint(
            &session.engine,
            &mut conn,
            &session.ctx,
            &vault_id,
            own_device_id,
            &device_key,
            device_id,
        )
        .await
        .map_err(|refusal| match refusal {
            JoinerCheckpointRefusal::NotEnrolled => {
                "the log does not enroll the joining device".to_string()
            }
            JoinerCheckpointRefusal::Unavailable(message)
            | JoinerCheckpointRefusal::Refused(message)
            | JoinerCheckpointRefusal::Failed(message) => message,
        })?
    };
    let own_writers = writer
        .as_ref()
        .map(ActiveWriter::own_writers)
        .unwrap_or_default();
    let quarantined = BTreeSet::new();
    RelaySession {
        engine: &session.engine,
        pool: &session.pool,
        ctx: &session.ctx,
        own_device_id,
        records: &RecordExchange::default(),
        holder: holder.as_ref(),
        admin: None,
        own_writers: &own_writers,
        quarantined: &quarantined,
        assets: None,
        proposals: ProposalRole::Idle,
        limits: RelayLimits {
            max_bytes: crate::client::MAX_EXCHANGE_BYTES,
            max_asset_bytes: METERED_MAX_ASSET_BYTES,
            loopback: super::RELAY_LOOPBACK,
        },
    }
    .upload_checkpoint(&target, &bytes)
    .await
    .map_err(|error| format!("upload the checkpoint: {error}"))
}
