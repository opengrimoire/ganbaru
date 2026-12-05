//! The authorization record lane of a space on a relay.
//!
//! The lane carries sealed envelopes of the authorization record store under blind ids, in the
//! order they arrived. The arrival position is only a transport cursor: it never orders the log,
//! which receivers select with their own chain verification. Members read the lane under their
//! epoch credential. A push also carries a signature of an admin key the space keeps on the relay,
//! so a member device that holds no admin key cannot fill the lane or take an id in it.

use super::{RELAY_PAGE_BYTES, RelayBinding, base64_length, check_bounded_text};
use ganbaru_sync_contracts::relay::MAX_RELAY_AUTHORIZATION_BYTES;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Signature domain of an authorization record push, signed with an admin key of the space.
pub const RELAY_AUTHORIZATION_PUSH_DOMAIN: &[u8] = b"ganbaru-sync/relay-authorization-push/v1";
/// Records in one push or pull page of the lane.
pub const MAX_RELAY_AUTHORIZATION_PAGE: usize = 1_024;
/// Records a relay may hold in one space's lane.
pub const MAX_RELAY_AUTHORIZATION_RECORDS: u64 = 65_536;
/// Bytes of sealed records a relay holds in one space's lane, and a device reads of one lane.
pub const MAX_RELAY_AUTHORIZATION_LANE_BYTES: u64 = 16 * 1024 * 1024;
/// Highest arrival position a lane can reach.
pub const MAX_RELAY_AUTHORIZATION_POSITION: u64 = i64::MAX as u64;

const MAX_AUTHORIZATION_TEXT_BYTES: usize = base64_length(MAX_RELAY_AUTHORIZATION_BYTES);
const DIGEST_DOMAIN: &[u8] = b"ganbaru-sync/relay-authorization-page/v1";

const _: () = assert!(MAX_RELAY_AUTHORIZATION_BYTES <= RELAY_PAGE_BYTES);
const _: () = assert!(MAX_RELAY_AUTHORIZATION_PAGE <= super::MAX_RELAY_PAGE_RECORDS);

/// One page of the lane, as a connection of some epoch may read it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayAuthorizationPage {
    /// Sealed records after the asked position, in arrival order.
    pub records: Vec<String>,
    /// Position of the last record of the page, or the asked position when the page is empty.
    pub cursor: u64,
    /// Highest position the connection may read, 0 for an empty lane.
    pub head: u64,
    /// Records the connection may read in total.
    pub count: u64,
    /// Whether more records follow the page.
    pub more: bool,
}

impl RelayAuthorizationPage {
    pub(super) fn validate(&self) -> Result<(), String> {
        if self.records.len() > MAX_RELAY_AUTHORIZATION_PAGE {
            return Err("relay authorization page has too many records".to_string());
        }
        check_records(&self.records)?;
        if self.count > MAX_RELAY_AUTHORIZATION_RECORDS {
            return Err("relay authorization lane is too long".to_string());
        }
        check_position(self.cursor)?;
        check_position(self.head)?;
        if self.more && self.records.is_empty() {
            return Err("relay authorization page is empty but not the last".to_string());
        }
        Ok(())
    }
}

/// Checks the records of a push.
pub(super) fn check_push(records: &[String]) -> Result<(), String> {
    if records.is_empty() || records.len() > MAX_RELAY_AUTHORIZATION_PAGE {
        return Err("relay authorization push has an invalid record count".to_string());
    }
    check_records(records)
}

fn check_records(records: &[String]) -> Result<(), String> {
    let mut total = 0usize;
    for record in records {
        check_bounded_text(
            "relay authorization record",
            record,
            MAX_AUTHORIZATION_TEXT_BYTES,
        )?;
        total = total.saturating_add(record.len());
    }
    if total > base64_length(RELAY_PAGE_BYTES) {
        return Err("relay authorization page is too large".to_string());
    }
    Ok(())
}

/// Checks an arrival position.
pub(super) fn check_position(position: u64) -> Result<(), String> {
    if position > MAX_RELAY_AUTHORIZATION_POSITION {
        return Err("relay authorization position is out of bounds".to_string());
    }
    Ok(())
}

impl RelayBinding {
    /// Payload an admin signs to push `records`, the encoded bytes of each, over this connection.
    pub fn authorization_push_payload<B: AsRef<[u8]>>(&self, records: &[B]) -> Vec<u8> {
        let mut hasher = Sha256::new();
        hasher.update(DIGEST_DOMAIN);
        hasher.update([0]);
        for record in records {
            let record = record.as_ref();
            hasher.update((record.len() as u64).to_be_bytes());
            hasher.update(record);
        }
        let digest: [u8; 32] = hasher.finalize().into();
        let mut payload = self.payload(digest.len());
        payload.extend_from_slice(&digest);
        payload
    }
}

#[cfg(test)]
mod tests {
    use super::super::{RelayRequest, RelayResponse, encode_relay_bytes};
    use super::*;
    use crate::protocol::Frame;
    use ganbaru_sync_contracts::SpaceId;
    use ganbaru_sync_contracts::keys::{PUBLIC_KEY_BYTES, SIGNATURE_BYTES};

    fn push(records: Vec<String>) -> RelayRequest {
        RelayRequest::AuthorizationPush {
            signer: encode_relay_bytes(&[1; PUBLIC_KEY_BYTES]),
            signature: encode_relay_bytes(&[2; SIGNATURE_BYTES]),
            records,
        }
    }

    fn page(records: Vec<String>) -> RelayAuthorizationPage {
        RelayAuthorizationPage {
            records,
            cursor: 3,
            head: 4,
            count: 4,
            more: false,
        }
    }

    fn answer(page: RelayAuthorizationPage) -> RelayResponse {
        RelayResponse::AuthorizationRecords { page }
    }

    #[test]
    fn lane_requests_are_bounded_and_need_authentication() {
        let record = encode_relay_bytes(&[7; 90]);
        assert!(push(vec![record.clone()]).validate().is_ok());
        assert!(!push(vec![record.clone()]).allowed_before_auth());
        assert!(!RelayRequest::AuthorizationPull { after: 0 }.allowed_before_auth());
        assert!(push(Vec::new()).validate().is_err());
        assert!(
            push(vec![record.clone(); MAX_RELAY_AUTHORIZATION_PAGE + 1])
                .validate()
                .is_err()
        );
        assert!(push(vec!["not base64!".to_string()]).validate().is_err());
        assert!(push(vec![String::new()]).validate().is_err());
        assert!(
            push(vec![encode_relay_bytes(&vec![
                0;
                MAX_RELAY_AUTHORIZATION_BYTES
                    + 1
            ])])
            .validate()
            .is_err()
        );
        let half = encode_relay_bytes(&vec![0; RELAY_PAGE_BYTES / 2 + 3]);
        assert!(push(vec![half.clone(), half]).validate().is_err());
        assert!(
            RelayRequest::AuthorizationPush {
                signer: encode_relay_bytes(&[1; PUBLIC_KEY_BYTES - 1]),
                signature: encode_relay_bytes(&[2; SIGNATURE_BYTES]),
                records: vec![record.clone()],
            }
            .validate()
            .is_err()
        );
        assert!(
            RelayRequest::AuthorizationPush {
                signer: encode_relay_bytes(&[1; PUBLIC_KEY_BYTES]),
                signature: encode_relay_bytes(&[2; SIGNATURE_BYTES + 1]),
                records: vec![record],
            }
            .validate()
            .is_err()
        );
        for after in [0, MAX_RELAY_AUTHORIZATION_POSITION] {
            assert!(RelayRequest::AuthorizationPull { after }.validate().is_ok());
        }
        assert!(
            RelayRequest::AuthorizationPull {
                after: MAX_RELAY_AUTHORIZATION_POSITION + 1
            }
            .validate()
            .is_err()
        );
        assert!(
            RelayRequest::Wait {
                have: Vec::new(),
                authorization_after: u64::MAX,
                proposals_after: None,
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn lane_pages_are_bounded() {
        let record = encode_relay_bytes(&[7; 90]);
        assert!(answer(page(vec![record.clone()])).validate().is_ok());
        assert!(answer(page(Vec::new())).validate().is_ok());
        assert!(
            answer(page(vec![record.clone(); MAX_RELAY_AUTHORIZATION_PAGE + 1]))
                .validate()
                .is_err()
        );
        assert!(answer(page(vec!["?".to_string()])).validate().is_err());
        let mut refused = page(vec![record]);
        refused.count = MAX_RELAY_AUTHORIZATION_RECORDS + 1;
        assert!(answer(refused.clone()).validate().is_err());
        refused.count = 1;
        refused.cursor = MAX_RELAY_AUTHORIZATION_POSITION + 1;
        assert!(answer(refused.clone()).validate().is_err());
        refused.cursor = 1;
        refused.head = u64::MAX;
        assert!(answer(refused).validate().is_err());
        let mut endless = page(Vec::new());
        endless.more = true;
        assert!(answer(endless).validate().is_err());
    }

    #[test]
    fn lane_frames_ignore_unknown_fields_and_refuse_trailing_bytes() {
        let original = answer(page(Vec::new()));
        let text = serde_json::to_string(&original).unwrap();
        assert!(serde_json::from_str::<RelayResponse>(&text).is_ok());
        assert!(serde_json::from_str::<RelayResponse>(&format!("{text}0")).is_err());
        let extended = text.replace("\"count\":4", "\"count\":4,\"extra\":1");
        assert_ne!(extended, text);
        // A newer relay may add an optional field without a protocol bump; see docs/data/version-policy.md.
        assert_eq!(
            serde_json::from_str::<RelayResponse>(&extended).unwrap(),
            original
        );
        let negative = text.replace("\"count\":4", "\"count\":-4");
        assert!(serde_json::from_str::<RelayResponse>(&negative).is_err());
    }

    #[test]
    fn a_push_signature_covers_the_connection_the_space_and_every_record_boundary() {
        let binding = RelayBinding {
            exporter: [7; 32],
            space: SpaceId::from_bytes([3; 16]),
        };
        let payload = binding.authorization_push_payload(&[b"ab".as_slice(), b"c"]);
        assert_eq!(
            payload,
            binding.authorization_push_payload(&[b"ab".as_slice(), b"c"])
        );
        for other in [
            binding.authorization_push_payload(&[b"a".as_slice(), b"bc"]),
            binding.authorization_push_payload(&[b"abc".as_slice()]),
            binding.authorization_push_payload(&[b"c".as_slice(), b"ab"]),
            RelayBinding {
                exporter: [8; 32],
                ..binding
            }
            .authorization_push_payload(&[b"ab".as_slice(), b"c"]),
            RelayBinding {
                space: SpaceId::from_bytes([4; 16]),
                ..binding
            }
            .authorization_push_payload(&[b"ab".as_slice(), b"c"]),
        ] {
            assert_ne!(payload, other);
        }
    }
}
