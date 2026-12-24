//! Authorized claims in the store: who may claim, the cap per claimant that spaces and mailboxes
//! share, and the quota a claimant shares with the spaces it claimed.

use super::{
    DAY_MS, TempDir, access, admin, chunk, chunk_header, claim_with, claimed_store, code_of,
    header_of, record, space_id, writer_id,
};
use crate::store::{
    AdminChange, ClaimAuthority, ClaimPolicy, ClaimRequest, MailboxPolicy, RelayStore,
    RetentionPolicy, StoreError,
};
use ganbaru_sync_contracts::mailbox::MailboxId;
use ganbaru_sync_contracts::{AdminKeyPair, MailboxOwnerKeyPair, MailboxOwnerPublicKey, SpaceId};
use ganbaru_sync_network::protocol::relay::{RelayRefusalCode, RelaySetupToken};

const FILL_BYTES: usize = 1000;
const NO_AGE_LIMIT: i64 = 1;

/// Claims `space` for a fresh admin, whose key it returns, on the authority of `claimant`.
async fn claim_under(
    store: &RelayStore,
    space: SpaceId,
    claimant: SpaceId,
    signer: &AdminKeyPair,
) -> Result<AdminKeyPair, StoreError> {
    let owner = admin();
    let admins = [owner.public_key()];
    store
        .claim(
            &ClaimRequest {
                space,
                authority: ClaimAuthority::Claimant {
                    space: claimant,
                    signer: signer.public_key(),
                },
                epoch: 1,
                access_key: access(&space, 1).public_key(),
                admins: &admins,
                counter: 1,
            },
            1,
        )
        .await?;
    Ok(owner)
}

async fn vault_store(
    dir: &TempDir,
    retention: RetentionPolicy,
    space: SpaceId,
    owner: &AdminKeyPair,
) -> RelayStore {
    claimed_store(dir, retention, space, owner, &access(&space, 1)).await
}

async fn stored(store: &RelayStore, space: SpaceId) -> u64 {
    store.state(&space).await.unwrap().stored_bytes
}

async fn fill(store: &RelayStore, space: SpaceId, seqs: std::ops::RangeInclusive<u64>) {
    for seq in seqs {
        let bytes = record(space, writer_id(1), seq, 1, 5, FILL_BYTES);
        store
            .push(&space, 1, &[(header_of(&bytes), bytes)], NO_AGE_LIMIT)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn an_admin_of_a_claimed_space_claims_further_spaces_without_a_token() {
    let dir = TempDir::new();
    let owner = admin();
    let store = vault_store(&dir, RetentionPolicy::default(), space_id(1), &owner).await;
    let token = RelaySetupToken::generate().unwrap();
    store.add_setup_token(&token, i64::MAX).await.unwrap();

    claim_under(&store, space_id(2), space_id(1), &owner)
        .await
        .unwrap();
    store.credential(&space_id(2), 1).await.unwrap();
    // The claim spent no setup token.
    claim_with(
        &store,
        space_id(3),
        &token,
        &access(&space_id(3), 1),
        &admin(),
    )
    .await
    .unwrap();
    // A claimed space is not claimed over.
    for taken in [space_id(2), space_id(3)] {
        assert_eq!(
            code_of(claim_under(&store, taken, space_id(1), &owner).await),
            RelayRefusalCode::SpaceExists
        );
    }
}

#[tokio::test]
async fn unknown_derived_and_foreign_claimants_get_the_same_refusal() {
    let dir = TempDir::new();
    let owner = admin();
    let store = vault_store(&dir, RetentionPolicy::default(), space_id(1), &owner).await;
    let shared_owner = claim_under(&store, space_id(2), space_id(1), &owner)
        .await
        .unwrap();

    let refusals = [
        // Unknown claimant.
        claim_under(&store, space_id(3), space_id(9), &owner).await,
        // A key outside the claimant's admin set, the other space's admin included.
        claim_under(&store, space_id(3), space_id(1), &admin()).await,
        claim_under(&store, space_id(3), space_id(1), &shared_owner).await,
        // A space claimed by another space claims nothing.
        claim_under(&store, space_id(3), space_id(2), &shared_owner).await,
        // The new space cannot answer for itself.
        claim_under(&store, space_id(1), space_id(1), &owner).await,
        // A stranger does not learn that the space exists.
        claim_under(&store, space_id(2), space_id(1), &admin()).await,
    ];
    let texts: Vec<String> = refusals
        .into_iter()
        .map(|refusal| refusal.unwrap_err().to_string())
        .collect();
    assert!(texts[0].contains("AdminSignature"));
    assert!(texts.iter().all(|text| *text == texts[0]), "{texts:?}");
    assert_eq!(store.spaces().await.unwrap().len(), 2);
}

#[tokio::test]
async fn a_removed_admin_and_a_removed_claimant_claim_nothing() {
    let dir = TempDir::new();
    let (owner, demoted) = (admin(), admin());
    let store = vault_store(&dir, RetentionPolicy::default(), space_id(1), &owner).await;
    let signer = owner.public_key();
    store
        .apply_admin(
            &space_id(1),
            &signer,
            1,
            AdminChange::AddKey(demoted.public_key()),
            1,
        )
        .await
        .unwrap();
    claim_under(&store, space_id(2), space_id(1), &demoted)
        .await
        .unwrap();
    store
        .apply_admin(
            &space_id(1),
            &signer,
            2,
            AdminChange::RemoveKey(demoted.public_key()),
            1,
        )
        .await
        .unwrap();
    assert_eq!(
        code_of(claim_under(&store, space_id(3), space_id(1), &demoted).await),
        RelayRefusalCode::AdminSignature
    );

    assert!(store.remove_space(&space_id(1)).await.unwrap());
    assert_eq!(
        code_of(claim_under(&store, space_id(3), space_id(1), &owner).await),
        RelayRefusalCode::AdminSignature
    );
    // What it claimed stays.
    store.credential(&space_id(2), 1).await.unwrap();
}

#[tokio::test]
async fn claims_stop_at_the_cap_of_each_claimant() {
    let dir = TempDir::new();
    let (owner, other) = (admin(), admin());
    let store = vault_store(&dir, RetentionPolicy::default(), space_id(1), &owner)
        .await
        .with_claim_policy(ClaimPolicy {
            max_claims_per_claimant: 2,
        });
    let token = RelaySetupToken::generate().unwrap();
    store.add_setup_token(&token, i64::MAX).await.unwrap();
    let key = access(&space_id(2), 1);
    claim_with(&store, space_id(2), &token, &key, &other)
        .await
        .unwrap();

    for byte in [10, 11] {
        claim_under(&store, space_id(byte), space_id(1), &owner)
            .await
            .unwrap();
    }
    assert_eq!(
        code_of(claim_under(&store, space_id(12), space_id(1), &owner).await),
        RelayRefusalCode::ClaimLimit
    );
    // Another claimant has its own cap.
    claim_under(&store, space_id(12), space_id(2), &other)
        .await
        .unwrap();
    // Removing a claimed space frees its place.
    assert!(store.remove_space(&space_id(10)).await.unwrap());
    claim_under(&store, space_id(13), space_id(1), &owner)
        .await
        .unwrap();
    // Removing the claimant and claiming it again does not reset its count.
    assert!(store.remove_space(&space_id(1)).await.unwrap());
    let again = RelaySetupToken::generate().unwrap();
    store.add_setup_token(&again, i64::MAX).await.unwrap();
    let key = access(&space_id(1), 1);
    claim_with(&store, space_id(1), &again, &key, &owner)
        .await
        .unwrap();
    assert_eq!(
        code_of(claim_under(&store, space_id(14), space_id(1), &owner).await),
        RelayRefusalCode::ClaimLimit
    );
}

#[tokio::test]
async fn a_cap_of_zero_turns_authorized_claims_off_and_keeps_claimed_spaces() {
    let dir = TempDir::new();
    let owner = admin();
    let store = vault_store(&dir, RetentionPolicy::default(), space_id(1), &owner).await;
    claim_under(&store, space_id(2), space_id(1), &owner)
        .await
        .unwrap();
    let off = store.with_claim_policy(ClaimPolicy {
        max_claims_per_claimant: 0,
    });
    assert_eq!(
        code_of(claim_under(&off, space_id(3), space_id(1), &owner).await),
        RelayRefusalCode::ClaimLimit
    );
    off.credential(&space_id(2), 1).await.unwrap();
}

#[tokio::test]
async fn malformed_authorized_claims_leave_nothing_behind() {
    let dir = TempDir::new();
    let owner = admin();
    let store = vault_store(&dir, RetentionPolicy::default(), space_id(1), &owner).await;
    let key = admin().public_key();
    let claim = |epoch, admins, counter| ClaimRequest {
        space: space_id(2),
        authority: ClaimAuthority::Claimant {
            space: space_id(1),
            signer: owner.public_key(),
        },
        epoch,
        access_key: access(&space_id(2), 1).public_key(),
        admins,
        counter,
    };
    for bad in [
        claim(0, &[key][..], 1),
        claim(1, &[], 1),
        claim(1, &[key, key], 1),
        claim(1, &[key], u64::MAX),
    ] {
        assert!(matches!(
            store.claim(&bad, 1).await,
            Err(StoreError::Refused(..))
        ));
    }
    assert_eq!(store.spaces().await.unwrap().len(), 1);
}

/// Encoded size of one record that [`fill`] pushes.
fn one_record() -> u64 {
    record(space_id(1), writer_id(1), 1, 1, 5, FILL_BYTES).len() as u64
}

/// A store whose quota holds `records` records, with space 1 claimed by setup token.
async fn store_for(dir: &TempDir, records: u64, owner: &AdminKeyPair) -> RelayStore {
    let retention = RetentionPolicy {
        quota_bytes: one_record() * records,
        ..RetentionPolicy::default()
    };
    vault_store(dir, retention, space_id(1), owner).await
}

async fn limit(store: &RelayStore, space: SpaceId) -> u64 {
    store.state(&space).await.unwrap().quota_bytes
}

async fn floor(store: &RelayStore, space: SpaceId) -> u64 {
    store.state(&space).await.unwrap().writers[0].floor
}

#[test]
fn the_parts_of_a_quota_add_up_to_it() {
    for quota_bytes in [0, 1, 7, 8, u64::MAX] {
        let retention = RetentionPolicy {
            quota_bytes,
            ..RetentionPolicy::default()
        };
        let sum = retention
            .claimant_bytes()
            .checked_add(retention.claimed_bytes());
        assert_eq!(sum, Some(quota_bytes));
    }
}

#[tokio::test]
async fn a_flooded_shared_space_trims_nothing_of_the_vault() {
    let dir = TempDir::new();
    let owner = admin();
    let store = store_for(&dir, 8, &owner).await;
    let (vault, shared) = (space_id(1), space_id(2));
    claim_under(&store, shared, vault, &owner).await.unwrap();
    fill(&store, vault, 1..=3).await;
    let sealed = chunk(vault, [7; 32], 1, 0, 1, 3);
    store
        .put_asset_chunk(&vault, 1, &chunk_header(&sealed), &sealed, NO_AGE_LIMIT)
        .await
        .unwrap();
    let before = store.state(&vault).await.unwrap();
    // The vault stays the largest space while the flood begins.
    fill(&store, shared, 1..=2).await;
    fill(&store, shared, 3..=20).await;
    let flood = chunk(shared, [8; 32], 1, 0, 1, 3);
    store
        .put_asset_chunk(&shared, 1, &chunk_header(&flood), &flood, NO_AGE_LIMIT)
        .await
        .unwrap();
    store.sweep(NO_AGE_LIMIT).await.unwrap();
    assert_eq!(store.state(&vault).await.unwrap(), before);
    assert_eq!(
        store
            .asset_chunk(&vault, 1, &[7; 32], 0, NO_AGE_LIMIT)
            .await
            .unwrap(),
        sealed
    );
    assert!(stored(&store, shared).await <= one_record() * 4);
    assert!(floor(&store, shared).await > 1);
}

#[tokio::test]
async fn a_full_vault_leaves_shared_spaces_room_and_trims_only_itself() {
    let dir = TempDir::new();
    let owner = admin();
    let store = store_for(&dir, 8, &owner).await;
    let one = one_record();
    let (vault, shared) = (space_id(1), space_id(2));
    claim_under(&store, shared, vault, &owner).await.unwrap();
    fill(&store, vault, 1..=8).await;
    assert_eq!(stored(&store, vault).await, one * 4);
    fill(&store, shared, 1..=4).await;
    assert_eq!(stored(&store, shared).await, one * 4);
    // More of the vault trims the vault, also in a sweep, and never the shared space.
    fill(&store, vault, 9..=12).await;
    store.sweep(NO_AGE_LIMIT).await.unwrap();
    assert_eq!(stored(&store, vault).await, one * 4);
    assert_eq!(floor(&store, vault).await, 9);
    assert_eq!(stored(&store, shared).await, one * 4);
    assert_eq!(floor(&store, shared).await, 1);
}

#[tokio::test]
async fn a_first_claim_halves_the_vault_and_the_last_removal_restores_it() {
    let dir = TempDir::new();
    let owner = admin();
    let store = store_for(&dir, 8, &owner).await;
    let one = one_record();
    let (vault, shared) = (space_id(1), space_id(2));
    fill(&store, vault, 1..=8).await;
    assert_eq!(stored(&store, vault).await, one * 8);
    assert_eq!(limit(&store, vault).await, one * 8);

    let shared_owner = claim_under(&store, shared, vault, &owner).await.unwrap();
    claim_under(&store, space_id(3), vault, &owner)
        .await
        .unwrap();
    assert_eq!(limit(&store, vault).await, one * 4);
    assert_eq!(limit(&store, shared).await, one * 4);
    // Neither the claim nor a shared push trims the vault; the sweep does, and only the vault.
    fill(&store, shared, 1..=4).await;
    assert_eq!(stored(&store, vault).await, one * 8);
    store.sweep(NO_AGE_LIMIT).await.unwrap();
    assert_eq!(stored(&store, vault).await, one * 4);
    assert_eq!(stored(&store, shared).await, one * 4);

    store
        .apply_admin(
            &shared,
            &shared_owner.public_key(),
            2,
            AdminChange::RemoveSpace,
            1,
        )
        .await
        .unwrap();
    assert_eq!(limit(&store, vault).await, one * 4);
    assert!(store.remove_space(&space_id(3)).await.unwrap());
    assert_eq!(limit(&store, vault).await, one * 8);
    fill(&store, vault, 9..=12).await;
    assert_eq!(stored(&store, vault).await, one * 8);
    store.sweep(NO_AGE_LIMIT).await.unwrap();
    assert_eq!(stored(&store, vault).await, one * 8);
}

#[tokio::test]
async fn claimed_spaces_share_their_limit_and_the_largest_gives_way() {
    let dir = TempDir::new();
    let (owner, other) = (admin(), admin());
    let store = store_for(&dir, 8, &owner).await;
    let one = one_record();
    let token = RelaySetupToken::generate().unwrap();
    store.add_setup_token(&token, i64::MAX).await.unwrap();
    let key = access(&space_id(9), 1);
    claim_with(&store, space_id(9), &token, &key, &other)
        .await
        .unwrap();
    for byte in [2, 3] {
        claim_under(&store, space_id(byte), space_id(1), &owner)
            .await
            .unwrap();
    }
    fill(&store, space_id(9), 1..=8).await;
    fill(&store, space_id(2), 1..=1).await;
    fill(&store, space_id(3), 1..=6).await;
    assert_eq!(stored(&store, space_id(2)).await, one);
    assert_eq!(stored(&store, space_id(3)).await, one * 3);
    // A space outside the group is untouched and has the whole quota.
    assert_eq!(stored(&store, space_id(9)).await, one * 8);
    assert_eq!(limit(&store, space_id(9)).await, one * 8);

    // Without their claimant the claimed spaces keep the same limit.
    assert!(store.remove_space(&space_id(1)).await.unwrap());
    assert_eq!(limit(&store, space_id(2)).await, one * 4);
    fill(&store, space_id(2), 2..=8).await;
    store.sweep(NO_AGE_LIMIT).await.unwrap();
    let left = stored(&store, space_id(2)).await + stored(&store, space_id(3)).await;
    assert_eq!(left, one * 4);
}

#[tokio::test]
async fn a_removed_claimant_is_not_claimed_under_another_one() {
    let dir = TempDir::new();
    let (owner, other) = (admin(), admin());
    let store = vault_store(&dir, RetentionPolicy::default(), space_id(1), &owner).await;
    let token = RelaySetupToken::generate().unwrap();
    store.add_setup_token(&token, i64::MAX).await.unwrap();
    let key = access(&space_id(9), 1);
    claim_with(&store, space_id(9), &token, &key, &other)
        .await
        .unwrap();
    claim_under(&store, space_id(2), space_id(1), &owner)
        .await
        .unwrap();
    assert!(store.remove_space(&space_id(1)).await.unwrap());
    assert_eq!(
        code_of(claim_under(&store, space_id(1), space_id(9), &other).await),
        RelayRefusalCode::SpaceExists
    );
    // A signer outside the claimant learns nothing about it.
    assert_eq!(
        code_of(claim_under(&store, space_id(1), space_id(9), &owner).await),
        RelayRefusalCode::AdminSignature
    );
    assert!(store.remove_space(&space_id(2)).await.unwrap());
    claim_under(&store, space_id(1), space_id(9), &other)
        .await
        .unwrap();
}

#[tokio::test]
async fn age_trims_each_space_of_a_claimant() {
    let dir = TempDir::new();
    let owner = admin();
    let store = vault_store(&dir, RetentionPolicy::default(), space_id(1), &owner).await;
    claim_under(&store, space_id(2), space_id(1), &owner)
        .await
        .unwrap();
    fill(&store, space_id(1), 1..=1).await;
    fill(&store, space_id(2), 1..=1).await;
    let late = i64::try_from(RetentionPolicy::default().max_age.as_millis()).unwrap() + DAY_MS;
    store.sweep(late).await.unwrap();
    assert_eq!(stored(&store, space_id(1)).await, 0);
    assert_eq!(stored(&store, space_id(2)).await, 0);
}

fn mailbox(byte: u8) -> MailboxId {
    MailboxId::from_bytes([byte; 16])
}

fn mailbox_owner(byte: u8) -> MailboxOwnerPublicKey {
    MailboxOwnerKeyPair::from_seed(&[byte; 32])
        .unwrap()
        .public_key()
}

/// Creates mailbox `byte` for owner `byte` on the authority of `signer`, an admin of `claimant`.
async fn mailbox_under(
    store: &RelayStore,
    byte: u8,
    claimant: SpaceId,
    signer: &AdminKeyPair,
) -> Result<(), StoreError> {
    store
        .create_mailbox_authorized(
            &mailbox(byte),
            &mailbox_owner(byte),
            &claimant,
            &signer.public_key(),
            1,
        )
        .await
}

#[tokio::test]
async fn an_admin_of_a_claimed_space_creates_mailboxes_without_a_token() {
    let dir = TempDir::new();
    let owner = admin();
    let store = vault_store(&dir, RetentionPolicy::default(), space_id(1), &owner).await;
    let token = RelaySetupToken::generate().unwrap();
    store.add_setup_token(&token, i64::MAX).await.unwrap();

    mailbox_under(&store, 1, space_id(1), &owner).await.unwrap();
    assert_eq!(
        store.mailbox_owner(&mailbox(1)).await.unwrap(),
        mailbox_owner(1)
    );
    // The creation spent no setup token.
    store
        .create_mailbox(&mailbox(2), &mailbox_owner(2), &token, 1)
        .await
        .unwrap();
    assert_eq!(
        code_of(mailbox_under(&store, 1, space_id(1), &owner).await),
        RelayRefusalCode::MailboxExists
    );
}

#[tokio::test]
async fn unknown_derived_and_foreign_mailbox_claimants_get_the_same_refusal() {
    let dir = TempDir::new();
    let owner = admin();
    let store = vault_store(&dir, RetentionPolicy::default(), space_id(1), &owner).await;
    let shared_owner = claim_under(&store, space_id(2), space_id(1), &owner)
        .await
        .unwrap();
    mailbox_under(&store, 9, space_id(1), &owner).await.unwrap();

    let refusals = [
        // Unknown claimant.
        mailbox_under(&store, 1, space_id(9), &owner).await,
        // A key outside the claimant's admin set, the other space's admin included.
        mailbox_under(&store, 1, space_id(1), &admin()).await,
        mailbox_under(&store, 1, space_id(1), &shared_owner).await,
        // A space claimed by another space creates no mailboxes.
        mailbox_under(&store, 1, space_id(2), &shared_owner).await,
        // A stranger does not learn that the mailbox exists.
        mailbox_under(&store, 9, space_id(1), &admin()).await,
    ];
    let texts: Vec<String> = refusals
        .into_iter()
        .map(|refusal| refusal.unwrap_err().to_string())
        .collect();
    assert!(texts[0].contains("AdminSignature"));
    assert!(texts.iter().all(|text| *text == texts[0]), "{texts:?}");
    assert_eq!(store.mailbox_count().await.unwrap(), 1);
}

#[tokio::test]
async fn mailboxes_and_spaces_share_the_claim_cap_and_removal_frees_a_place() {
    let dir = TempDir::new();
    let owner = admin();
    let store = vault_store(&dir, RetentionPolicy::default(), space_id(1), &owner)
        .await
        .with_claim_policy(ClaimPolicy {
            max_claims_per_claimant: 2,
        });
    claim_under(&store, space_id(2), space_id(1), &owner)
        .await
        .unwrap();
    mailbox_under(&store, 1, space_id(1), &owner).await.unwrap();
    assert_eq!(
        code_of(mailbox_under(&store, 2, space_id(1), &owner).await),
        RelayRefusalCode::ClaimLimit
    );
    assert_eq!(
        code_of(claim_under(&store, space_id(3), space_id(1), &owner).await),
        RelayRefusalCode::ClaimLimit
    );
    // Removing the mailbox frees its place.
    store
        .remove_mailbox(&mailbox(1), &mailbox_owner(1))
        .await
        .unwrap();
    mailbox_under(&store, 2, space_id(1), &owner).await.unwrap();

    // A mailbox outlives its claimant and keeps counting for it.
    assert!(store.remove_space(&space_id(1)).await.unwrap());
    assert_eq!(
        store.mailbox_owner(&mailbox(2)).await.unwrap(),
        mailbox_owner(2)
    );
    let again = RelaySetupToken::generate().unwrap();
    store.add_setup_token(&again, i64::MAX).await.unwrap();
    let key = access(&space_id(1), 1);
    claim_with(&store, space_id(1), &again, &key, &owner)
        .await
        .unwrap();
    assert_eq!(
        code_of(mailbox_under(&store, 3, space_id(1), &owner).await),
        RelayRefusalCode::ClaimLimit
    );
}

#[tokio::test]
async fn a_space_named_by_mailboxes_is_not_claimed_under_another_space() {
    let dir = TempDir::new();
    let (owner, other) = (admin(), admin());
    let store = vault_store(&dir, RetentionPolicy::default(), space_id(1), &owner).await;
    let token = RelaySetupToken::generate().unwrap();
    store.add_setup_token(&token, i64::MAX).await.unwrap();
    let key = access(&space_id(2), 1);
    claim_with(&store, space_id(2), &token, &key, &other)
        .await
        .unwrap();
    mailbox_under(&store, 1, space_id(2), &other).await.unwrap();
    assert!(store.remove_space(&space_id(2)).await.unwrap());
    assert_eq!(
        code_of(claim_under(&store, space_id(2), space_id(1), &owner).await),
        RelayRefusalCode::SpaceExists
    );
}

#[tokio::test]
async fn authorized_mailboxes_respect_the_global_cap_and_a_zero_claim_cap() {
    let dir = TempDir::new();
    let owner = admin();
    let store = vault_store(&dir, RetentionPolicy::default(), space_id(1), &owner)
        .await
        .with_mailbox_policy(MailboxPolicy {
            max_mailboxes: 1,
            ..MailboxPolicy::default()
        });
    mailbox_under(&store, 1, space_id(1), &owner).await.unwrap();
    assert_eq!(
        code_of(mailbox_under(&store, 2, space_id(1), &owner).await),
        RelayRefusalCode::MailboxFull
    );
    let off = store.with_claim_policy(ClaimPolicy {
        max_claims_per_claimant: 0,
    });
    assert_eq!(
        code_of(mailbox_under(&off, 2, space_id(1), &owner).await),
        RelayRefusalCode::ClaimLimit
    );
    assert_eq!(off.mailbox_count().await.unwrap(), 1);
}

/// A store whose vault is `space`, as the server with the full copy sets it.
async fn companion_store(dir: &TempDir, retention: RetentionPolicy, space: SpaceId) -> RelayStore {
    let store = RelayStore::open(&dir.0.join("relay.sqlite"), retention)
        .await
        .unwrap();
    store.set_vault_claimant(&space, &[]).await.unwrap();
    store
}

#[tokio::test]
async fn admins_of_the_vault_claim_without_its_space_on_the_relay() {
    let dir = TempDir::new();
    let (owner, other) = (admin(), admin());
    let store = companion_store(&dir, RetentionPolicy::default(), space_id(1)).await;
    let claims = |space, signer| claim_under(&store, space, space_id(1), signer);
    // Without a key nobody claims.
    assert_eq!(
        code_of(claims(space_id(2), &owner).await),
        RelayRefusalCode::AdminSignature
    );

    let admins = [owner.public_key(), other.public_key()];
    store
        .set_vault_claimant(&space_id(1), &admins)
        .await
        .unwrap();
    let shared_owner = claims(space_id(2), &owner).await.unwrap();
    claims(space_id(3), &other).await.unwrap();
    for (space, claimant, signer) in [
        // A stranger, the admin of a shared space, and a shared space as the claimant.
        (space_id(4), space_id(1), &admin()),
        (space_id(4), space_id(1), &shared_owner),
        (space_id(4), space_id(2), &shared_owner),
        // The space of the vault itself.
        (space_id(1), space_id(1), &owner),
        (space_id(1), space_id(2), &shared_owner),
    ] {
        assert_eq!(
            code_of(claim_under(&store, space, claimant, signer).await),
            RelayRefusalCode::AdminSignature
        );
    }
    let ids: Vec<SpaceId> = store
        .spaces()
        .await
        .unwrap()
        .iter()
        .map(|space| space.space)
        .collect();
    assert_eq!(ids, [space_id(2), space_id(3)]);
}

#[tokio::test]
async fn an_admin_removed_from_the_vault_claims_and_creates_nothing_more() {
    let dir = TempDir::new();
    let (owner, removed) = (admin(), admin());
    let store = companion_store(&dir, RetentionPolicy::default(), space_id(1)).await;
    let admins = [owner.public_key(), removed.public_key()];
    store
        .set_vault_claimant(&space_id(1), &admins)
        .await
        .unwrap();
    claim_under(&store, space_id(2), space_id(1), &removed)
        .await
        .unwrap();

    for left in [&admins[..1], &[]] {
        store.set_vault_claimant(&space_id(1), left).await.unwrap();
        assert_eq!(
            code_of(claim_under(&store, space_id(3), space_id(1), &removed).await),
            RelayRefusalCode::AdminSignature
        );
        let created = mailbox_under(&store, 1, space_id(1), &removed).await;
        assert_eq!(code_of(created), RelayRefusalCode::AdminSignature);
    }
    // What was claimed before keeps working.
    store.credential(&space_id(2), 1).await.unwrap();
}

#[tokio::test]
async fn spaces_of_a_vault_share_the_quota_and_age_out_without_a_row_for_the_vault() {
    let dir = TempDir::new();
    let owner = admin();
    let retention = RetentionPolicy {
        quota_bytes: 20 * FILL_BYTES as u64,
        ..RetentionPolicy::default()
    };
    let store = companion_store(&dir, retention, space_id(1)).await;
    let admins = [owner.public_key()];
    store
        .set_vault_claimant(&space_id(1), &admins)
        .await
        .unwrap();
    for space in [space_id(2), space_id(3)] {
        claim_under(&store, space, space_id(1), &owner)
            .await
            .unwrap();
        fill(&store, space, 1..=12).await;
    }
    let total = stored(&store, space_id(2)).await + stored(&store, space_id(3)).await;
    assert!(total <= retention.claimed_bytes(), "{total} bytes");
    assert!(total > 0);

    store.sweep(1000 * DAY_MS).await.unwrap();
    for space in [space_id(2), space_id(3)] {
        assert_eq!(stored(&store, space).await, 0);
    }
}

#[tokio::test]
async fn a_store_with_a_size_limit_refuses_writes_past_it_and_keeps_answering() {
    const MAX_BYTES: u64 = 512 * 1024;
    let dir = TempDir::new();
    let path = dir.0.join("relay.sqlite");
    let store = RelayStore::open_within(&path, RetentionPolicy::default(), MAX_BYTES)
        .await
        .unwrap();
    let owner = admin();
    let admins = [owner.public_key()];
    store
        .set_vault_claimant(&space_id(1), &admins)
        .await
        .unwrap();
    claim_under(&store, space_id(2), space_id(1), &owner)
        .await
        .unwrap();
    let mut stored_records = 0;
    let failure = loop {
        let bytes = record(
            space_id(2),
            writer_id(1),
            stored_records + 1,
            1,
            5,
            8 * 1024,
        );
        let pushed = store
            .push(&space_id(2), 1, &[(header_of(&bytes), bytes)], NO_AGE_LIMIT)
            .await;
        match pushed {
            Ok(_) => stored_records += 1,
            Err(error) => break error,
        }
        assert!(stored_records < 100);
    };
    assert!(matches!(failure, StoreError::Database(_)), "{failure}");
    assert!(stored_records > 0);
    assert!(std::fs::metadata(&path).unwrap().len() <= MAX_BYTES);
    store.credential(&space_id(2), 1).await.unwrap();
    store.set_vault_claimant(&space_id(1), &[]).await.unwrap();
}
