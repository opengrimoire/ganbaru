//! Relay proposal records: the frozen encoding, header authentication, epochs, ids, and bounds.
//! Invariant 11 of the collaboration design: every remote decoder is bounded and tested on
//! malformed input.

use super::*;
use crate::SignedProposal;
use crate::compatibility::OlderSide;
use crate::relay::{
    MAX_RELAY_PROPOSAL_BYTES, MAX_RELAY_PROPOSAL_PLAINTEXT_BYTES, RELAY_PROPOSAL_HEADER_BYTES,
    RelayProposalBody, RelayProposalId, RelayProposalRecord,
};
use crate::tests::fixtures::{enroll_entry, proposal};

fn first() -> SpaceKey {
    space_key(1, 0x41)
}

fn golden() -> SignedProposal {
    proposal(enroll_entry(), 1)
}

fn body() -> RelayProposalBody {
    RelayProposalBody::Proposal(Box::new(golden()))
}

fn sealed(key: &SpaceKey) -> RelayProposalRecord {
    RelayProposalRecord::seal_with_nonce(key, &first(), &body(), RECORD_NONCE).unwrap()
}

#[test]
fn a_proposal_record_encodes_to_frozen_bytes_and_round_trips() {
    let record = sealed(&space_key(2, 0x42));
    let bytes = record.encode();
    assert_vector("relay-proposal-record", &hex(&bytes));
    let decoded = RelayProposalRecord::decode(&bytes).unwrap();
    assert_eq!(decoded, record);
    assert_eq!(decoded.header().epoch, 2);
    assert_eq!(decoded.open(&space_key(2, 0x42), &first()).unwrap(), body());
    assert!(!format!("{record:?}").contains(&hex(&golden().encode()[..8])));
}

#[test]
fn a_proposal_record_id_is_blind_and_stable_across_epochs() {
    let bytes = body().encode();
    let space = golden().proposal.space;
    let id = RelayProposalId::derive(&space, &first(), &bytes).unwrap();
    assert_eq!(sealed(&first()).header().id, id);
    assert_eq!(sealed(&space_key(2, 0x42)).header().id, id);
    assert_ne!(id.as_bytes(), &sha256(&bytes));
    assert_ne!(
        id,
        RelayProposalId::derive(&SpaceId::from_bytes([9; 16]), &first(), &bytes).unwrap()
    );
    assert_eq!(
        RelayProposalId::derive(&space, &space_key(2, 0x41), &bytes).unwrap_err(),
        RelayError::Crypto(CryptoError::Epoch)
    );
}

#[test]
fn a_proposal_record_opens_only_with_the_keys_it_was_sealed_under() {
    let key = space_key(2, 0x42);
    let record = sealed(&key);
    assert_eq!(
        record.open(&first(), &first()).unwrap_err(),
        RelayError::WrongEpoch { stated: 2, key: 1 }
    );
    assert_eq!(
        record.open(&space_key(2, 0x43), &first()).unwrap_err(),
        RelayError::Authentication
    );
    assert_eq!(
        record.open(&key, &space_key(1, 0x44)).unwrap_err(),
        RelayError::Mismatch("proposal record id")
    );
    assert_eq!(
        record.open(&key, &key).unwrap_err(),
        RelayError::Crypto(CryptoError::Epoch)
    );
    // A record of another lane is never a proposal record.
    assert!(RelayProposalRecord::decode(&super::record(&key).encode()).is_err());
    assert!(crate::relay::RelayAuthorizationRecord::decode(&record.encode()).is_err());
}

#[test]
fn every_mutated_header_byte_prefix_and_seeded_mutation_fails_to_open() {
    let key = space_key(2, 0x42);
    let bytes = sealed(&key).encode();
    let refuses = |bytes: &[u8]| {
        RelayProposalRecord::decode(bytes)
            .and_then(|record| record.open(&key, &first()))
            .is_err()
    };
    for index in 0..RELAY_PROPOSAL_HEADER_BYTES {
        for bit in 0..8 {
            let mut mutated = bytes.clone();
            mutated[index] ^= 1 << bit;
            assert!(refuses(&mutated), "byte {index} bit {bit}");
        }
    }
    for length in 0..bytes.len() {
        assert!(refuses(&bytes[..length]), "prefix {length}");
    }
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(refuses(&trailing));
    let mut random = XorShift::new(0x7072_6f70);
    for _ in 0..2_000 {
        let mutated = mutate(&bytes, &mut random);
        if mutated != bytes {
            assert!(refuses(&mutated));
        }
    }
}

#[test]
fn contents_that_disagree_with_the_header_or_are_not_signed_are_refused() {
    let key = space_key(2, 0x42);
    let open = |space: SpaceId, plaintext: &[u8]| {
        let header = crate::relay::RelayProposalHeader {
            space,
            id: RelayProposalId::derive(&space, &first(), plaintext).unwrap(),
            epoch: 2,
        };
        RelayProposalRecord::seal_plaintext(&key, header, plaintext, RECORD_NONCE)
            .unwrap()
            .open(&key, &first())
            .unwrap_err()
    };
    let space = golden().proposal.space;
    let bytes = body().encode();
    assert_eq!(
        open(SpaceId::from_bytes([0x77; 16]), &bytes),
        RelayError::Mismatch("space")
    );
    let mut forged = bytes.clone();
    *forged.last_mut().unwrap() ^= 1;
    assert_eq!(open(space, &forged), RelayError::Mismatch("proposal"));
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert_eq!(open(space, &trailing), RelayError::Mismatch("proposal"));
    assert_eq!(
        open(space, b"\0not a proposal"),
        RelayError::Mismatch("proposal")
    );
    // The encoding of one kind is never read as another, and no further kind exists.
    let mut other_kind = bytes.clone();
    other_kind[0] = 1;
    assert!(matches!(
        open(space, &other_kind),
        RelayError::Codec(_) | RelayError::Certificate(_) | RelayError::Version(_)
    ));
    let mut unknown_kind = bytes.clone();
    unknown_kind[0] = 2;
    assert_eq!(
        open(space, &unknown_kind),
        RelayError::Codec(CodecError::Malformed("relay proposal kind"))
    );
    let mut renamed = *sealed(&key).header();
    renamed.id = RelayProposalId::from_bytes([0x11; 32]);
    assert_eq!(
        RelayProposalRecord::seal_plaintext(&key, renamed, &bytes, RECORD_NONCE)
            .unwrap()
            .open(&key, &first())
            .unwrap_err(),
        RelayError::Mismatch("proposal record id")
    );
}

#[test]
fn proposal_record_bounds_and_versions_are_typed_rejections() {
    let key = space_key(2, 0x42);
    let record = sealed(&key);
    let bytes = record.encode();
    let bound = RelayError::Codec(CodecError::Bounds("relay proposal record"));
    assert_eq!(
        RelayProposalRecord::decode(&vec![0; MAX_RELAY_PROPOSAL_BYTES + 1]).unwrap_err(),
        bound
    );
    let oversized = vec![0; MAX_RELAY_PROPOSAL_PLAINTEXT_BYTES + 1];
    assert_eq!(
        RelayProposalRecord::seal_plaintext(&key, *record.header(), &oversized, RECORD_NONCE)
            .unwrap_err(),
        bound
    );
    let mut newer = bytes.clone();
    newer[4] = 3;
    assert!(matches!(
        RelayProposalRecord::decode(&newer).unwrap_err(),
        RelayError::Version(gap) if gap.remote == 3 && gap.older() == OlderSide::Local
    ));
    let mut no_epoch = bytes.clone();
    no_epoch[RELAY_PROPOSAL_HEADER_BYTES - 4..RELAY_PROPOSAL_HEADER_BYTES].fill(0);
    assert_eq!(
        RelayProposalRecord::decode(&no_epoch).unwrap_err(),
        RelayError::Codec(CodecError::Malformed("relay proposal epoch"))
    );
    // A sealed empty proposal is refused before any key is used.
    let empty = &bytes[..RELAY_PROPOSAL_HEADER_BYTES + RELAY_NONCE_BYTES + 16];
    assert_eq!(
        RelayProposalRecord::decode(empty).unwrap_err(),
        RelayError::Codec(CodecError::Truncated)
    );
}
