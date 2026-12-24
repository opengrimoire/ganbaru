//! The log head store: who stores and reads a head, how many a space keeps, and what epochs,
//! wipes, and repairs remove (security invariants 5, 8, and 11).

use super::{TempDir, access, admin, claim_with, claimed_store, code_of, space_id};
use crate::store::{AdminChange, MAX_RELAY_HEADS, RelayStore, RetentionPolicy, StoreResult};
use ganbaru_sync_contracts::relay::{RELAY_HEAD_MAGIC, RELAY_HEAD_VERSION, RELAY_NONCE_BYTES};
use ganbaru_sync_contracts::{AdminKeyPair, RelayHeadId, RelayHeadRecord, SpaceId};
use ganbaru_sync_network::protocol::relay::{RelayRefusalCode, RelaySetupToken};

pub(super) fn head_id(id: u32) -> RelayHeadId {
    let mut bytes = [0u8; 32];
    bytes[..4].copy_from_slice(&id.to_be_bytes());
    RelayHeadId::from_bytes(bytes)
}

/// A well-formed head; the relay never opens the ciphertext.
pub(super) fn lane_head(space: SpaceId, id: u32, epoch: u32, fill: u8) -> Vec<u8> {
    let mut bytes = RELAY_HEAD_MAGIC.to_vec();
    bytes.push(RELAY_HEAD_VERSION);
    bytes.extend_from_slice(space.as_bytes());
    bytes.extend_from_slice(head_id(id).as_bytes());
    bytes.extend_from_slice(&epoch.to_be_bytes());
    bytes.extend_from_slice(&[7u8; RELAY_NONCE_BYTES]);
    bytes.extend_from_slice(&[fill; 40]);
    bytes
}

async fn put(
    store: &RelayStore,
    space: SpaceId,
    epoch: u32,
    signer: &AdminKeyPair,
    record: &[u8],
) -> StoreResult<()> {
    let header = *RelayHeadRecord::decode(record).unwrap().header();
    store
        .put_head(&space, epoch, &signer.public_key(), &header, record)
        .await
}

async fn vault(dir: &TempDir, space: SpaceId, owner: &AdminKeyPair) -> RelayStore {
    claimed_store(
        dir,
        RetentionPolicy::default(),
        space,
        owner,
        &access(&space, 1),
    )
    .await
}

async fn missing(store: &RelayStore, space: SpaceId, epoch: u32, id: u32) -> bool {
    match store.head(&space, epoch, &head_id(id)).await {
        Ok(_) => false,
        refused => {
            assert_eq!(code_of(refused), RelayRefusalCode::NotFound);
            true
        }
    }
}

#[tokio::test]
async fn a_head_is_read_by_its_id_and_a_newer_one_replaces_it() {
    let dir = TempDir::new();
    let (space, owner) = (space_id(1), admin());
    let store = vault(&dir, space, &owner).await;
    assert!(missing(&store, space, 1, 1).await);
    for fill in [1, 2] {
        let record = lane_head(space, 1, 1, fill);
        put(&store, space, 1, &owner, &record).await.unwrap();
        assert_eq!(store.head(&space, 1, &head_id(1)).await.unwrap(), record);
    }
    assert!(missing(&store, space, 1, 2).await);
    // A head counts against nothing the space's records are kept under.
    assert_eq!(store.state(&space).await.unwrap().stored_bytes, 0);
}

#[tokio::test]
async fn invariant_5_only_an_admin_stores_a_head_of_its_space_at_the_current_epoch() {
    let dir = TempDir::new();
    let (space, owner, stranger) = (space_id(1), admin(), admin());
    let store = vault(&dir, space, &owner).await;
    let other = space_id(2);
    let token = RelaySetupToken::generate().unwrap();
    let expires_at_ms = super::unix_time_ms() + super::DAY_MS;
    store.add_setup_token(&token, expires_at_ms).await.unwrap();
    claim_with(&store, other, &token, &access(&other, 1), &stranger)
        .await
        .unwrap();
    let record = lane_head(space, 1, 1, 1);
    for (signer, epoch, record, code) in [
        (&stranger, 1, &record, RelayRefusalCode::AdminSignature),
        (&owner, 2, &record, RelayRefusalCode::StaleEpoch),
        (
            &owner,
            1,
            &lane_head(other, 1, 1, 1),
            RelayRefusalCode::BadRecord,
        ),
        (
            &owner,
            1,
            &lane_head(space, 1, 2, 1),
            RelayRefusalCode::BadRecord,
        ),
    ] {
        let refused = put(&store, space, epoch, signer, record).await;
        assert_eq!(code_of(refused), code);
    }
    put(&store, space, 1, &owner, &record).await.unwrap();
    // The id of one space names nothing in another, and an old credential reads nothing.
    assert!(missing(&store, other, 1, 1).await);
    let refused = store.head(&space, 2, &head_id(1)).await;
    assert_eq!(code_of(refused), RelayRefusalCode::StaleEpoch);
}

#[tokio::test]
async fn invariant_11_a_space_keeps_a_fixed_number_of_heads_and_the_oldest_go() {
    let dir = TempDir::new();
    let (space, owner) = (space_id(1), admin());
    let store = vault(&dir, space, &owner).await;
    for id in 0..=MAX_RELAY_HEADS {
        put(&store, space, 1, &owner, &lane_head(space, id, 1, 1))
            .await
            .unwrap();
    }
    assert!(missing(&store, space, 1, 0).await);
    for id in 1..=MAX_RELAY_HEADS {
        assert!(!missing(&store, space, 1, id).await, "{id}");
    }
}

#[tokio::test]
async fn invariant_8_a_new_epoch_a_wipe_and_a_repair_remove_every_head() {
    let space = space_id(1);
    for change in [
        None,
        Some(AdminChange::Wipe),
        Some(AdminChange::RelayEpochRepair {
            epoch: 1,
            access_key: access(&space, 1).public_key(),
            direction: ganbaru_sync_network::protocol::relay::RelayRepairDirection::Keep,
            entry: None,
            revoked_through: 0,
        }),
    ] {
        let dir = TempDir::new();
        let owner = admin();
        let store = vault(&dir, space, &owner).await;
        put(&store, space, 1, &owner, &lane_head(space, 1, 1, 1))
            .await
            .unwrap();
        let epoch = match change {
            Some(change) => {
                store
                    .apply_admin(&space, &owner.public_key(), 1, change, 2)
                    .await
                    .unwrap();
                1
            }
            None => {
                let next = access(&space, 2).public_key();
                store
                    .register_epoch(&space, 1, 2, &next, b"e", 2)
                    .await
                    .unwrap();
                2
            }
        };
        assert!(missing(&store, space, epoch, 1).await, "epoch {epoch}");
    }
}
