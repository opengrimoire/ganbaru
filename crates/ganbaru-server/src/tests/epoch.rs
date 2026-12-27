//! What a credential below the current epoch may do: the catch-up window and its end, the one
//! entry a credential catching up reads, revocation by an admin's repair, and what a rotation
//! and a repair delete.

use super::checkpoint::store_grant;
use super::{
    DAY_MS, TempDir, access, admin, claimed_store, code_of, open_store, record, space_id, writer_id,
};
use crate::store::EpochStanding::{self, CatchUp, Closed, Current};
use crate::store::{
    AdminChange, EpochPolicy, MAX_SPACE_EPOCH_ENTRY_BYTES, RelayStore, RetentionPolicy, StoreError,
};
use ganbaru_sync_contracts::{AdminKeyPair, RelayAccessKeyPair, RelayAccessPublicKey, SpaceId};
use ganbaru_sync_network::protocol::relay::{
    MAX_RELAY_EPOCH_ENTRY_BYTES, RelayRefusalCode, RelayRepairDirection,
};
use std::time::Duration;

const WINDOW_MS: i64 = 30 * DAY_MS;
/// How many epochs of a test space have an access key, more than any test registers.
const EPOCH_KEYS: u32 = 128;

/// A space at epoch 1, its admin, and the access keys of its epochs.
struct Space {
    dir: TempDir,
    store: RelayStore,
    space: SpaceId,
    owner: AdminKeyPair,
    keys: Vec<RelayAccessKeyPair>,
    counter: u64,
}

impl Space {
    async fn new() -> Self {
        let dir = TempDir::new();
        let space = space_id(1);
        let owner = admin();
        let keys: Vec<RelayAccessKeyPair> = (1..=EPOCH_KEYS)
            .map(|epoch| access(&space, epoch))
            .collect();
        let store = claimed_store(&dir, RetentionPolicy::default(), space, &owner, &keys[0]).await;
        Self {
            dir,
            store,
            space,
            owner,
            keys,
            counter: 0,
        }
    }

    fn key(&self, epoch: u32) -> RelayAccessPublicKey {
        self.keys[epoch as usize - 1].public_key()
    }

    async fn register(&self, epoch: u32, now_ms: i64) {
        self.store
            .register_epoch(
                &self.space,
                epoch - 1,
                epoch,
                &self.key(epoch),
                format!("entry {epoch}").as_bytes(),
                now_ms,
            )
            .await
            .unwrap();
    }

    /// Registers `epoch` with `entry`.
    async fn register_entry(
        &self,
        epoch: u32,
        entry: &[u8],
        now_ms: i64,
    ) -> Result<(), StoreError> {
        self.store
            .register_epoch(
                &self.space,
                epoch - 1,
                epoch,
                &self.key(epoch),
                entry,
                now_ms,
            )
            .await
    }

    /// Fills the space with entries of the largest size and returns the newest epoch.
    async fn fill(&self, now_ms: i64) -> u32 {
        let largest = vec![7; MAX_RELAY_EPOCH_ENTRY_BYTES];
        let room = usize::try_from(MAX_SPACE_EPOCH_ENTRY_BYTES).unwrap() / largest.len();
        let newest = u32::try_from(room).unwrap() + 1;
        for epoch in 2..=newest {
            self.register_entry(epoch, &largest, now_ms).await.unwrap();
        }
        newest
    }

    /// The epochs whose entries the relay keeps.
    async fn kept(&self) -> Vec<u32> {
        let mut kept = Vec::new();
        loop {
            let after = kept.last().copied().unwrap_or(0);
            let page = self.store.epochs(&self.space, after).await.unwrap();
            kept.extend(page.entries.into_iter().map(|(epoch, _)| epoch));
            if !page.more {
                return kept;
            }
        }
    }

    async fn repair(
        &mut self,
        epoch: u32,
        key: &RelayAccessPublicKey,
        entry: Option<&[u8]>,
        revoked_through: u32,
        now_ms: i64,
    ) -> Result<(), StoreError> {
        let current = self.store.state(&self.space).await.unwrap().current_epoch;
        let change = AdminChange::RelayEpochRepair {
            epoch,
            access_key: *key,
            direction: RelayRepairDirection::between(current, epoch)
                .unwrap_or(RelayRepairDirection::Raise),
            entry: entry.map(<[u8]>::to_vec),
            revoked_through,
        };
        let applied = self
            .store
            .apply_admin(
                &self.space,
                &self.owner.public_key(),
                self.counter + 1,
                change,
                now_ms,
            )
            .await;
        if applied.is_ok() {
            self.counter += 1;
        }
        applied.map(|_| ())
    }

    async fn revoke(&mut self, epoch: u32, through: u32, now_ms: i64) {
        let key = self.key(epoch);
        self.repair(epoch, &key, None, through, now_ms)
            .await
            .unwrap();
    }

    async fn standing(&self, epoch: u32, now_ms: i64) -> EpochStanding {
        self.store
            .standing(&self.space, epoch, now_ms)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn an_old_credential_catches_up_for_the_window_and_is_closed_after_it() {
    let space = Space::new().await;
    assert_eq!(space.standing(1, 0).await, Current);
    space.register(2, 100).await;
    assert_eq!(space.standing(2, 100).await, Current);
    assert_eq!(space.standing(1, 100).await, CatchUp);
    assert_eq!(space.standing(1, 100 + WINDOW_MS - 1).await, CatchUp);
    assert_eq!(space.standing(1, 100 + WINDOW_MS).await, Closed);
    assert_eq!(space.standing(2, 100 + WINDOW_MS).await, Current);
    assert_eq!(space.standing(3, 100).await, Closed);
    assert_eq!(space.standing(0, 100).await, Closed);
    assert_eq!(
        code_of(space.store.standing(&space_id(9), 1, 100).await),
        RelayRefusalCode::UnknownSpace
    );
}

#[tokio::test]
async fn a_window_that_ended_stays_closed_when_the_clock_goes_back_and_the_relay_restarts() {
    let space = Space::new().await;
    space.register(2, 100).await;
    assert_eq!(space.standing(1, 100 + WINDOW_MS).await, Closed);
    assert_eq!(space.standing(1, 101).await, Closed);
    let reopened = open_store(&space.dir, RetentionPolicy::default()).await;
    assert_eq!(
        reopened.standing(&space.space, 1, 101).await.unwrap(),
        Closed
    );
}

#[tokio::test]
async fn the_sweep_closes_ended_windows_without_a_request() {
    let space = Space::new().await;
    space.register(2, 100).await;
    space.register(3, 200).await;
    space.store.sweep(150 + WINDOW_MS).await.unwrap();
    assert_eq!(space.standing(1, 101).await, Closed);
    assert_eq!(space.standing(2, 201).await, CatchUp);
}

#[tokio::test]
async fn a_clock_before_the_registration_serves_nothing_to_an_old_credential() {
    let space = Space::new().await;
    space.register(2, WINDOW_MS).await;
    assert_eq!(space.standing(1, WINDOW_MS - 1).await, Closed);
    // Nothing ended, so the window is there once the clock is right again.
    assert_eq!(space.standing(1, WINDOW_MS).await, CatchUp);
}

#[tokio::test]
async fn each_rotation_of_a_quick_series_has_its_own_window() {
    let space = Space::new().await;
    space.register(2, 100).await;
    space.register(3, 200).await;
    space.register(4, 300).await;
    for (epoch, registered) in [(1, 100), (2, 200), (3, 300)] {
        assert_eq!(space.standing(epoch, 300).await, CatchUp, "{epoch}");
        let page = space
            .store
            .catch_up_entry(&space.space, epoch, 0)
            .await
            .unwrap();
        let next = epoch + 1;
        assert_eq!(page.current_epoch, next);
        assert_eq!(page.entries, [(next, format!("entry {next}").into_bytes())]);
        assert!(!page.more);
        let after = space
            .store
            .catch_up_entry(&space.space, epoch, next)
            .await
            .unwrap();
        assert!(after.entries.is_empty());
        assert_eq!(
            space.standing(epoch, registered + WINDOW_MS).await,
            Closed,
            "{epoch}"
        );
    }
}

#[tokio::test]
async fn an_entry_goes_once_no_credential_reads_it_and_its_access_key_stays() {
    let mut space = Space::new().await;
    space.register(2, 100).await;
    space.register(3, 200).await;
    space.register(4, 300).await;
    space.store.sweep(100 + WINDOW_MS - 1).await.unwrap();
    assert_eq!(space.kept().await, [2, 3, 4]);
    space.store.sweep(100 + WINDOW_MS).await.unwrap();
    assert_eq!(space.kept().await, [3, 4]);
    for epoch in [2, 3] {
        assert_eq!(
            space.standing(epoch, 100 + WINDOW_MS).await,
            CatchUp,
            "{epoch}"
        );
        let page = space
            .store
            .catch_up_entry(&space.space, epoch, 0)
            .await
            .unwrap();
        let next = epoch + 1;
        assert_eq!(page.entries, [(next, format!("entry {next}").into_bytes())]);
    }
    space.store.sweep(300 + 2 * WINDOW_MS).await.unwrap();
    assert_eq!(space.kept().await, [4]);
    // A repair that keeps the stored key deletes nothing written under it, so the key is known.
    let writer = writer_id(1);
    let bytes = record(space.space, writer, 1, 4, 1, 32);
    super::push_one(&space.store, &bytes, 400).await;
    let key = space.key(4);
    space.repair(4, &key, None, 0, 500).await.unwrap();
    assert_eq!(
        space
            .store
            .pull(&space.space, 4, &Default::default())
            .await
            .unwrap()
            .records,
        [bytes]
    );
    let key = space.key(2);
    space.repair(2, &key, None, 0, 600).await.unwrap();
    assert_eq!(space.standing(2, 600).await, Current);
}

#[tokio::test]
async fn a_registration_past_the_entry_limit_is_refused_and_a_repeated_one_succeeds() {
    let space = Space::new().await;
    let newest = space.fill(100).await;
    assert_eq!(
        code_of(space.register_entry(newest + 1, b"one more", 200).await),
        RelayRefusalCode::AuthorizationFull
    );
    assert_eq!(space.standing(newest, 200).await, Current);
    assert_eq!(space.kept().await.len(), newest as usize - 1);
    space.register_entry(newest, b"again", 200).await.unwrap();
    // The ended windows make room again.
    space
        .register_entry(newest + 1, b"one more", 100 + WINDOW_MS)
        .await
        .unwrap();
    assert_eq!(space.kept().await, [newest + 1]);
}

#[tokio::test]
async fn an_admin_repairs_a_space_at_its_entry_limit() {
    let mut space = Space::new().await;
    let newest = space.fill(100).await;
    let largest = vec![9; MAX_RELAY_EPOCH_ENTRY_BYTES];
    let next = access(&space.space, newest + 1).public_key();
    space
        .repair(newest + 1, &next, Some(&largest), 0, 200)
        .await
        .unwrap();
    assert_eq!(space.standing(newest + 1, 200).await, Current);
    let key = space.key(2);
    space
        .repair(2, &key, Some(b"entry 2"), 0, 300)
        .await
        .unwrap();
    assert_eq!(space.kept().await, [2]);
    space.register(3, 400).await;
    assert_eq!(space.kept().await, [2, 3]);
}

#[tokio::test]
async fn ordinary_rotations_over_several_windows_are_never_refused() {
    let space = Space::new().await;
    let entry = vec![5; 128 * 1024];
    for epoch in 2..=120_u32 {
        space
            .register_entry(epoch, &entry, i64::from(epoch) * DAY_MS)
            .await
            .unwrap();
    }
    assert_eq!(space.standing(119, 120 * DAY_MS).await, CatchUp);
}

#[tokio::test]
async fn a_window_of_zero_closes_an_epoch_as_the_next_one_registers() {
    let space = Space::new().await;
    let store = space.store.clone().with_epoch_policy(EpochPolicy {
        catch_up_window: Duration::ZERO,
    });
    space.register(2, 100).await;
    assert_eq!(store.standing(&space.space, 1, 100).await.unwrap(), Closed);
    assert_eq!(store.standing(&space.space, 2, 100).await.unwrap(), Current);
}

#[tokio::test]
async fn an_admin_revokes_old_epochs_at_once_and_a_later_repair_never_reopens_them() {
    let mut space = Space::new().await;
    space.register(2, 100).await;
    space.register(3, 200).await;
    space.revoke(3, 1, 300).await;
    assert_eq!(space.standing(1, 300).await, Closed);
    assert_eq!(space.standing(2, 300).await, CatchUp);
    assert_eq!(space.standing(3, 300).await, Current);
    // The window of epoch 2 runs on from its registration, not from the repair.
    assert_eq!(space.standing(2, 200 + WINDOW_MS - 1).await, CatchUp);
    space.revoke(3, 2, 301).await;
    space.revoke(3, 0, 302).await;
    assert_eq!(space.standing(1, 302).await, Closed);
    assert_eq!(space.standing(2, 302).await, Closed);
    assert_eq!(space.standing(3, 302).await, Current);
}

/// A demoted admin closes the true epoch under an epoch of its own. The repair below gives the
/// true epoch back whole and keeps closed what was revoked below it.
#[tokio::test]
async fn a_repair_below_keeps_earlier_revocations_and_restores_the_epoch_it_names() {
    let mut space = Space::new().await;
    space.register(2, 100).await;
    space.register(3, 200).await;
    space.revoke(3, 1, 300).await;
    let squat = access(&space.space, 4).public_key();
    space.repair(4, &squat, None, 3, 400).await.unwrap();
    assert_eq!(space.standing(3, 400).await, Closed);
    let key = space.key(3);
    space.repair(3, &key, None, 0, 500).await.unwrap();
    assert_eq!(space.standing(3, 500).await, Current);
    assert_eq!(space.standing(1, 500).await, Closed);
    // The revocation that named epochs 2 and 3 stays for epoch 2, which the true chain left.
    assert_eq!(space.standing(2, 500).await, Closed);
    space.register(4, 600).await;
    assert_eq!(space.standing(3, 600).await, CatchUp);

    // Replacing the key of an epoch reopens the one below it only when no admin revoked that.
    space.revoke(4, 3, 700).await;
    let other = access(&space.space, 4).public_key();
    space.repair(4, &other, None, 0, 901).await.unwrap();
    assert_eq!(space.standing(3, 901).await, Closed);
    assert_eq!(space.standing(4, 901).await, Current);
}

#[tokio::test]
async fn a_repair_past_the_next_epoch_or_signed_for_another_current_epoch_is_refused() {
    let mut space = Space::new().await;
    space.register(2, 100).await;
    let key = space.key(2);
    for epoch in [4, 5, u32::MAX] {
        assert_eq!(
            code_of(space.repair(epoch, &key, None, 0, 200).await),
            RelayRefusalCode::UnknownEpoch
        );
    }
    use RelayRepairDirection::{Keep, Lower, Raise};
    for (epoch, wrong) in [(1, [Keep, Raise]), (2, [Lower, Raise]), (3, [Lower, Keep])] {
        for direction in wrong {
            let change = AdminChange::RelayEpochRepair {
                epoch,
                access_key: space.key(epoch),
                direction,
                entry: None,
                revoked_through: 0,
            };
            let refused = space
                .store
                .apply_admin(&space.space, &space.owner.public_key(), 1, change, 200)
                .await;
            assert_eq!(code_of(refused), RelayRefusalCode::StaleEpoch);
        }
    }
    assert_eq!(space.standing(2, 200).await, Current);
}

/// Only the holder repairs, an admin takes the epochs over with a higher term alone, and a key
/// that left the admin set holds nothing.
#[tokio::test]
async fn one_admin_at_a_time_repairs_the_epochs() {
    let space = Space::new().await;
    let second = admin();
    let apply = async |space: &Space, signer: &AdminKeyPair, change: AdminChange| {
        let counter = space.store.state(&space.space).await.unwrap().admin_counter + 1;
        space
            .store
            .apply_admin(&space.space, &signer.public_key(), counter, change, 100)
            .await
    };
    let hold = |term| AdminChange::HoldEpochs { term };
    let repair = AdminChange::RelayEpochRepair {
        epoch: 1,
        access_key: space.key(1),
        direction: RelayRepairDirection::Keep,
        entry: None,
        revoked_through: 0,
    };
    let owner = &space.owner;
    apply(&space, owner, AdminChange::AddKey(second.public_key()))
        .await
        .unwrap();
    apply(&space, &second, repair.clone()).await.unwrap();
    apply(&space, owner, hold(2)).await.unwrap();
    assert_eq!(
        code_of(apply(&space, &second, repair.clone()).await),
        RelayRefusalCode::AdminSet
    );
    for term in [0, 1, 2] {
        assert_eq!(
            code_of(apply(&space, &second, hold(term)).await),
            RelayRefusalCode::AdminSet
        );
    }
    apply(&space, owner, repair.clone()).await.unwrap();
    apply(&space, &second, hold(3)).await.unwrap();
    assert_eq!(
        code_of(apply(&space, owner, repair.clone()).await),
        RelayRefusalCode::AdminSet
    );
    let holder = space.store.state(&space.space).await.unwrap().epoch_holder;
    assert_eq!(holder.map(|holder| holder.key), Some(second.public_key()));
    apply(&space, &second, hold(u32::MAX)).await.unwrap();
    apply(&space, owner, AdminChange::RemoveKey(second.public_key()))
        .await
        .unwrap();
    apply(&space, owner, repair).await.unwrap();
    apply(&space, owner, hold(1)).await.unwrap();
}

#[tokio::test]
async fn a_repair_cannot_revoke_the_epoch_it_names_or_carry_a_bad_entry() {
    let mut space = Space::new().await;
    space.register(2, 100).await;
    let key = space.key(2);
    for through in [2, 3, u32::MAX] {
        assert_eq!(
            code_of(space.repair(2, &key, None, through, 200).await),
            RelayRefusalCode::BadRequest
        );
    }
    let huge = vec![1; MAX_RELAY_EPOCH_ENTRY_BYTES + 1];
    for entry in [&[][..], &huge] {
        assert_eq!(
            code_of(space.repair(2, &key, Some(entry), 0, 200).await),
            RelayRefusalCode::BadRequest
        );
    }
    assert_eq!(space.standing(1, 200).await, CatchUp);
}

#[tokio::test]
async fn a_repair_of_a_squatted_epoch_lets_the_members_of_the_epoch_before_catch_up() {
    let mut space = Space::new().await;
    let squat = access(&space.space, 2);
    space
        .store
        .register_epoch(&space.space, 1, 2, &squat.public_key(), b"squat", 100)
        .await
        .unwrap();
    // The squatter's registration also closes the window, and the repair opens it again.
    let repaired_at = 100 + WINDOW_MS;
    assert_eq!(space.standing(1, repaired_at).await, Closed);
    let real = space.key(2);
    space
        .repair(2, &real, Some(b"real"), 0, repaired_at)
        .await
        .unwrap();
    assert_eq!(space.standing(1, repaired_at).await, CatchUp);
    let page = space
        .store
        .catch_up_entry(&space.space, 1, 0)
        .await
        .unwrap();
    assert_eq!(page.entries, [(2, b"real".to_vec())]);
    assert_eq!(space.standing(1, repaired_at + WINDOW_MS).await, Closed);
}

#[tokio::test]
async fn an_entry_set_by_a_repair_replaces_a_wrong_one_under_the_right_key() {
    let mut space = Space::new().await;
    space.register(2, 100).await;
    let key = space.key(2);
    space.repair(2, &key, Some(b"right"), 0, 200).await.unwrap();
    assert_eq!(
        space.store.epochs(&space.space, 0).await.unwrap().entries,
        [(2, b"right".to_vec())]
    );
    space.revoke(2, 0, 300).await;
    assert_eq!(
        space.store.epochs(&space.space, 0).await.unwrap().entries,
        [(2, b"right".to_vec())]
    );
}

#[tokio::test]
async fn a_rotation_and_a_repair_delete_every_checkpoint_grant() {
    let mut space = Space::new().await;
    store_grant(&space.store, &space.space, 1).await;
    assert_eq!(space.store.checkpoint_rows().await.unwrap(), (1, 1));
    space.register(2, 100).await;
    assert_eq!(space.store.checkpoint_rows().await.unwrap(), (0, 0));
    store_grant(&space.store, &space.space, 2).await;
    space.revoke(2, 0, 200).await;
    assert_eq!(space.store.checkpoint_rows().await.unwrap(), (0, 0));
}

#[tokio::test]
async fn a_registration_seen_twice_changes_nothing_and_an_old_credential_registers_nothing() {
    let space = Space::new().await;
    space.register(2, 100).await;
    let writer = writer_id(1);
    let bytes = record(space.space, writer, 1, 2, 1, 32);
    super::push_one(&space.store, &bytes, 150).await;
    space.register(2, 200).await;
    assert_eq!(space.standing(1, 100 + WINDOW_MS).await, Closed);
    space
        .store
        .register_epoch(&space.space, 1, 2, &space.key(2), b"planted", 250)
        .await
        .unwrap();
    let other = access(&space.space, 2).public_key();
    assert!(
        space
            .store
            .register_epoch(&space.space, 1, 2, &other, b"planted", 300)
            .await
            .is_err()
    );
    assert!(
        space
            .store
            .register_epoch(&space.space, 1, 3, &other, b"planted", 300)
            .await
            .is_err()
    );
    assert_eq!(
        space.store.epochs(&space.space, 0).await.unwrap().entries,
        [(2, b"entry 2".to_vec())]
    );
    assert_eq!(
        space
            .store
            .pull(&space.space, 2, &Default::default())
            .await
            .unwrap()
            .records,
        [bytes]
    );
}
