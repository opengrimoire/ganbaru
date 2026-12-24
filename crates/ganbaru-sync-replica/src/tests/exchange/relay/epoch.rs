//! Rotations over a relay: a lagging device catches up through the next epoch's entry across
//! several rotations, a key opened only from an entry pushes nothing, an entry that does not fit
//! its space, epoch, or access key opens nothing, a closed or revoked epoch reads nothing, an
//! anchor's pass heals a wrong entry once, and no content is pushed while a removal waits for its
//! key epoch (security invariants 5, 8, and 15).

use super::*;
use crate::relay::epoch::open_entry;
use ganbaru_sync_contracts::SpaceId;

async fn close_through(pool: &sqlx::SqlitePool, epoch: u32) {
    sqlx::query("UPDATE relay_spaces SET closed_through = ?")
        .bind(i64::from(epoch))
        .execute(pool)
        .await
        .expect("close epochs");
}

pub(super) async fn entry_of(pool: &sqlx::SqlitePool, epoch: u32) -> Option<Vec<u8>> {
    sqlx::query_scalar("SELECT entry FROM relay_epochs WHERE epoch = ?")
        .bind(i64::from(epoch))
        .fetch_one(pool)
        .await
        .expect("read the entry")
}

pub(super) async fn records_of(pool: &sqlx::SqlitePool, writer: WriterId) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM relay_records WHERE writer_id = ?")
        .bind(writer.as_bytes().as_slice())
        .fetch_one(pool)
        .await
        .expect("count records")
}

/// A space on `relay` whose hub, phone, and tablet all settled at epoch 1.
pub(super) async fn settled(relay: &TestRelay, label: &str) -> (Keyed, Keyed, Keyed) {
    let (hub_device, members) = keyed_space(label, &[PHONE_DEVICE, TABLET_DEVICE]).await;
    let mut members = members.into_iter();
    let phone = members.next().expect("phone");
    let tablet = members.next().expect("tablet");
    hub_device.claim(relay).await;
    for keyed in [&hub_device, &phone, &tablet] {
        assert_eq!(keyed.pass(relay).await.problem, None);
    }
    (hub_device, phone, tablet)
}

#[test]
fn a_device_offline_across_two_rotations_catches_up_over_the_relay() {
    block_on(async {
        let relay = start_relay("relay-two-rotations").await;
        let (mut hub_device, mut phone, tablet) = settled(&relay, "two-rotations").await;
        let space = hub_device.replica.ctx.space;
        let charter = hub_device.replica.charter().await;
        let enroll = authority::enroll_entry(Enrollment {
            device_id: SECOND_ADMIN_DEVICE.to_string(),
            device_key: device_key(SECOND_ADMIN_DEVICE).public_key(),
            tls_fingerprint: [61; 32],
            label: SECOND_ADMIN_DEVICE.to_string(),
            device_kind: DeviceKind::Desktop,
        });
        let enroll = authority::propose(space, charter, &hub_keys().admin, enroll, NOW_MS)
            .expect("sign proposal");
        sequence_here(&mut hub_device.replica, &enroll).await;
        remove_and_rotate(&mut hub_device, SECOND_ADMIN_DEVICE).await;
        assert_eq!(hub_device.pass(&relay).await.registered, vec![2]);
        // The second rotation closes nothing of the first one's window.
        remove_and_rotate(&mut hub_device, TABLET_DEVICE).await;
        hub_device.replica.seal_note("note-at-three").await;
        assert_eq!(hub_device.pass(&relay).await.registered, vec![3]);

        let caught_up = phone.pass(&relay).await;
        assert_eq!(caught_up.problem, None, "{caught_up:?}");
        assert_eq!(caught_up.epoch, 3, "{caught_up:?}");
        phone.replica.apply().await;
        assert!(phone.replica.has_note("note-at-three").await);

        // The tablet was kept by the first rotation and left out by the second: it learns the
        // key of epoch 2 and reads nothing with it.
        for _ in 0..2 {
            let removed = tablet.pass(&relay).await;
            assert!(removed.problem.is_some(), "{removed:?}");
            assert_eq!(removed.pulled, 0, "{removed:?}");
        }
        assert!(tablet.relay_keys().await.key(3).is_none());
        hub_device.close().await;
        phone.close().await;
        tablet.close().await;
    });
}

#[test]
fn invariant_8_a_key_opened_only_from_an_entry_pushes_and_deposits_nothing() {
    block_on(async {
        let relay = start_relay("relay-provisional").await;
        let (mut hub_device, mut phone, tablet) = settled(&relay, "provisional").await;
        remove_and_rotate(&mut hub_device, TABLET_DEVICE).await;
        assert_eq!(hub_device.pass(&relay).await.registered, vec![2]);
        let pool = relay_database(&relay).await;
        // The relay withholds the removal the entry extends, so the phone's chain cannot reach
        // the epoch although its envelope opens.
        for statement in [
            "DELETE FROM relay_authorization",
            "DELETE FROM relay_records",
        ] {
            sqlx::query(statement)
                .execute(&pool)
                .await
                .expect("withhold records");
        }
        let entry = entry_of(&pool, 2).await.expect("the entry of epoch 2");
        assert!(open_entry(phone.keys.as_ref(), &phone.replica.ctx.space, 2, &entry).is_some());
        phone.replica.seal_note("note-held").await;
        let stopped = phone.pass(&relay).await;
        assert_eq!(
            stopped.problem,
            Some(RelayProblem::EpochAhead),
            "{stopped:?}"
        );
        assert_eq!(stopped.pushed, 0, "{stopped:?}");
        assert_eq!(phone.view().await.key_epoch, 1);
        assert_eq!(phone.relay_keys().await.newest_epoch(), Some(1));
        assert_eq!(records_of(&pool, phone.replica.writer.id()).await, 0);
        pool.close().await;
        hub_device.close().await;
        phone.close().await;
        tablet.close().await;
    });
}

/// A key epoch record of `epoch` that seals `key` to `recipient` and names `access_key`.
async fn entry_for(
    hub: &Keyed,
    key: &SpaceKey,
    recipient: &Keyed,
    access_key: ganbaru_sync_contracts::RelayAccessPublicKey,
) -> Vec<u8> {
    entry_after(hub, key, recipient, access_key, None).await
}

/// [`entry_for`] that continues the entry `previous`, or the hub's newest one.
pub(super) async fn entry_after(
    hub: &Keyed,
    key: &SpaceKey,
    recipient: &Keyed,
    access_key: ganbaru_sync_contracts::RelayAccessPublicKey,
    previous: Option<ganbaru_sync_contracts::Digest32>,
) -> Vec<u8> {
    let space = hub.replica.ctx.space;
    let first = hub.relay_keys().await;
    let device = device_key(PHONE_DEVICE);
    let (_, own) = hub.replica.own_records(hub.replica.writer.id()).await;
    let head =
        authorization_record(own.last().expect("a hub record")).expect("an authorization record");
    let proposal = Proposal {
        space,
        charter: hub.replica.charter().await,
        author: AdminPublicKey::from_bytes(*device.public_key().as_bytes()),
        created_at_ms: i64::try_from(NOW_MS).expect("a small time"),
        entry: Entry::KeyEpoch(KeyEpoch {
            key_epoch: key.epoch(),
            wrapped_previous: Some(
                ChainLink::seal(&space, key, first.key(1).expect("epoch 1 key")).expect("link"),
            ),
            envelopes: vec![
                KeyEnvelope::seal(&space, key, &recipient.keys.public_key()).expect("envelope"),
            ],
            relay_access_key: access_key,
        }),
    };
    let record = AuthorizationRecord {
        epoch: head.epoch,
        revision: head.revision + 1,
        previous_entry_hash: previous.unwrap_or_else(|| head.hash()),
        anchor_device_id: PHONE_DEVICE.to_string(),
        proposal: sign_device_proposal(&proposal, &device).expect("sign the key epoch"),
        sequencing: Sequencing::Empty,
    };
    carried_by(hub, PHONE_DEVICE, &device, vec![record])
        .await
        .pop()
        .expect("the key epoch record")
}

#[test]
fn invariant_5_an_entry_opens_only_for_its_space_epoch_access_key_and_recipient() {
    block_on(async {
        let relay = start_relay("relay-open-entry").await;
        let (hub_device, phone, tablet) = settled(&relay, "open-entry").await;
        let space = hub_device.replica.ctx.space;
        let key = SpaceKey::generate(2).expect("key");
        let other = SpaceKey::generate(2).expect("key");
        let access = |key: &SpaceKey| key.relay_access_public_key(&space).expect("access key");
        let entry = entry_for(&hub_device, &key, &phone, access(&key)).await;
        let opens = |keyed: &Keyed, space: &SpaceId, epoch: u32, entry: &[u8]| {
            open_entry(keyed.keys.as_ref(), space, epoch, entry).is_some()
        };
        assert!(opens(&phone, &space, 2, &entry));
        assert!(!opens(&tablet, &space, 2, &entry));
        assert!(!opens(&phone, &space, 3, &entry));
        assert!(!opens(&phone, &SpaceId::from_bytes([9; 16]), 2, &entry));
        assert!(!opens(&phone, &space, 2, &entry[..entry.len() - 1]));
        assert!(!opens(&phone, &space, 2, &[]));
        let foreign = entry_for(&hub_device, &key, &phone, access(&other)).await;
        assert!(!opens(&phone, &space, 2, &foreign));
        hub_device.close().await;
        phone.close().await;
        tablet.close().await;
    });
}

#[test]
fn an_epoch_closed_at_the_relay_stops_a_lagging_device_with_nothing_read() {
    block_on(async {
        let relay = start_relay("relay-closed").await;
        let (mut hub_device, phone, tablet) = settled(&relay, "closed").await;
        remove_and_rotate(&mut hub_device, TABLET_DEVICE).await;
        hub_device.replica.seal_note("note-after-removal").await;
        assert_eq!(hub_device.pass(&relay).await.registered, vec![2]);
        let pool = relay_database(&relay).await;
        close_through(&pool, 1).await;
        for keyed in [&phone, &tablet] {
            let stopped = keyed.pass(&relay).await;
            assert_eq!(
                stopped.problem,
                Some(RelayProblem::EpochAhead),
                "{stopped:?}"
            );
            assert_eq!((stopped.pulled, stopped.pushed), (0, 0), "{stopped:?}");
            assert_eq!(keyed.view().await.key_epoch, 1);
        }
        assert_eq!(hub_device.pass(&relay).await.problem, None);
        pool.close().await;
        hub_device.close().await;
        phone.close().await;
        tablet.close().await;
    });
}

#[test]
fn an_admin_revokes_an_old_epoch_at_once() {
    block_on(async {
        let relay = start_relay("relay-revoke").await;
        let (mut hub_device, phone, tablet) = settled(&relay, "revoke").await;
        remove_and_rotate(&mut hub_device, TABLET_DEVICE).await;
        assert_eq!(hub_device.pass(&relay).await.registered, vec![2]);
        let admin = hub_keys().admin;
        let writers = hub_device.replica.writer.own_writers();
        let quarantined = BTreeSet::new();
        let pool = relay_database(&relay).await;
        let before = entry_of(&pool, 2).await;
        {
            let mut session = hub_device.session(&quarantined, &writers);
            session
                .revoke_epochs(&relay.target, 1)
                .await
                .expect_err("only an admin revokes");
            session.admin = Some(&admin);
            session
                .revoke_epochs(&relay.target, 2)
                .await
                .expect_err("the newest epoch is not revoked");
            session
                .revoke_epochs(&relay.target, 1)
                .await
                .expect("revoke epoch 1");
        }
        for keyed in [&phone, &tablet] {
            let stopped = keyed.pass(&relay).await;
            assert_eq!(
                stopped.problem,
                Some(RelayProblem::EpochAhead),
                "{stopped:?}"
            );
            assert_eq!(keyed.view().await.key_epoch, 1);
        }
        assert_eq!(entry_of(&pool, 2).await, before);
        let settled = hub_device.pass(&relay).await;
        assert_eq!((settled.problem, settled.epoch), (None, 2), "{settled:?}");
        pool.close().await;
        hub_device.close().await;
        phone.close().await;
        tablet.close().await;
    });
}

#[test]
fn an_admin_pass_heals_a_missing_or_wrong_entry_once() {
    block_on(async {
        let relay = start_relay("relay-heal").await;
        let (mut hub_device, phone, tablet) = settled(&relay, "heal").await;
        remove_and_rotate(&mut hub_device, TABLET_DEVICE).await;
        assert_eq!(hub_device.pass(&relay).await.registered, vec![2]);
        let pool = relay_database(&relay).await;
        let genuine = entry_of(&pool, 2).await;
        assert!(genuine.is_some());
        for wrong in [None, Some(vec![7_u8; 64])] {
            sqlx::query("UPDATE relay_epochs SET entry = ? WHERE epoch = 2")
                .bind(wrong.clone())
                .execute(&pool)
                .await
                .expect("plant an entry");
            // A device that is no admin leaves it.
            let stopped = phone.pass(&relay).await;
            assert_eq!(stopped.problem, Some(RelayProblem::EpochDisputed));
            assert_eq!(entry_of(&pool, 2).await, wrong);
            let healed = hub_device.pass(&relay).await;
            assert_eq!((healed.problem, healed.epoch), (None, 2), "{healed:?}");
            assert_eq!(healed.repaired, None, "{healed:?}");
            assert_eq!(entry_of(&pool, 2).await, genuine);
            // A healed entry is left alone: the relay would fail a second write of it.
            sqlx::query(
                "CREATE TRIGGER keep_entry BEFORE UPDATE ON relay_epochs \
                 BEGIN SELECT RAISE(ABORT, 'kept'); END",
            )
            .execute(&pool)
            .await
            .expect("keep the entry");
            assert_eq!(hub_device.pass(&relay).await.problem, None);
            sqlx::query("DROP TRIGGER keep_entry")
                .execute(&pool)
                .await
                .expect("drop the trigger");
        }
        assert_eq!(phone.pass(&relay).await.epoch, 2);
        pool.close().await;
        hub_device.close().await;
        phone.close().await;
        tablet.close().await;
    });
}

#[test]
fn no_content_is_pushed_while_a_removal_waits_for_its_key_epoch() {
    block_on(async {
        let relay = start_relay("relay-pending-removal").await;
        let (mut hub_device, phone, tablet) = settled(&relay, "pending-removal").await;
        let pool = relay_database(&relay).await;
        let writer = hub_device.replica.writer.id();
        let before = records_of(&pool, writer).await;
        let removal = super::authorization::unsealed_removal(&hub_device, TABLET_DEVICE).await;
        hub_device.replica.hold_records(&removal).await;
        hub_device.replica.apply().await;
        assert!(hub_device.view().await.pending_removal.is_some());
        add_note(&mut *acquire(&hub_device.replica.pool).await, "note-image").await;
        hub_device
            .replica
            .add_image("note-image", 0, &png(64, 5))
            .await;
        hub_device.replica.seal().await;
        let held = hub_device.pass(&relay).await;
        assert_eq!(
            (held.epoch, held.pushed, held.uploaded),
            (1, 0, 0),
            "{held:?}"
        );
        assert_eq!(records_of(&pool, writer).await, before);

        // The removed tablet reads the old lane until the rotation registers and finds nothing.
        assert_eq!(tablet.pass(&relay).await.pulled, 0);
        {
            let mut conn = acquire(&hub_device.replica.pool).await;
            authority::complete_rotation(
                &hub_device.replica.engine,
                &mut conn,
                &hub_device.replica.ctx,
                &mut hub_device.replica.writer.local(),
                NOW_MS,
            )
            .await
            .expect("seal the key epoch")
            .expect("the anchor seals it");
        }
        commit_sequenced(&mut hub_device.replica).await;
        let rotated = hub_device.pass(&relay).await;
        assert_eq!(rotated.registered, vec![2], "{rotated:?}");
        assert!(rotated.pushed > 0 && rotated.uploaded == 1, "{rotated:?}");
        pool.close().await;
        hub_device.close().await;
        phone.close().await;
        tablet.close().await;
    });
}
