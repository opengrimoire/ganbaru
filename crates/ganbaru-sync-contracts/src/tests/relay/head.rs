//! Relay head records and head requests: the frozen encodings, what each signature and the AAD
//! bind, epochs, ids, and bounds. Invariant 11 of the collaboration design: every remote decoder
//! is bounded and tested on malformed input.

use super::*;
use crate::DeviceKeyPair;
use crate::compatibility::OlderSide;
use crate::relay::{
    HeadNonce, HeadRequest, LogHead, MAX_RELAY_HEAD_BYTES, MAX_RELAY_HEAD_PLAINTEXT_BYTES,
    RELAY_HEAD_HEADER_BYTES, RelayHeadHeader, RelayHeadId, RelayHeadRecord, RelayProposalBody,
    RelayProposalRecord, SignedLogHead,
};
use crate::tests::fixtures::device_key;

fn first() -> SpaceKey {
    space_key(1, 0x41)
}

fn other_key() -> DeviceKeyPair {
    DeviceKeyPair::from_seed(&[0x61; 32]).unwrap()
}

fn head() -> LogHead {
    LogHead {
        space: SpaceId::from_bytes([0x71; 16]),
        charter: [0x72; 32],
        epoch: 3,
        key_epoch: 2,
        anchor: "anchor-device".to_string(),
        device_id: "joining-device".to_string(),
        nonce: HeadNonce::from_bytes([0x73; 32]),
        revision: 9,
        entry_hash: [0x74; 32],
    }
}

fn signed() -> SignedLogHead {
    head().sign(&device_key()).unwrap()
}

fn request() -> HeadRequest {
    HeadRequest {
        space: head().space,
        charter: head().charter,
        device_id: head().device_id,
        nonce: head().nonce,
    }
}

fn sealed(key: &SpaceKey, head: &SignedLogHead) -> RelayHeadRecord {
    RelayHeadRecord::seal_with_nonce(key, &first(), head, RECORD_NONCE).unwrap()
}

#[test]
fn a_head_record_and_a_head_request_encode_to_frozen_bytes_and_round_trip() {
    let key = space_key(2, 0x42);
    let record = sealed(&key, &signed());
    let bytes = record.encode();
    assert_vector("relay-head-record", &hex(&bytes));
    let decoded = RelayHeadRecord::decode(&bytes).unwrap();
    assert_eq!(decoded, record);
    let opened = decoded.open(&key, &first()).unwrap();
    assert_eq!(opened, signed());
    assert!(opened.is_signed_by(&device_key().public_key()));
    assert!(!opened.is_signed_by(&other_key().public_key()));

    let body = RelayProposalBody::HeadRequest(request().sign(&device_key()).unwrap());
    let record = RelayProposalRecord::seal_with_nonce(&key, &first(), &body, RECORD_NONCE).unwrap();
    assert_vector("relay-head-request-record", &hex(&record.encode()));
    let opened = RelayProposalRecord::decode(&record.encode())
        .unwrap()
        .open(&key, &first())
        .unwrap();
    assert_eq!(opened, body);
    let RelayProposalBody::HeadRequest(opened) = opened else {
        panic!("a head request");
    };
    assert!(opened.is_signed_by(&device_key().public_key()));
    assert!(!opened.is_signed_by(&other_key().public_key()));
}

/// Every field the joining device relies on is under the anchor's signature.
#[test]
fn a_head_signature_covers_every_field() {
    let key = device_key().public_key();
    let changes: [fn(&mut LogHead); 9] = [
        |head| head.space = SpaceId::from_bytes([0x01; 16]),
        |head| head.charter[0] ^= 1,
        |head| head.epoch += 1,
        |head| head.key_epoch += 1,
        |head| head.anchor.push('x'),
        |head| head.device_id.push('x'),
        |head| head.nonce = HeadNonce::from_bytes([0x02; 32]),
        |head| head.revision += 1,
        |head| head.entry_hash[0] ^= 1,
    ];
    for (index, change) in changes.iter().enumerate() {
        let mut changed = signed();
        change(&mut changed.head);
        assert!(!changed.is_signed_by(&key), "head field {index}");
    }
    let changes: [fn(&mut HeadRequest); 4] = [
        |request| request.space = SpaceId::from_bytes([0x01; 16]),
        |request| request.charter[0] ^= 1,
        |request| request.device_id.push('x'),
        |request| request.nonce = HeadNonce::from_bytes([0x02; 32]),
    ];
    for (index, change) in changes.iter().enumerate() {
        let mut changed = request().sign(&device_key()).unwrap();
        change(&mut changed.request);
        assert!(!changed.is_signed_by(&key), "request field {index}");
    }
    assert!(
        LogHead {
            anchor: "not a device".to_string(),
            ..head()
        }
        .sign(&device_key())
        .is_err()
    );
}

#[test]
fn a_head_record_opens_only_with_the_keys_and_under_the_header_it_was_sealed_with() {
    let key = space_key(2, 0x42);
    let record = sealed(&key, &signed());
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
        RelayError::Mismatch("head record id")
    );
    assert!(RelayHeadRecord::decode(&super::record(&key).encode()).is_err());
    assert!(RelayProposalRecord::decode(&record.encode()).is_err());

    let reseal = |header: RelayHeadHeader| {
        RelayHeadRecord::seal_plaintext(
            &space_key(header.epoch, 0x42),
            header,
            &signed().encode(),
            RECORD_NONCE,
        )
        .unwrap()
        .open(&space_key(header.epoch, 0x42), &first())
        .unwrap_err()
    };
    let header = *record.header();
    assert_eq!(
        reseal(RelayHeadHeader {
            space: SpaceId::from_bytes([0x77; 16]),
            ..header
        }),
        RelayError::Mismatch("space")
    );
    assert_eq!(
        reseal(RelayHeadHeader { epoch: 3, ..header }),
        RelayError::Mismatch("key epoch")
    );
    assert_eq!(
        reseal(RelayHeadHeader {
            id: RelayHeadId::from_bytes([0x11; 32]),
            ..header
        }),
        RelayError::Mismatch("head record id")
    );
}

#[test]
fn a_head_id_names_one_device_and_one_nonce_in_one_space() {
    let id = |space: SpaceId, device: &str, nonce: u8| {
        RelayHeadId::derive(
            &space,
            &first(),
            device,
            &HeadNonce::from_bytes([nonce; 32]),
        )
        .unwrap()
    };
    let space = head().space;
    let own = id(space, "joining-device", 0x73);
    assert_eq!(sealed(&space_key(2, 0x42), &signed()).header().id, own);
    assert_ne!(own, id(space, "joining-device", 0x74));
    assert_ne!(own, id(space, "other-device", 0x73));
    assert_ne!(
        own,
        id(SpaceId::from_bytes([9; 16]), "joining-device", 0x73)
    );
    assert_eq!(
        RelayHeadId::derive(&space, &space_key(2, 0x41), "d", &head().nonce).unwrap_err(),
        RelayError::Crypto(CryptoError::Epoch)
    );
    assert_ne!(
        HeadNonce::generate().unwrap(),
        HeadNonce::generate().unwrap()
    );
}

#[test]
fn every_mutated_head_record_is_refused() {
    let key = space_key(2, 0x42);
    let bytes = sealed(&key, &signed()).encode();
    let refuses = |bytes: &[u8]| {
        RelayHeadRecord::decode(bytes)
            .and_then(|record| record.open(&key, &first()))
            .is_err()
    };
    for index in 0..RELAY_HEAD_HEADER_BYTES {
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
    let mut random = XorShift::new(0x6865_6164);
    for _ in 0..2_000 {
        let mutated = mutate(&bytes, &mut random);
        if mutated != bytes {
            assert!(refuses(&mutated));
        }
    }
}

#[test]
fn head_record_contents_bounds_and_versions_are_typed_rejections() {
    let key = space_key(2, 0x42);
    let record = sealed(&key, &signed());
    let bytes = record.encode();
    let bound = RelayError::Codec(CodecError::Bounds("relay head record"));
    assert_eq!(
        RelayHeadRecord::decode(&vec![0; MAX_RELAY_HEAD_BYTES + 1]).unwrap_err(),
        bound
    );
    let oversized = vec![0; MAX_RELAY_HEAD_PLAINTEXT_BYTES + 1];
    assert_eq!(
        RelayHeadRecord::seal_plaintext(&key, *record.header(), &oversized, RECORD_NONCE)
            .unwrap_err(),
        bound
    );
    let mut newer = bytes.clone();
    newer[4] = 2;
    assert!(matches!(
        RelayHeadRecord::decode(&newer).unwrap_err(),
        RelayError::Version(gap) if gap.remote == 2 && gap.older() == OlderSide::Local
    ));
    let mut no_epoch = bytes.clone();
    no_epoch[RELAY_HEAD_HEADER_BYTES - 4..RELAY_HEAD_HEADER_BYTES].fill(0);
    assert_eq!(
        RelayHeadRecord::decode(&no_epoch).unwrap_err(),
        RelayError::Codec(CodecError::Malformed("relay head epoch"))
    );
    let empty = &bytes[..RELAY_HEAD_HEADER_BYTES + RELAY_NONCE_BYTES + 16];
    assert_eq!(
        RelayHeadRecord::decode(empty).unwrap_err(),
        RelayError::Codec(CodecError::Truncated)
    );
    // The largest device ids fit the bound.
    let longest = LogHead {
        anchor: "a".repeat(crate::bounds::MAX_DEVICE_ID_BYTES),
        device_id: "b".repeat(crate::bounds::MAX_DEVICE_ID_BYTES),
        ..head()
    };
    let longest = sealed(&key, &longest.sign(&device_key()).unwrap()).encode();
    assert_eq!(longest.len(), MAX_RELAY_HEAD_BYTES);
    assert!(
        RelayHeadRecord::decode(&longest)
            .unwrap()
            .open(&key, &first())
            .is_ok()
    );
    // Sealed contents that are not a whole head are refused after they authenticate.
    let plaintext = signed().encode();
    let mut trailing = plaintext.clone();
    trailing.push(0);
    for contents in [&plaintext[..plaintext.len() - 1], &trailing, b"\x01"] {
        assert!(
            RelayHeadRecord::seal_plaintext(&key, *record.header(), contents, RECORD_NONCE)
                .unwrap()
                .open(&key, &first())
                .is_err()
        );
    }
}
