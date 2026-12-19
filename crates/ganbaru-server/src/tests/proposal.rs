//! The proposal lane store: who deposits, whom a deposit counts against, who reads and drops, and
//! what epochs, wipes, repairs, and admin changes remove (security invariants 5, 8, and 11).

use super::{TempDir, access, admin, claimed_store, code_of, record, space_id, writer_id};
use crate::limits::SourceKey;
use crate::store::{
    AdminChange, ProposalDepositor, ProposalPage, ProposalPolicy, ProposalShare, RelayStore,
    RetentionPolicy, StoreResult,
};
use ganbaru_sync_contracts::relay::{
    RELAY_NONCE_BYTES, RELAY_PROPOSAL_MAGIC, RELAY_PROPOSAL_VERSION,
};
use ganbaru_sync_contracts::{AdminKeyPair, RelayProposalRecord, SpaceId};
use ganbaru_sync_network::protocol::relay::{MAX_RELAY_PROPOSAL_PAGE, RelayRefusalCode};
use std::net::{IpAddr, Ipv4Addr};

/// A well-formed proposal; the relay never opens the ciphertext.
pub(super) fn lane_proposal(space: SpaceId, id: u16, epoch: u32, fill: u8) -> Vec<u8> {
    let mut bytes = RELAY_PROPOSAL_MAGIC.to_vec();
    bytes.push(RELAY_PROPOSAL_VERSION);
    bytes.extend_from_slice(space.as_bytes());
    let mut proposal_id = [0u8; 32];
    proposal_id[..2].copy_from_slice(&id.to_be_bytes());
    bytes.extend_from_slice(&proposal_id);
    bytes.extend_from_slice(&epoch.to_be_bytes());
    bytes.extend_from_slice(&[7u8; RELAY_NONCE_BYTES]);
    bytes.extend_from_slice(&[fill; 40]);
    bytes
}

fn proposals(space: SpaceId, ids: std::ops::Range<u16>) -> Vec<Vec<u8>> {
    ids.map(|id| lane_proposal(space, id, 1, 1)).collect()
}

fn source(last: u8) -> ProposalDepositor {
    ProposalDepositor::Source(SourceKey::of(IpAddr::V4(Ipv4Addr::new(192, 0, 2, last))))
}

fn signed(key: &AdminKeyPair) -> ProposalDepositor {
    ProposalDepositor::Admin(key.public_key())
}

async fn deposit(
    store: &RelayStore,
    space: SpaceId,
    epoch: u32,
    depositor: &ProposalDepositor,
    records: &[Vec<u8>],
) -> StoreResult<()> {
    let records: Vec<_> = records
        .iter()
        .map(|bytes| {
            let record = RelayProposalRecord::decode(bytes).unwrap();
            (*record.header(), bytes.clone())
        })
        .collect();
    store
        .deposit_proposals(&space, epoch, depositor, &records)
        .await
}

async fn read(store: &RelayStore, space: SpaceId, owner: &AdminKeyPair) -> ProposalPage {
    store
        .pull_proposals(&space, 1, &owner.public_key(), 0, &[])
        .await
        .unwrap()
}

fn records(page: &ProposalPage) -> Vec<Vec<u8>> {
    page.proposals
        .iter()
        .map(|(_, record)| record.clone())
        .collect()
}

async fn vault(
    dir: &TempDir,
    space: SpaceId,
    owner: &AdminKeyPair,
    policy: ProposalPolicy,
) -> RelayStore {
    claimed_store(
        dir,
        RetentionPolicy::default(),
        space,
        owner,
        &access(&space, 1),
    )
    .await
    .with_proposal_policy(policy)
}

async fn change(store: &RelayStore, space: SpaceId, owner: &AdminKeyPair, change: AdminChange) {
    let counter = store.state(&space).await.unwrap().admin_counter + 1;
    store
        .apply_admin(&space, &owner.public_key(), counter, change, 2)
        .await
        .unwrap();
}

fn policy(proposals: u64, unattributed: u64) -> ProposalPolicy {
    let share = ProposalShare {
        proposals,
        bytes: u64::MAX,
    };
    ProposalPolicy {
        admin: share,
        source: share,
        unattributed: ProposalShare {
            proposals: unattributed,
            bytes: u64::MAX,
        },
    }
}

#[tokio::test]
async fn a_deposit_is_read_in_arrival_order_and_a_newer_one_supersedes_its_own() {
    let dir = TempDir::new();
    let (space, owner) = (space_id(1), admin());
    let store = vault(&dir, space, &owner, ProposalPolicy::default()).await;
    let [first, second] = [1, 2].map(|id| lane_proposal(space, id, 1, 1));
    let member = source(1);
    deposit(&store, space, 1, &member, &[first.clone(), second.clone()])
        .await
        .unwrap();
    let resealed = lane_proposal(space, 1, 1, 9);
    deposit(&store, space, 1, &member, std::slice::from_ref(&resealed))
        .await
        .unwrap();
    let page = read(&store, space, &owner).await;
    assert_eq!(records(&page), [second.clone(), resealed.clone()]);
    assert_eq!((page.count, page.more), (2, false));
    // Another depositor's record under the same id stands beside it.
    deposit(&store, space, 1, &source(2), std::slice::from_ref(&first))
        .await
        .unwrap();
    assert_eq!(
        records(&read(&store, space, &owner).await),
        [second, resealed, first]
    );
}

#[tokio::test]
async fn handled_proposals_go_and_their_positions_never_return() {
    let dir = TempDir::new();
    let (space, owner) = (space_id(1), admin());
    let store = vault(&dir, space, &owner, ProposalPolicy::default()).await;
    deposit(&store, space, 1, &source(1), &proposals(space, 1..4))
        .await
        .unwrap();
    let before = read(&store, space, &owner).await;
    let positions: Vec<u64> = before.proposals.iter().map(|(at, _)| *at).collect();
    let rest = store
        .pull_proposals(
            &space,
            1,
            &owner.public_key(),
            positions[0],
            &positions[..2],
        )
        .await
        .unwrap();
    assert_eq!(rest.proposals, before.proposals[2..]);
    assert_eq!(rest.count, 1);
    store
        .pull_proposals(&space, 1, &owner.public_key(), 0, &positions)
        .await
        .unwrap();
    assert!(!store.has_proposal_after(&space, 0).await.unwrap());
    deposit(&store, space, 1, &source(1), &proposals(space, 1..2))
        .await
        .unwrap();
    assert!(
        store
            .has_proposal_after(&space, positions[2])
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn invariant_5_only_an_admin_of_the_space_reads_or_drops() {
    let dir = TempDir::new();
    let (space, owner, stranger) = (space_id(1), admin(), admin());
    let store = vault(&dir, space, &owner, ProposalPolicy::default()).await;
    deposit(&store, space, 1, &source(1), &proposals(space, 1..2))
        .await
        .unwrap();
    let position = read(&store, space, &owner).await.proposals[0].0;
    let refused = store
        .pull_proposals(&space, 1, &stranger.public_key(), 0, &[position])
        .await;
    assert_eq!(code_of(refused), RelayRefusalCode::AdminSignature);
    assert_eq!(read(&store, space, &owner).await.count, 1);
    let refused = deposit(
        &store,
        space,
        1,
        &signed(&stranger),
        &proposals(space, 2..3),
    )
    .await;
    assert_eq!(code_of(refused), RelayRefusalCode::AdminSignature);
    // A position of another space's lane is not the space's to drop.
    let other = space_id(2);
    let token = ganbaru_sync_network::protocol::relay::RelaySetupToken::generate().unwrap();
    let expires_at_ms = super::unix_time_ms() + super::DAY_MS;
    store.add_setup_token(&token, expires_at_ms).await.unwrap();
    super::claim_with(&store, other, &token, &access(&other, 1), &stranger)
        .await
        .unwrap();
    store
        .pull_proposals(&other, 1, &stranger.public_key(), 0, &[position])
        .await
        .unwrap();
    assert_eq!(read(&store, space, &owner).await.count, 1);
}

#[tokio::test]
async fn invariant_11_an_admin_key_evicts_only_its_own_oldest() {
    let dir = TempDir::new();
    let (space, owner, hostile) = (space_id(1), admin(), admin());
    let store = vault(&dir, space, &owner, policy(4, 4)).await;
    change(
        &store,
        space,
        &owner,
        AdminChange::AddKey(hostile.public_key()),
    )
    .await;
    let honest = proposals(space, 1..3);
    deposit(&store, space, 1, &signed(&owner), &honest)
        .await
        .unwrap();
    let member = proposals(space, 3..4);
    deposit(&store, space, 1, &source(1), &member)
        .await
        .unwrap();
    for batch in [100..120, 120..150] {
        deposit(
            &store,
            space,
            1,
            &signed(&hostile),
            &proposals(space, batch),
        )
        .await
        .unwrap();
    }
    let page = read(&store, space, &owner).await;
    assert_eq!(page.count, 7);
    assert_eq!(
        records(&page),
        [honest, member, proposals(space, 146..150)].concat()
    );
}

#[tokio::test]
async fn invariant_11_an_admin_share_is_bounded_in_bytes() {
    let dir = TempDir::new();
    let (space, owner) = (space_id(1), admin());
    let size = lane_proposal(space, 1, 1, 1).len() as u64;
    let mut limits = policy(100, 100);
    limits.admin.bytes = size * 3;
    let store = vault(&dir, space, &owner, limits).await;
    deposit(&store, space, 1, &signed(&owner), &proposals(space, 0..9))
        .await
        .unwrap();
    assert_eq!(
        records(&read(&store, space, &owner).await),
        proposals(space, 6..9)
    );
}

#[tokio::test]
async fn invariant_11_one_source_fills_its_share_and_evicts_nobody() {
    let dir = TempDir::new();
    let (space, owner) = (space_id(1), admin());
    let store = vault(&dir, space, &owner, policy(3, 100)).await;
    let flood = proposals(space, 0..3);
    deposit(&store, space, 1, &source(1), &flood).await.unwrap();
    let refused = deposit(&store, space, 1, &source(1), &proposals(space, 3..4)).await;
    assert_eq!(code_of(refused), RelayRefusalCode::ProposalsFull);
    assert_eq!(records(&read(&store, space, &owner).await), flood);
    // Another source has its own share, and a superseding deposit still fits in a full one.
    deposit(&store, space, 1, &source(2), &proposals(space, 4..5))
        .await
        .unwrap();
    deposit(&store, space, 1, &source(1), &proposals(space, 1..2))
        .await
        .unwrap();
}

#[tokio::test]
async fn invariant_11_one_source_is_bounded_in_bytes() {
    let dir = TempDir::new();
    let (space, owner) = (space_id(1), admin());
    let size = lane_proposal(space, 1, 1, 1).len() as u64;
    let mut limits = policy(100, 100);
    limits.source.bytes = size * 2;
    let store = vault(&dir, space, &owner, limits).await;
    let refused = deposit(&store, space, 1, &source(1), &proposals(space, 0..3)).await;
    assert_eq!(code_of(refused), RelayRefusalCode::ProposalsFull);
    deposit(&store, space, 1, &source(1), &proposals(space, 0..2))
        .await
        .unwrap();
}

#[tokio::test]
async fn invariant_11_many_sources_fill_only_the_unattributed_part() {
    let dir = TempDir::new();
    let (space, owner) = (space_id(1), admin());
    let store = vault(&dir, space, &owner, policy(4, 6)).await;
    for last in 1..=6 {
        deposit(
            &store,
            space,
            1,
            &source(last),
            &proposals(space, u16::from(last)..u16::from(last) + 1),
        )
        .await
        .unwrap();
    }
    let refused = deposit(&store, space, 1, &source(7), &proposals(space, 7..8)).await;
    assert_eq!(code_of(refused), RelayRefusalCode::ProposalsFull);
    // Admin proposals, records, and authorization records keep their room.
    deposit(&store, space, 1, &signed(&owner), &proposals(space, 50..54))
        .await
        .unwrap();
    assert_eq!(read(&store, space, &owner).await.count, 10);
    assert_eq!(store.state(&space).await.unwrap().stored_bytes, 0);
    let lane = super::authorization::lane_record(space, 1, 1, 1);
    let header = *ganbaru_sync_contracts::RelayAuthorizationRecord::decode(&lane)
        .unwrap()
        .header();
    store
        .push_authorization(&space, 1, &owner.public_key(), &[(header, lane)], 1)
        .await
        .unwrap();
}

#[tokio::test]
async fn invariant_11_the_unattributed_part_is_bounded_in_bytes() {
    let dir = TempDir::new();
    let (space, owner) = (space_id(1), admin());
    let size = lane_proposal(space, 1, 1, 1).len() as u64;
    let mut limits = policy(100, 100);
    limits.unattributed.bytes = size * 2;
    let store = vault(&dir, space, &owner, limits).await;
    deposit(&store, space, 1, &source(1), &proposals(space, 0..2))
        .await
        .unwrap();
    let refused = deposit(&store, space, 1, &source(2), &proposals(space, 2..3)).await;
    assert_eq!(code_of(refused), RelayRefusalCode::ProposalsFull);
}

#[tokio::test]
async fn invariant_8_only_the_current_epoch_deposits_and_a_new_epoch_empties_the_lane() {
    let dir = TempDir::new();
    let (space, owner) = (space_id(1), admin());
    let store = vault(&dir, space, &owner, ProposalPolicy::default()).await;
    for foreign in [
        lane_proposal(space, 1, 2, 1),
        lane_proposal(space_id(9), 1, 1, 1),
    ] {
        let refused = deposit(&store, space, 1, &source(1), &[foreign]).await;
        assert_eq!(code_of(refused), RelayRefusalCode::BadRecord);
    }
    deposit(&store, space, 1, &source(1), &proposals(space, 1..2))
        .await
        .unwrap();
    store
        .register_epoch(&space, 1, 2, &access(&space, 2).public_key(), b"e", 2)
        .await
        .unwrap();
    assert!(!store.has_proposal_after(&space, 0).await.unwrap());
    let late = deposit(&store, space, 1, &source(1), &proposals(space, 1..2)).await;
    assert_eq!(code_of(late), RelayRefusalCode::StaleEpoch);
    let late = store
        .pull_proposals(&space, 1, &owner.public_key(), 0, &[])
        .await;
    assert_eq!(code_of(late), RelayRefusalCode::StaleEpoch);
}

#[tokio::test]
async fn a_removed_admin_key_loses_its_share_and_a_wipe_or_repair_empties_the_lane() {
    let dir = TempDir::new();
    let (space, owner, second) = (space_id(1), admin(), admin());
    let store = vault(&dir, space, &owner, ProposalPolicy::default()).await;
    change(
        &store,
        space,
        &owner,
        AdminChange::AddKey(second.public_key()),
    )
    .await;
    let own = proposals(space, 1..2);
    deposit(&store, space, 1, &signed(&owner), &own)
        .await
        .unwrap();
    deposit(&store, space, 1, &signed(&second), &proposals(space, 2..3))
        .await
        .unwrap();
    change(
        &store,
        space,
        &owner,
        AdminChange::RemoveKey(second.public_key()),
    )
    .await;
    assert_eq!(records(&read(&store, space, &owner).await), own);
    change(&store, space, &owner, AdminChange::Wipe).await;
    assert_eq!(read(&store, space, &owner).await.count, 0);
    deposit(&store, space, 1, &signed(&owner), &own)
        .await
        .unwrap();
    let repair = AdminChange::RelayEpochRepair {
        epoch: 1,
        access_key: access(&space, 1).public_key(),
        direction: ganbaru_sync_network::protocol::relay::RelayRepairDirection::Keep,
        entry: None,
        revoked_through: 0,
    };
    change(&store, space, &owner, repair).await;
    assert_eq!(read(&store, space, &owner).await.count, 0);
}

#[tokio::test]
async fn pages_are_bounded() {
    let dir = TempDir::new();
    let (space, owner) = (space_id(1), admin());
    let store = vault(&dir, space, &owner, policy(1_000, 1_000)).await;
    let total = u16::try_from(MAX_RELAY_PROPOSAL_PAGE).unwrap() + 3;
    deposit(&store, space, 1, &source(1), &proposals(space, 0..total))
        .await
        .unwrap();
    let first = read(&store, space, &owner).await;
    assert_eq!(first.proposals.len(), MAX_RELAY_PROPOSAL_PAGE);
    assert!(first.more);
    let last = first.proposals.last().unwrap().0;
    let rest = store
        .pull_proposals(&space, 1, &owner.public_key(), last, &[])
        .await
        .unwrap();
    assert_eq!((rest.proposals.len(), rest.more), (3, false));
}

#[test]
fn proposals_refuse_other_formats() {
    let bytes = lane_proposal(space_id(1), 1, 1, 1);
    assert!(RelayProposalRecord::decode(&bytes).is_ok());
    for cut in 0..bytes.len().min(80) {
        assert!(RelayProposalRecord::decode(&bytes[..cut]).is_err());
    }
    let operation = record(space_id(1), writer_id(1), 1, 1, 1, 40);
    assert!(RelayProposalRecord::decode(&operation).is_err());
}
