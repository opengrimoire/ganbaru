//! Authorization records over a relay's lane: a member admits an invitee's device and applies
//! its operations while the anchor is away, forged and out-of-chain records change nothing,
//! arrival order does not matter, removals reach members once the key rotated and not before, a
//! member behind a rotation catches up, contests and fork evidence travel, and a lane that lost
//! its records is filled again.

use super::*;
use crate::records::{
    LaneFrame, MAX_REREAD_WAIT, MIN_REREAD_WAIT, RecordLimits, RelayLane, RereadGate,
};
use crate::relay::authorization::{LaneUse, lane_key};
use crate::tests::exchange::flood::{ManualClock, large_changes};
use crate::tests::exchange::handover::enroll_mobile;
use crate::tests::exchange::seeded_device;
use ganbaru_sync::{LaneBounds, LaneTier, RecordCursor};
use ganbaru_sync_contracts::{
    Envelope, RelayAuthorizationId, RelayAuthorizationRecord, Remove, SpaceId, Yield,
};
use std::time::Instant;

/// Seed of the device that joins after the relay is claimed.
const INVITEE_SEED: u8 = 64;

/// Every envelope of the record store of `keyed`.
async fn stored_records(keyed: &Keyed) -> Vec<Vec<u8>> {
    let mut conn = acquire(&keyed.replica.pool).await;
    let page = keyed
        .replica
        .engine
        .record_page(
            &mut conn,
            &keyed.replica.ctx,
            &RecordCursor::default(),
            usize::MAX / 16,
            100_000,
        )
        .await
        .expect("record page");
    assert!(!page.more);
    page.envelopes.into_iter().map(|one| one.bytes).collect()
}

/// The writers whose fork the record store of `keyed` proves.
async fn forked_writers(keyed: &Keyed) -> Vec<WriterId> {
    let mut conn = acquire(&keyed.replica.pool).await;
    keyed
        .replica
        .engine
        .authorization_storage(&mut conn, &keyed.replica.ctx)
        .await
        .expect("storage")
        .forked_writers
        .into_iter()
        .map(|forked| forked.writer)
        .collect()
}

/// Seals `envelopes` under epoch 1 and puts them on the lane in the given order, as a holder of
/// the space key and of an admin key could.
async fn put_on_lane(relay: &TestRelay, hub: &Keyed, envelopes: &[Vec<u8>]) {
    let keys = hub.relay_keys().await;
    let first = keys.key(1).expect("epoch 1 key");
    let frames: Vec<Vec<u8>> = envelopes
        .iter()
        .map(|envelope| {
            RelayAuthorizationRecord::seal(first, first, envelope)
                .expect("seal")
                .encode()
        })
        .collect();
    put_frames(relay, hub.replica.ctx.space, &frames).await;
}

async fn put_frames(relay: &TestRelay, space: SpaceId, frames: &[Vec<u8>]) {
    let records: Vec<_> = frames
        .iter()
        .map(|frame| {
            let record = RelayAuthorizationRecord::decode(frame).expect("decode");
            (*record.header(), frame.clone())
        })
        .collect();
    relay
        .store
        .push_authorization(&space, 1, &hub_keys().admin.public_key(), &records, 1)
        .await
        .expect("push to the lane");
}

/// The key epoch of every lane record, in arrival order.
async fn lane_epochs(relay: &TestRelay) -> Vec<i64> {
    let pool = relay_database(relay).await;
    let epochs = sqlx::query_scalar("SELECT epoch FROM relay_authorization ORDER BY position")
        .fetch_all(&pool)
        .await
        .expect("read the lane");
    pool.close().await;
    epochs
}

/// Makes the relay refuse every operation it holds of `writer`, as after trimming them.
async fn trim(relay: &TestRelay, writer: WriterId) {
    let pool = relay_database(relay).await;
    sqlx::query("UPDATE relay_floors SET floor = next_seq WHERE writer_id = ?")
        .bind(writer.as_bytes().as_slice())
        .execute(&pool)
        .await
        .expect("trim");
    pool.close().await;
}

/// Undoes [`trim`].
async fn restore(relay: &TestRelay, writer: WriterId) {
    let pool = relay_database(relay).await;
    sqlx::query("UPDATE relay_floors SET floor = 1 WHERE writer_id = ?")
        .bind(writer.as_bytes().as_slice())
        .execute(&pool)
        .await
        .expect("restore");
    pool.close().await;
}

async fn enroll_invitee(hub: &mut Keyed, seed: u8) {
    let charter = hub.replica.charter().await;
    let proposal = enroll_mobile(hub.replica.ctx.space, charter, seed);
    sequence_here(&mut hub.replica, &proposal).await;
}

/// A record that enrolls [`seeded_device`] 70 on top of the hub's head, signed by `admin` and
/// sequenced by the hub's anchor.
async fn enrollment_record(hub: &Keyed, admin: &AdminKeyPair) -> AuthorizationRecord {
    let records = hub.replica.own_records(hub.replica.writer.id()).await.1;
    let head = authorization_record(records.last().expect("a record")).expect("a record");
    let charter = hub.replica.charter().await;
    let mut record = head.clone();
    record.revision = head.revision + 1;
    record.previous_entry_hash = head.hash();
    record.proposal = signed_entry(
        hub,
        charter,
        admin,
        Entry::Enroll(Enroll {
            device_id: seeded_device(70),
            device_key: device_key(&seeded_device(70)).public_key(),
            tls_fingerprint: [70; 32],
            label: "Forged".to_string(),
            device_kind: DeviceKind::Mobile,
            role: DeviceRole::Member,
        }),
    );
    record.sequencing = Sequencing::Empty;
    record
}

#[test]
fn a_member_admits_an_invitees_device_and_applies_its_operations_while_the_anchor_is_away() {
    block_on(async {
        let relay = start_relay("relay-lane-admit").await;
        let (mut hub_device, members) = keyed_space("lane-admit", &[PHONE_DEVICE]).await;
        let mut phone = members.into_iter().next().expect("phone");
        hub_device.claim(&relay).await;

        // The invitee joins at the anchor, which then uploads the records and leaves.
        enroll_invitee(&mut hub_device, INVITEE_SEED).await;
        let invitee_id = seeded_device(INVITEE_SEED);
        let keys = new_space_keys(&invitee_id);
        let charter = hub_device.replica.charter().await;
        let published = authority::device_key_proposal(
            hub_device.replica.ctx.space,
            charter,
            &invitee_id,
            keys.as_ref(),
            NOW_MS,
        )
        .expect("sign the invitee's device key");
        sequence_here(&mut hub_device.replica, &published).await;
        let mut invitee = Replica::new("relay-invitee-lane-admit", &invitee_id).await;
        invitee.writer.attach_keys(keys.clone());
        let (transport, _changes) = hub(&hub_device.replica);
        done(
            invitee
                .exchange(&transport, &ids(&invitee_id))
                .await
                .expect("link over the LAN"),
        );
        drop(transport);
        invitee.apply().await;
        let mut invitee = Keyed {
            replica: invitee,
            keys,
            records: RecordExchange::default(),
        };
        let pushed = hub_device.pass(&relay).await;
        assert_eq!(pushed.problem, None, "{pushed:?}");
        let hub_view = hub_device.view().await;
        trim(&relay, hub_device.replica.writer.id()).await;

        invitee.replica.seal_note("note-from-invitee").await;
        let sent = invitee.pass(&relay).await;
        assert!(sent.pushed > 0, "{sent:?}");

        // The hub's operations are out of reach, so only the lane carries the enrollment.
        let pulled = phone.pass(&relay).await;
        assert!(pulled.records > 0, "{pulled:?}");
        phone.replica.apply().await;
        assert_eq!(phone.view().await, hub_view);
        // The invitee's note depends on operations of the hub it read, which the relay serves
        // again while the hub itself stays away.
        assert!(!phone.replica.has_note("note-from-invitee").await);
        restore(&relay, hub_device.replica.writer.id()).await;
        let pulled = phone.pass(&relay).await;
        assert!(pulled.pulled > 0, "{pulled:?}");
        phone.replica.apply().await;
        assert!(phone.replica.has_note("note-from-invitee").await);
        assert_eq!(phone.view().await, hub_view);

        // A settled pass reads nothing again.
        assert_eq!(phone.pass(&relay).await.records, 0);
        hub_device.close().await;
        invitee.close().await;
        phone.close().await;
    });
}

#[test]
fn forged_and_out_of_chain_records_change_nothing_and_hold_back_no_other() {
    block_on(async {
        let relay = start_relay("relay-lane-forged").await;
        let (mut hub_device, members) = keyed_space("lane-forged", &[PHONE_DEVICE]).await;
        let phone = members.into_iter().next().expect("phone");
        hub_device.claim(&relay).await;
        let hub_key = device_key(HUB_DEVICE);

        // An enrollment no admin of the log signed, one that continues no entry, and one whose
        // envelope was altered after it was signed.
        let stranger = enrollment_record(&hub_device, &stranger_admin()).await;
        let mut orphan = enrollment_record(&hub_device, &hub_keys().admin).await;
        orphan.previous_entry_hash = [9; 32];
        let honest = enrollment_record(&hub_device, &hub_keys().admin).await;
        let mut forged = carried_by(&hub_device, HUB_DEVICE, &hub_key, vec![stranger]).await;
        forged.extend(carried_by(&hub_device, HUB_DEVICE, &hub_key, vec![orphan]).await);
        let mut altered = carried_by(&hub_device, HUB_DEVICE, &hub_key, vec![honest])
            .await
            .pop()
            .expect("a record");
        *altered.last_mut().expect("a signature") ^= 1;
        forged.push(altered);
        put_on_lane(&relay, &hub_device, &forged).await;

        // A frame that does not open, under an id of its own.
        let keys = hub_device.relay_keys().await;
        let first = keys.key(1).expect("epoch 1 key");
        let mut broken = RelayAuthorizationRecord::seal(first, first, &forged[0])
            .expect("seal")
            .encode();
        *broken.last_mut().expect("a tag") ^= 1;
        broken[ID_OFFSET] ^= 1;
        put_frames(&relay, hub_device.replica.ctx.space, &[broken]).await;

        enroll_invitee(&mut hub_device, INVITEE_SEED).await;
        put_on_lane(&relay, &hub_device, &stored_records(&hub_device).await).await;
        trim(&relay, hub_device.replica.writer.id()).await;

        let mut phone = phone;
        let pulled = phone.pass(&relay).await;
        assert_eq!(pulled.problem, Some(RelayProblem::RecordRefused));
        assert!(pulled.records > 0);
        phone.replica.apply().await;
        let view = phone.view().await;
        assert_eq!(view, hub_device.view().await);
        assert!(
            view.devices
                .iter()
                .all(|device| device.device_id != seeded_device(70))
        );
        hub_device.close().await;
        phone.close().await;
    });
}

/// Where a lane frame's record id starts: after the magic, the version, and the space id.
const ID_OFFSET: usize = ganbaru_sync_contracts::relay::RELAY_AUTHORIZATION_MAGIC.len() + 1 + 16;

#[test]
fn records_apply_in_chain_order_whatever_order_they_arrive_in() {
    block_on(async {
        let relay = start_relay("relay-lane-order").await;
        let (mut hub_device, members) = keyed_space("lane-order", &[PHONE_DEVICE]).await;
        let mut phone = members.into_iter().next().expect("phone");
        hub_device.claim(&relay).await;
        for seed in 64..68 {
            enroll_invitee(&mut hub_device, seed).await;
        }
        let mut envelopes = stored_records(&hub_device).await;
        envelopes
            .sort_by_key(|bytes| std::cmp::Reverse(Envelope::decode(bytes).expect("decode").seq));
        put_on_lane(&relay, &hub_device, &envelopes).await;
        let pulled = phone.pass(&relay).await;
        assert_eq!(pulled.pulled, 0);
        assert!(pulled.records >= 4, "{pulled:?}");
        phone.replica.apply().await;
        assert_eq!(phone.view().await, hub_device.view().await);
        hub_device.close().await;
        phone.close().await;
    });
}

/// The records of a removal of `device_id` whose key epoch the anchor has not sealed.
pub(super) async fn unsealed_removal(hub_device: &Keyed, device_id: &str) -> Vec<Vec<u8>> {
    let charter = hub_device.replica.charter().await;
    let mut removal = enrollment_record(hub_device, &hub_keys().admin).await;
    removal.proposal = signed_entry(
        hub_device,
        charter,
        &hub_keys().admin,
        Entry::Remove(Remove {
            device_id: device_id.to_string(),
        }),
    );
    removal.sequencing = Sequencing::Removal {
        cutoffs: Vec::new(),
        discovery_key: [6; 32],
    };
    carried_by(
        hub_device,
        HUB_DEVICE,
        &device_key(HUB_DEVICE),
        vec![removal],
    )
    .await
}

#[test]
fn a_removal_waits_for_its_key_epoch() {
    block_on(async {
        let relay = start_relay("relay-lane-removal").await;
        let (mut hub_device, members) =
            keyed_space("lane-removal", &[PHONE_DEVICE, TABLET_DEVICE]).await;
        let phone = members.into_iter().next().expect("phone");
        hub_device.claim(&relay).await;
        assert_eq!(hub_device.pass(&relay).await.problem, None);
        assert_eq!(phone.pass(&relay).await.problem, None);
        let before = lane_epochs(&relay).await;
        assert!(!before.is_empty() && before.iter().all(|epoch| *epoch == 1));

        // A removal whose key epoch is not sealed yet, as after a crash between the two: nothing
        // is sealed under the key the removed device holds.
        let removal = unsealed_removal(&hub_device, TABLET_DEVICE).await;
        hub_device.replica.hold_records(&removal).await;
        hub_device.replica.apply().await;
        assert_eq!(
            hub_device.view().await.pending_removal.as_deref(),
            Some(TABLET_DEVICE)
        );
        hub_device.pass(&relay).await;
        assert_eq!(lane_epochs(&relay).await, before);

        // Once the key epoch is sealed, the removal goes out under it alone.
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
        while hub_device.pass(&relay).await.more {}
        let after = lane_epochs(&relay).await;
        assert!(after.len() > before.len());
        assert_eq!(after[..before.len()], before[..]);
        assert!(after[before.len()..].iter().all(|epoch| *epoch == 2));
        let lane = relay
            .store
            .pull_authorization(&hub_device.replica.ctx.space, 1, 0)
            .await
            .expect("pull");
        assert_eq!(lane.records.len(), before.len());
        hub_device.close().await;
        phone.close().await;
    });
}

#[test]
fn a_member_behind_a_rotation_catches_up_and_the_removed_device_does_not() {
    block_on(async {
        let relay = start_relay("relay-lane-rotation").await;
        let (mut hub_device, members) =
            keyed_space("lane-rotation", &[PHONE_DEVICE, TABLET_DEVICE]).await;
        let mut members = members.into_iter();
        let mut phone = members.next().expect("phone");
        let tablet = members.next().expect("tablet");
        hub_device.claim(&relay).await;
        assert_eq!(hub_device.pass(&relay).await.problem, None);
        assert_eq!(phone.pass(&relay).await.problem, None);
        let before = lane_epochs(&relay).await;
        assert!(!before.is_empty() && before.iter().all(|epoch| *epoch == 1));

        remove_and_rotate(&mut hub_device, TABLET_DEVICE).await;
        enroll_invitee(&mut hub_device, INVITEE_SEED).await;
        while hub_device.pass(&relay).await.more {}
        let after = lane_epochs(&relay).await;
        assert!(after.len() > before.len());
        assert_eq!(after[..before.len()], before[..]);
        assert!(after[before.len()..].iter().all(|epoch| *epoch == 2));

        let pulled = phone.pass(&relay).await;
        assert_eq!(pulled.epoch, 2, "{pulled:?}");
        assert!(pulled.records > 0);
        phone.replica.apply().await;
        let view = phone.view().await;
        assert_eq!(view, hub_device.view().await);
        assert!(
            view.devices.iter().any(
                |device| device.device_id == TABLET_DEVICE && device.removed_revision.is_some()
            )
        );

        // The removed device's credential reads no record sealed after its removal.
        let removed = tablet.pass(&relay).await;
        assert_eq!(removed.epoch, 1);
        let lane = relay
            .store
            .pull_authorization(&tablet.replica.ctx.space, 1, 0)
            .await
            .expect("pull");
        assert_eq!(lane.records.len(), before.len());
        hub_device.close().await;
        phone.close().await;
        tablet.close().await;
    });
}

#[test]
fn a_lane_key_needs_the_anchor_an_open_log_and_the_logs_own_epoch() {
    block_on(async {
        let (hub_device, _) = keyed_space("lane-key", &[]).await;
        let keys = hub_device.relay_keys().await;
        let view = hub_device.view().await;
        let allowed =
            |view: &AuthorizationView, epoch| lane_key(&keys, view, HUB_DEVICE, epoch).is_some();
        assert!(allowed(&view, 1));
        assert!(!allowed(&view, 2));
        assert!(lane_key(&keys, &view, PHONE_DEVICE, 1).is_none());
        let mut closed = view.clone();
        closed.closed_revision = Some(1);
        let mut frozen = view.clone();
        frozen.frozen_at = Some(1);
        let mut rotated = view.clone();
        rotated.key_epoch = 2;
        let mut removing = view.clone();
        removing.pending_removal = Some(PHONE_DEVICE.to_string());
        for stopped in [closed, frozen, rotated, removing] {
            assert!(!allowed(&stopped, 1));
        }
        hub_device.close().await;
    });
}

#[test]
fn contests_travel_over_the_lane() {
    block_on(async {
        let relay = start_relay("relay-lane-contest").await;
        let (hub_device, members) = keyed_space("lane-contest", &[PHONE_DEVICE]).await;
        let phone = members.into_iter().next().expect("phone");
        hub_device.claim(&relay).await;
        let charter = hub_device.replica.charter().await;
        let mut record = enrollment_record(&hub_device, &hub_keys().admin).await;
        record.proposal = signed_entry(
            &hub_device,
            charter,
            &hub_keys().admin,
            Entry::Yield(Yield {
                handover_hash: [5; 32],
            }),
        );
        let contest = carried_by(
            &hub_device,
            HUB_DEVICE,
            &device_key(HUB_DEVICE),
            vec![record],
        )
        .await;
        hub_device.replica.hold_records(&contest).await;
        assert_eq!(hub_device.pass(&relay).await.problem, None);
        assert!(phone.pass(&relay).await.records > 0);
        let held = stored_records(&phone).await;
        assert!(contest.iter().all(|envelope| held.contains(envelope)));
        hub_device.close().await;
        phone.close().await;
    });
}

#[test]
fn fork_evidence_travels_over_the_lane() {
    block_on(async {
        let relay = start_relay("relay-lane-fork").await;
        let (hub_device, members) = keyed_space("lane-fork", &[PHONE_DEVICE]).await;
        let phone = members.into_iter().next().expect("phone");
        hub_device.claim(&relay).await;
        let head = hub_device.view().await.revision;
        let (genesis, _) = hub_device
            .replica
            .own_records(hub_device.replica.writer.id())
            .await;
        let (key, fork_genesis) =
            throwaway_writer(&genesis, 84, HUB_DEVICE, &device_key(HUB_DEVICE));
        let first = large_changes(&fork_genesis, &key, head, 64, 1);
        let second = large_changes(&fork_genesis, &key, head, 64, 2);
        let record = enrollment_record(&hub_device, &hub_keys().admin).await;
        let mut operation = operation_of(
            hub_device
                .replica
                .own_records(hub_device.replica.writer.id())
                .await
                .1
                .last()
                .expect("a record"),
        );
        operation.content = Content::Authorization(Box::new(record));
        let continued = seal_next(&first, &key, operation);
        let writer = Envelope::decode(&fork_genesis).expect("decode").writer;
        let fork = vec![fork_genesis, first, second, continued];
        hub_device.replica.hold_records(&fork).await;
        assert!(!forked_writers(&phone).await.contains(&writer));
        assert_eq!(hub_device.pass(&relay).await.problem, None);
        assert!(phone.pass(&relay).await.records > 0);
        assert!(forked_writers(&phone).await.contains(&writer));
        let sent = stored_records(&hub_device).await;
        let held = stored_records(&phone).await;
        // Data envelopes are stored as evidence without their body, under the same hash and
        // signature, and travel as stored. The rest of the fork travels whole.
        for envelope in &fork {
            let stored = Envelope::decode(envelope).expect("decode").proof_bytes();
            assert_eq!(
                (sent.contains(&stored), held.contains(&stored)),
                (true, true)
            );
        }
        hub_device.close().await;
        phone.close().await;
    });
}

#[test]
fn a_lane_that_lost_its_records_is_filled_again() {
    block_on(async {
        let relay = start_relay("relay-lane-wipe").await;
        let (mut hub_device, members) = keyed_space("lane-wipe", &[PHONE_DEVICE]).await;
        let phone = members.into_iter().next().expect("phone");
        hub_device.claim(&relay).await;
        assert_eq!(hub_device.pass(&relay).await.problem, None);
        let filled = lane_epochs(&relay).await.len();
        assert_eq!(phone.pass(&relay).await.problem, None);
        // A settled pass uploads nothing again, and a member uploads nothing at all.
        assert_eq!(lane_epochs(&relay).await.len(), filled);
        let pool = relay_database(&relay).await;
        sqlx::query("DELETE FROM relay_authorization")
            .execute(&pool)
            .await
            .expect("empty the lane");
        pool.close().await;
        assert_eq!(
            phone.admin_pass(&relay, MAX_EXCHANGE_BYTES).await.problem,
            None
        );
        assert!(lane_epochs(&relay).await.is_empty());
        assert_eq!(hub_device.pass(&relay).await.problem, None);
        assert_eq!(lane_epochs(&relay).await.len(), filled);
        enroll_invitee(&mut hub_device, INVITEE_SEED).await;
        hub_device.pass(&relay).await;
        assert!(lane_epochs(&relay).await.len() > filled);
        hub_device.close().await;
        phone.close().await;
    });
}

#[test]
fn a_changed_vault_forgets_what_it_read_of_a_lane() {
    let exchange = RecordExchange::default();
    let peer = crate::records::peer_key(SpaceId::from_bytes([1; 16]), "relay:00");
    let forgets: [fn(&RecordExchange); 2] = [RecordExchange::resume, RecordExchange::reset_vault];
    for forget in forgets {
        let mut lane = exchange.take_lane(&peer);
        lane.cursor = 7;
        exchange.keep_lane(&peer, lane);
        assert_eq!(exchange.lane_cursor(&peer), 7);
        forget(&exchange);
        assert_eq!(exchange.lane_cursor(&peer), 0);

        // A pass that took the lane before does not put it back.
        let mut lane = exchange.take_lane(&peer);
        lane.cursor = 7;
        forget(&exchange);
        exchange.keep_lane(&peer, lane);
        assert_eq!(exchange.lane_cursor(&peer), 0);
    }
}

#[test]
fn rereads_wait_longer_each_time_and_start_over_after_a_quiet_time() {
    let mut now = Instant::now();
    let mut gate = RereadGate::default();
    let mut wait = MIN_REREAD_WAIT;
    assert!(gate.enter(now));
    while wait < MAX_REREAD_WAIT {
        assert!(!gate.enter(now + wait - Duration::from_secs(1)));
        now += wait;
        assert!(gate.enter(now));
        wait = (wait * 2).min(MAX_REREAD_WAIT);
    }
    now += MAX_REREAD_WAIT * 2;
    assert!(gate.enter(now));
    assert!(gate.open(now + MIN_REREAD_WAIT));
}

/// The lane as the record exchange of `keyed` knows it.
fn known_lane<T>(keyed: &Keyed, relay: &TestRelay, read: impl FnOnce(&RelayLane) -> T) -> T {
    let name = format!(
        "relay:{}",
        encode_relay_bytes(&relay.target.certificate_fingerprint)
    );
    let peer = crate::records::peer_key(keyed.replica.ctx.space, &name);
    let lane = keyed.records.take_lane(&peer);
    let value = read(&lane);
    keyed.records.keep_lane(&peer, lane);
    value
}

/// Every envelope the lane holds, opened with the keys of `keyed`.
async fn lane_envelopes(relay: &TestRelay, keyed: &Keyed) -> Vec<Vec<u8>> {
    let keys = keyed.relay_keys().await;
    let first = keys.key(1).expect("epoch 1 key");
    let pool = relay_database(relay).await;
    let frames: Vec<Vec<u8>> = sqlx::query_scalar("SELECT record FROM relay_authorization")
        .fetch_all(&pool)
        .await
        .expect("read the lane");
    pool.close().await;
    frames
        .iter()
        .map(|frame| {
            let record = RelayAuthorizationRecord::decode(frame).expect("decode");
            let key = keys.key(record.header().epoch).expect("an epoch key");
            record.open(key, first).expect("open")
        })
        .collect()
}

/// The stored record of `keyed` whose proposed entry `is` names.
async fn entry_envelope(keyed: &Keyed, is: impl Fn(&Entry) -> bool) -> Vec<u8> {
    stored_records(keyed)
        .await
        .into_iter()
        .find(|bytes| match operation_of(bytes).content {
            Content::Authorization(record) => is(&record.proposal.proposal.entry),
            _ => false,
        })
        .expect("a stored record of the entry")
}

/// Bytes of the frames the lane holds.
async fn lane_bytes(relay: &TestRelay) -> u64 {
    let pool = relay_database(relay).await;
    let bytes: i64 =
        sqlx::query_scalar("SELECT COALESCE(SUM(length(record)), 0) FROM relay_authorization")
            .fetch_one(&pool)
            .await
            .expect("measure the lane");
    pool.close().await;
    u64::try_from(bytes).expect("a size")
}

/// `count` records that continue no entry, carried by a writer of `seed` that the tablet
/// certifies, after the certificate. `fill` tells one set of records from another.
async fn flood(hub: &Keyed, seed: u8, fill: u8, count: usize) -> Vec<Vec<u8>> {
    let (genesis, own) = hub.replica.own_records(hub.replica.writer.id()).await;
    let template = operation_of(own.last().expect("a hub record"));
    let head = enrollment_record(hub, &hub_keys().admin).await;
    let (key, genesis) =
        throwaway_writer(&genesis, seed, TABLET_DEVICE, &device_key(TABLET_DEVICE));
    let mut sealed = vec![genesis];
    for index in 0..count {
        let mut record = head.clone();
        record.previous_entry_hash = [fill; 32];
        record.previous_entry_hash[..8].copy_from_slice(&index.to_be_bytes());
        let mut operation = template.clone();
        operation.content = Content::Authorization(Box::new(record));
        sealed.push(seal_next(
            sealed.last().expect("a genesis"),
            &key,
            operation,
        ));
    }
    sealed
}

/// Lane bounds small enough for a test to flood.
const SMALL_LANE: u64 = 64 * 1024;

fn small_lane() -> RecordLimits {
    RecordLimits {
        lane_bytes: SMALL_LANE,
        ..RecordLimits::default()
    }
}

#[test]
fn a_flood_at_the_anchor_leaves_the_lane_room_for_a_removal() {
    block_on(async {
        let relay = start_relay_with(
            "relay-lane-flood",
            AuthorizationPolicy {
                max_bytes: SMALL_LANE,
                ..AuthorizationPolicy::default()
            },
        )
        .await;
        let (mut hub_device, members) =
            keyed_space("lane-flood", &[PHONE_DEVICE, TABLET_DEVICE]).await;
        let mut phone = members.into_iter().next().expect("phone");
        hub_device.records = RecordExchange::default().with_limits(small_lane());
        let clock = ManualClock::new();
        phone.records = RecordExchange::default()
            .with_limits(small_lane())
            .with_clock(clock.clock());
        hub_device.claim(&relay).await;
        assert_eq!(hub_device.pass(&relay).await.problem, None);
        let chain = lane_bytes(&relay).await;

        // Records under certified writers, one set after another, as the live tablet would
        // send them between the passes, and records whose certificate the anchor never saw.
        let mut flooded = 0u64;
        for seed in 100..104 {
            let records = flood(&hub_device, seed, seed, 100).await;
            flooded += records.iter().map(|one| one.len() as u64).sum::<u64>();
            hub_device.replica.hold_records(&records).await;
            while hub_device.pass(&relay).await.more {}
        }
        let uncertified = flood(&hub_device, 110, 110, 20).await;
        hub_device.replica.hold_records(&uncertified[1..]).await;
        while hub_device.pass(&relay).await.more {}
        assert!(flooded > SMALL_LANE, "{flooded}");
        let held = lane_bytes(&relay).await;
        assert!(held <= chain + SMALL_LANE / 2, "{held} after {chain}");
        let pulled = phone.pass(&relay).await;
        assert_eq!(pulled.problem, None, "{pulled:?}");
        let on_phone = stored_records(&phone).await;
        assert!(
            uncertified[1..]
                .iter()
                .all(|envelope| !on_phone.contains(envelope))
        );

        remove_and_rotate(&mut hub_device, TABLET_DEVICE).await;
        // The removed tablet goes on.
        let more = flood(&hub_device, 120, 120, 100).await;
        hub_device.replica.hold_records(&more).await;
        let pushed = hub_device.pass(&relay).await;
        assert_eq!(pushed.problem, None, "{pushed:?}");
        let removal = entry_envelope(&hub_device, |entry| matches!(entry, Entry::Remove(_))).await;
        assert!(lane_envelopes(&relay, &hub_device).await.contains(&removal));

        clock.advance(Duration::from_secs(60));
        let pulled = phone.pass(&relay).await;
        phone.replica.apply().await;
        assert_eq!(pulled.epoch, 2, "{pulled:?}");
        assert_eq!(phone.view().await, hub_device.view().await);
        assert!(
            phone.view().await.devices.iter().any(
                |device| device.device_id == TABLET_DEVICE && device.removed_revision.is_some()
            )
        );
        assert!(stored_records(&phone).await.contains(&removal));

        // What follows reaches the phone over the lane alone.
        enroll_invitee(&mut hub_device, INVITEE_SEED).await;
        assert_eq!(hub_device.pass(&relay).await.problem, None);
        trim(&relay, hub_device.replica.writer.id()).await;
        clock.advance(Duration::from_secs(60));
        phone.pass(&relay).await;
        phone.replica.apply().await;
        assert_eq!(phone.view().await, hub_device.view().await);
        hub_device.close().await;
        phone.close().await;
    });
}

#[test]
fn what_a_lane_holds_bounds_the_less_needed_tiers_together() {
    let bounds = LaneBounds {
        bytes: 800,
        records: 80,
        overhead: 0,
    };
    let mut held = LaneUse::default();
    held.add(LaneTier::Chain, 10_000);
    assert!(held.takes(LaneTier::Rest, 100, &bounds));
    assert!(!held.takes(LaneTier::Rest, 101, &bounds));
    held.add(LaneTier::Rest, 100);
    assert!(!held.takes(LaneTier::Rest, 1, &bounds));
    assert!(held.takes(LaneTier::Evidence, 200, &bounds));
    assert!(!held.takes(LaneTier::Evidence, 201, &bounds));
    held.add(LaneTier::Evidence, 200);
    assert!(held.takes(LaneTier::Contest, 100, &bounds));
    assert!(!held.takes(LaneTier::Contest, 101, &bounds));
    // A frame the store no longer selects takes the same room as the rest.
    let frames = [(
        RelayAuthorizationId::from_bytes([1; 32]),
        LaneFrame {
            opened: true,
            bytes: 100,
        },
    )]
    .into();
    let stale = LaneUse::of(&frames, &[]);
    assert!(!stale.takes(LaneTier::Rest, 1, &bounds));
    assert!(stale.takes(LaneTier::Chain, 10_000, &bounds));
    // The records are bounded as the bytes are.
    let mut many = LaneUse::default();
    for _ in 0..10 {
        many.add(LaneTier::Rest, 0);
    }
    assert!(!many.takes(LaneTier::Rest, 0, &bounds));
    assert!(many.takes(LaneTier::Evidence, 0, &bounds));
}

#[test]
fn a_member_reads_no_more_than_a_lane_holds_between_two_rereads() {
    block_on(async {
        let relay = start_relay("relay-lane-overrun").await;
        let (hub_device, members) = keyed_space("lane-overrun", &[PHONE_DEVICE]).await;
        let mut phone = members.into_iter().next().expect("phone");
        hub_device.claim(&relay).await;
        assert_eq!(hub_device.pass(&relay).await.problem, None);
        let sent = lane_epochs(&relay).await.len() as u64;
        let clock = ManualClock::new();
        let limits = |lane_records, lane_bytes| RecordLimits {
            lane_records,
            lane_bytes,
            ..RecordLimits::default()
        };

        // A lane of exactly the bound is read whole, and again after a wipe filled it anew.
        phone.records = RecordExchange::default()
            .with_limits(limits(sent, lane_bytes(&relay).await))
            .with_clock(clock.clock());
        assert_eq!(phone.pass(&relay).await.problem, None);
        assert!(known_lane(&phone, &relay, |lane| lane.complete));
        let pool = relay_database(&relay).await;
        sqlx::query("DELETE FROM relay_authorization")
            .execute(&pool)
            .await
            .expect("empty the lane");
        pool.close().await;
        assert_eq!(hub_device.pass(&relay).await.problem, None);
        assert_eq!(phone.pass(&relay).await.problem, None);
        assert!(known_lane(&phone, &relay, |lane| lane.complete));

        // A longer one is not, on either bound.
        for limits in [limits(sent - 1, u64::MAX), limits(u64::MAX, 1)] {
            phone.records = RecordExchange::default()
                .with_limits(limits)
                .with_clock(clock.clock());
            let refused = phone.pass(&relay).await;
            assert_eq!(refused.problem, Some(RelayProblem::RecordRefused));
            assert!(known_lane(&phone, &relay, |lane| lane.overrun
                && !lane.complete
                && lane.received.0 <= limits.lane_bytes
                && lane.received.1 <= limits.lane_records));
        }

        // What the relay lost since is read only once the wait is over.
        phone.records = RecordExchange::default()
            .with_limits(limits(sent - 1, u64::MAX))
            .with_clock(clock.clock());
        phone.pass(&relay).await;
        let pool = relay_database(&relay).await;
        sqlx::query(
            "DELETE FROM relay_authorization WHERE position = \
             (SELECT MAX(position) FROM relay_authorization)",
        )
        .execute(&pool)
        .await
        .expect("shorten the lane");
        pool.close().await;
        assert_eq!(
            phone.pass(&relay).await.problem,
            Some(RelayProblem::RecordRefused)
        );
        clock.advance(MIN_REREAD_WAIT);
        assert_eq!(phone.pass(&relay).await.problem, None);
        assert!(known_lane(&phone, &relay, |lane| lane.complete));
        hub_device.close().await;
        phone.close().await;
    });
}

#[test]
fn a_record_dropped_behind_a_bad_copy_is_read_again() {
    block_on(async {
        let relay = start_relay("relay-lane-refetch").await;
        let (hub_device, members) = keyed_space("lane-refetch", &[PHONE_DEVICE]).await;
        let mut phone = members.into_iter().next().expect("phone");
        let clock = ManualClock::new();
        phone.records = RecordExchange::default().with_clock(clock.clock());
        hub_device.claim(&relay).await;
        let record = enrollment_record(&hub_device, &hub_keys().admin).await;
        let carried = carried_by(
            &hub_device,
            HUB_DEVICE,
            &device_key(HUB_DEVICE),
            vec![record],
        )
        .await;
        let hash = Envelope::decode(&carried[1]).expect("decode").hash();
        let mut bad = carried[1].clone();
        *bad.last_mut().expect("a signature") ^= 1;
        for envelope in [bad, carried[1].clone(), carried[0].clone()] {
            put_on_lane(&relay, &hub_device, &[envelope]).await;
            phone.pass(&relay).await;
        }
        assert!(!phone.replica.holds_verified(&hash).await);
        assert_eq!(phone.replica.refetching().await, vec![hash.to_vec()]);

        // The reread waits, so a hash no one holds never makes every pass read the lane.
        phone.pass(&relay).await;
        assert!(!phone.replica.holds_verified(&hash).await);
        clock.advance(MIN_REREAD_WAIT);
        phone.pass(&relay).await;
        assert!(phone.replica.holds_verified(&hash).await);
        assert!(phone.replica.refetching().await.is_empty());
        hub_device.close().await;
        phone.close().await;
    });
}

#[test]
fn a_record_that_replaces_one_of_its_size_is_uploaded() {
    block_on(async {
        let relay = start_relay("relay-lane-replaced").await;
        let (hub_device, _) = keyed_space("lane-replaced", &[TABLET_DEVICE]).await;
        hub_device.claim(&relay).await;
        let first = flood(&hub_device, 100, 1, 1).await;
        hub_device.replica.hold_records(&first).await;
        assert_eq!(hub_device.pass(&relay).await.problem, None);
        assert_eq!(hub_device.pass(&relay).await.problem, None);
        let before = lane_epochs(&relay).await.len();

        let second = flood(&hub_device, 100, 2, 1).await;
        assert_eq!(first[1].len(), second[1].len());
        let hash = Envelope::decode(&first[1]).expect("decode").hash();
        sqlx::query("DELETE FROM sync_auth_envelopes WHERE envelope_hash = ?")
            .bind(hash.as_slice())
            .execute(&hub_device.replica.pool)
            .await
            .expect("drop a record");
        hub_device.replica.hold_records(&second).await;
        assert!(stored_records(&hub_device).await.contains(&second[1]));
        assert_eq!(hub_device.pass(&relay).await.problem, None);
        assert_eq!(lane_epochs(&relay).await.len(), before + 1);
        hub_device.close().await;
    });
}

#[test]
fn a_store_that_changed_since_the_selection_seals_nothing() {
    block_on(async {
        let (mut hub_device, _) = keyed_space("lane-step", &[]).await;
        let keys = hub_device.relay_keys().await;
        let admin = hub_keys().admin;
        let own_writers = hub_device.replica.writer.own_writers();
        let quarantined = BTreeSet::new();
        let pool = hub_device.replica.pool.clone();
        let ctx = hub_device.replica.ctx.clone();
        let engine = ganbaru_sync::Engine::vault();
        let holder = hub_device.keys.clone();
        let records = RecordExchange::default();
        let session = RelaySession {
            engine: &engine,
            pool: &pool,
            ctx: &ctx,
            own_device_id: HUB_DEVICE,
            records: &records,
            holder: holder.as_ref(),
            admin: Some(&admin),
            own_writers: &own_writers,
            quarantined: &quarantined,
            assets: None,
            proposals: ProposalRole::Idle,
            limits: RelayLimits {
                max_bytes: MAX_EXCHANGE_BYTES,
                max_asset_bytes: UNMETERED_MAX_ASSET_BYTES,
                loopback: LoopbackPolicy::Allow,
            },
        };
        let lane = RelayLane::default();
        let (fingerprint, selected) = session
            .select_lane(&keys, 1, &lane)
            .await
            .expect("select")
            .expect("the anchor seals records");
        let sealed = session
            .seal_step(&keys, 1, &fingerprint, &selected)
            .await
            .expect("seal");
        assert!(sealed.is_some());
        enroll_invitee(&mut hub_device, INVITEE_SEED).await;
        let sealed = session
            .seal_step(&keys, 1, &fingerprint, &selected)
            .await
            .expect("seal");
        assert!(sealed.is_none());
        hub_device.close().await;
    });
}
