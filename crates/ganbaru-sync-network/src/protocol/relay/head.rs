//! Signed log heads of a space on a relay.
//!
//! An admin stores the sealed head that answers one joining device's request, under the blind id
//! of that request, with a signature bound to the connection, the space, and the record. A
//! credential of the current epoch fetches one head by its id. The relay learns neither the
//! device nor the head.

use super::{RelayBinding, base64_length, check_bounded_text, check_fixed_text};
use ganbaru_sync_contracts::relay::{MAX_RELAY_HEAD_BYTES, RELAY_HEAD_ID_BYTES};
use sha2::{Digest, Sha256};

/// Signature domain of a stored head, signed with an admin key of the space.
pub const RELAY_HEAD_PUT_DOMAIN: &[u8] = b"ganbaru-sync/relay-head-put/v1";

/// Checks the sealed head of a request or an answer.
pub(super) fn check_record(record: &str) -> Result<(), String> {
    check_bounded_text("relay head", record, base64_length(MAX_RELAY_HEAD_BYTES))
}

/// Checks the id of a head.
pub(super) fn check_id(id: &str) -> Result<(), String> {
    check_fixed_text("relay head id", id, base64_length(RELAY_HEAD_ID_BYTES))
}

impl RelayBinding {
    /// Payload an admin signs to store the head encoded as `record` over this connection.
    pub fn head_put_payload(&self, record: &[u8]) -> Vec<u8> {
        let digest: [u8; 32] = Sha256::digest(record).into();
        let mut payload = self.payload(digest.len());
        payload.extend_from_slice(&digest);
        payload
    }
}

#[cfg(test)]
mod tests {
    use super::super::{RelayAdminProof, RelayRequest, RelayResponse, encode_relay_bytes};
    use super::*;
    use crate::protocol::Frame;
    use ganbaru_sync_contracts::SpaceId;
    use ganbaru_sync_contracts::keys::{PUBLIC_KEY_BYTES, SIGNATURE_BYTES};

    fn text(bytes: usize) -> String {
        encode_relay_bytes(&vec![7; bytes])
    }

    fn put(signer: usize, signature: usize, record: String) -> RelayRequest {
        RelayRequest::HeadPut {
            proof: RelayAdminProof {
                signer: text(signer),
                signature: text(signature),
            },
            record,
        }
    }

    fn get(id: String) -> RelayRequest {
        RelayRequest::HeadGet { id }
    }

    #[test]
    fn head_requests_are_bounded_and_need_authentication() {
        for accepted in [
            put(
                PUBLIC_KEY_BYTES,
                SIGNATURE_BYTES,
                text(MAX_RELAY_HEAD_BYTES),
            ),
            get(text(RELAY_HEAD_ID_BYTES)),
        ] {
            assert!(accepted.validate().is_ok(), "{accepted:?}");
            assert!(!accepted.allowed_before_auth());
        }
        for refused in [
            put(
                PUBLIC_KEY_BYTES,
                SIGNATURE_BYTES,
                text(MAX_RELAY_HEAD_BYTES + 1),
            ),
            put(PUBLIC_KEY_BYTES, SIGNATURE_BYTES, String::new()),
            put(PUBLIC_KEY_BYTES, SIGNATURE_BYTES, "not base64!".to_string()),
            put(PUBLIC_KEY_BYTES - 1, SIGNATURE_BYTES, text(90)),
            put(PUBLIC_KEY_BYTES, SIGNATURE_BYTES + 1, text(90)),
            get(text(RELAY_HEAD_ID_BYTES - 1)),
            get(text(RELAY_HEAD_ID_BYTES + 1)),
            get("?".repeat(base64_length(RELAY_HEAD_ID_BYTES))),
        ] {
            assert!(refused.validate().is_err(), "{refused:?}");
        }
    }

    #[test]
    fn head_answers_are_bounded() {
        let head = |record| RelayResponse::Head { record };
        assert!(RelayResponse::HeadStored.validate().is_ok());
        assert!(head(text(MAX_RELAY_HEAD_BYTES)).validate().is_ok());
        for refused in [
            head(text(MAX_RELAY_HEAD_BYTES + 1)),
            head(String::new()),
            head("?".to_string()),
        ] {
            assert!(refused.validate().is_err(), "{refused:?}");
        }
    }

    #[test]
    fn a_head_signature_covers_the_connection_the_space_and_the_record() {
        let binding = RelayBinding {
            exporter: [7; 32],
            space: SpaceId::from_bytes([3; 16]),
        };
        let payload = binding.head_put_payload(b"ab");
        for other in [
            RelayBinding {
                exporter: [8; 32],
                ..binding
            },
            RelayBinding {
                space: SpaceId::from_bytes([4; 16]),
                ..binding
            },
        ] {
            assert_ne!(payload, other.head_put_payload(b"ab"));
        }
        assert_ne!(payload, binding.head_put_payload(b"ac"));
    }
}
