//! Relay authorization records: the frozen encoding, header authentication, epochs, ids, and
//! bounds.

use super::*;
use crate::bounds::MAX_OPERATION_BYTES;
use crate::compatibility::OlderSide;
use crate::relay::{
    MAX_RELAY_AUTHORIZATION_BYTES, RELAY_AUTHORIZATION_HEADER_BYTES, RelayAuthorizationId,
    RelayAuthorizationRecord,
};

fn first() -> SpaceKey {
    space_key(1, 0x41)
}

fn sealed(key: &SpaceKey) -> RelayAuthorizationRecord {
    RelayAuthorizationRecord::seal_with_nonce(key, &first(), &operation(), RECORD_NONCE).unwrap()
}

#[test]
fn an_authorization_record_encodes_to_frozen_bytes_and_round_trips() {
    let record = sealed(&space_key(2, 0x42));
    let bytes = record.encode();
    assert_vector("relay-authorization-record", &hex(&bytes));
    let decoded = RelayAuthorizationRecord::decode(&bytes).unwrap();
    assert_eq!(decoded, record);
    assert_eq!(decoded.header().epoch, 2);
    assert_eq!(
        decoded.open(&space_key(2, 0x42), &first()).unwrap(),
        operation()
    );
    let text = format!("{record:?}");
    assert!(!text.contains(&hex(&operation()[..8])));
}

#[test]
fn an_authorization_record_id_is_blind_stable_across_epochs_and_covers_the_signature() {
    let envelope = operation();
    let space = Envelope::decode(&envelope).unwrap().space;
    let id = RelayAuthorizationId::derive(&space, &first(), &envelope).unwrap();
    assert_eq!(sealed(&first()).header().id, id);
    assert_eq!(sealed(&space_key(2, 0x42)).header().id, id);
    assert_ne!(id.as_bytes(), &sha256(&envelope));
    assert_ne!(
        id,
        RelayAuthorizationId::derive(&SpaceId::from_bytes([9; 16]), &first(), &envelope).unwrap()
    );
    let mut resigned = envelope.clone();
    *resigned.last_mut().unwrap() ^= 1;
    assert_ne!(
        id,
        RelayAuthorizationId::derive(&space, &first(), &resigned).unwrap()
    );
    assert_eq!(
        RelayAuthorizationId::derive(&space, &space_key(2, 0x41), &envelope).unwrap_err(),
        RelayError::Crypto(CryptoError::Epoch)
    );
}

#[test]
fn an_authorization_record_opens_only_with_the_keys_it_was_sealed_under() {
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
        RelayError::Mismatch("authorization record id")
    );
    assert_eq!(
        record.open(&key, &key).unwrap_err(),
        RelayError::Crypto(CryptoError::Epoch)
    );
    // A record of the operation lane is never an authorization record.
    assert!(RelayAuthorizationRecord::decode(&super::record(&key).encode()).is_err());
    assert!(RelayRecord::decode(&record.encode()).is_err());
}

#[test]
fn every_mutated_header_byte_prefix_and_seeded_mutation_fails_to_open() {
    let key = space_key(2, 0x42);
    let bytes = sealed(&key).encode();
    let refuses = |bytes: &[u8]| {
        RelayAuthorizationRecord::decode(bytes)
            .and_then(|record| record.open(&key, &first()))
            .is_err()
    };
    for index in 0..RELAY_AUTHORIZATION_HEADER_BYTES {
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
    let mut random = XorShift::new(0x6c61_6e65);
    for _ in 0..2_000 {
        let mutated = mutate(&bytes, &mut random);
        if mutated != bytes {
            assert!(refuses(&mutated));
        }
    }
}

#[test]
fn contents_that_disagree_with_the_header_are_refused() {
    let key = space_key(2, 0x42);
    let header = *sealed(&key).header();
    let mut moved = header;
    moved.space = SpaceId::from_bytes([0x77; 16]);
    let record =
        RelayAuthorizationRecord::seal_plaintext(&key, moved, &operation(), RECORD_NONCE).unwrap();
    assert_eq!(
        record.open(&key, &first()).unwrap_err(),
        RelayError::Mismatch("space")
    );
    let mut renamed = header;
    renamed.id = RelayAuthorizationId::from_bytes([0x11; 32]);
    let record =
        RelayAuthorizationRecord::seal_plaintext(&key, renamed, &operation(), RECORD_NONCE)
            .unwrap();
    assert_eq!(
        record.open(&key, &first()).unwrap_err(),
        RelayError::Mismatch("authorization record id")
    );
    let mut trailing = operation();
    trailing.push(0);
    let record =
        RelayAuthorizationRecord::seal_plaintext(&key, header, &trailing, RECORD_NONCE).unwrap();
    assert!(matches!(
        record.open(&key, &first()).unwrap_err(),
        RelayError::Codec(_)
    ));
    assert!(RelayAuthorizationRecord::seal(&key, &first(), b"not an envelope").is_err());
}

#[test]
fn authorization_record_bounds_and_versions_are_typed_rejections() {
    let key = space_key(2, 0x42);
    let record = sealed(&key);
    let bytes = record.encode();
    assert_eq!(
        RelayAuthorizationRecord::decode(&vec![0; MAX_RELAY_AUTHORIZATION_BYTES + 1]).unwrap_err(),
        RelayError::Codec(CodecError::Bounds("relay authorization record"))
    );
    assert_eq!(
        RelayAuthorizationRecord::seal_plaintext(
            &key,
            *record.header(),
            &vec![0; MAX_OPERATION_BYTES + 1],
            RECORD_NONCE
        )
        .unwrap_err(),
        RelayError::Codec(CodecError::Bounds("relay authorization record"))
    );
    let mut newer = bytes.clone();
    newer[4] = 2;
    assert!(matches!(
        RelayAuthorizationRecord::decode(&newer).unwrap_err(),
        RelayError::Version(gap) if gap.remote == 2 && gap.older() == OlderSide::Local
    ));
    let mut unversioned = bytes.clone();
    unversioned[4] = 0;
    assert_eq!(
        RelayAuthorizationRecord::decode(&unversioned).unwrap_err(),
        RelayError::Codec(CodecError::Malformed("format version"))
    );
    let mut no_epoch = bytes.clone();
    no_epoch[RELAY_AUTHORIZATION_HEADER_BYTES - 4..RELAY_AUTHORIZATION_HEADER_BYTES].fill(0);
    assert_eq!(
        RelayAuthorizationRecord::decode(&no_epoch).unwrap_err(),
        RelayError::Codec(CodecError::Malformed("relay authorization epoch"))
    );
    // A sealed empty envelope is refused before any key is used.
    let empty = &bytes[..RELAY_AUTHORIZATION_HEADER_BYTES + RELAY_NONCE_BYTES + 16];
    assert_eq!(
        RelayAuthorizationRecord::decode(empty).unwrap_err(),
        RelayError::Codec(CodecError::Truncated)
    );
}
