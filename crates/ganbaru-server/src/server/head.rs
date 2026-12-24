//! Log head requests of a session that authenticated to a space. Storing a head proves an admin
//! key of the space, bound to this connection and to the record.

use super::proposal::proven_admin;
use super::{Next, Session, bad_request, refused, store_failure};
use ganbaru_sync_contracts::relay::{MAX_RELAY_HEAD_BYTES, RELAY_HEAD_ID_BYTES};
use ganbaru_sync_contracts::{RelayHeadId, RelayHeadRecord, SpaceId};
use ganbaru_sync_network::protocol::relay::{
    RELAY_HEAD_PUT_DOMAIN, RelayAdminProof, RelayRefusalCode, RelayResponse, decode_relay_bytes,
    encode_relay_bytes,
};

impl Session {
    /// Stores a head of the `space` this session authenticated to at `epoch`.
    pub(super) async fn head_put(
        &self,
        space: SpaceId,
        epoch: u32,
        proof: &RelayAdminProof,
        record: &str,
    ) -> (RelayResponse, Next) {
        let parsed =
            decode_relay_bytes("relay head", record, MAX_RELAY_HEAD_BYTES).and_then(|bytes| {
                RelayHeadRecord::decode(&bytes)
                    .map(|record| (*record.header(), bytes))
                    .map_err(|error| error.to_string())
            });
        let (header, bytes) = match parsed {
            Ok(parsed) => parsed,
            Err(error) => return refused(RelayRefusalCode::BadRecord, &error),
        };
        let payload = self.binding(space).head_put_payload(&bytes);
        let signer = match proven_admin(proof, RELAY_HEAD_PUT_DOMAIN, &payload) {
            Ok(signer) => signer,
            Err(answer) => return answer,
        };
        match self
            .shared
            .store
            .put_head(&space, epoch, &signer, &header, &bytes)
            .await
        {
            Ok(()) => (RelayResponse::HeadStored, Next::Continue),
            Err(error) => store_failure(error),
        }
    }

    /// Answers the head under `id`.
    pub(super) async fn head_get(
        &self,
        space: SpaceId,
        epoch: u32,
        id: &str,
    ) -> (RelayResponse, Next) {
        let id = decode_relay_bytes("relay head id", id, RELAY_HEAD_ID_BYTES).and_then(|bytes| {
            <[u8; RELAY_HEAD_ID_BYTES]>::try_from(bytes)
                .map_err(|_| "relay head id has another length".to_string())
        });
        let id = match id {
            Ok(id) => RelayHeadId::from_bytes(id),
            Err(error) => return bad_request(&error),
        };
        match self.shared.store.head(&space, epoch, &id).await {
            Ok(record) => (
                RelayResponse::Head {
                    record: encode_relay_bytes(&record),
                },
                Next::Continue,
            ),
            Err(error) => store_failure(error),
        }
    }
}
