use super::fixtures::{
    GOLDEN_SCOPE_ROOT_KEY, device_key, golden_charter, golden_shared_charter, person, space,
};
use super::golden::assert_vector;
use crate::bounds::{MAX_CHARTER_BYTES, MAX_DEVICE_ID_BYTES, MAX_ROW_KEY_BYTES};
use crate::codec::CodecError;
use crate::ids::hex;
use crate::signing::{CHARTER_HASH_DOMAIN, domain_digest};
use crate::{
    AdminKeyPair, CharterError, RowKey, ScopeKind, ScopeRoot, SignedCharter, SpaceKind,
    sign_charter,
};
use ganbaru_contacts::PersonKeyPair;

/// Offset of the space kind tag: version, space id, and founder key come first.
const KIND_OFFSET: usize = 1 + 16 + 32;
/// Offset of the scope kind code of a shared charter: the tag and the parent space id.
const SCOPE_KIND_OFFSET: usize = KIND_OFFSET + 1 + 16;
/// Offset of the root key length of a shared charter.
const ROOT_KEY_OFFSET: usize = SCOPE_KIND_OFFSET + 1;

fn decode(bytes: &[u8]) -> Result<SignedCharter, CharterError> {
    SignedCharter::decode(bytes)
}

#[test]
fn shared_charters_encode_to_frozen_bytes() {
    assert_vector("charter-shared", &hex(&golden_shared_charter().encode()));
}

#[test]
fn charters_decode_before_the_person_key_and_verify_against_it() {
    let charter = golden_charter();
    let decoded = decode(&charter.encode()).unwrap();
    assert_eq!(decoded, charter);
    assert_eq!(decoded.verify(&person().public_key()), Ok(()));
    let (_, stranger) = PersonKeyPair::generate().unwrap();
    assert_eq!(
        decoded.verify(&stranger.public_key()),
        Err(CharterError::Founder)
    );
    assert_eq!(
        charter.hash(),
        domain_digest(CHARTER_HASH_DOMAIN, &[&charter.encode()])
    );
    assert_eq!(charter.charter.anchor_device_key, device_key().public_key());
    for version in [0, 1, 3, u8::MAX] {
        let mut bytes = charter.encode();
        bytes[0] = version;
        assert_eq!(decode(&bytes), Err(CharterError::Version));
    }
    let mut trailing = charter.encode();
    trailing.push(0);
    assert_eq!(
        decode(&trailing),
        Err(CharterError::Codec(CodecError::Trailing))
    );
}

#[test]
fn the_shared_space_id_leaves_out_the_anchor_admin_key_that_the_signature_covers() {
    let charter = golden_shared_charter();
    let admin = AdminKeyPair::from_seed(&[0x57; 32]).unwrap();
    let mut rekeyed = charter.charter.clone();
    rekeyed.anchor_admin_key = admin.public_key();
    assert_eq!(rekeyed.shared_space_id(), Some(charter.charter.space));
    let resigned = sign_charter(&rekeyed, &person()).unwrap();
    assert_ne!(resigned.hash(), charter.hash());
    assert_ne!(resigned.signature, charter.signature);

    let mut swapped = charter.clone();
    swapped.charter.anchor_admin_key = admin.public_key();
    assert_eq!(
        decode(&swapped.encode())
            .unwrap()
            .verify(&person().public_key()),
        Err(CharterError::Signature)
    );
}

#[test]
fn shared_charters_round_trip_and_commit_their_id_to_every_other_field() {
    let charter = golden_shared_charter();
    let decoded = decode(&charter.encode()).unwrap();
    assert_eq!(decoded, charter);
    assert_eq!(decoded.verify(&person().public_key()), Ok(()));
    assert_eq!(
        decoded.charter.kind,
        SpaceKind::Shared {
            parent: space(),
            root: ScopeRoot {
                kind: ScopeKind::Project,
                key: RowKey::new(GOLDEN_SCOPE_ROOT_KEY).unwrap(),
            },
        }
    );
    assert_ne!(charter.charter.space, space());
    assert_eq!(golden_charter().charter.shared_space_id(), None);

    let mut later = charter.charter.clone();
    later.created_at_ms += 1;
    assert_ne!(later.shared_space_id(), Some(charter.charter.space));
    assert_eq!(sign_charter(&later, &person()), Err(CharterError::SpaceId));

    let mut forged = charter.encode();
    forged[1] ^= 1;
    assert_eq!(decode(&forged), Err(CharterError::SpaceId));
    let mut moved = charter.encode();
    moved[KIND_OFFSET + 1] ^= 1;
    assert_eq!(decode(&moved), Err(CharterError::SpaceId));
}

#[test]
fn only_the_founder_signs_and_verifies_a_charter() {
    let (_, stranger) = PersonKeyPair::generate().unwrap();
    assert_eq!(
        sign_charter(&golden_charter().charter, &stranger),
        Err(CharterError::Founder)
    );

    let mut claimed = golden_charter().charter;
    claimed.founder = stranger.public_key();
    let signed = sign_charter(&claimed, &stranger).unwrap();
    assert_eq!(signed.verify(&stranger.public_key()), Ok(()));
    assert_eq!(
        signed.verify(&person().public_key()),
        Err(CharterError::Founder)
    );

    let mut resigned = golden_charter();
    resigned.signature = signed.signature;
    assert_eq!(
        resigned.verify(&person().public_key()),
        Err(CharterError::Signature)
    );
}

#[test]
fn unknown_space_kinds_and_scope_kinds_are_refused() {
    for tag in [2, u8::MAX] {
        let mut bytes = golden_charter().encode();
        bytes[KIND_OFFSET] = tag;
        assert_eq!(
            decode(&bytes),
            Err(CharterError::Codec(CodecError::Malformed("space kind")))
        );
    }
    for code in [0, 6, u8::MAX] {
        let mut bytes = golden_shared_charter().encode();
        bytes[SCOPE_KIND_OFFSET] = code;
        assert_eq!(
            decode(&bytes),
            Err(CharterError::Codec(CodecError::Malformed("scope kind")))
        );
    }
    for kind in ScopeKind::ALL {
        assert_eq!(ScopeKind::from_code(kind.code()), Some(kind));
        assert_eq!(ScopeKind::from_name(kind.as_str()), Some(kind));
    }
    assert_eq!(ScopeKind::from_name("space"), None);
}

/// A shared charter whose root key bytes are `key`, with the rest of the golden encoding after it
/// and a space id that still derives from the fields, so only the key can fail.
fn with_root_key(key: &[u8]) -> Vec<u8> {
    let golden = golden_shared_charter().encode();
    let old_length = usize::from(golden[ROOT_KEY_OFFSET]);
    let mut bytes = golden[..ROOT_KEY_OFFSET].to_vec();
    bytes.push(u8::try_from(key.len()).unwrap());
    bytes.extend_from_slice(key);
    bytes.extend_from_slice(&golden[ROOT_KEY_OFFSET + 1 + old_length..]);
    bytes
}

#[test]
fn invalid_root_keys_are_refused() {
    for key in [&b""[..], b"   ", b"a\0b", &[0xff, 0xfe]] {
        assert_eq!(
            decode(&with_root_key(key)),
            Err(CharterError::Codec(CodecError::Malformed("scope root key"))),
            "{key:?}"
        );
    }
    assert_eq!(
        decode(&with_root_key(&[b'k'; MAX_ROW_KEY_BYTES + 1])),
        Err(CharterError::Codec(CodecError::Bounds("scope root key")))
    );
}

#[test]
fn truncated_charters_are_refused() {
    for charter in [golden_charter(), golden_shared_charter()] {
        let bytes = charter.encode();
        for length in 0..bytes.len() {
            assert!(decode(&bytes[..length]).is_err(), "length {length}");
        }
    }
}

#[test]
fn the_charter_bound_fits_the_largest_charter_and_refuses_more() {
    let mut charter = golden_shared_charter().charter;
    charter.anchor_device_id = "d".repeat(MAX_DEVICE_ID_BYTES);
    charter.created_at_ms = i64::MAX;
    if let SpaceKind::Shared { root, .. } = &mut charter.kind {
        root.key = RowKey::new("k".repeat(MAX_ROW_KEY_BYTES)).unwrap();
    }
    charter.space = charter.shared_space_id().unwrap();
    let encoded = sign_charter(&charter, &person()).unwrap().encode();
    assert_eq!(encoded.len(), MAX_CHARTER_BYTES);
    assert!(decode(&encoded).is_ok());
    let mut oversized = encoded;
    oversized.push(0);
    assert_eq!(
        decode(&oversized),
        Err(CharterError::Codec(CodecError::Bounds("space charter")))
    );
}
