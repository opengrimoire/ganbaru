//! Authorized claims in the store: who may claim, the cap per claimant, and the quota a claimant
//! shares with the spaces it claimed.

use super::{
    DAY_MS, TempDir, access, admin, claim_with, claimed_store, code_of, header_of, open_store,
    record, space_id, writer_id,
};
use crate::store::{
    AdminChange, ClaimAuthority, ClaimPolicy, ClaimRequest, RelayStore, RetentionPolicy, StoreError,
};
use ganbaru_handoff::protocol::relay::{RelayRefusalCode, RelaySetupToken};
use ganbaru_sync_contracts::{AdminKeyPair, SpaceId};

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

#[tokio::test]
async fn a_claimant_and_its_claims_share_one_quota() {
    let dir = TempDir::new();
    let (owner, other) = (admin(), admin());
    let store = vault_store(&dir, RetentionPolicy::default(), space_id(1), &owner).await;
    fill(&store, space_id(1), 1..=1).await;
    let one = stored(&store, space_id(1)).await;
    drop(store);
    // Room for six records across the group.
    let store = open_store(
        &dir,
        RetentionPolicy {
            quota_bytes: one * 6,
            ..RetentionPolicy::default()
        },
    )
    .await;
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
    fill(&store, space_id(9), 1..=6).await;
    fill(&store, space_id(2), 1..=2).await;
    fill(&store, space_id(3), 1..=3).await;
    assert_eq!(stored(&store, space_id(3)).await, one * 3);
    // The group is full: the space that holds the most gives up its own oldest records.
    fill(&store, space_id(3), 4..=6).await;
    assert_eq!(stored(&store, space_id(1)).await, one);
    assert_eq!(stored(&store, space_id(2)).await, one * 2);
    assert_eq!(stored(&store, space_id(3)).await, one * 3);
    // Writes to the claimant count too, and take from the largest space of the group.
    fill(&store, space_id(1), 2..=2).await;
    assert_eq!(stored(&store, space_id(1)).await, one * 2);
    assert_eq!(stored(&store, space_id(3)).await, one * 2);
    // A space outside the group is untouched.
    assert_eq!(stored(&store, space_id(9)).await, one * 6);

    // Without their claimant the claimed spaces still share one quota.
    assert!(store.remove_space(&space_id(1)).await.unwrap());
    fill(&store, space_id(2), 3..=8).await;
    let left = stored(&store, space_id(2)).await + stored(&store, space_id(3)).await;
    assert_eq!(left, one * 6);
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
