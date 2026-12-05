//! Authorization record lane requests of a session that authenticated to a space. A push also
//! proves an admin key of the space, bound to this connection and to the records it carries.

use super::{Next, Session, bad_request, refused, store_failure, unix_time_ms};
use ganbaru_sync_contracts::relay::MAX_RELAY_AUTHORIZATION_BYTES;
use ganbaru_sync_contracts::{RelayAuthorizationHeader, RelayAuthorizationRecord, SpaceId};
use ganbaru_sync_network::protocol::relay::{
    RELAY_AUTHORIZATION_PUSH_DOMAIN, RelayAuthorizationPage, RelayRefusalCode, RelayResponse,
    decode_relay_admin_key, decode_relay_bytes, decode_relay_signature, encode_relay_bytes,
};

type Parsed = (RelayAuthorizationHeader, Vec<u8>);

fn parse(records: &[String]) -> Result<Vec<Parsed>, String> {
    records
        .iter()
        .map(|text| {
            let bytes = decode_relay_bytes(
                "relay authorization record",
                text,
                MAX_RELAY_AUTHORIZATION_BYTES,
            )?;
            let record =
                RelayAuthorizationRecord::decode(&bytes).map_err(|error| error.to_string())?;
            Ok((*record.header(), bytes))
        })
        .collect()
}

impl Session {
    /// Stores authorization records of the `space` this session authenticated to at `epoch`.
    pub(super) async fn authorization_push(
        &self,
        space: SpaceId,
        epoch: u32,
        signer: &str,
        signature: &str,
        records: &[String],
    ) -> (RelayResponse, Next) {
        let credential = decode_relay_admin_key(signer)
            .and_then(|signer| decode_relay_signature(signature).map(|proof| (signer, proof)));
        let (signer, signature) = match credential {
            Ok(credential) => credential,
            Err(error) => return bad_request(&error),
        };
        let parsed = match parse(records) {
            Ok(parsed) => parsed,
            Err(error) => return refused(RelayRefusalCode::BadRecord, &error),
        };
        let frames: Vec<&[u8]> = parsed.iter().map(|(_, bytes)| bytes.as_slice()).collect();
        let payload = self.binding(space).authorization_push_payload(&frames);
        if !signer.verify(RELAY_AUTHORIZATION_PUSH_DOMAIN, &payload, &signature) {
            return refused(
                RelayRefusalCode::AdminSignature,
                "authorization push is not signed by its admin key",
            );
        }
        match self
            .shared
            .store
            .push_authorization(&space, epoch, &signer, &parsed, unix_time_ms())
            .await
        {
            Ok(()) => {
                self.shared.wake(&space);
                (RelayResponse::AuthorizationStored, Next::Continue)
            }
            Err(error) => store_failure(error),
        }
    }

    /// The page of the lane after `after`.
    pub(super) async fn authorization_pull(
        &self,
        space: SpaceId,
        epoch: u32,
        after: u64,
    ) -> (RelayResponse, Next) {
        match self
            .shared
            .store
            .pull_authorization(&space, epoch, after)
            .await
        {
            Ok(page) => (
                RelayResponse::AuthorizationRecords {
                    page: RelayAuthorizationPage {
                        records: page
                            .records
                            .iter()
                            .map(|record| encode_relay_bytes(record))
                            .collect(),
                        cursor: page.cursor,
                        head: page.head,
                        count: page.count,
                        more: page.more,
                    },
                },
                Next::Continue,
            ),
            Err(error) => store_failure(error),
        }
    }
}
