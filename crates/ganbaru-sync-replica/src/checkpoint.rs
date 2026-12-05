//! Checkpoint transfer on a direct link. A device that holds the space builds a checkpoint
//! sealed to the encryption key the selected log certifies for the joining device, and the
//! joiner fetches it in chunks over its pinned connection, then imports it.
//!
//! When no direct link reaches the joiner, the same sealed bytes travel through the relay under a
//! one-time grant (see [`crate::relay::RelayCheckpoint`]): the joiner holds no space key before
//! its import, so it reads by a fetch secret that only the sealed mailbox answer carries, and the
//! relay never learns which person joins.

use super::client::{PeerIds, SyncTransport, answer};
use super::keys::SpaceKeys;
use super::wire::{bytes_from_wire, bytes_to_wire, hash_to_wire};
use ganbaru_sync::{CheckpointBuilder, CheckpointImport, Engine, Joiner, SpaceKeyHolder};
use ganbaru_sync_contracts::{
    Digest32, EncryptionKeyPair, SpaceId, checkpoint::MAX_SEALED_CHECKPOINT_BYTES,
};
use ganbaru_sync_network::protocol::{
    ControlMessage, MAX_SYNC_CHECKPOINT_BYTES, PROTOCOL_VERSION, SYNC_ASSET_CHUNK_BYTES,
};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;
use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The error code a hub answers when it no longer holds the checkpoint a fetch continues; the
/// joiner starts the fetch again from the first byte.
pub const CHECKPOINT_RESTART: &str = "checkpoint_restart";
/// The error code a hub answers when it does not serve checkpoints, or the space has none.
pub const CHECKPOINT_UNAVAILABLE: &str = "checkpoint_unavailable";
/// How long a built checkpoint is served to its recipient before a fetch from the first byte
/// builds it again. Staleness is bounded anyway: the joiner exchanges with the anchor after the
/// import before the space is usable.
const CHECKPOINT_TTL: Duration = Duration::from_secs(2 * 60);
/// How many built checkpoints a hub keeps at once. A fetch whose checkpoint was dropped
/// restarts.
const MAX_CACHED_CHECKPOINTS: usize = 4;
/// How many bytes of built checkpoints a hub keeps at once: one checkpoint of the largest size
/// the exchange moves. The newest checkpoint is always kept, so the bound drops older ones
/// first and a fetch whose checkpoint was dropped restarts.
const MAX_CACHED_CHECKPOINT_BYTES: usize = MAX_SEALED_CHECKPOINT_BYTES;
/// How many times a fetch restarts before it gives up.
const MAX_FETCH_RESTARTS: usize = 2;

const _: () = assert!(
    MAX_SEALED_CHECKPOINT_BYTES as u64 == MAX_SYNC_CHECKPOINT_BYTES,
    "the wire bound of a checkpoint is the bound its opener enforces"
);

/// Reads this device's keys for the vault with the given id, which sign the checkpoints the
/// hub builds and open the space key they carry.
pub type CheckpointKeys = Arc<
    dyn Fn(String) -> Pin<Box<dyn Future<Output = Result<SpaceKeys, String>> + Send>> + Send + Sync,
>;

/// A checkpoint the hub built, held for the chunks its recipient fetches.
#[derive(Debug)]
pub(crate) struct BuiltCheckpoint {
    space: SpaceId,
    device_id: String,
    bytes: Vec<u8>,
    digest: String,
    built: Instant,
}

impl BuiltCheckpoint {
    pub(crate) fn new(space: SpaceId, device_id: String, bytes: Vec<u8>) -> Self {
        let digest: Digest32 = Sha256::digest(&bytes).into();
        Self {
            space,
            device_id,
            bytes,
            digest: hash_to_wire(&digest),
            built: Instant::now(),
        }
    }

    /// The chunk that starts at `offset`, or `None` when the checkpoint ends before it.
    pub(crate) fn chunk(&self, offset: u64) -> Option<ControlMessage> {
        let start = usize::try_from(offset).ok()?;
        if start >= self.bytes.len() {
            return None;
        }
        let end = self.bytes.len().min(start + SYNC_ASSET_CHUNK_BYTES);
        Some(ControlMessage::SyncCheckpointChunk {
            size: self.bytes.len() as u64,
            digest: self.digest.clone(),
            data: bytes_to_wire(&self.bytes[start..end]),
        })
    }
}

/// The checkpoints a hub serves and the keys it builds them with.
#[derive(Clone)]
pub struct HubCheckpoints {
    keys: CheckpointKeys,
    built: Arc<Mutex<VecDeque<Arc<BuiltCheckpoint>>>>,
}

impl HubCheckpoints {
    pub fn new(keys: CheckpointKeys) -> Self {
        Self {
            keys,
            built: Arc::default(),
        }
    }

    pub(crate) async fn keys(&self, vault_id: &str) -> Result<SpaceKeys, String> {
        (self.keys)(vault_id.to_string()).await
    }

    /// The fresh checkpoint built for `device_id` in `space`, if the hub still holds one.
    pub(crate) fn cached(&self, space: SpaceId, device_id: &str) -> Option<Arc<BuiltCheckpoint>> {
        let mut built = self
            .built
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        built.retain(|checkpoint| checkpoint.built.elapsed() < CHECKPOINT_TTL);
        built
            .iter()
            .find(|checkpoint| checkpoint.space == space && checkpoint.device_id == device_id)
            .cloned()
    }

    /// Holds `checkpoint`, replacing an earlier one of the same recipient and dropping the
    /// oldest beyond the count and byte bounds.
    pub(crate) fn hold(&self, checkpoint: BuiltCheckpoint) -> Arc<BuiltCheckpoint> {
        self.hold_within(checkpoint, MAX_CACHED_CHECKPOINT_BYTES)
    }

    fn hold_within(&self, checkpoint: BuiltCheckpoint, max_bytes: usize) -> Arc<BuiltCheckpoint> {
        let checkpoint = Arc::new(checkpoint);
        let mut built = self
            .built
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        built.retain(|held| {
            !(held.space == checkpoint.space && held.device_id == checkpoint.device_id)
        });
        built.push_back(checkpoint.clone());
        let mut bytes: usize = built.iter().map(|held| held.bytes.len()).sum();
        while built.len() > 1 && (built.len() > MAX_CACHED_CHECKPOINTS || bytes > max_bytes) {
            if let Some(dropped) = built.pop_front() {
                bytes -= dropped.bytes.len();
            }
        }
        checkpoint
    }
}

/// Why a checkpoint fetch ended without bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchRefusal {
    /// The hub answered with an error, by code and message.
    Refused { code: String, message: String },
    /// The chunks do not form one checkpoint within its bound, or the bytes do not match the
    /// digest the hub announced.
    Invalid(String),
    /// The transport failed.
    Transport(String),
}

/// Fetches the checkpoint the hub behind `transport` builds for this device in `ids.space_id`.
/// The size and digest the first chunk announces bind every later chunk, and the assembled
/// bytes must hash to that digest. The bytes are still hostile: only the import opens them.
pub async fn fetch_checkpoint<T: SyncTransport>(
    transport: &T,
    ids: &PeerIds,
) -> Result<Vec<u8>, FetchRefusal> {
    let mut restarts = 0;
    loop {
        match fetch_once(transport, ids).await? {
            Some(bytes) => return Ok(bytes),
            None if restarts < MAX_FETCH_RESTARTS => restarts += 1,
            None => {
                return Err(FetchRefusal::Invalid(
                    "the hub dropped the checkpoint during every fetch".to_string(),
                ));
            }
        }
    }
}

/// One fetch from the first byte, `None` when the hub asks for a restart.
async fn fetch_once<T: SyncTransport>(
    transport: &T,
    ids: &PeerIds,
) -> Result<Option<Vec<u8>>, FetchRefusal> {
    let mut bytes = Vec::new();
    let mut announced: Option<(u64, String)> = None;
    loop {
        let request = ControlMessage::SyncCheckpointGet {
            protocol_version: PROTOCOL_VERSION,
            space_id: ids.space_id.clone(),
            device_id: ids.device_id.clone(),
            offset: bytes.len() as u64,
        };
        let response = transport
            .request(request)
            .await
            .map_err(FetchRefusal::Transport)?;
        if let ControlMessage::Error { code, message, .. } = &response {
            if code == CHECKPOINT_RESTART {
                return Ok(None);
            }
            return Err(FetchRefusal::Refused {
                code: code.clone(),
                message: message.clone(),
            });
        }
        let (size, digest, data) =
            answer(response, "SyncCheckpointChunk", |response| match response {
                ControlMessage::SyncCheckpointChunk { size, digest, data } => {
                    Some((size, digest, data))
                }
                _ => None,
            })
            .map_err(FetchRefusal::Invalid)?;
        if size == 0 || size > MAX_SYNC_CHECKPOINT_BYTES {
            return Err(FetchRefusal::Invalid(
                "the checkpoint size is out of bounds".to_string(),
            ));
        }
        match &announced {
            None => announced = Some((size, digest)),
            Some(first) if *first == (size, digest) => {}
            Some(_) => {
                return Err(FetchRefusal::Invalid(
                    "a chunk names another checkpoint".to_string(),
                ));
            }
        }
        let chunk = bytes_from_wire(&data).map_err(FetchRefusal::Invalid)?;
        if chunk.is_empty() || bytes.len() as u64 + chunk.len() as u64 > size {
            return Err(FetchRefusal::Invalid(
                "a chunk does not fit the checkpoint".to_string(),
            ));
        }
        bytes.extend_from_slice(&chunk);
        if bytes.len() as u64 == size {
            let digest: Digest32 = Sha256::digest(&bytes).into();
            let expected = announced.map(|(_, digest)| digest).unwrap_or_default();
            if hash_to_wire(&digest) != expected {
                return Err(FetchRefusal::Invalid(
                    "the checkpoint does not match its digest".to_string(),
                ));
            }
            return Ok(Some(bytes));
        }
    }
}

/// Fetches the checkpoint of the invited space and imports it. The import refuses a checkpoint
/// of another charter than `invited`, one sealed to another key than `recipient`, and one
/// whose log does not enroll `joiner`. A successful import does not yet make the space usable:
/// the caller exchanges with the anchor the imported log names first, since the hub that built
/// the checkpoint may hold a prefix of the log that a later removal ends.
pub async fn fetch_and_import<T: SyncTransport>(
    transport: &T,
    ids: &PeerIds,
    conn: &mut SqliteConnection,
    recipient: &EncryptionKeyPair,
    invited: &Digest32,
    joiner: Joiner<'_>,
    now_ms: u64,
) -> Result<CheckpointImport, String> {
    let bytes = fetch_checkpoint(transport, ids)
        .await
        .map_err(|refusal| format!("fetch checkpoint: {refusal:?}"))?;
    Engine::vault()
        .import_checkpoint(conn, &bytes, recipient, invited, joiner, now_ms)
        .await
        .map_err(|error| format!("import checkpoint: {error}"))
}

#[cfg(test)]
mod tests;

/// Why this device built no checkpoint for a joining device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinerCheckpointRefusal {
    /// The space is personal, closed, or this device's own join of it is unconfirmed.
    Unavailable(String),
    /// The selected log does not enroll the device, removed it, or a contest holds it.
    NotEnrolled,
    /// The selected log does not let this device build checkpoints, or the history cannot be
    /// built.
    Refused(String),
    /// A local fault.
    Failed(String),
}

/// Builds the checkpoint of `ctx`'s space for `joiner`, signed by this device, `device_id`,
/// with its device key in `keys` and carrying the newest space key they open, under the rules every path that serves one shares: a shared space that is
/// not closed and whose join this device confirmed, sealed to the key the selected log
/// certifies for an enrolled device no contest holds. The engine adds the rule that only the
/// anchor or a member manager's live device builds.
pub async fn joiner_checkpoint(
    engine: &Engine,
    conn: &mut SqliteConnection,
    ctx: &ganbaru_sync::SpaceContext,
    vault_id: &str,
    device_id: &str,
    keys: &SpaceKeys,
    joiner: &str,
) -> Result<Vec<u8>, JoinerCheckpointRefusal> {
    let read = |error: ganbaru_sync::SyncError| {
        JoinerCheckpointRefusal::Failed(format!("read sync authorization: {error}"))
    };
    if ctx.space == SpaceId::personal(vault_id) {
        return Err(JoinerCheckpointRefusal::Unavailable(
            "the personal space has no checkpoint".to_string(),
        ));
    }
    if engine
        .space_suspended(conn, ctx.space)
        .await
        .map_err(read)?
    {
        return Err(JoinerCheckpointRefusal::Unavailable(
            "the space is closed".to_string(),
        ));
    }
    if engine
        .joining_head(conn, ctx.space)
        .await
        .map_err(read)?
        .is_some()
    {
        return Err(JoinerCheckpointRefusal::Unavailable(
            "this device has not confirmed its join of the space".to_string(),
        ));
    }
    // Read before the recipient: a removal in between rotates, and the builder then carries none.
    let held = engine.relay_keys(conn, ctx, keys).await.map_err(read)?;
    let space_key = held.newest_epoch().and_then(|epoch| held.key(epoch));
    let recipient = engine
        .checkpoint_recipient(conn, ctx, joiner)
        .await
        .map_err(read)?
        .ok_or(JoinerCheckpointRefusal::NotEnrolled)?;
    engine
        .build_checkpoint(
            conn,
            ctx,
            ganbaru_sync::HistoryBoundary::Full,
            CheckpointBuilder {
                device_id,
                device_key: keys.device_key(),
                space_key,
            },
            &recipient,
        )
        .await
        .map_err(|error| match error {
            ganbaru_sync::SyncError::Checkpoint(refusal) => {
                JoinerCheckpointRefusal::Refused(format!("build checkpoint: {refusal}"))
            }
            error => JoinerCheckpointRefusal::Failed(format!("build checkpoint: {error}")),
        })
}
