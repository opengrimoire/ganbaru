//! The `GBCP` checkpoint format: sealing to one device, the builder signature, and refusal of
//! tampered, moved, truncated, extended, misaddressed, transplanted, and oversized checkpoints.

use super::fixtures::XorShift;
use super::mutation::mutate;
use crate::backup::{
    BACKUP_CHUNK_BYTES, BackupHeader, CHUNK_FRAME_PREFIX_BYTES, ChunkSealer, FileKey,
};
use crate::checkpoint::{
    CHECKPOINT_HEADER_BYTES, CHECKPOINT_MAGIC, CHECKPOINT_VERSION, CheckpointError,
    CheckpointHeader, MAX_CHECKPOINT_PLAINTEXT_BYTES, checkpoint_info, open_checkpoint,
    seal_checkpoint,
};
use crate::crypto::{EncryptionKeyPair, KeyEnvelope, SPACE_KEY_BYTES, TAG_BYTES};
use crate::ids::SpaceId;
use crate::keys::DeviceKeyPair;
use zeroize::Zeroizing;

const SIGNER: &str = "device-admin";

fn space() -> SpaceId {
    SpaceId::from_bytes([0x3c; 16])
}

fn pair(byte: u8) -> EncryptionKeyPair {
    EncryptionKeyPair::from_secret(Zeroizing::new([byte; SPACE_KEY_BYTES])).unwrap()
}

fn signer(byte: u8) -> DeviceKeyPair {
    DeviceKeyPair::from_seed(&[byte; 32]).unwrap()
}

/// A payload of `length` bytes that differs at every position modulo 251.
fn payload(length: usize) -> Vec<u8> {
    (0..length).map(|index| (index % 251) as u8).collect()
}

fn seal(payload: &[u8]) -> Vec<u8> {
    seal_checkpoint(&space(), &pair(1).public_key(), SIGNER, &signer(9), payload).unwrap()
}

/// Byte ranges of each frame after the header.
fn frames(sealed: &[u8]) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = CHECKPOINT_HEADER_BYTES;
    while start < sealed.len() {
        let length = u32::from_be_bytes(sealed[start..start + 4].try_into().unwrap()) as usize;
        let end = start + CHUNK_FRAME_PREFIX_BYTES + length;
        ranges.push(start..end);
        start = end;
    }
    ranges
}

#[test]
fn checkpoint_round_trips_small_and_multi_chunk_payloads() {
    for length in [0, 1, BACKUP_CHUNK_BYTES, 2 * BACKUP_CHUNK_BYTES + 17] {
        let sealed = seal(&payload(length));
        let opened = open_checkpoint(&sealed, &pair(1)).unwrap();
        assert_eq!(opened.header.space, space());
        assert_eq!(opened.header.recipient(), pair(1).public_key().key_id());
        assert_eq!(opened.signer_device_id, SIGNER);
        assert_eq!(opened.payload, payload(length));
        assert!(opened.verify_signer(&signer(9).public_key()));
    }
}

#[test]
fn checkpoint_chunks_carry_full_plaintext_before_the_last() {
    let sealed = seal(&payload(2 * BACKUP_CHUNK_BYTES));
    let ranges = frames(&sealed);
    assert_eq!(ranges.len(), 3);
    for range in &ranges[..2] {
        assert_eq!(
            range.len(),
            CHUNK_FRAME_PREFIX_BYTES + BACKUP_CHUNK_BYTES + TAG_BYTES
        );
    }
    assert_eq!(&sealed[..4], &CHECKPOINT_MAGIC);
    assert_eq!(sealed[4], CHECKPOINT_VERSION);
}

#[test]
fn checkpoint_signature_checks_against_the_logged_key_only() {
    let opened = open_checkpoint(&seal(b"rows"), &pair(1)).unwrap();
    assert!(!opened.verify_signer(&signer(8).public_key()));
}

#[test]
fn checkpoint_refuses_another_recipient() {
    let sealed = seal(b"rows");
    assert_eq!(
        open_checkpoint(&sealed, &pair(2)).unwrap_err(),
        CheckpointError::Key
    );
}

#[test]
fn checkpoint_refuses_a_tampered_chunk_header_or_signature() {
    let sealed = seal(&payload(BACKUP_CHUNK_BYTES + 5));
    let ranges = frames(&sealed);
    // A ciphertext byte of each chunk, and the space id, which the envelope info and the AAD
    // both bind.
    for position in [
        ranges[0].start + CHUNK_FRAME_PREFIX_BYTES + 3,
        ranges[1].end - 1,
        5,
    ] {
        let mut tampered = sealed.clone();
        tampered[position] ^= 1;
        let error = open_checkpoint(&tampered, &pair(1)).unwrap_err();
        assert!(
            matches!(
                error,
                CheckpointError::Authentication | CheckpointError::Key
            ),
            "{position}: {error:?}"
        );
    }
}

#[test]
fn checkpoint_refuses_reordered_chunks() {
    let sealed = seal(&payload(3 * BACKUP_CHUNK_BYTES));
    let ranges = frames(&sealed);
    let mut reordered = sealed[..CHECKPOINT_HEADER_BYTES].to_vec();
    reordered.extend_from_slice(&sealed[ranges[1].clone()]);
    reordered.extend_from_slice(&sealed[ranges[0].clone()]);
    for range in &ranges[2..] {
        reordered.extend_from_slice(&sealed[range.clone()]);
    }
    assert_eq!(
        open_checkpoint(&reordered, &pair(1)).unwrap_err(),
        CheckpointError::Authentication
    );
}

#[test]
fn checkpoint_refuses_truncation_at_every_boundary() {
    let sealed = seal(&payload(BACKUP_CHUNK_BYTES + 100));
    let ranges = frames(&sealed);
    // Inside the header, at the end of the header, inside a frame prefix, inside a
    // ciphertext, and at the end of a frame that is not the last.
    for cut in [
        3,
        CHECKPOINT_HEADER_BYTES - 1,
        CHECKPOINT_HEADER_BYTES,
        ranges[0].start + 10,
        ranges[0].end - 1,
        ranges[0].end,
        sealed.len() - 1,
    ] {
        let error = open_checkpoint(&sealed[..cut], &pair(1)).unwrap_err();
        assert!(
            matches!(
                error,
                CheckpointError::Truncated | CheckpointError::Authentication
            ),
            "{cut}: {error:?}"
        );
    }
}

/// A checkpoint of one short chunk keeps a pass over every length cheap; the cuts at chunk
/// boundaries of a longer checkpoint are covered above.
#[test]
fn checkpoint_refuses_every_prefix_and_seeded_mutation() {
    let sealed = seal(b"rows of a short checkpoint");
    assert!(open_checkpoint(&sealed, &pair(1)).is_ok());
    for length in 0..sealed.len() {
        assert!(
            open_checkpoint(&sealed[..length], &pair(1)).is_err(),
            "{length}"
        );
    }
    let mut random = XorShift::new(0x6370_0001);
    for _ in 0..1_500 {
        let mutated = mutate(&sealed, &mut random);
        if mutated != sealed {
            assert!(open_checkpoint(&mutated, &pair(1)).is_err(), "{mutated:?}");
        }
    }
}

#[test]
fn checkpoint_refuses_trailing_bytes_and_a_chunk_after_the_last() {
    let sealed = seal(b"rows");
    let mut extended = sealed.clone();
    extended.push(0);
    assert!(open_checkpoint(&extended, &pair(1)).is_err());
    let mut doubled = sealed.clone();
    doubled.extend_from_slice(&sealed[CHECKPOINT_HEADER_BYTES..]);
    // Bytes after the final chunk are refused before they are opened.
    assert_eq!(
        open_checkpoint(&doubled, &pair(1)).unwrap_err(),
        CheckpointError::Malformed
    );
}

#[test]
fn checkpoint_refuses_wrong_magic_and_version() {
    let mut sealed = seal(b"rows");
    sealed[0] = b'X';
    assert_eq!(
        open_checkpoint(&sealed, &pair(1)).unwrap_err(),
        CheckpointError::NotCheckpoint
    );
    let mut sealed = seal(b"rows");
    sealed[4] = CHECKPOINT_VERSION + 1;
    assert_eq!(
        open_checkpoint(&sealed, &pair(1)).unwrap_err(),
        CheckpointError::Version(CHECKPOINT_VERSION + 1)
    );
    let mut backup = b"GBBK".to_vec();
    backup.extend_from_slice(&sealed[4..]);
    assert_eq!(
        open_checkpoint(&backup, &pair(1)).unwrap_err(),
        CheckpointError::NotCheckpoint
    );
}

#[test]
fn checkpoint_refuses_out_of_bound_chunk_lengths_before_reading_them() {
    let sealed = seal(b"rows");
    let start = CHECKPOINT_HEADER_BYTES;
    for length in [0u32, (TAG_BYTES - 1) as u32, u32::MAX] {
        let mut forged = sealed.clone();
        forged[start..start + 4].copy_from_slice(&length.to_be_bytes());
        assert_eq!(
            open_checkpoint(&forged, &pair(1)).unwrap_err(),
            CheckpointError::Malformed,
            "{length}"
        );
    }
}

/// A backup chunk sealed under the very file key a checkpoint header carries still fails,
/// because its AAD binds the backup header digest.
#[test]
fn checkpoint_refuses_a_backup_chunk_under_the_same_file_key() {
    let key = [0x61u8; 32];
    let recipient = pair(1);
    let envelope =
        KeyEnvelope::seal_secret(&checkpoint_info(&space()), &key, &recipient.public_key())
            .unwrap();
    let header = CheckpointHeader {
        space: space(),
        envelope,
    };
    let (backup, _) = BackupHeader::seal(&space(), None, &recipient.public_key()).unwrap();
    let mut sealer = ChunkSealer::new(&backup, FileKey::from_bytes(key));
    let mut buffer = vec![0u8; 1 + SIGNER.len() + 64];
    buffer[0] = SIGNER.len() as u8;
    buffer[1..1 + SIGNER.len()].copy_from_slice(SIGNER.as_bytes());
    let nonce = sealer.seal_in_place(&mut buffer, true).unwrap();
    let mut forged = header.to_bytes();
    forged.extend_from_slice(&(buffer.len() as u32).to_be_bytes());
    forged.extend_from_slice(&nonce);
    forged.extend_from_slice(&buffer);
    assert_eq!(
        open_checkpoint(&forged, &recipient).unwrap_err(),
        CheckpointError::Authentication
    );
}

#[test]
fn checkpoint_refuses_a_payload_over_the_bound_and_an_invalid_signer() {
    let oversized = vec![0u8; MAX_CHECKPOINT_PLAINTEXT_BYTES];
    assert_eq!(
        seal_checkpoint(
            &space(),
            &pair(1).public_key(),
            SIGNER,
            &signer(9),
            &oversized
        )
        .unwrap_err(),
        CheckpointError::TooLarge
    );
    assert_eq!(
        seal_checkpoint(&space(), &pair(1).public_key(), "", &signer(9), b"rows").unwrap_err(),
        CheckpointError::Malformed
    );
}
