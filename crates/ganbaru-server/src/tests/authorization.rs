//! The authorization record lane store: who writes it, what a credential reads, its bounds, and
//! what wipes and repairs remove.

use super::{DAY_MS, TempDir, access, admin, claimed_store, code_of, record, space_id, writer_id};
use crate::store::{AdminChange, AuthorizationPolicy, RelayStore, RetentionPolicy, StoreResult};
use ganbaru_sync_contracts::relay::{
    RELAY_AUTHORIZATION_MAGIC, RELAY_AUTHORIZATION_VERSION, RELAY_NONCE_BYTES,
};
use ganbaru_sync_contracts::{AdminKeyPair, RelayAuthorizationRecord, SpaceId};
use ganbaru_sync_network::protocol::relay::{MAX_RELAY_AUTHORIZATION_PAGE, RelayRefusalCode};

/// A well-formed lane record; the relay never opens the ciphertext.
pub(super) fn lane_record(space: SpaceId, id: u16, epoch: u32, fill: u8) -> Vec<u8> {
    let mut bytes = RELAY_AUTHORIZATION_MAGIC.to_vec();
    bytes.push(RELAY_AUTHORIZATION_VERSION);
    bytes.extend_from_slice(space.as_bytes());
    let mut record_id = [0u8; 32];
    record_id[..2].copy_from_slice(&id.to_be_bytes());
    bytes.extend_from_slice(&record_id);
    bytes.extend_from_slice(&epoch.to_be_bytes());
    bytes.extend_from_slice(&[7u8; RELAY_NONCE_BYTES]);
    bytes.extend_from_slice(&[fill; 40]);
    bytes
}

async fn push(
    store: &RelayStore,
    space: SpaceId,
    epoch: u32,
    signer: &AdminKeyPair,
    records: &[Vec<u8>],
) -> StoreResult<()> {
    let records: Vec<_> = records
        .iter()
        .map(|bytes| {
            let record = RelayAuthorizationRecord::decode(bytes).unwrap();
            (*record.header(), bytes.clone())
        })
        .collect();
    store
        .push_authorization(&space, epoch, &signer.public_key(), &records, 1)
        .await
}

async fn stored(store: &RelayStore, space: SpaceId) -> u64 {
    store.state(&space).await.unwrap().stored_bytes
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

#[tokio::test]
async fn records_are_read_in_arrival_order_and_stored_once() {
    let dir = TempDir::new();
    let (space, owner) = (space_id(1), admin());
    let store = vault(&dir, space, &owner).await;
    let records = [
        lane_record(space, 9, 1, 1),
        lane_record(space, 3, 1, 1),
        lane_record(space, 5, 1, 1),
    ];
    push(&store, space, 1, &owner, &records[..2]).await.unwrap();
    push(&store, space, 1, &owner, &records).await.unwrap();
    let page = store.pull_authorization(&space, 1, 0).await.unwrap();
    assert_eq!(page.records, records);
    assert_eq!((page.count, page.more), (3, false));
    assert_eq!(page.cursor, page.head);
    assert_eq!(
        stored(&store, space).await,
        records.iter().map(Vec::len).sum::<usize>() as u64
    );
    let after = store
        .pull_authorization(&space, 1, page.head)
        .await
        .unwrap();
    assert!(after.records.is_empty());
    assert_eq!((after.cursor, after.count), (page.head, 3));
    assert!(
        !store
            .has_authorization_after(&space, 1, page.head)
            .await
            .unwrap()
    );

    // Other bytes under a stored id replace it at a new position and move the byte count.
    let mut replacement = lane_record(space, 9, 1, 2);
    replacement.push(0);
    push(&store, space, 1, &owner, std::slice::from_ref(&replacement))
        .await
        .unwrap();
    let after = store
        .pull_authorization(&space, 1, page.head)
        .await
        .unwrap();
    assert_eq!(after.records, [replacement]);
    assert_eq!(after.count, 3);
    assert_eq!(
        stored(&store, space).await,
        records.iter().map(Vec::len).sum::<usize>() as u64 + 1
    );
}

#[tokio::test]
async fn only_an_admin_writes_at_the_current_epoch_of_the_named_space() {
    let dir = TempDir::new();
    let (space, owner) = (space_id(1), admin());
    let store = vault(&dir, space, &owner).await;
    let own = [lane_record(space, 1, 1, 1)];
    assert_eq!(
        code_of(push(&store, space, 1, &admin(), &own).await),
        RelayRefusalCode::AdminSignature
    );
    assert_eq!(
        code_of(push(&store, space_id(2), 1, &owner, &own).await),
        RelayRefusalCode::UnknownSpace
    );
    for foreign in [
        lane_record(space_id(2), 2, 1, 1),
        lane_record(space, 2, 2, 1),
    ] {
        let batch = [own[0].clone(), foreign];
        assert_eq!(
            code_of(push(&store, space, 1, &owner, &batch).await),
            RelayRefusalCode::BadRecord
        );
    }
    store
        .register_epoch(&space, 1, 2, &access(&space, 2).public_key(), b"e", 2)
        .await
        .unwrap();
    for epoch in [1, 3] {
        assert_eq!(
            code_of(push(&store, space, epoch, &owner, &own).await),
            RelayRefusalCode::StaleEpoch
        );
    }
    // A refused batch stores nothing.
    let page = store.pull_authorization(&space, 2, 0).await.unwrap();
    assert_eq!((page.count, page.head), (0, 0));
    assert_eq!(stored(&store, space).await, 0);
}

#[tokio::test]
async fn an_older_credential_reads_only_its_epochs() {
    let dir = TempDir::new();
    let (space, owner) = (space_id(1), admin());
    let store = vault(&dir, space, &owner).await;
    let first = lane_record(space, 1, 1, 1);
    let second = lane_record(space, 2, 2, 1);
    push(&store, space, 1, &owner, std::slice::from_ref(&first))
        .await
        .unwrap();
    store
        .register_epoch(&space, 1, 2, &access(&space, 2).public_key(), b"e", 2)
        .await
        .unwrap();
    push(&store, space, 2, &owner, std::slice::from_ref(&second))
        .await
        .unwrap();
    let old = store.pull_authorization(&space, 1, 0).await.unwrap();
    assert_eq!((old.records, old.count), (vec![first], 1));
    assert!(
        !store
            .has_authorization_after(&space, 1, old.head)
            .await
            .unwrap()
    );
    assert!(
        store
            .has_authorization_after(&space, 2, old.head)
            .await
            .unwrap()
    );
    let new = store.pull_authorization(&space, 2, old.head).await.unwrap();
    assert_eq!((new.records, new.count), (vec![second], 2));
}

#[tokio::test]
async fn a_full_lane_refuses_new_records_and_keeps_the_old() {
    let dir = TempDir::new();
    let (space, owner) = (space_id(1), admin());
    let size = lane_record(space, 1, 1, 1).len() as u64;
    let store = vault(&dir, space, &owner)
        .await
        .with_authorization_policy(AuthorizationPolicy {
            max_records: 3,
            max_bytes: size * 2,
        });
    let records = [1, 2, 3].map(|id| lane_record(space, id, 1, 1));
    push(&store, space, 1, &owner, &records[..2]).await.unwrap();
    assert_eq!(
        code_of(push(&store, space, 1, &owner, &records[2..]).await),
        RelayRefusalCode::AuthorizationFull
    );
    let store = store.with_authorization_policy(AuthorizationPolicy {
        max_records: 2,
        max_bytes: size * 8,
    });
    assert_eq!(
        code_of(push(&store, space, 1, &owner, &records[2..]).await),
        RelayRefusalCode::AuthorizationFull
    );
    // A retry of stored records is not new.
    push(&store, space, 1, &owner, &records[..2]).await.unwrap();
    assert_eq!(stored(&store, space).await, size * 2);
}

#[tokio::test]
async fn retention_never_trims_the_lane() {
    let dir = TempDir::new();
    let (space, owner) = (space_id(1), admin());
    let retention = RetentionPolicy {
        quota_bytes: 256,
        ..RetentionPolicy::default()
    };
    let store = claimed_store(&dir, retention, space, &owner, &access(&space, 1)).await;
    let records = [1, 2, 3].map(|id| lane_record(space, id, 1, 1));
    push(&store, space, 1, &owner, &records).await.unwrap();
    store
        .enforce_retention(&space, 4_000 * DAY_MS)
        .await
        .unwrap();
    let page = store.pull_authorization(&space, 1, 0).await.unwrap();
    assert_eq!(page.records, records);
}

#[tokio::test]
async fn pages_are_bounded() {
    let dir = TempDir::new();
    let (space, owner) = (space_id(1), admin());
    let store = vault(&dir, space, &owner).await;
    let total = MAX_RELAY_AUTHORIZATION_PAGE + 3;
    let records: Vec<_> = (0..total)
        .map(|id| lane_record(space, u16::try_from(id).unwrap(), 1, 1))
        .collect();
    push(&store, space, 1, &owner, &records).await.unwrap();
    let first = store.pull_authorization(&space, 1, 0).await.unwrap();
    assert_eq!(first.records.len(), MAX_RELAY_AUTHORIZATION_PAGE);
    assert!(first.more && first.cursor < first.head);
    let rest = store
        .pull_authorization(&space, 1, first.cursor)
        .await
        .unwrap();
    assert_eq!((rest.records.len(), rest.more), (3, false));
    assert_eq!(rest.cursor, rest.head);
}

#[tokio::test]
async fn a_wipe_empties_the_lane_and_never_reuses_a_position() {
    let dir = TempDir::new();
    let (space, owner) = (space_id(1), admin());
    let store = vault(&dir, space, &owner).await;
    let lane = [lane_record(space, 1, 1, 1)];
    push(&store, space, 1, &owner, &lane).await.unwrap();
    let before = store.pull_authorization(&space, 1, 0).await.unwrap();
    store
        .apply_admin(&space, &owner.public_key(), 1, AdminChange::Wipe, 2)
        .await
        .unwrap();
    let wiped = store.pull_authorization(&space, 1, 0).await.unwrap();
    assert_eq!((wiped.count, wiped.head), (0, 0));
    assert_eq!(stored(&store, space).await, 0);
    push(&store, space, 1, &owner, &lane).await.unwrap();
    let again = store.pull_authorization(&space, 1, 0).await.unwrap();
    assert!(again.head > before.head);
}

#[tokio::test]
async fn a_repair_deletes_the_records_above_the_repaired_epoch() {
    let dir = TempDir::new();
    let (space, owner) = (space_id(1), admin());
    let first_key = access(&space, 1);
    let store = claimed_store(&dir, RetentionPolicy::default(), space, &owner, &first_key).await;
    let kept = lane_record(space, 1, 1, 1);
    push(&store, space, 1, &owner, std::slice::from_ref(&kept))
        .await
        .unwrap();
    store
        .register_epoch(&space, 1, 2, &access(&space, 2).public_key(), b"e", 2)
        .await
        .unwrap();
    push(&store, space, 2, &owner, &[lane_record(space, 2, 2, 1)])
        .await
        .unwrap();
    store
        .apply_admin(
            &space,
            &owner.public_key(),
            1,
            AdminChange::RelayEpochRepair {
                epoch: 1,
                access_key: first_key.public_key(),
                direction: ganbaru_sync_network::protocol::relay::RelayRepairDirection::Lower,
                entry: None,
                revoked_through: 0,
            },
            3,
        )
        .await
        .unwrap();
    let page = store.pull_authorization(&space, 1, 0).await.unwrap();
    assert_eq!(stored(&store, space).await, kept.len() as u64);
    assert_eq!(page.records, [kept]);
}

#[test]
fn lane_records_refuse_other_formats() {
    let bytes = lane_record(space_id(1), 1, 1, 1);
    assert!(RelayAuthorizationRecord::decode(&bytes).is_ok());
    let operation = record(space_id(1), writer_id(1), 1, 1, 1, 40);
    assert!(RelayAuthorizationRecord::decode(&operation).is_err());
}
