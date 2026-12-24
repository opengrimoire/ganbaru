//! The head digest two devices compare in the space handshake, so a space both hold alike costs
//! one comparison instead of an exchange, and the device side of that handshake.

use crate::client::{SyncTransport, answer};
use ganbaru_sync::AuthorizationView;
use ganbaru_sync_contracts::{SpaceId, VersionVector};
use ganbaru_sync_network::protocol::{
    ControlMessage, PROTOCOL_VERSION, SPACE_DIGEST_BYTES, SyncSpaceHead,
};
use sha2::{Digest as _, Sha256};
use std::collections::BTreeMap;

/// Separates head digests from every other hash of the same bytes.
const HEAD_DIGEST_DOMAIN: &[u8] = b"ganbaru sync space head";

/// The head digest of `space`: a truncated hash of the selected authorization head and the
/// stored vector. Two devices with the same digest hold the same operations and select the same
/// log head, so the operation lanes of the space need no exchange. The digest covers nothing
/// else: unselected branches, objections, yields, fork evidence, kit records, and asset bytes
/// can still differ, so record exchange and asset collection run whatever the digests say.
pub fn head_digest(
    space: &SpaceId,
    view: Option<&AuthorizationView>,
    stored: &VersionVector,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(HEAD_DIGEST_DOMAIN);
    hasher.update(space.as_bytes());
    match view {
        Some(view) => {
            hasher.update([1]);
            hasher.update(view.epoch.to_be_bytes());
            hasher.update(view.revision.to_be_bytes());
            hasher.update(view.entry_hash);
        }
        None => hasher.update([0]),
    }
    hasher.update(stored.encode());
    hasher.finalize()[..SPACE_DIGEST_BYTES]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A space the peer answers this device in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PeerSpace {
    pub space: SpaceId,
    /// Whether both head digests are known and equal, so the operation lanes need no exchange.
    pub in_step: bool,
}

/// Runs the space handshake as `device_id`: names `local`, the spaces this device believes the
/// peer is enrolled in with its own head digest of each, and returns the ones the peer answers.
/// A caller names only spaces whose log shows the peer, so the request tells the peer nothing
/// about other spaces. An answer that names a space this device did not offer is an error.
pub async fn handshake<T: SyncTransport>(
    transport: &T,
    device_id: &str,
    local: &BTreeMap<SpaceId, Option<String>>,
) -> Result<Vec<PeerSpace>, String> {
    let request = ControlMessage::SyncSpaces {
        protocol_version: PROTOCOL_VERSION,
        device_id: device_id.to_string(),
        spaces: local
            .iter()
            .map(|(space, digest)| SyncSpaceHead {
                space_id: space.to_hex(),
                digest: digest.clone(),
            })
            .collect(),
    };
    request.validate()?;
    let response = transport.request(request).await?;
    response.validate()?;
    let answered = answer(response, "SyncSpaceList", |response| match response {
        ControlMessage::SyncSpaceList { spaces } => Some(spaces),
        _ => None,
    })?;
    answered
        .iter()
        .map(|head| {
            let (space, digest) = SpaceId::from_hex(&head.space_id)
                .and_then(|space| local.get_key_value(&space))
                .ok_or_else(|| "the peer named a space this device did not offer".to_string())?;
            Ok(PeerSpace {
                space: *space,
                in_step: head.digest.is_some() && head.digest == *digest,
            })
        })
        .collect()
}
