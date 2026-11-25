//! Checkpoint grant sessions. An authenticated space connection offers a checkpoint and puts
//! its bytes; a connection that opens with a locator and its fetch secret reads them once,
//! before any space authentication, because the joining device holds no space key yet. The
//! opening request is charged to the source's rate limit before any store work, and a wrong
//! secret gets the same refusal as a missing checkpoint.

use super::{Next, Phase, Session, bad_request, refused, store_failure, unix_time_ms};
use crate::store::CheckpointOffer;
use ganbaru_handoff::protocol::relay::{
    RELAY_CHECKPOINT_CHUNK_BYTES, RELAY_PROTOCOL_VERSION, RelayCheckpointLocator,
    RelayCheckpointSecret, RelayRefusalCode, RelayRequest, RelayResponse, decode_relay_bytes,
    decode_relay_fixed, encode_relay_bytes,
};
use ganbaru_sync_contracts::SpaceId;

impl Session {
    /// Records a checkpoint offer of the `space` this session authenticated to at `epoch`.
    pub(super) async fn checkpoint_offer(
        &self,
        space: SpaceId,
        epoch: u32,
        locator: &str,
        secret_digest: &str,
        size: u64,
        digest: &str,
    ) -> (RelayResponse, Next) {
        let parsed = (|| -> Result<CheckpointOffer, String> {
            Ok(CheckpointOffer {
                locator: RelayCheckpointLocator::from_text(locator)?,
                secret_digest: decode_relay_fixed("relay checkpoint secret digest", secret_digest)?,
                size,
                digest: decode_relay_fixed("relay checkpoint digest", digest)?,
            })
        })();
        let offer = match parsed {
            Ok(offer) => offer,
            Err(error) => return bad_request(&error),
        };
        match self
            .shared
            .store
            .offer_checkpoint(&space, epoch, &offer, unix_time_ms())
            .await
        {
            Ok(()) => (RelayResponse::CheckpointOffered, Next::Continue),
            Err(error) => store_failure(error),
        }
    }

    /// Stores one chunk of a checkpoint the authenticated `space` offered.
    pub(super) async fn checkpoint_put(
        &self,
        space: SpaceId,
        locator: &str,
        offset: u64,
        data: &str,
    ) -> (RelayResponse, Next) {
        let parsed = RelayCheckpointLocator::from_text(locator).and_then(|locator| {
            decode_relay_bytes("relay checkpoint chunk", data, RELAY_CHECKPOINT_CHUNK_BYTES)
                .map(|data| (locator, data))
        });
        let (locator, data) = match parsed {
            Ok(parsed) => parsed,
            Err(error) => return bad_request(&error),
        };
        match self
            .shared
            .store
            .put_checkpoint_chunk(&space, &locator, offset, &data, unix_time_ms())
            .await
        {
            Ok(complete) => (RelayResponse::CheckpointStored { complete }, Next::Continue),
            Err(error) => store_failure(error),
        }
    }

    /// Opens a checkpoint for the holder of its fetch secret.
    pub(super) async fn checkpoint_hello(
        &mut self,
        protocol_version: u16,
        locator: &str,
        secret: &str,
    ) -> (RelayResponse, Next) {
        if protocol_version != RELAY_PROTOCOL_VERSION {
            return refused(RelayRefusalCode::Version, "unsupported relay protocol");
        }
        if !self
            .shared
            .mailbox_rate
            .try_take(self.source, std::time::Instant::now())
        {
            return refused(
                RelayRefusalCode::RateLimited,
                "too many checkpoint requests; try again later",
            );
        }
        let parsed = RelayCheckpointLocator::from_text(locator).and_then(|locator| {
            RelayCheckpointSecret::from_text(secret).map(|secret| (locator, secret))
        });
        let (locator, secret) = match parsed {
            Ok(parsed) => parsed,
            Err(error) => return bad_request(&error),
        };
        // The slot comes first: opening spends the grant, so a busy relay must refuse before it.
        let Some(permit) = self.shared.authenticated.try_acquire(self.source) else {
            return refused(RelayRefusalCode::Busy, "relay is at its connection limit");
        };
        let opened = match self
            .shared
            .store
            .open_checkpoint(&locator, &secret, unix_time_ms())
            .await
        {
            Ok(opened) => opened,
            // The connection learned nothing it may try again on.
            Err(error) => return (store_failure(error).0, Next::Close),
        };
        // Replacing the pending permit releases its slot.
        self.permit = permit;
        self.phase = Phase::Checkpoint(locator);
        (
            RelayResponse::CheckpointOpened {
                size: opened.size,
                digest: encode_relay_bytes(&opened.digest),
            },
            Next::Continue,
        )
    }

    /// Serves a request on a connection that opened a checkpoint.
    pub(super) async fn checkpoint_reader(
        &mut self,
        locator: RelayCheckpointLocator,
        request: RelayRequest,
    ) -> (RelayResponse, Next) {
        let RelayRequest::CheckpointGet { offset } = request else {
            return bad_request("this connection only reads its checkpoint");
        };
        match self
            .shared
            .store
            .checkpoint_chunk(&locator, offset, unix_time_ms())
            .await
        {
            Ok(data) => (
                RelayResponse::CheckpointChunk {
                    data: encode_relay_bytes(&data),
                },
                Next::Continue,
            ),
            Err(error) => store_failure(error),
        }
    }
}
