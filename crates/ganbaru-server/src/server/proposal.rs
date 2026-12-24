//! Proposal lane requests of a session that authenticated to a space. A deposit may prove an
//! admin key of the space, and a read always does, bound to this connection and to what it asks.

use super::{Next, Session, bad_request, refused, store_failure};
use crate::store::ProposalDepositor;
use ganbaru_sync_contracts::relay::MAX_RELAY_PROPOSAL_BYTES;
use ganbaru_sync_contracts::{AdminPublicKey, RelayProposalHeader, RelayProposalRecord, SpaceId};
use ganbaru_sync_network::protocol::relay::{
    RELAY_PROPOSAL_DEPOSIT_DOMAIN, RELAY_PROPOSAL_PULL_DOMAIN, RelayAdminProof, RelayProposalEntry,
    RelayProposalPage, RelayRefusalCode, RelayResponse, decode_relay_admin_key, decode_relay_bytes,
    decode_relay_signature, encode_relay_bytes,
};

fn parse(records: &[String]) -> Result<Vec<(RelayProposalHeader, Vec<u8>)>, String> {
    records
        .iter()
        .map(|text| {
            let bytes = decode_relay_bytes("relay proposal", text, MAX_RELAY_PROPOSAL_BYTES)?;
            let record = RelayProposalRecord::decode(&bytes).map_err(|error| error.to_string())?;
            Ok((*record.header(), bytes))
        })
        .collect()
}

/// The admin key `proof` proves over `payload`.
pub(super) fn proven_admin(
    proof: &RelayAdminProof,
    domain: &[u8],
    payload: &[u8],
) -> Result<AdminPublicKey, (RelayResponse, Next)> {
    let decoded = decode_relay_admin_key(&proof.signer).and_then(|signer| {
        decode_relay_signature(&proof.signature).map(|signature| (signer, signature))
    });
    let (signer, signature) = decoded.map_err(|error| bad_request(&error))?;
    if !signer.verify(domain, payload, &signature) {
        return Err(refused(
            RelayRefusalCode::AdminSignature,
            "request is not signed by its admin key",
        ));
    }
    Ok(signer)
}

impl Session {
    /// Stores proposals of the `space` this session authenticated to at `epoch`.
    pub(super) async fn proposal_deposit(
        &self,
        space: SpaceId,
        epoch: u32,
        proof: Option<&RelayAdminProof>,
        records: &[String],
    ) -> (RelayResponse, Next) {
        let parsed = match parse(records) {
            Ok(parsed) => parsed,
            Err(error) => return refused(RelayRefusalCode::BadRecord, &error),
        };
        let depositor = match proof {
            None => ProposalDepositor::Source(self.source),
            Some(proof) => {
                let frames: Vec<&[u8]> = parsed.iter().map(|(_, bytes)| bytes.as_slice()).collect();
                let payload = self.binding(space).proposal_deposit_payload(&frames);
                match proven_admin(proof, RELAY_PROPOSAL_DEPOSIT_DOMAIN, &payload) {
                    Ok(signer) => ProposalDepositor::Admin(signer),
                    Err(answer) => return answer,
                }
            }
        };
        match self
            .shared
            .store
            .deposit_proposals(&space, epoch, &depositor, &parsed)
            .await
        {
            Ok(()) => {
                self.shared.wake(&space);
                (RelayResponse::ProposalsStored, Next::Continue)
            }
            Err(error) => store_failure(error),
        }
    }

    /// Drops the proposals `handled` and answers the page of the lane after `after`.
    pub(super) async fn proposal_pull(
        &self,
        space: SpaceId,
        epoch: u32,
        proof: &RelayAdminProof,
        after: u64,
        handled: &[u64],
    ) -> (RelayResponse, Next) {
        let payload = self.binding(space).proposal_pull_payload(after, handled);
        let signer = match proven_admin(proof, RELAY_PROPOSAL_PULL_DOMAIN, &payload) {
            Ok(signer) => signer,
            Err(answer) => return answer,
        };
        match self
            .shared
            .store
            .pull_proposals(&space, epoch, &signer, after, handled)
            .await
        {
            Ok(page) => (
                RelayResponse::Proposals {
                    page: RelayProposalPage {
                        proposals: page
                            .proposals
                            .iter()
                            .map(|(position, record)| RelayProposalEntry {
                                position: *position,
                                record: encode_relay_bytes(record),
                            })
                            .collect(),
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
