//! Checkpoint grant storage: offers bounded across the relay and per space, ordered full chunks
//! checked against the offered digest, a single opening per fetch secret, deletion after the
//! last chunk is read, expiry, and removal with the space.

use super::{DAY_MS, TempDir, access, admin, claimed_store, code_of, space_id};
use crate::server::unix_time_ms;
use crate::store::{
    AdminChange, CHECKPOINT_READ_WINDOW, CheckpointOffer, CheckpointPolicy, RelayStore,
    RetentionPolicy,
};
use ganbaru_sync_contracts::{AdminKeyPair, SpaceId};
use ganbaru_sync_network::protocol::relay::{
    RELAY_CHECKPOINT_CHUNK_BYTES, RelayCheckpointLocator, RelayCheckpointSecret, RelayRefusalCode,
};
use sha2::{Digest, Sha256};

const NOW_MS: i64 = DAY_MS;

fn locator(byte: u8) -> RelayCheckpointLocator {
    RelayCheckpointLocator::from_bytes([byte; 32])
}

fn secret(byte: u8) -> RelayCheckpointSecret {
    RelayCheckpointSecret::from_bytes([byte; 32])
}

fn offer(at: RelayCheckpointLocator, key: &RelayCheckpointSecret, bytes: &[u8]) -> CheckpointOffer {
    CheckpointOffer {
        locator: at,
        secret_digest: key.digest(),
        size: u64::try_from(bytes.len()).unwrap(),
        digest: Sha256::digest(bytes).into(),
    }
}

/// Bytes that take two chunks, the last one short.
fn two_chunks() -> Vec<u8> {
    (0..RELAY_CHECKPOINT_CHUNK_BYTES + 5)
        .map(|index| u8::try_from(index % 251).unwrap())
        .collect()
}

async fn store_with(
    dir: &TempDir,
    owner: &AdminKeyPair,
    policy: CheckpointPolicy,
) -> (RelayStore, SpaceId) {
    let space = space_id(1);
    let store = claimed_store(
        dir,
        RetentionPolicy::default(),
        space,
        owner,
        &access(&space, 1),
    )
    .await
    .with_checkpoint_policy(policy);
    (store, space)
}

async fn upload(store: &RelayStore, space: &SpaceId, at: RelayCheckpointLocator, bytes: &[u8]) {
    let mut offset = 0usize;
    for piece in bytes.chunks(RELAY_CHECKPOINT_CHUNK_BYTES) {
        let complete = store
            .put_checkpoint_chunk(space, &at, u64::try_from(offset).unwrap(), piece, NOW_MS)
            .await
            .unwrap();
        offset += piece.len();
        assert_eq!(complete, offset == bytes.len());
    }
}

/// Stores a whole one-chunk checkpoint as a device at `epoch` does.
pub(super) async fn store_grant(store: &RelayStore, space: &SpaceId, epoch: u32) {
    let bytes = [7u8; 64];
    store
        .offer_checkpoint(space, epoch, &offer(locator(1), &secret(2), &bytes), NOW_MS)
        .await
        .unwrap();
    upload(store, space, locator(1), &bytes).await;
}

#[tokio::test]
async fn a_checkpoint_is_read_once_by_its_secret_and_then_deleted() {
    let dir = TempDir::new();
    let (store, space) = store_with(&dir, &admin(), CheckpointPolicy::default()).await;
    let bytes = two_chunks();
    store
        .offer_checkpoint(&space, 1, &offer(locator(1), &secret(2), &bytes), NOW_MS)
        .await
        .unwrap();
    // An incomplete checkpoint cannot be opened.
    assert_eq!(
        code_of(store.open_checkpoint(&locator(1), &secret(2), NOW_MS).await),
        RelayRefusalCode::UnknownCheckpoint
    );
    upload(&store, &space, locator(1), &bytes).await;
    // A wrong secret and an unknown locator get the same refusal and consume nothing.
    for (at, key) in [(locator(1), secret(3)), (locator(9), secret(2))] {
        assert_eq!(
            code_of(store.open_checkpoint(&at, &key, NOW_MS).await),
            RelayRefusalCode::UnknownCheckpoint
        );
    }
    // Reading before opening is refused.
    assert_eq!(
        code_of(store.checkpoint_chunk(&locator(1), 0, NOW_MS).await),
        RelayRefusalCode::UnknownCheckpoint
    );
    let opened = store
        .open_checkpoint(&locator(1), &secret(2), NOW_MS)
        .await
        .unwrap();
    assert_eq!(opened.size, u64::try_from(bytes.len()).unwrap());
    assert_eq!(opened.digest, <[u8; 32]>::from(Sha256::digest(&bytes)));
    // A second opening, even with the right secret, is refused.
    assert_eq!(
        code_of(store.open_checkpoint(&locator(1), &secret(2), NOW_MS).await),
        RelayRefusalCode::UnknownCheckpoint
    );
    let chunk = u64::try_from(RELAY_CHECKPOINT_CHUNK_BYTES).unwrap();
    for bad in [1, chunk + 1, opened.size, u64::MAX] {
        assert_eq!(
            code_of(store.checkpoint_chunk(&locator(1), bad, NOW_MS).await),
            RelayRefusalCode::BadRequest,
            "{bad}"
        );
    }
    let first = store
        .checkpoint_chunk(&locator(1), 0, NOW_MS)
        .await
        .unwrap();
    let last = store
        .checkpoint_chunk(&locator(1), chunk, NOW_MS)
        .await
        .unwrap();
    assert_eq!([first, last].concat(), bytes);
    assert_eq!(
        code_of(store.checkpoint_chunk(&locator(1), 0, NOW_MS).await),
        RelayRefusalCode::UnknownCheckpoint
    );
    assert_eq!(store.checkpoint_rows().await.unwrap(), (0, 0));
}

#[tokio::test]
async fn chunks_arrive_in_order_full_and_must_match_the_offered_digest() {
    let dir = TempDir::new();
    let (store, space) = store_with(&dir, &admin(), CheckpointPolicy::default()).await;
    let bytes = two_chunks();
    let at = locator(1);
    store
        .offer_checkpoint(&space, 1, &offer(at, &secret(2), &bytes), NOW_MS)
        .await
        .unwrap();
    let chunk = RELAY_CHECKPOINT_CHUNK_BYTES;
    let cases: [(u64, &[u8]); 4] = [
        (1, &bytes[..chunk]),
        (0, &bytes[..chunk - 1]),
        (0, &bytes[..0]),
        (u64::try_from(chunk).unwrap(), &bytes[chunk..]),
    ];
    for (offset, data) in cases {
        assert_eq!(
            code_of(
                store
                    .put_checkpoint_chunk(&space, &at, offset, data, NOW_MS)
                    .await
            ),
            RelayRefusalCode::BadRequest,
            "{offset} {}",
            data.len()
        );
    }
    // Another space cannot put into this checkpoint.
    assert_eq!(
        code_of(
            store
                .put_checkpoint_chunk(&space_id(2), &at, 0, &bytes[..chunk], NOW_MS)
                .await
        ),
        RelayRefusalCode::UnknownCheckpoint
    );
    // An overrun past the offered size is refused.
    let mut longer = bytes.clone();
    longer.extend_from_slice(&[0; 8]);
    store
        .put_checkpoint_chunk(&space, &at, 0, &longer[..chunk], NOW_MS)
        .await
        .unwrap();
    assert_eq!(
        code_of(
            store
                .put_checkpoint_chunk(
                    &space,
                    &at,
                    u64::try_from(chunk).unwrap(),
                    &longer[chunk..],
                    NOW_MS
                )
                .await
        ),
        RelayRefusalCode::BadRequest
    );
    // Bytes that do not match the digest delete the checkpoint.
    let mut wrong = bytes[chunk..].to_vec();
    wrong[0] ^= 1;
    assert_eq!(
        code_of(
            store
                .put_checkpoint_chunk(&space, &at, u64::try_from(chunk).unwrap(), &wrong, NOW_MS)
                .await
        ),
        RelayRefusalCode::BadRecord
    );
    assert_eq!(
        code_of(
            store
                .put_checkpoint_chunk(&space, &at, 0, &bytes[..chunk], NOW_MS)
                .await
        ),
        RelayRefusalCode::UnknownCheckpoint
    );
    // The locator is free again.
    store
        .offer_checkpoint(&space, 1, &offer(at, &secret(2), &bytes), NOW_MS)
        .await
        .unwrap();
}

#[tokio::test]
async fn offers_are_bounded_across_the_relay_and_per_space() {
    let dir = TempDir::new();
    let policy = CheckpointPolicy {
        max_checkpoints: 3,
        max_bytes: 300,
        max_per_space: 2,
        ..CheckpointPolicy::default()
    };
    let owner = admin();
    let (store, space) = store_with(&dir, &owner, policy).await;
    let other = space_id(2);
    let token = ganbaru_sync_network::protocol::relay::RelaySetupToken::generate().unwrap();
    store
        .add_setup_token(&token, unix_time_ms() + DAY_MS)
        .await
        .unwrap();
    super::claim_with(&store, other, &token, &access(&other, 1), &admin())
        .await
        .unwrap();
    let small = [7u8; 100];
    store
        .offer_checkpoint(&space, 1, &offer(locator(1), &secret(1), &small), NOW_MS)
        .await
        .unwrap();
    assert_eq!(
        code_of(
            store
                .offer_checkpoint(&space, 1, &offer(locator(1), &secret(5), &small), NOW_MS)
                .await
        ),
        RelayRefusalCode::BadRequest
    );
    store
        .offer_checkpoint(&space, 1, &offer(locator(2), &secret(2), &small), NOW_MS)
        .await
        .unwrap();
    assert_eq!(
        code_of(
            store
                .offer_checkpoint(&space, 1, &offer(locator(3), &secret(3), &small), NOW_MS)
                .await
        ),
        RelayRefusalCode::CheckpointFull
    );
    assert_eq!(
        code_of(
            store
                .offer_checkpoint(
                    &other,
                    1,
                    &offer(locator(3), &secret(3), &[1u8; 101]),
                    NOW_MS
                )
                .await
        ),
        RelayRefusalCode::CheckpointFull
    );
    store
        .offer_checkpoint(&other, 1, &offer(locator(3), &secret(3), &small), NOW_MS)
        .await
        .unwrap();
    assert_eq!(
        code_of(
            store
                .offer_checkpoint(&other, 1, &offer(locator(4), &secret(4), &[1u8; 1]), NOW_MS)
                .await
        ),
        RelayRefusalCode::CheckpointFull
    );
    // An unknown space and a session below the current epoch are refused.
    assert_eq!(
        code_of(
            store
                .offer_checkpoint(
                    &space_id(9),
                    1,
                    &offer(locator(5), &secret(5), &small),
                    NOW_MS
                )
                .await
        ),
        RelayRefusalCode::UnknownSpace
    );
    store
        .register_epoch(
            &space,
            1,
            2,
            &access(&space, 2).public_key(),
            b"entry",
            NOW_MS,
        )
        .await
        .unwrap();
    assert_eq!(
        code_of(
            store
                .offer_checkpoint(&space, 1, &offer(locator(5), &secret(5), &small), NOW_MS)
                .await
        ),
        RelayRefusalCode::StaleEpoch
    );
}

#[tokio::test]
async fn grants_expire_and_go_with_a_wiped_or_removed_space() {
    let dir = TempDir::new();
    let policy = CheckpointPolicy {
        lifetime: std::time::Duration::from_secs(60),
        ..CheckpointPolicy::default()
    };
    let owner = admin();
    let (store, space) = store_with(&dir, &owner, policy).await;
    let bytes = [3u8; 10];
    store
        .offer_checkpoint(&space, 1, &offer(locator(1), &secret(1), &bytes), NOW_MS)
        .await
        .unwrap();
    upload(&store, &space, locator(1), &bytes).await;
    let expired = NOW_MS + 60_000;
    assert_eq!(
        code_of(
            store
                .open_checkpoint(&locator(1), &secret(1), expired)
                .await
        ),
        RelayRefusalCode::UnknownCheckpoint
    );
    store
        .offer_checkpoint(&space, 1, &offer(locator(2), &secret(2), &bytes), NOW_MS)
        .await
        .unwrap();
    upload(&store, &space, locator(2), &bytes).await;
    store
        .open_checkpoint(&locator(2), &secret(2), NOW_MS)
        .await
        .unwrap();
    // An opened checkpoint that is never finished is still deleted at expiry.
    store.sweep(expired).await.unwrap();
    assert_eq!(store.checkpoint_rows().await.unwrap(), (0, 0));
    store
        .offer_checkpoint(&space, 1, &offer(locator(3), &secret(3), &bytes), NOW_MS)
        .await
        .unwrap();
    upload(&store, &space, locator(3), &bytes).await;
    store
        .apply_admin(&space, &owner.public_key(), 1, AdminChange::Wipe, NOW_MS)
        .await
        .unwrap();
    assert_eq!(store.checkpoint_rows().await.unwrap(), (0, 0));
    store
        .offer_checkpoint(&space, 1, &offer(locator(4), &secret(4), &bytes), NOW_MS)
        .await
        .unwrap();
    upload(&store, &space, locator(4), &bytes).await;
    assert_eq!(store.checkpoint_rows().await.unwrap(), (1, 1));
    assert!(store.remove_space(&space).await.unwrap());
    assert_eq!(store.checkpoint_rows().await.unwrap(), (0, 0));
}

#[tokio::test]
async fn a_relay_with_checkpoints_turned_off_refuses_offers_and_openings() {
    let dir = TempDir::new();
    let (store, space) = store_with(
        &dir,
        &admin(),
        CheckpointPolicy {
            max_checkpoints: 0,
            ..CheckpointPolicy::default()
        },
    )
    .await;
    assert_eq!(
        code_of(
            store
                .offer_checkpoint(&space, 1, &offer(locator(1), &secret(1), &[1]), NOW_MS)
                .await
        ),
        RelayRefusalCode::CheckpointFull
    );
    assert_eq!(
        code_of(store.open_checkpoint(&locator(1), &secret(1), NOW_MS).await),
        RelayRefusalCode::UnknownCheckpoint
    );
}

#[tokio::test]
async fn an_opened_checkpoint_frees_its_slot_after_the_read_window() {
    let dir = TempDir::new();
    let policy = CheckpointPolicy {
        max_per_space: 1,
        ..CheckpointPolicy::default()
    };
    let owner = admin();
    let (store, space) = store_with(&dir, &owner, policy).await;
    let bytes = two_chunks();
    store
        .offer_checkpoint(&space, 1, &offer(locator(1), &secret(1), &bytes), NOW_MS)
        .await
        .unwrap();
    upload(&store, &space, locator(1), &bytes).await;
    store
        .open_checkpoint(&locator(1), &secret(1), NOW_MS)
        .await
        .unwrap();
    let window = i64::try_from(CHECKPOINT_READ_WINDOW.as_millis()).unwrap();
    // The abandoned read holds the space's one slot until the window ends.
    let inside = NOW_MS + window - 1;
    assert!(
        store
            .offer_checkpoint(&space, 1, &offer(locator(2), &secret(2), &bytes), inside)
            .await
            .is_err()
    );
    store
        .checkpoint_chunk(&locator(1), 0, inside)
        .await
        .unwrap();
    let after = NOW_MS + window;
    assert_eq!(
        code_of(store.checkpoint_chunk(&locator(1), 0, after).await),
        RelayRefusalCode::UnknownCheckpoint
    );
    store
        .offer_checkpoint(&space, 1, &offer(locator(2), &secret(2), &bytes), after)
        .await
        .unwrap();
}

#[tokio::test]
async fn opening_a_checkpoint_never_extends_an_earlier_expiry() {
    let dir = TempDir::new();
    let policy = CheckpointPolicy {
        lifetime: std::time::Duration::from_secs(60),
        ..CheckpointPolicy::default()
    };
    let owner = admin();
    let (store, space) = store_with(&dir, &owner, policy).await;
    let bytes = two_chunks();
    store
        .offer_checkpoint(&space, 1, &offer(locator(1), &secret(1), &bytes), NOW_MS)
        .await
        .unwrap();
    upload(&store, &space, locator(1), &bytes).await;
    store
        .open_checkpoint(&locator(1), &secret(1), NOW_MS + 30_000)
        .await
        .unwrap();
    assert_eq!(
        code_of(
            store
                .checkpoint_chunk(&locator(1), 0, NOW_MS + 60_000)
                .await
        ),
        RelayRefusalCode::UnknownCheckpoint
    );
    store.sweep(NOW_MS + 60_000).await.unwrap();
    assert_eq!(store.checkpoint_rows().await.unwrap(), (0, 0));
}
