//! The space key a checkpoint brings: only the current epoch's key travels, only the key the
//! selected log announces is kept and used, and it yields to an envelope of the device's own.

use std::sync::Arc;

use ganbaru_sync_contracts::{
    DeviceKey, EncryptionPublicKey, KeyEnvelope, Proposal, RecoveryKey, SpaceKey, sign_proposal,
};

use super::*;
use crate::SpaceKeyHolder;
use crate::checkpoint::CarriedKey;
use crate::tests::replica::anchor_admin;
use crate::tests::space_keys::TestKeys;

/// The guest device's keys.
struct GuestKeys<'a> {
    device: DeviceKeyPair,
    encryption: &'a EncryptionKeyPair,
}

impl SpaceKeyHolder for GuestKeys<'_> {
    fn device_key(&self) -> &DeviceKeyPair {
        &self.device
    }

    fn encryption_key(&self) -> EncryptionPublicKey {
        self.encryption.public_key()
    }

    fn open(&self, space: &SpaceId, epoch: u32, envelope: &KeyEnvelope) -> Option<SpaceKey> {
        envelope.open(space, epoch, self.encryption).ok()
    }
}

/// A [`Source`] whose space has started key epoch 1, with the anchor's keys.
async fn keyed(salt: u8) -> (Source, Arc<TestKeys>) {
    let mut source = source(salt, 1).await;
    let keys = TestKeys::new(anchor_device_key(&person()));
    source.shared.anchor.keys = Some(keys.clone());
    propose_in_child(
        &mut source.founder,
        &mut source.shared,
        &anchor_device_key(&person()),
        Entry::DeviceKey(DeviceKey {
            device_id: ANCHOR_DEVICE_ID.to_owned(),
            encryption_key: keys.encryption_key(),
            admin_key: None,
        }),
    )
    .await
    .unwrap();
    rotate(&mut source).await;
    (source, keys)
}

/// Publishes a fresh recovery key, which opens the next key epoch.
async fn rotate(source: &mut Source) {
    let admin = anchor_admin(&person());
    let recovery = EncryptionKeyPair::generate().unwrap();
    let proposal = sign_proposal(
        &Proposal {
            space: source.shared.ctx.space,
            charter: source.shared.charter,
            author: admin.public_key(),
            created_at_ms: i64::try_from(source.founder.now_ms).unwrap(),
            entry: Entry::RecoveryKey(RecoveryKey {
                encryption_key: recovery.public_key(),
            }),
        },
        &admin,
    )
    .unwrap();
    let ctx = source.shared.ctx.clone();
    source
        .founder
        .engine
        .sequence_proposal(
            &mut source.founder.conn,
            &ctx,
            &proposal,
            [9; 32],
            &mut source.shared.anchor.local(),
            source.founder.now_ms,
        )
        .await
        .unwrap()
        .unwrap();
}

/// The key of `epoch` the anchor holds.
async fn anchor_key(source: &mut Source, keys: &TestKeys, epoch: u32) -> SpaceKey {
    let ctx = source.shared.ctx.clone();
    source
        .founder
        .engine
        .relay_keys(&mut source.founder.conn, &ctx, keys)
        .await
        .unwrap()
        .key(epoch)
        .unwrap()
        .clone()
}

/// A checkpoint the anchor builds holding `key`.
async fn built_with(source: &mut Source, key: &SpaceKey) -> Vec<u8> {
    source
        .founder
        .engine
        .build_checkpoint(
            &mut source.founder.conn,
            &source.shared.ctx,
            HistoryBoundary::Full,
            CheckpointBuilder {
                space_key: Some(key),
                ..builder(ANCHOR_DEVICE_ID, &anchor_device_key(&person()))
            },
            &source.encryption.public_key(),
        )
        .await
        .unwrap()
}

/// A validly signed checkpoint carrying `envelope` as the key of `epoch`.
async fn carrying(source: &mut Source, epoch: u32, envelope: KeyEnvelope) -> Vec<u8> {
    let (charter, ops) = source.parts().await;
    let payload = encode_payload(&charter, Some(&CarriedKey { epoch, envelope }), &ops).unwrap();
    source.sealed(&payload, ANCHOR_DEVICE_ID, &anchor_device_key(&person()))
}

/// The newest epoch the guest opens relay records with, and whether it holds epoch 1.
async fn opened(joiner: &mut Replica, source: &Source) -> (Option<u32>, bool) {
    let holder = GuestKeys {
        device: device_key(&source.guest, 0),
        encryption: &source.encryption,
    };
    let keys = joiner
        .engine
        .relay_keys(&mut joiner.conn, &source.shared.ctx, &holder)
        .await
        .unwrap();
    (keys.newest_epoch(), keys.key(1).is_some())
}

/// Replaces the key `joiner` keeps with `envelope` as the key of `epoch`.
async fn overwrite(joiner: &mut Replica, epoch: u32, envelope: &KeyEnvelope) {
    sqlx::query("UPDATE sync_checkpoint_keys SET epoch = ?, envelope = ?")
        .bind(i64::from(epoch))
        .bind(envelope.to_bytes().to_vec())
        .execute(&mut joiner.conn)
        .await
        .unwrap();
}

#[test]
fn a_joiner_opens_the_current_epoch_and_the_earlier_ones_with_the_key_its_checkpoint_brings() {
    block_on(async {
        let (mut source, keys) = keyed(0x80).await;
        rotate(&mut source).await;
        let key = anchor_key(&mut source, &keys, 2).await;
        let bytes = built_with(&mut source, &key).await;
        let mut joiner = source.joiner(0x80).await;
        import(&mut joiner, &bytes, &source, &guest_device())
            .await
            .unwrap();
        assert_eq!(opened(&mut joiner, &source).await, (Some(2), true));
        joiner.check_invariants().await;

        let purged = joiner
            .engine
            .purge_space(&mut joiner.conn, &source.shared.ctx, &guest_device())
            .await
            .unwrap();
        assert!(purged.is_ok(), "{purged:?}");
        assert_eq!(
            joiner
                .count("SELECT COUNT(*) FROM sync_checkpoint_keys")
                .await,
            0
        );
    });
}

#[test]
fn a_builder_carries_no_key_it_lacks_and_none_of_a_superseded_epoch() {
    block_on(async {
        let (mut source, keys) = keyed(0x81).await;
        let superseded = anchor_key(&mut source, &keys, 1).await;
        rotate(&mut source).await;
        let ahead = SpaceKey::generate(3).unwrap();
        for bytes in [
            source.build().await,
            built_with(&mut source, &superseded).await,
            built_with(&mut source, &ahead).await,
        ] {
            let mut joiner = source.joiner(0x81).await;
            import(&mut joiner, &bytes, &source, &guest_device())
                .await
                .unwrap();
            assert_eq!(opened(&mut joiner, &source).await, (None, false));
        }
    });
}

#[test]
fn a_key_the_log_does_not_open_its_current_epoch_with_aborts_the_import() {
    block_on(async {
        let (mut source, keys) = keyed(0x82).await;
        let superseded = anchor_key(&mut source, &keys, 1).await;
        rotate(&mut source).await;
        let current = anchor_key(&mut source, &keys, 2).await;
        let space = source.shared.ctx.space;
        let guest = source.encryption.public_key();
        let stranger = EncryptionKeyPair::generate().unwrap().public_key();
        let seal = |key: &SpaceKey, to| KeyEnvelope::seal(&space, key, to).unwrap();
        let other_space = KeyEnvelope::seal(&source.founder.ctx.space, &current, &guest).unwrap();
        let made_up = SpaceKey::generate(2).unwrap();
        let unopened = SpaceKey::generate(3).unwrap();
        let mut joiner = source.joiner(0x82).await;
        for (epoch, envelope) in [
            // A key of the builder's own for the current epoch, and for one the log never opened.
            (2, seal(&made_up, &guest)),
            (3, seal(&unopened, &guest)),
            // The real key of a superseded epoch.
            (1, seal(&superseded, &guest)),
            // The current key for another recipient, under another epoch, or of another space.
            (2, seal(&current, &stranger)),
            (1, seal(&current, &guest)),
            (2, other_space),
        ] {
            let bytes = carrying(&mut source, epoch, envelope).await;
            refused(&mut joiner, &bytes, &source, |refusal| {
                *refusal == CheckpointRefusal::Key
            })
            .await;
        }
        let bytes = carrying(&mut source, 2, seal(&current, &guest)).await;
        import(&mut joiner, &bytes, &source, &guest_device())
            .await
            .unwrap();
    });
}

#[test]
fn a_kept_key_is_checked_against_the_log_every_time_it_is_used() {
    block_on(async {
        let (mut source, keys) = keyed(0x83).await;
        let key = anchor_key(&mut source, &keys, 1).await;
        let bytes = built_with(&mut source, &key).await;
        let mut joiner = source.joiner(0x83).await;
        import(&mut joiner, &bytes, &source, &guest_device())
            .await
            .unwrap();
        assert_eq!(opened(&mut joiner, &source).await, (Some(1), true));
        // A key another chain announced for the epoch, as after a fork is settled.
        let space = source.shared.ctx.space;
        let lost = SpaceKey::generate(1).unwrap();
        let envelope = KeyEnvelope::seal(&space, &lost, &source.encryption.public_key()).unwrap();
        overwrite(&mut joiner, 1, &envelope).await;
        assert_eq!(opened(&mut joiner, &source).await, (None, false));
    });
}

#[test]
fn a_kept_key_yields_to_an_envelope_of_the_devices_own() {
    block_on(async {
        let (mut source, keys) = keyed(0x84).await;
        let key = anchor_key(&mut source, &keys, 1).await;
        let bytes = built_with(&mut source, &key).await;
        let mut joiner = source.joiner(0x84).await;
        import(&mut joiner, &bytes, &source, &guest_device())
            .await
            .unwrap();
        propose_in_child(
            &mut source.founder,
            &mut source.shared,
            &device_key(&source.guest, 0),
            Entry::DeviceKey(DeviceKey {
                device_id: guest_device(),
                encryption_key: source.encryption.public_key(),
                admin_key: None,
            }),
        )
        .await
        .unwrap();
        rotate(&mut source).await;
        let (_, ops) = source.parts().await;
        let ctx = source.shared.ctx.clone();
        receive(&mut joiner, &ctx, &ops).await;
        assert_eq!(opened(&mut joiner, &source).await, (Some(1), true));
        // As the first seal notes the device whose envelopes are its own.
        sqlx::query("UPDATE sync_spaces SET local_device_id = ? WHERE space_id = ?")
            .bind(guest_device())
            .bind(ctx.space.as_bytes().as_slice())
            .execute(&mut joiner.conn)
            .await
            .unwrap();
        assert_eq!(opened(&mut joiner, &source).await, (Some(2), true));
    });
}
