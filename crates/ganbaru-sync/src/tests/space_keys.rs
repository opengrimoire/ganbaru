//! Space keys on the authorization log: device key entries, the first key epoch a recovery key
//! starts, removals that take effect only with the key epoch the anchor seals after them, the
//! chain of wrapped previous keys, and anchors that cannot open the current epoch.

use std::sync::Arc;

use ganbaru_sync_contracts::{
    AdminKeyPair, AdminPublicKey, AuthorizationRecord, ChainLink, Content, DeviceKey,
    DeviceKeyPair, DeviceRole, Digest32, EncryptionKeyPair, EncryptionPublicKey, Entry, Envelope,
    KeyEnvelope, KeyEpoch, Proposal, ProposalRejection, RecoveryKey, RecoverySeed, Sequencing,
    SetRole, SignedProposal, SpaceId, SpaceKey, sign_device_proposal,
};

use super::authorization::{genesis_of, head, remove_entry, seal_after, view};
use super::block_on;
use super::replica::{
    ANCHOR_DEVICE_ID, Identity, Replica, anchor_admin, anchor_device_key, connection_from,
    device_id, device_key, person, person_proposal, proposal, recovery_admin, recovery_seed,
    test_charter,
};
use crate::error::failpoints;
use crate::local::prepare_snapshot_copy;
use crate::{KeyEpochStanding, SpaceKeyHolder, StoredSpaceKey, SyncError};

/// The keys of one test installation: its device signing key, a device encryption key, and
/// optionally the recovery key a kit derives.
pub(super) struct TestKeys {
    device: DeviceKeyPair,
    encryption: EncryptionKeyPair,
    recovery: Option<EncryptionKeyPair>,
}

impl TestKeys {
    pub(super) fn new(device: DeviceKeyPair) -> Arc<Self> {
        Arc::new(Self {
            device,
            encryption: EncryptionKeyPair::generate().unwrap(),
            recovery: None,
        })
    }

    fn with_recovery(device: DeviceKeyPair, recovery: EncryptionKeyPair) -> Arc<Self> {
        Arc::new(Self {
            device,
            encryption: EncryptionKeyPair::generate().unwrap(),
            recovery: Some(recovery),
        })
    }
}

impl SpaceKeyHolder for TestKeys {
    fn device_key(&self) -> &DeviceKeyPair {
        &self.device
    }

    fn encryption_key(&self) -> EncryptionPublicKey {
        self.encryption.public_key()
    }

    fn open(&self, space: &SpaceId, epoch: u32, envelope: &KeyEnvelope) -> Option<SpaceKey> {
        std::iter::once(&self.encryption)
            .chain(self.recovery.as_ref())
            .find_map(|pair| envelope.open(space, epoch, pair).ok())
    }
}

/// A device key entry for `device_id` publishing `encryption_key`, signed by `signer`.
fn device_key_proposal(
    replica: &Replica,
    signer: &DeviceKeyPair,
    device_id: &str,
    encryption_key: EncryptionPublicKey,
) -> SignedProposal {
    let proposal = Proposal {
        space: replica.ctx.space,
        charter: test_charter(&person(), replica.ctx.space).hash(),
        author: AdminPublicKey::from_bytes(*signer.public_key().as_bytes()),
        created_at_ms: i64::try_from(replica.now_ms).unwrap(),
        entry: Entry::DeviceKey(DeviceKey {
            device_id: device_id.to_owned(),
            encryption_key,
            admin_key: None,
        }),
    };
    sign_device_proposal(&proposal, signer).unwrap()
}

/// An anchor holding `keys` that published its own encryption key.
pub(super) async fn keyed_anchor(salt: u64, keys: Arc<TestKeys>) -> Replica {
    let mut anchor = Replica::anchor(0, salt).await;
    anchor.identity.keys = Some(keys.clone());
    let own = device_key_proposal(
        &anchor,
        &anchor_device_key(&person()),
        ANCHOR_DEVICE_ID,
        keys.encryption.public_key(),
    );
    anchor.sequence_signed(&own).await.unwrap().unwrap();
    anchor
}

/// Sequences a device key entry for member `index` holding `keys` on `anchor`.
pub(super) async fn publish_member(anchor: &mut Replica, index: usize, keys: &TestKeys) -> u64 {
    let signed = device_key_proposal(
        anchor,
        &device_key(&person(), index),
        &device_id(index),
        keys.encryption.public_key(),
    );
    anchor.sequence_signed(&signed).await.unwrap().unwrap()
}

/// Sequences the recovery key entry that starts key epoch 1.
pub(super) async fn start_epochs(anchor: &mut Replica, recovery: &EncryptionKeyPair) -> u64 {
    let entry = Entry::RecoveryKey(RecoveryKey {
        encryption_key: recovery.public_key(),
    });
    anchor.sequence(entry).await.unwrap().unwrap()
}

pub(super) async fn stored_keys(replica: &mut Replica) -> Vec<StoredSpaceKey> {
    replica
        .engine
        .space_keys(&mut replica.conn, &replica.ctx)
        .await
        .unwrap()
}

/// Opens the own envelope `replica` stores for `epoch` with `keys`.
async fn own_key(replica: &mut Replica, keys: &TestKeys, epoch: u32) -> Option<SpaceKey> {
    let space = replica.ctx.space;
    stored_keys(replica)
        .await
        .into_iter()
        .find(|stored| stored.epoch == epoch)?
        .own_envelope
        .and_then(|envelope| keys.open(&space, epoch, &envelope))
}

/// A member that stored and applied everything `anchor` sealed.
pub(super) async fn synced_member(index: usize, salt: u64, anchor: &mut Replica) -> Replica {
    let mut member = Replica::new(index, salt).await;
    member.pull(anchor).await;
    member.apply_all().await.unwrap();
    member
}

#[test]
fn device_key_entries_are_signed_by_the_live_device_they_name() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 1).await;
        let keys = TestKeys::new(device_key(&person(), 1));

        let wrong = device_key_proposal(
            &anchor,
            &device_key(&person(), 2),
            &device_id(1),
            keys.encryption.public_key(),
        );
        assert_eq!(
            anchor.sequence_signed(&wrong).await.unwrap(),
            Err(ProposalRejection::NotAdmin)
        );

        let revision = publish_member(&mut anchor, 1, &keys).await;
        assert_eq!(view(&mut anchor).await.revision, revision);
        let published = view(&mut anchor)
            .await
            .devices
            .into_iter()
            .find(|device| device.device_id == device_id(1))
            .unwrap();
        assert_eq!(published.encryption_key, Some(keys.encryption.public_key()));

        anchor.remove(&device_id(2)).await.unwrap();
        let removed = device_key_proposal(
            &anchor,
            &device_key(&person(), 2),
            &device_id(2),
            keys.encryption.public_key(),
        );
        assert_eq!(
            anchor.sequence_signed(&removed).await.unwrap(),
            Err(ProposalRejection::DeviceRemoved)
        );
    });
}

#[test]
fn a_key_epoch_proposal_is_refused_because_only_the_anchor_seals_one() {
    block_on(async {
        let keys = TestKeys::new(anchor_device_key(&person()));
        let mut anchor = keyed_anchor(2, keys.clone()).await;
        let space = anchor.ctx.space;
        let key = SpaceKey::generate(1).unwrap();
        let proposal = Proposal {
            space,
            charter: test_charter(&person(), space).hash(),
            author: AdminPublicKey::from_bytes(
                *anchor_device_key(&person()).public_key().as_bytes(),
            ),
            created_at_ms: i64::try_from(anchor.now_ms).unwrap(),
            entry: Entry::KeyEpoch(KeyEpoch {
                key_epoch: 1,
                wrapped_previous: None,
                envelopes: vec![
                    KeyEnvelope::seal(&space, &key, &keys.encryption.public_key()).unwrap(),
                ],
                relay_access_key: key.relay_access_public_key(&space).unwrap(),
            }),
        };
        let signed = sign_device_proposal(&proposal, &anchor_device_key(&person())).unwrap();
        assert_eq!(
            anchor.sequence_signed(&signed).await.unwrap(),
            Err(ProposalRejection::AnchorOnly)
        );
    });
}

#[test]
fn the_first_recovery_key_opens_epoch_one_for_every_published_device() {
    block_on(async {
        let anchor_keys = TestKeys::new(anchor_device_key(&person()));
        let mut anchor = keyed_anchor(3, anchor_keys.clone()).await;
        let member_keys = TestKeys::new(device_key(&person(), 1));
        publish_member(&mut anchor, 1, &member_keys).await;
        let recovery = EncryptionKeyPair::generate().unwrap();
        let revision = start_epochs(&mut anchor, &recovery).await;

        let head = view(&mut anchor).await;
        assert_eq!(head.revision, revision + 1, "the key epoch follows at once");
        assert_eq!(head.key_epoch, 1);
        assert_eq!(head.recovery_encryption_key, Some(recovery.public_key()));
        assert_eq!(head.pending_removal, None);

        let anchor_key = own_key(&mut anchor, &anchor_keys, 1).await.unwrap();
        let mut member = synced_member(1, 3, &mut anchor).await;
        let member_key = own_key(&mut member, &member_keys, 1).await.unwrap();
        assert_eq!(anchor_key.bytes(), member_key.bytes());
        assert_eq!(stored_keys(&mut member).await[0].wrapped_previous, None);

        let unpublished = TestKeys::new(device_key(&person(), 2));
        let mut other = synced_member(2, 3, &mut anchor).await;
        assert!(own_key(&mut other, &unpublished, 1).await.is_none());

        // A device that publishes after epoch 1 gets the current key with its entry.
        publish_member(&mut anchor, 2, &unpublished).await;
        other.pull(&mut anchor).await;
        other.apply_all().await.unwrap();
        let late = own_key(&mut other, &unpublished, 1).await.unwrap();
        assert_eq!(late.bytes(), anchor_key.bytes());
    });
}

#[test]
fn a_removal_seals_with_a_key_epoch_the_removed_device_cannot_open() {
    block_on(async {
        let anchor_keys = TestKeys::new(anchor_device_key(&person()));
        let mut anchor = keyed_anchor(4, anchor_keys.clone()).await;
        let kept_keys = TestKeys::new(device_key(&person(), 1));
        let removed_keys = TestKeys::new(device_key(&person(), 2));
        publish_member(&mut anchor, 1, &kept_keys).await;
        publish_member(&mut anchor, 2, &removed_keys).await;
        start_epochs(&mut anchor, &EncryptionKeyPair::generate().unwrap()).await;

        let removal = anchor.remove(&device_id(2)).await.unwrap();
        let head = view(&mut anchor).await;
        assert_eq!(head.revision, removal + 1);
        assert_eq!(head.key_epoch, 2);
        assert_eq!(head.pending_removal, None);
        let removed = head
            .devices
            .iter()
            .find(|device| device.device_id == device_id(2))
            .unwrap();
        assert_eq!(removed.removed_revision, Some(removal));

        let mut kept = synced_member(1, 4, &mut anchor).await;
        let mut gone = synced_member(2, 4, &mut anchor).await;
        let new_key = own_key(&mut kept, &kept_keys, 2).await.unwrap();
        assert_eq!(
            own_key(&mut anchor, &anchor_keys, 2).await.unwrap().bytes(),
            new_key.bytes()
        );
        assert!(own_key(&mut gone, &removed_keys, 1).await.is_some());
        assert!(own_key(&mut gone, &removed_keys, 2).await.is_none());
        let space = anchor.ctx.space;
        let link = stored_keys(&mut kept).await[1]
            .wrapped_previous
            .clone()
            .unwrap();
        assert_eq!(
            link.open(&space, &new_key).unwrap().bytes(),
            own_key(&mut kept, &kept_keys, 1).await.unwrap().bytes()
        );
    });
}

#[test]
fn a_removal_before_the_first_key_epoch_applies_alone() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 5).await;
        let removal = anchor.remove(&device_id(1)).await.unwrap();
        let head = view(&mut anchor).await;
        assert_eq!(head.revision, removal);
        assert_eq!(head.key_epoch, 0);
        assert_eq!(head.pending_removal, None);
        assert!(anchor.count("SELECT count(*) FROM sync_space_keys").await == 0);
        let removed = head
            .devices
            .iter()
            .find(|device| device.device_id == device_id(1))
            .unwrap();
        assert_eq!(removed.removed_revision, Some(removal));
    });
}

#[test]
fn a_removal_without_its_key_epoch_stays_pending_on_every_replica() {
    block_on(async {
        let anchor_keys = TestKeys::new(anchor_device_key(&person()));
        let mut anchor = keyed_anchor(6, anchor_keys).await;
        start_epochs(&mut anchor, &EncryptionKeyPair::generate().unwrap()).await;
        let removal = anchor.remove(&device_id(3)).await.unwrap();
        let ops = anchor.own_ops().await;
        let (last, prefix) = ops.split_last().unwrap();

        let mut first = Replica::new(1, 6).await;
        let mut second = Replica::new(2, 6).await;
        for member in [&mut first, &mut second] {
            member.receive(prefix).await;
            member.apply_all().await.unwrap();
        }
        let pending = view(&mut first).await;
        assert_eq!(pending, view(&mut second).await);
        assert_eq!(first.dump().await, second.dump().await);
        assert_eq!(
            pending.revision, removal,
            "the pending removal is the selected head"
        );
        assert_eq!(pending.pending_removal, Some(device_id(3)));
        assert_eq!(pending.key_epoch, 1);
        assert_eq!(pending.frozen_at, None);
        assert!(first.evidence().await.is_empty());
        let still_live = pending
            .devices
            .iter()
            .find(|device| device.device_id == device_id(3))
            .unwrap();
        assert_eq!(still_live.removed_revision, None);

        first.receive(std::slice::from_ref(last)).await;
        first.apply_all().await.unwrap();
        let applied = view(&mut first).await;
        assert_eq!(applied.revision, removal + 1);
        assert_eq!(applied.key_epoch, 2);
        assert_eq!(applied.pending_removal, None);
        assert_eq!(applied, view(&mut anchor).await);
    });
}

#[test]
fn a_failed_seal_leaves_neither_the_removal_nor_its_key_epoch() {
    block_on(async {
        let anchor_keys = TestKeys::new(anchor_device_key(&person()));
        let mut anchor = keyed_anchor(7, anchor_keys).await;
        start_epochs(&mut anchor, &EncryptionKeyPair::generate().unwrap()).await;
        let before = anchor.snapshot().await;
        let head = view(&mut anchor).await;

        failpoints::arm("seal_records.between");
        let crashed = anchor.sequence(remove_entry(&device_id(1))).await;
        failpoints::clear();
        assert!(
            matches!(crashed, Err(SyncError::Failpoint("seal_records.between"))),
            "{crashed:?}"
        );
        assert!(anchor.snapshot().await == before, "the crash left records");
        anchor.conn = connection_from(&before).await;
        assert_eq!(view(&mut anchor).await, head);

        let removal = anchor.remove(&device_id(1)).await.unwrap();
        assert_eq!(view(&mut anchor).await.revision, removal + 1);
    });
}

#[test]
fn chain_links_walk_back_through_every_epoch() {
    block_on(async {
        let anchor_keys = TestKeys::new(anchor_device_key(&person()));
        let mut anchor = keyed_anchor(8, anchor_keys.clone()).await;
        start_epochs(&mut anchor, &EncryptionKeyPair::generate().unwrap()).await;
        for index in 1..=4 {
            anchor.remove(&device_id(index)).await.unwrap();
        }
        let stored = stored_keys(&mut anchor).await;
        assert_eq!(
            stored.iter().map(|keys| keys.epoch).collect::<Vec<_>>(),
            vec![1, 2, 3, 4, 5]
        );
        let space = anchor.ctx.space;
        let mut key = anchor_keys
            .open(&space, 5, stored[4].own_envelope.as_ref().unwrap())
            .unwrap();
        for index in (1..5).rev() {
            key = stored[index]
                .wrapped_previous
                .as_ref()
                .unwrap()
                .open(&space, &key)
                .unwrap();
            let direct = anchor_keys
                .open(
                    &space,
                    key.epoch(),
                    stored[index - 1].own_envelope.as_ref().unwrap(),
                )
                .unwrap();
            assert_eq!(key.epoch(), stored[index - 1].epoch);
            assert_eq!(key.bytes(), direct.bytes());
        }
    });
}

#[test]
fn an_anchor_without_the_current_key_refuses_to_seal() {
    block_on(async {
        let anchor_keys = TestKeys::new(anchor_device_key(&person()));
        let mut anchor = keyed_anchor(9, anchor_keys).await;
        start_epochs(&mut anchor, &EncryptionKeyPair::generate().unwrap()).await;
        anchor.identity.keys = None;
        let head = view(&mut anchor).await;

        assert_eq!(
            anchor.sequence(remove_entry(&device_id(1))).await.unwrap(),
            Err(ProposalRejection::KeyUnavailable)
        );
        let member_keys = TestKeys::new(device_key(&person(), 1));
        let signed = device_key_proposal(
            &anchor,
            &device_key(&person(), 1),
            &device_id(1),
            member_keys.encryption.public_key(),
        );
        assert_eq!(
            anchor.sequence_signed(&signed).await.unwrap(),
            Err(ProposalRejection::KeyUnavailable)
        );

        // Keys whose encryption key the anchor never published open nothing either.
        anchor.identity.keys = Some(TestKeys::new(anchor_device_key(&person())));
        assert_eq!(
            anchor.sequence(remove_entry(&device_id(1))).await.unwrap(),
            Err(ProposalRejection::KeyUnavailable)
        );
        assert_eq!(view(&mut anchor).await, head);
    });
}

#[test]
fn a_kit_recovered_anchor_opens_the_current_epoch_with_the_recovery_key() {
    block_on(async {
        let anchor_keys = TestKeys::new(anchor_device_key(&person()));
        let mut anchor = keyed_anchor(10, anchor_keys).await;
        let recovery = recovery_seed(&person()).recovery_encryption_key().unwrap();
        start_epochs(&mut anchor, &recovery).await;

        let mut recovered = synced_member(3, 10, &mut anchor).await;
        let forced = recovered
            .handover_proposal(&recovery_admin(&person()))
            .await;
        recovered
            .seal_handover(&forced, None)
            .await
            .unwrap()
            .unwrap();

        let without_kit = TestKeys::new(device_key(&person(), 3));
        recovered.identity.keys = Some(without_kit.clone());
        let own = device_key_proposal(
            &recovered,
            &device_key(&person(), 3),
            &device_id(3),
            without_kit.encryption.public_key(),
        );
        assert_eq!(
            recovered.sequence_signed(&own).await.unwrap(),
            Err(ProposalRejection::KeyUnavailable)
        );

        let with_kit = TestKeys::with_recovery(device_key(&person(), 3), recovery);
        recovered.identity.keys = Some(with_kit.clone());
        let own = device_key_proposal(
            &recovered,
            &device_key(&person(), 3),
            &device_id(3),
            with_kit.encryption.public_key(),
        );
        recovered.sequence_signed(&own).await.unwrap().unwrap();
        let kit_removal = person_proposal(
            &person(),
            recovered.ctx.space,
            &recovery_admin(&person()),
            recovered.now_ms,
            remove_entry(&device_id(4)),
        );
        let removal = recovered
            .sequence_signed(&kit_removal)
            .await
            .unwrap()
            .unwrap();
        let head = view(&mut recovered).await;
        assert_eq!(head.revision, removal + 1);
        assert_eq!(head.key_epoch, 2);
        let own_only = TestKeys::new(device_key(&person(), 3));
        assert!(own_key(&mut recovered, &with_kit, 2).await.is_some());
        assert!(own_key(&mut recovered, &own_only, 2).await.is_none());
    });
}

#[test]
fn a_snapshot_copy_rebuilds_its_space_keys_from_the_log() {
    block_on(async {
        let anchor_keys = TestKeys::new(anchor_device_key(&person()));
        let mut anchor = keyed_anchor(11, anchor_keys.clone()).await;
        start_epochs(&mut anchor, &EncryptionKeyPair::generate().unwrap()).await;
        let stored = stored_keys(&mut anchor).await;
        assert_eq!(stored.len(), 1);
        assert!(stored[0].own_envelope.is_some());

        let mut copy = connection_from(&anchor.snapshot().await).await;
        prepare_snapshot_copy(&mut copy, anchor.engine.manifest())
            .await
            .unwrap();
        let emptied: i64 = sqlx::query_scalar("SELECT count(*) FROM sync_space_keys")
            .fetch_one(&mut copy)
            .await
            .unwrap();
        assert_eq!(
            emptied, 0,
            "a snapshot never carries another device's envelope"
        );

        anchor.conn = copy;
        // Applying notes the local device again, whose envelopes the rebuild keeps.
        anchor.apply_once().await.unwrap();
        assert_eq!(stored_keys(&mut anchor).await, stored);
    });
}

#[test]
fn an_anchor_reached_past_a_pending_removal_publishes_its_key_and_completes_it() {
    block_on(async {
        let anchor_keys = TestKeys::new(anchor_device_key(&person()));
        let mut anchor = keyed_anchor(12, anchor_keys).await;
        let recovery = recovery_seed(&person()).recovery_encryption_key().unwrap();
        start_epochs(&mut anchor, &recovery).await;
        let removal = anchor.remove(&device_id(3)).await.unwrap();
        let ops = anchor.own_ops().await;
        let (_, prefix) = ops.split_last().unwrap();

        let mut recovered = Replica::new(1, 12).await;
        recovered.receive(prefix).await;
        recovered.apply_all().await.unwrap();
        assert_eq!(
            view(&mut recovered).await.pending_removal,
            Some(device_id(3))
        );
        let forced = recovered
            .handover_proposal(&recovery_admin(&person()))
            .await;
        recovered
            .seal_handover(&forced, None)
            .await
            .unwrap()
            .unwrap();
        let handed = view(&mut recovered).await;
        assert_eq!(handed.pending_removal, Some(device_id(3)));

        // Without an envelope it opens, the new anchor can neither publish nor seal.
        let without_kit = TestKeys::new(device_key(&person(), 1));
        recovered.identity.keys = Some(without_kit.clone());
        let own = device_key_proposal(
            &recovered,
            &device_key(&person(), 1),
            &device_id(1),
            without_kit.encryption.public_key(),
        );
        assert_eq!(
            recovered.sequence_signed(&own).await.unwrap(),
            Err(ProposalRejection::KeyUnavailable)
        );

        // Another device's key first needs the rotation, which the anchor cannot seal before
        // it publishes its own key.
        let with_kit = TestKeys::with_recovery(device_key(&person(), 1), recovery);
        recovered.identity.keys = Some(with_kit.clone());
        let other = device_key_proposal(
            &recovered,
            &device_key(&person(), 2),
            &device_id(2),
            TestKeys::new(device_key(&person(), 2))
                .encryption
                .public_key(),
        );
        assert_eq!(
            recovered.sequence_signed(&other).await.unwrap(),
            Err(ProposalRejection::KeyUnavailable)
        );
        assert_eq!(view(&mut recovered).await, handed);

        let own = device_key_proposal(
            &recovered,
            &device_key(&person(), 1),
            &device_id(1),
            with_kit.encryption.public_key(),
        );
        let published = recovered.sequence_signed(&own).await.unwrap().unwrap();
        let head = view(&mut recovered).await;
        assert_eq!(
            head.revision,
            published + 1,
            "the key epoch follows at once"
        );
        assert_eq!(head.key_epoch, 2);
        assert_eq!(head.pending_removal, None);
        let gone = head
            .devices
            .iter()
            .find(|device| device.device_id == device_id(3))
            .unwrap();
        assert_eq!(gone.removed_revision, Some(removal));
        assert!(own_key(&mut recovered, &with_kit, 2).await.is_some());
    });
}

#[test]
fn a_replaced_recovery_key_opens_no_later_epoch() {
    block_on(async {
        let anchor_keys = TestKeys::new(anchor_device_key(&person()));
        let mut anchor = keyed_anchor(13, anchor_keys).await;
        start_epochs(
            &mut anchor,
            &recovery_seed(&person()).recovery_encryption_key().unwrap(),
        )
        .await;
        let replacement = RecoverySeed::from_bytes([0x5a; 32]);
        start_epochs(&mut anchor, &replacement.recovery_encryption_key().unwrap()).await;
        assert_eq!(view(&mut anchor).await.key_epoch, 2);

        let mut recovered = synced_member(3, 13, &mut anchor).await;
        // The point a handover the replaced kit signs continues from names neither the kit's
        // recovery encryption key nor a key of this desktop, so the replica refuses that forced
        // handover before sealing it. The engine itself seals it, which shows why.
        let point = recovered
            .engine
            .handover_point(
                &mut recovered.conn,
                &recovered.ctx,
                &recovery_admin(&person()).public_key(),
                &device_id(3),
            )
            .await
            .unwrap()
            .unwrap();
        assert!(point.by_kit);
        assert_eq!(point.view.key_epoch, 2);
        assert_eq!(
            point.view.recovery_encryption_key,
            Some(replacement.recovery_encryption_key().unwrap().public_key())
        );
        assert!(
            point
                .view
                .devices
                .iter()
                .all(|device| device.device_id != device_id(3) || device.encryption_key.is_none())
        );
        let forced = recovered
            .handover_proposal(&recovery_admin(&person()))
            .await;
        recovered
            .seal_handover(&forced, None)
            .await
            .unwrap()
            .unwrap();
        let own = |recovered: &Replica, keys: &TestKeys| {
            device_key_proposal(
                recovered,
                &device_key(&person(), 3),
                &device_id(3),
                keys.encryption.public_key(),
            )
        };

        // The replaced kit's key opens epoch 1 only, so it cannot reach the current key.
        let old_kit = TestKeys::with_recovery(
            device_key(&person(), 3),
            recovery_seed(&person()).recovery_encryption_key().unwrap(),
        );
        let signed = own(&recovered, &old_kit);
        recovered.identity.keys = Some(old_kit);
        assert_eq!(
            recovered.sequence_signed(&signed).await.unwrap(),
            Err(ProposalRejection::KeyUnavailable)
        );

        let new_kit = TestKeys::with_recovery(
            device_key(&person(), 3),
            replacement.recovery_encryption_key().unwrap(),
        );
        let signed = own(&recovered, &new_kit);
        recovered.identity.keys = Some(new_kit.clone());
        recovered.sequence_signed(&signed).await.unwrap().unwrap();
        assert!(own_key(&mut recovered, &new_kit, 2).await.is_some());
    });
}

/// A key epoch proposal for `epoch`, past the first, signed by `signer` and sealed to
/// `recipients`.
fn key_epoch_proposal(
    space: SpaceId,
    signer: &DeviceKeyPair,
    created_at_ms: u64,
    epoch: u32,
    recipients: &[EncryptionPublicKey],
) -> SignedProposal {
    let key = SpaceKey::generate(epoch).unwrap();
    let mut envelopes: Vec<KeyEnvelope> = recipients
        .iter()
        .map(|recipient| KeyEnvelope::seal(&space, &key, recipient).unwrap())
        .collect();
    envelopes.sort_by_key(|envelope| envelope.recipient);
    let proposal = Proposal {
        space,
        charter: test_charter(&person(), space).hash(),
        author: AdminPublicKey::from_bytes(*signer.public_key().as_bytes()),
        created_at_ms: i64::try_from(created_at_ms).unwrap(),
        entry: Entry::KeyEpoch(KeyEpoch {
            key_epoch: epoch,
            wrapped_previous: Some(
                ChainLink::seal(&space, &key, &SpaceKey::generate(epoch - 1).unwrap()).unwrap(),
            ),
            envelopes,
            relay_access_key: key.relay_access_public_key(&space).unwrap(),
        }),
    };
    sign_device_proposal(&proposal, signer).unwrap()
}

/// Where a test record goes: its anchor device, revision, and parent.
struct Place<'a> {
    anchor_device_id: &'a str,
    revision: u64,
    previous_entry_hash: Digest32,
}

/// The place at `revision` on `previous_entry_hash` under `anchor_device_id`.
fn at(anchor_device_id: &str, revision: u64, previous_entry_hash: Digest32) -> Place<'_> {
    Place {
        anchor_device_id,
        revision,
        previous_entry_hash,
    }
}

/// The record `signed` at `place`, carried by `writer` right after `previous`.
fn carried(
    previous: &[u8],
    writer: &Identity,
    place: Place<'_>,
    signed: SignedProposal,
    sequencing: Sequencing,
    now_ms: u64,
) -> Vec<u8> {
    let record = AuthorizationRecord {
        epoch: 0,
        revision: place.revision,
        previous_entry_hash: place.previous_entry_hash,
        anchor_device_id: place.anchor_device_id.to_owned(),
        proposal: signed,
        sequencing,
    };
    seal_after(
        previous,
        &writer.key,
        Content::Authorization(Box::new(record)),
        place.revision - 1,
        now_ms,
    )
}

/// The hash of the authorization record `bytes` carries.
fn record_hash(bytes: &[u8]) -> Digest32 {
    match Envelope::decode(bytes)
        .unwrap()
        .operation()
        .unwrap()
        .content
    {
        Content::Authorization(record) => record.hash(),
        _ => unreachable!("the test carries records"),
    }
}

/// A key epoch record decides as authentic only when a stored check-valid chain admits it, and
/// as forged only when the stored records prove it invalid: a record whose parent is missing or
/// lacks a bound carrier stays undecided, and a record standing on a forged admin record is
/// forged however its own signature reads.
#[test]
fn a_key_epoch_with_an_unknown_parent_is_undecided() {
    block_on(async {
        let anchor_keys = TestKeys::new(anchor_device_key(&person()));
        let mut anchor = keyed_anchor(14, anchor_keys.clone()).await;
        let member_keys = TestKeys::new(device_key(&person(), 1));
        let kept_keys = TestKeys::new(device_key(&person(), 2));
        publish_member(&mut anchor, 1, &member_keys).await;
        publish_member(&mut anchor, 2, &kept_keys).await;
        let recovery = EncryptionKeyPair::generate().unwrap();
        start_epochs(&mut anchor, &recovery).await;
        let (_, fork_revision, fork_hash) = head(&mut anchor).await;
        anchor.remove(&device_id(2)).await.unwrap();
        let (_, head_revision, head_hash) = head(&mut anchor).await;
        let real = anchor
            .engine
            .key_epoch_entry(&mut anchor.conn, &anchor.ctx, 2)
            .await
            .unwrap()
            .unwrap();
        let (space, now_ms) = (anchor.ctx.space, anchor.now_ms);
        let genesis = anchor.own_ops().await[0].clone();

        // A second anchor writer carries a removal of device 1 on a branch the walk does not
        // select, and a member writer carries a forged admin role and an anchor removal it
        // holds no bound certificate for.
        let anchor_writer = Identity::new(
            [77; 32],
            &anchor_device_key(&person()),
            ANCHOR_DEVICE_ID,
            None,
        );
        let anchor_genesis = genesis_of(&genesis, &anchor_writer);
        let losing = carried(
            &anchor_genesis,
            &anchor_writer,
            at(ANCHOR_DEVICE_ID, fork_revision + 1, fork_hash),
            proposal(
                space,
                &anchor_admin(&person()),
                now_ms,
                remove_entry(&device_id(1)),
            ),
            Sequencing::Removal {
                cutoffs: Vec::new(),
                discovery_key: [9; 32],
            },
            now_ms,
        );
        let member_writer = Identity::new([78; 32], &device_key(&person(), 2), &device_id(2), None);
        let member_genesis = genesis_of(&genesis, &member_writer);
        let stranger = AdminKeyPair::from_seed(&[79; 32]).unwrap();
        let forged_role = carried(
            &member_genesis,
            &member_writer,
            at(ANCHOR_DEVICE_ID, head_revision + 1, head_hash),
            proposal(
                space,
                &stranger,
                now_ms,
                Entry::SetRole(SetRole::Device {
                    device_id: device_id(2),
                    role: DeviceRole::Admin(stranger.public_key()),
                }),
            ),
            Sequencing::Empty,
            now_ms,
        );
        let unbound = carried(
            &forged_role,
            &member_writer,
            at(ANCHOR_DEVICE_ID, head_revision + 1, head_hash),
            proposal(
                space,
                &anchor_admin(&person()),
                now_ms + 1,
                remove_entry(&device_id(1)),
            ),
            Sequencing::Removal {
                cutoffs: Vec::new(),
                discovery_key: [10; 32],
            },
            now_ms,
        );
        let (losing_hash, role_hash, unbound_hash) = (
            record_hash(&losing),
            record_hash(&forged_role),
            record_hash(&unbound),
        );
        let admission = anchor
            .engine
            .admit_records(
                &mut anchor.conn,
                &anchor.ctx,
                &[
                    anchor_genesis,
                    losing.clone(),
                    member_genesis,
                    forged_role,
                    unbound.clone(),
                ],
                now_ms,
            )
            .await
            .unwrap();
        assert_eq!(admission.admitted, 5, "every record is stored");

        let rotated = [
            anchor_keys.encryption.public_key(),
            kept_keys.encryption.public_key(),
            recovery.public_key(),
        ];
        let anchor_signed = |epoch| {
            key_epoch_proposal(
                space,
                &anchor_device_key(&person()),
                now_ms,
                epoch,
                &rotated,
            )
        };
        let genuine = carried(
            &losing,
            &anchor_writer,
            at(ANCHOR_DEVICE_ID, fork_revision + 2, losing_hash),
            anchor_signed(2),
            Sequencing::Empty,
            now_ms,
        );
        let unknown = carried(
            &losing,
            &anchor_writer,
            at(ANCHOR_DEVICE_ID, fork_revision + 2, [0xab; 32]),
            anchor_signed(2),
            Sequencing::Empty,
            now_ms,
        );
        let self_named = carried(
            &unbound,
            &member_writer,
            at(&device_id(2), fork_revision + 2, losing_hash),
            key_epoch_proposal(space, &device_key(&person(), 2), now_ms, 2, &rotated),
            Sequencing::Empty,
            now_ms,
        );
        let on_role = carried(
            &unbound,
            &member_writer,
            at(ANCHOR_DEVICE_ID, head_revision + 2, role_hash),
            anchor_signed(3),
            Sequencing::Empty,
            now_ms,
        );
        let on_unbound = carried(
            &unbound,
            &member_writer,
            at(ANCHOR_DEVICE_ID, head_revision + 2, unbound_hash),
            anchor_signed(3),
            Sequencing::Empty,
            now_ms,
        );

        let mut standings = Vec::new();
        for (bytes, epoch) in [
            (genuine, 2),
            (unknown, 2),
            (self_named, 2),
            (on_role, 3),
            (on_unbound, 3),
            (vec![0xde; 64], 2),
            (real.clone(), 2),
            (real, 3),
        ] {
            standings.push(
                anchor
                    .engine
                    .key_epoch_standing(&mut anchor.conn, &anchor.ctx, &bytes, epoch)
                    .await
                    .unwrap(),
            );
        }
        assert_eq!(
            standings,
            [
                KeyEpochStanding::Authentic,
                KeyEpochStanding::Undecided,
                KeyEpochStanding::Forged,
                KeyEpochStanding::Forged,
                KeyEpochStanding::Undecided,
                KeyEpochStanding::Forged,
                KeyEpochStanding::Authentic,
                KeyEpochStanding::Forged,
            ],
            "a key epoch on a losing branch, on an unknown parent, naming its own signer as \
             anchor, on a forged admin role, on an unbound removal, garbage, the selected one, \
             and the selected one asked for the wrong epoch"
        );
    });
}
