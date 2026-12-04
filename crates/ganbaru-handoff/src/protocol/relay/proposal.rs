//! The proposal lane of a space on a relay.
//!
//! Members deposit sealed proposals for the anchor under their epoch credential. The credential is
//! shared by every member, so a deposit may also carry a signature of an admin key the space keeps
//! on the relay, which gives the deposit that key's own share of the lane. An admin reads the lane
//! and drops what it handled with a signature bound to the connection, the space, and the request.
//! The relay sees blind ids and never sequences.

use super::{
    KEY_TEXT_LENGTH, RELAY_PAGE_BYTES, RelayBinding, SIGNATURE_TEXT_LENGTH, base64_length,
    check_bounded_text, check_fixed_text,
};
use ganbaru_sync_contracts::relay::MAX_RELAY_PROPOSAL_BYTES;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Signature domain of an attributed deposit, signed with an admin key of the space.
pub const RELAY_PROPOSAL_DEPOSIT_DOMAIN: &[u8] = b"ganbaru-sync/relay-proposal-deposit/v1";
/// Signature domain of a lane read, signed with an admin key of the space.
pub const RELAY_PROPOSAL_PULL_DOMAIN: &[u8] = b"ganbaru-sync/relay-proposal-pull/v1";
/// Proposals in one deposit or page, and positions in one list of handled proposals.
pub const MAX_RELAY_PROPOSAL_PAGE: usize = 256;
/// Proposals a relay may hold in one space's lane: every admin key's share and the unattributed
/// part.
pub const MAX_RELAY_PROPOSALS: u64 = 8_192;
/// Highest arrival position a lane can reach.
pub const MAX_RELAY_PROPOSAL_POSITION: u64 = i64::MAX as u64;

const MAX_PROPOSAL_TEXT_BYTES: usize = base64_length(MAX_RELAY_PROPOSAL_BYTES);

const _: () = assert!(MAX_RELAY_PROPOSAL_BYTES <= RELAY_PAGE_BYTES);
const _: () = assert!(MAX_RELAY_PROPOSAL_PAGE <= super::MAX_RELAY_PAGE_RECORDS / 4);

/// An admin key and its signature over the payload of the request that carries it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayAdminProof {
    /// Admin public key.
    pub signer: String,
    /// Signature over the request's payload.
    pub signature: String,
}

impl RelayAdminProof {
    pub(super) fn validate(&self) -> Result<(), String> {
        check_fixed_text("relay admin key", &self.signer, KEY_TEXT_LENGTH)?;
        check_fixed_text("relay signature", &self.signature, SIGNATURE_TEXT_LENGTH)
    }
}

/// One proposal of a page.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayProposalEntry {
    /// Arrival position, which the relay never reuses.
    pub position: u64,
    /// The sealed proposal.
    pub record: String,
}

/// One page of the lane.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayProposalPage {
    /// Proposals after the asked position, in arrival order.
    pub proposals: Vec<RelayProposalEntry>,
    /// Proposals the lane holds.
    pub count: u64,
    /// Whether more proposals follow the page.
    pub more: bool,
}

impl RelayProposalPage {
    pub(super) fn validate(&self) -> Result<(), String> {
        if self.proposals.len() > MAX_RELAY_PROPOSAL_PAGE {
            return Err("relay proposal page has too many proposals".to_string());
        }
        check_records(self.proposals.iter().map(|entry| &entry.record))?;
        for entry in &self.proposals {
            check_position(entry.position)?;
        }
        if self
            .proposals
            .windows(2)
            .any(|pair| pair[0].position >= pair[1].position)
        {
            return Err("relay proposal page is out of order".to_string());
        }
        if self.count > MAX_RELAY_PROPOSALS {
            return Err("relay proposal lane is too long".to_string());
        }
        if self.more && self.proposals.is_empty() {
            return Err("relay proposal page is empty but not the last".to_string());
        }
        Ok(())
    }
}

/// Checks the records of a deposit.
pub(super) fn check_deposit(records: &[String]) -> Result<(), String> {
    if records.is_empty() || records.len() > MAX_RELAY_PROPOSAL_PAGE {
        return Err("relay proposal deposit has an invalid record count".to_string());
    }
    check_records(records.iter())
}

fn check_records<'a>(records: impl Iterator<Item = &'a String>) -> Result<(), String> {
    let mut total = 0usize;
    for record in records {
        check_bounded_text("relay proposal", record, MAX_PROPOSAL_TEXT_BYTES)?;
        total = total.saturating_add(record.len());
    }
    if total > base64_length(RELAY_PAGE_BYTES) {
        return Err("relay proposal page is too large".to_string());
    }
    Ok(())
}

/// Checks an arrival position.
pub(super) fn check_position(position: u64) -> Result<(), String> {
    if position > MAX_RELAY_PROPOSAL_POSITION {
        return Err("relay proposal position is out of bounds".to_string());
    }
    Ok(())
}

/// Checks the positions of a list of handled proposals.
pub(super) fn check_handled(handled: &[u64]) -> Result<(), String> {
    if handled.len() > MAX_RELAY_PROPOSAL_PAGE {
        return Err("relay proposal list has too many positions".to_string());
    }
    handled
        .iter()
        .try_for_each(|position| check_position(*position))
}

impl RelayBinding {
    /// Payload an admin signs to deposit `records`, the encoded bytes of each, over this
    /// connection.
    pub fn proposal_deposit_payload<B: AsRef<[u8]>>(&self, records: &[B]) -> Vec<u8> {
        let mut hasher = Sha256::new();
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

    /// Payload an admin signs to read the lane after `after` and drop the proposals `handled`,
    /// over this connection.
    pub fn proposal_pull_payload(&self, after: u64, handled: &[u64]) -> Vec<u8> {
        let mut payload = self.payload(8 * (handled.len() + 1));
        payload.extend_from_slice(&after.to_be_bytes());
        for position in handled {
            payload.extend_from_slice(&position.to_be_bytes());
        }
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

    fn proof() -> RelayAdminProof {
        RelayAdminProof {
            signer: encode_relay_bytes(&[1; PUBLIC_KEY_BYTES]),
            signature: encode_relay_bytes(&[2; SIGNATURE_BYTES]),
        }
    }

    fn record(bytes: usize) -> String {
        encode_relay_bytes(&vec![7; bytes])
    }

    fn deposit(records: Vec<String>) -> RelayRequest {
        RelayRequest::ProposalDeposit {
            proof: Some(proof()),
            records,
        }
    }

    fn pull(after: u64, handled: Vec<u64>) -> RelayRequest {
        RelayRequest::ProposalPull {
            proof: proof(),
            after,
            handled,
        }
    }

    fn entry(position: u64) -> RelayProposalEntry {
        RelayProposalEntry {
            position,
            record: record(90),
        }
    }

    fn answer(proposals: Vec<RelayProposalEntry>, count: u64, more: bool) -> RelayResponse {
        RelayResponse::Proposals {
            page: RelayProposalPage {
                proposals,
                count,
                more,
            },
        }
    }

    #[test]
    fn proposal_requests_are_bounded_and_need_authentication() {
        assert!(deposit(vec![record(90)]).validate().is_ok());
        assert!(!deposit(vec![record(90)]).allowed_before_auth());
        assert!(!pull(0, Vec::new()).allowed_before_auth());
        assert!(
            RelayRequest::ProposalDeposit {
                proof: None,
                records: vec![record(90)]
            }
            .validate()
            .is_ok()
        );
        for refused in [
            deposit(Vec::new()),
            deposit(vec![record(90); MAX_RELAY_PROPOSAL_PAGE + 1]),
            deposit(vec!["not base64!".to_string()]),
            deposit(vec![String::new()]),
            deposit(vec![record(MAX_RELAY_PROPOSAL_BYTES + 1)]),
            deposit(vec![record(MAX_RELAY_PROPOSAL_BYTES); 10]),
            RelayRequest::ProposalDeposit {
                proof: Some(RelayAdminProof {
                    signer: encode_relay_bytes(&[1; PUBLIC_KEY_BYTES - 1]),
                    ..proof()
                }),
                records: vec![record(90)],
            },
            RelayRequest::ProposalPull {
                proof: RelayAdminProof {
                    signature: encode_relay_bytes(&[2; SIGNATURE_BYTES + 1]),
                    ..proof()
                },
                after: 0,
                handled: Vec::new(),
            },
            pull(MAX_RELAY_PROPOSAL_POSITION + 1, Vec::new()),
            pull(0, vec![u64::MAX]),
            pull(0, vec![1; MAX_RELAY_PROPOSAL_PAGE + 1]),
            RelayRequest::Wait {
                have: Vec::new(),
                authorization_after: 0,
                proposals_after: Some(u64::MAX),
            },
        ] {
            assert!(refused.validate().is_err(), "{refused:?}");
        }
        assert!(
            pull(
                MAX_RELAY_PROPOSAL_POSITION,
                vec![1; MAX_RELAY_PROPOSAL_PAGE]
            )
            .validate()
            .is_ok()
        );
    }

    #[test]
    fn proposal_pages_are_bounded_and_in_arrival_order() {
        assert!(answer(Vec::new(), 0, false).validate().is_ok());
        assert!(answer(vec![entry(1), entry(4)], 2, true).validate().is_ok());
        for refused in [
            answer(Vec::new(), 0, true),
            answer(vec![entry(4), entry(1)], 2, false),
            answer(vec![entry(4), entry(4)], 2, false),
            answer(vec![entry(MAX_RELAY_PROPOSAL_POSITION + 1)], 1, false),
            answer(vec![entry(1)], MAX_RELAY_PROPOSALS + 1, false),
            answer(
                (1..=MAX_RELAY_PROPOSAL_PAGE as u64 + 1)
                    .map(entry)
                    .collect(),
                1,
                false,
            ),
            answer(
                vec![RelayProposalEntry {
                    position: 1,
                    record: "?".to_string(),
                }],
                1,
                false,
            ),
            answer(
                (1..=10)
                    .map(|position| RelayProposalEntry {
                        position,
                        record: record(MAX_RELAY_PROPOSAL_BYTES),
                    })
                    .collect(),
                10,
                false,
            ),
        ] {
            assert!(refused.validate().is_err());
        }
    }

    #[test]
    fn proposal_frames_ignore_unknown_fields_and_refuse_trailing_bytes() {
        let original = answer(vec![entry(1)], 1, false);
        let text = serde_json::to_string(&original).unwrap();
        assert!(serde_json::from_str::<RelayResponse>(&text).is_ok());
        assert!(serde_json::from_str::<RelayResponse>(&format!("{text}0")).is_err());
        // A newer relay may add an optional field without a protocol bump; see docs/data/version-policy.md.
        for (from, to) in [
            ("\"count\":1", "\"count\":1,\"extra\":1"),
            ("\"position\":1", "\"position\":1,\"extra\":1"),
        ] {
            let changed = text.replace(from, to);
            assert_ne!(changed, text);
            assert_eq!(
                serde_json::from_str::<RelayResponse>(&changed).unwrap(),
                original
            );
        }
        let negative = text.replace("\"count\":1", "\"count\":-1");
        assert!(serde_json::from_str::<RelayResponse>(&negative).is_err());
    }

    #[test]
    fn proposal_signatures_cover_the_connection_the_space_and_every_boundary() {
        let binding = RelayBinding {
            exporter: [7; 32],
            space: SpaceId::from_bytes([3; 16]),
        };
        let elsewhere = [
            RelayBinding {
                exporter: [8; 32],
                ..binding
            },
            RelayBinding {
                space: SpaceId::from_bytes([4; 16]),
                ..binding
            },
        ];
        let deposit = binding.proposal_deposit_payload(&[b"ab".as_slice(), b"c"]);
        let pull = binding.proposal_pull_payload(1, &[2, 3]);
        for other in &elsewhere {
            assert_ne!(
                deposit,
                other.proposal_deposit_payload(&[b"ab".as_slice(), b"c"])
            );
            assert_ne!(pull, other.proposal_pull_payload(1, &[2, 3]));
        }
        assert_ne!(
            deposit,
            binding.proposal_deposit_payload(&[b"a".as_slice(), b"bc"])
        );
        assert_ne!(
            deposit,
            binding.proposal_deposit_payload(&[b"c".as_slice(), b"ab"])
        );
        assert_ne!(pull, binding.proposal_pull_payload(1, &[3, 2]));
        assert_ne!(pull, binding.proposal_pull_payload(1, &[2]));
        assert_ne!(pull, binding.proposal_pull_payload(2, &[2, 3]));
    }
}
