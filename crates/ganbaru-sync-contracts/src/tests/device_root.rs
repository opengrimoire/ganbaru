use super::golden::assert_vector;
use crate::device_root::{DEVICE_ADMIN_INDEX, DEVICE_ADMIN_INFO, DEVICE_WRITER_INFO};
use crate::ids::hex;
use crate::{AdminKeyPair, DeviceRootSecret, SpaceId, WriterKeyPair};
use ring::hmac;

const ROOT: [u8; 32] = [0x77; 32];

fn root() -> DeviceRootSecret {
    DeviceRootSecret::from_bytes(ROOT)
}

fn personal() -> SpaceId {
    SpaceId::personal("vault-golden")
}

fn shared() -> SpaceId {
    SpaceId::from_bytes([0x5a; 16])
}

/// HKDF-SHA256 with an empty salt and one 32-byte output block, computed from HMAC directly.
fn reference_hkdf(secret: &[u8], info: &[u8]) -> [u8; 32] {
    let extract = hmac::Key::new(hmac::HMAC_SHA256, &[]);
    let prk = hmac::sign(&extract, secret);
    let expand = hmac::Key::new(hmac::HMAC_SHA256, prk.as_ref());
    let mut block = info.to_vec();
    block.push(1);
    let okm = hmac::sign(&expand, &block);
    let mut output = [0u8; 32];
    output.copy_from_slice(&okm.as_ref()[..32]);
    output
}

fn info(label: &[u8], space: &SpaceId, index: u64) -> Vec<u8> {
    let mut info = label.to_vec();
    info.push(0);
    info.extend_from_slice(space.as_bytes());
    info.extend_from_slice(&index.to_be_bytes());
    info
}

#[test]
fn derived_keys_match_their_vectors() {
    let root = root();
    let lines = [
        root.writer_key(&personal(), 0)
            .unwrap()
            .public_key()
            .as_bytes()
            .to_owned(),
        root.writer_key(&personal(), 1)
            .unwrap()
            .public_key()
            .as_bytes()
            .to_owned(),
        root.writer_key(&shared(), 0)
            .unwrap()
            .public_key()
            .as_bytes()
            .to_owned(),
        root.writer_key(&shared(), u64::MAX)
            .unwrap()
            .public_key()
            .as_bytes()
            .to_owned(),
        *root.admin_key(&personal()).unwrap().public_key().as_bytes(),
        *root.admin_key(&shared()).unwrap().public_key().as_bytes(),
    ]
    .map(|key| hex(&key))
    .join("\n");
    assert_vector("device-root-keys", &lines);
}

#[test]
fn derivation_is_hkdf_sha256_over_label_space_and_index() {
    let root = root();
    let space = shared();
    assert_eq!(
        *root.derive(DEVICE_WRITER_INFO, &space, 7),
        reference_hkdf(&ROOT, &info(DEVICE_WRITER_INFO, &space, 7))
    );
    assert_eq!(
        root.writer_key(&space, 7).unwrap().public_key(),
        WriterKeyPair::from_seed(&reference_hkdf(&ROOT, &info(DEVICE_WRITER_INFO, &space, 7)))
            .unwrap()
            .public_key()
    );
    assert_eq!(
        root.admin_key(&space).unwrap().public_key(),
        AdminKeyPair::from_seed(&reference_hkdf(
            &ROOT,
            &info(DEVICE_ADMIN_INFO, &space, DEVICE_ADMIN_INDEX)
        ))
        .unwrap()
        .public_key()
    );
}

#[test]
fn every_input_separates_the_derived_key() {
    let root = root();
    let base = root.writer_key(&personal(), 0).unwrap().public_key();
    // Another space, another index, another purpose, and another root each give another key.
    assert_ne!(base, root.writer_key(&shared(), 0).unwrap().public_key());
    assert_ne!(base, root.writer_key(&personal(), 1).unwrap().public_key());
    assert_ne!(
        *base.as_bytes(),
        *root.admin_key(&personal()).unwrap().public_key().as_bytes()
    );
    assert_ne!(
        base,
        DeviceRootSecret::from_bytes([0x78; 32])
            .writer_key(&personal(), 0)
            .unwrap()
            .public_key()
    );
    assert_ne!(
        root.admin_key(&personal()).unwrap().public_key(),
        root.admin_key(&shared()).unwrap().public_key()
    );
    // The same inputs give the same key on every device that holds the root.
    assert_eq!(base, root.writer_key(&personal(), 0).unwrap().public_key());
}

#[test]
fn generated_roots_differ_and_never_print() {
    let first = DeviceRootSecret::generate().unwrap();
    let second = DeviceRootSecret::generate().unwrap();
    assert_ne!(first.as_bytes(), second.as_bytes());
    let printed = format!("{:?}", root());
    assert_eq!(printed, "DeviceRootSecret(..)");
    assert!(!printed.contains("77"));
}
