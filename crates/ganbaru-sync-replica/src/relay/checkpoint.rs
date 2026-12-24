//! Checkpoints through the relay's one-time grants.
//!
//! A device that may build checkpoints of a space uploads one for an enrolled joiner on its
//! authenticated space session, under a random locator and a fresh fetch secret whose digest
//! alone the relay keeps. The locator, the secret, and the checkpoint's SHA-256 and size travel
//! to the joiner inside a sealed mailbox message (see `ganbaru_collaboration::CheckpointGrant`),
//! so the relay never learns which person it serves. The joiner, which holds no space key yet,
//! opens the grant before any space authentication, reads the chunks once, and checks the bytes
//! against the digest and size of the sealed message, never against what the relay announces.
//! The checkpoint is then verified and imported exactly like one fetched on a direct link.

use super::connection::{dial, exchange};
use super::{RelayError, RelayProblem, RelaySession, RelayTarget, unexpected};
use ganbaru_collaboration::{CheckpointGrant, InvitationId};
use ganbaru_sync::RelayKeys;
use ganbaru_sync_contracts::{DevicePublicKey, Server, ServerMode, SpaceId};
use ganbaru_sync_network::dial::LoopbackPolicy;
use ganbaru_sync_network::protocol::MAX_SYNC_CHECKPOINT_BYTES;
use ganbaru_sync_network::protocol::relay::{
    RELAY_CHECKPOINT_CHUNK_BYTES, RELAY_PROTOCOL_VERSION, RelayCheckpointLocator,
    RelayCheckpointSecret, RelayRequest, RelayResponse, decode_relay_bytes, encode_relay_bytes,
};
use sha2::{Digest, Sha256};

/// A checkpoint the relay holds for one joiner: where it is, how to open it once, and what it
/// must read back.
#[derive(Clone, PartialEq, Eq)]
pub struct RelayCheckpoint {
    pub locator: RelayCheckpointLocator,
    pub secret: RelayCheckpointSecret,
    /// SHA-256 of the checkpoint bytes.
    pub digest: [u8; 32],
    /// Length of the checkpoint bytes.
    pub size: u64,
}

impl std::fmt::Debug for RelayCheckpoint {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RelayCheckpoint")
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

impl RelayCheckpoint {
    /// The grant a sealed mailbox message carries for this checkpoint, for the device
    /// `device_key` joining `space` through `invitation`.
    pub fn grant(
        &self,
        invitation: InvitationId,
        space: SpaceId,
        device_key: DevicePublicKey,
    ) -> CheckpointGrant {
        CheckpointGrant {
            invitation,
            space,
            device_key,
            locator: *self.locator.as_bytes(),
            secret: *self.secret.as_bytes(),
            digest: self.digest,
            size: self.size,
        }
    }

    /// The checkpoint a received `grant` names.
    pub fn of_grant(grant: &CheckpointGrant) -> Self {
        Self {
            locator: RelayCheckpointLocator::from_bytes(grant.locator),
            secret: RelayCheckpointSecret::from_bytes(grant.secret),
            digest: grant.digest,
            size: grant.size,
        }
    }
}

impl RelayTarget {
    /// The relay `server` names, `None` when it runs as an anchor.
    pub fn of_server(server: &Server) -> Option<Self> {
        (server.mode == ServerMode::Relay).then(|| Self {
            endpoints: server.endpoints.clone(),
            certificate_fingerprint: server.certificate_fingerprint,
        })
    }
}

impl RelaySession<'_> {
    /// Uploads `bytes`, a checkpoint built for one joiner, to `target` under a fresh grant.
    ///
    /// Authenticates at the newest key epoch this device holds, which must be the relay's
    /// current one, because the relay refuses grants offered at an older epoch.
    pub async fn upload_checkpoint(
        &self,
        target: &RelayTarget,
        bytes: &[u8],
    ) -> Result<RelayCheckpoint, RelayError> {
        let size = u64::try_from(bytes.len()).map_err(|_| "checkpoint too large".to_string())?;
        if bytes.is_empty() || size > MAX_SYNC_CHECKPOINT_BYTES {
            return Err("the checkpoint size is out of bounds".to_string().into());
        }
        let keys = self.open_keys().await?;
        let epoch = keys.newest_epoch().ok_or_else(|| {
            RelayError::new(
                RelayProblem::NoKeys,
                "this device holds no key epoch of the space yet",
            )
        })?;
        let mut connection = match self.authenticate(target, &keys, epoch).await? {
            super::Authenticated::Session {
                connection,
                current,
            } if current == epoch => connection,
            super::Authenticated::Session { .. }
            | super::Authenticated::UnknownEpoch
            | super::Authenticated::Closed => {
                return Err(RelayError::new(
                    RelayProblem::EpochUnsettled,
                    "the relay is not at this device's newest key epoch",
                ));
            }
            super::Authenticated::KeyMismatch => {
                return Err(RelayError::new(
                    RelayProblem::AccessRefused,
                    format!("the relay holds another access key for epoch {epoch}"),
                ));
            }
        };
        let checkpoint = RelayCheckpoint {
            locator: RelayCheckpointLocator::generate()?,
            secret: RelayCheckpointSecret::generate()?,
            digest: Sha256::digest(bytes).into(),
            size,
        };
        let locator = checkpoint.locator.to_text();
        let offer = RelayRequest::CheckpointOffer {
            locator: locator.clone(),
            secret_digest: encode_relay_bytes(&checkpoint.secret.digest()),
            size,
            digest: encode_relay_bytes(&checkpoint.digest),
        };
        self.fence_checkpoint(&keys, epoch).await?;
        match connection.request(&offer).await? {
            RelayResponse::CheckpointOffered => {}
            other => return Err(unexpected("CheckpointOffered", &other)),
        }
        let chunks = bytes.chunks(RELAY_CHECKPOINT_CHUNK_BYTES);
        let last = chunks.len() - 1;
        for (index, chunk) in chunks.enumerate() {
            let put = RelayRequest::CheckpointPut {
                locator: locator.clone(),
                offset: (index * RELAY_CHECKPOINT_CHUNK_BYTES) as u64,
                data: encode_relay_bytes(chunk),
            };
            self.fence_checkpoint(&keys, epoch).await?;
            match connection.request(&put).await? {
                RelayResponse::CheckpointStored { complete } if complete == (index == last) => {}
                other => return Err(unexpected("CheckpointStored", &other)),
            }
        }
        Ok(checkpoint)
    }

    /// Ends the upload once a removal or a rotation committed, see [`Self::seals_in`]. The relay
    /// opens an incomplete checkpoint to nobody and drops it when it registers the rotation.
    async fn fence_checkpoint(&self, keys: &RelayKeys, epoch: u32) -> Result<(), RelayError> {
        if self.seals(keys, epoch).await? {
            return Ok(());
        }
        Err(RelayError::new(
            RelayProblem::EpochUnsettled,
            "a removal or a rotation ended the key epoch of the checkpoint",
        ))
    }
}

/// Reads the checkpoint `grant` names from `target` once and checks it against the grant's
/// digest and size.
///
/// The fetch spends the grant whatever the outcome once the relay opened it, so a caller drops
/// the grant after any attempt. Every failure the relay can cause, including bytes that do not
/// match, is reported as an error and never as a refused checkpoint: a relay cannot end a join.
pub async fn fetch_relay_checkpoint(
    target: &RelayTarget,
    loopback: LoopbackPolicy,
    grant: &RelayCheckpoint,
) -> Result<Vec<u8>, RelayError> {
    if grant.size == 0 || grant.size > MAX_SYNC_CHECKPOINT_BYTES {
        return Err(RelayError::new(
            RelayProblem::Refused,
            "the granted checkpoint size is out of bounds",
        ));
    }
    let size = usize::try_from(grant.size).map_err(|_| "checkpoint too large".to_string())?;
    let (mut stream, _exporter) = dial(target, loopback).await?;
    let hello = RelayRequest::CheckpointHello {
        protocol_version: RELAY_PROTOCOL_VERSION,
        locator: grant.locator.to_text(),
        secret: grant.secret.to_text(),
    };
    match exchange(&mut stream, &hello).await? {
        RelayResponse::CheckpointOpened { size: opened, .. } if opened == grant.size => {}
        RelayResponse::CheckpointOpened { .. } => {
            return Err(RelayError::new(
                RelayProblem::Refused,
                "the relay opened a checkpoint of another size",
            ));
        }
        other => return Err(unexpected("CheckpointOpened", &other)),
    }
    let mut bytes = Vec::with_capacity(size.min(RELAY_CHECKPOINT_CHUNK_BYTES));
    while bytes.len() < size {
        let get = RelayRequest::CheckpointGet {
            offset: bytes.len() as u64,
        };
        let data = match exchange(&mut stream, &get).await? {
            RelayResponse::CheckpointChunk { data } => data,
            other => return Err(unexpected("CheckpointChunk", &other)),
        };
        let chunk = decode_relay_bytes(
            "relay checkpoint chunk",
            &data,
            RELAY_CHECKPOINT_CHUNK_BYTES,
        )
        .map_err(|error| RelayError::new(RelayProblem::Refused, error))?;
        let expected = (size - bytes.len()).min(RELAY_CHECKPOINT_CHUNK_BYTES);
        if chunk.len() != expected {
            return Err(RelayError::new(
                RelayProblem::Refused,
                "a relay checkpoint chunk has the wrong length",
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    let digest: [u8; 32] = Sha256::digest(&bytes).into();
    if digest != grant.digest {
        return Err(RelayError::new(
            RelayProblem::Refused,
            "the relay served a checkpoint that does not match its grant",
        ));
    }
    Ok(bytes)
}
