//! A planned handover from the hub to a promoted desktop, and the proposals the hub holds for
//! an anchor it no longer is.

use super::{
    DirectTransport, HUB_DEVICE, LAPTOP_DEVICE, PHONE_DEVICE, Replica, TABLET_DEVICE, block_on,
    contact_source, device_key, hub_keys, open_hub, phone_ids, seeded_device, test_contact,
};
use crate::authority::{self, Enrollment};
use crate::client::{self, PeerIds};
use crate::hub::{HubForwards, HubProposals, SyncHub};
use crate::outbox::Outbox;
use crate::tests::{NOW_MS, VAULT_ID, acquire};
use crate::writer::{SequencedCheck, WriterCheck, check_writer, create_writer, read_stored_writer};
use ganbaru_sync::Engine;
use ganbaru_sync_contracts::{
    AdminKeyPair, DeviceKind, Digest32, ProposalRejection, SignedProposal, SpaceId, VersionVector,
};
use std::sync::Arc;
use tokio::sync::watch;

pub(super) fn laptop_ids() -> PeerIds {
    PeerIds {
        vault_id: VAULT_ID.to_string(),
        space_id: ganbaru_sync_contracts::SpaceId::personal(VAULT_ID).to_hex(),
        device_id: LAPTOP_DEVICE.to_string(),
    }
}

/// A hub whose service answers forward requests from the outbox of `replica`, as the app does.
fn forwarding_hub(replica: &Replica) -> DirectTransport {
    let (pool, ctx) = (replica.pool.clone(), replica.ctx.clone());
    let path = replica.directory.files().outbox_path();
    let forwards: HubForwards = Arc::new(move |requester, settled| {
        let (pool, ctx, path) = (pool.clone(), ctx.clone(), path.clone());
        Box::pin(async move {
            let mut outbox = Outbox::load(&path)?;
            let mut conn = acquire(&pool).await;
            authority::collect_forwards(
                &Engine::vault(),
                &mut conn,
                &ctx,
                &mut outbox,
                &requester,
                &settled,
            )
            .await
        })
    });
    DirectTransport(
        SyncHub::new(open_hub(replica), watch::Sender::new(0))
            .with_contact(contact_source(test_contact()))
            .with_forwards(forwards),
    )
}

/// Sequences a proposal through the writer of `replica`, which must anchor, and records the
/// commit.
pub(super) async fn sequence_here(replica: &mut Replica, proposal: &SignedProposal) -> u64 {
    let mut conn = acquire(&replica.pool).await;
    let revision = authority::sequence(
        &replica.engine,
        &mut conn,
        &replica.ctx,
        &mut replica.writer.local(),
        proposal,
        NOW_MS,
    )
    .await
    .expect("sequence")
    .expect("the anchor accepts the proposal");
    drop(conn);
    commit_sequenced(replica).await;
    revision
}

/// Records the stored head of the replica's writer after sequencing through it.
pub(super) async fn commit_sequenced(replica: &mut Replica) {
    let seq = replica.stored().await.get(&replica.writer.id());
    replica.writer.committed(seq).expect("record commit");
}

/// The enrollment of [`seeded_device`] `seed` as a mobile, signed with the hub's admin key.
pub(super) fn enroll_mobile(space: SpaceId, charter: Digest32, seed: u8) -> SignedProposal {
    enroll_mobile_at(space, charter, seed, NOW_MS + 1)
}

/// [`enroll_mobile`] signed at `created_at_ms`.
pub(super) fn enroll_mobile_at(
    space: SpaceId,
    charter: Digest32,
    seed: u8,
    created_at_ms: u64,
) -> SignedProposal {
    let device_id = seeded_device(seed);
    authority::propose(
        space,
        charter,
        &hub_keys().admin,
        authority::enroll_entry(Enrollment {
            device_key: device_key(&device_id).public_key(),
            tls_fingerprint: [seed; 32],
            label: device_id.clone(),
            device_id,
            device_kind: DeviceKind::Mobile,
        }),
        created_at_ms,
    )
    .expect("sign enrollment")
}

async fn hold(replica: &Replica, proposal: &SignedProposal) -> Result<u64, ProposalRejection> {
    let mut outbox = Outbox::load(&replica.directory.files().outbox_path()).expect("outbox");
    let mut conn = acquire(&replica.pool).await;
    authority::hold_for_anchor(
        &replica.engine,
        &mut conn,
        &replica.ctx,
        &mut outbox,
        proposal.clone(),
    )
    .await
    .expect("hold")
}

#[test]
fn a_promoted_desktop_takes_the_anchor_and_collects_what_the_hub_holds() {
    block_on(async {
        let mut hub_replica = Replica::new("hub-handover", HUB_DEVICE).await;
        let mut laptop = Replica::new("laptop-handover", LAPTOP_DEVICE).await;
        let laptop_admin = AdminKeyPair::from_seed(&[29; 32]).expect("admin seed");
        let charter = hub_replica.charter().await;
        let space = hub_replica.ctx.space;

        // The anchor enrolls the laptop and promotes it with the admin key it sent at pairing.
        let enroll = authority::propose(
            space,
            charter,
            &hub_keys().admin,
            authority::enroll_entry(Enrollment {
                device_id: LAPTOP_DEVICE.to_string(),
                device_key: device_key(LAPTOP_DEVICE).public_key(),
                tls_fingerprint: [27; 32],
                label: "Laptop".to_string(),
                device_kind: DeviceKind::Desktop,
            }),
            NOW_MS,
        )
        .expect("sign enrollment");
        sequence_here(&mut hub_replica, &enroll).await;
        let promote = authority::propose(
            space,
            charter,
            &hub_keys().admin,
            authority::promote_entry(LAPTOP_DEVICE, laptop_admin.public_key()),
            NOW_MS,
        )
        .expect("sign promotion");
        sequence_here(&mut hub_replica, &promote).await;

        let transport = forwarding_hub(&hub_replica);
        laptop
            .exchange(&transport, &laptop_ids())
            .await
            .expect("pull the log");
        laptop.apply().await;
        let stored = laptop.stored().await;
        let mut conn = acquire(&laptop.pool).await;
        let view = laptop
            .engine
            .authorization(&mut conn, &laptop.ctx)
            .await
            .expect("read authorization")
            .expect("charter");
        assert_eq!(view.anchor_device_id, HUB_DEVICE);
        assert!(authority::is_admin(
            &view,
            LAPTOP_DEVICE,
            &laptop_admin.public_key()
        ));
        assert!(
            !authority::is_admin(&view, PHONE_DEVICE, &laptop_admin.public_key()),
            "a member holds no admin role"
        );
        let handover = authority::seal_handover_here(
            &laptop.engine,
            &mut conn,
            &laptop.ctx,
            &laptop_admin,
            &mut laptop.writer.local(),
            Some(stored),
            NOW_MS,
        )
        .await
        .expect("seal handover")
        .expect("the promoted desktop takes the anchor");
        drop(conn);
        commit_sequenced(&mut laptop).await;
        laptop
            .exchange(&transport, &laptop_ids())
            .await
            .expect("push the handover");
        hub_replica.apply().await;
        let hub_view = {
            let mut conn = acquire(&hub_replica.pool).await;
            hub_replica
                .engine
                .authorization(&mut conn, &hub_replica.ctx)
                .await
                .expect("read authorization")
                .expect("charter")
        };
        assert_eq!(
            (
                hub_view.anchor_device_id.as_str(),
                hub_view.epoch,
                hub_view.revision
            ),
            (LAPTOP_DEVICE, 1, handover)
        );
        // The admin hub still removes the devices it unlinked, but never itself or the anchor,
        // and never a device it simply has no link to.
        assert_eq!(
            authority::unlinked_devices(&hub_view, HUB_DEVICE, |device| device != PHONE_DEVICE),
            vec![TABLET_DEVICE.to_string()]
        );
        assert!(authority::unlinked_devices(&hub_view, HUB_DEVICE, |_| false).is_empty());

        // The hub no longer anchors: it holds what devices propose for the laptop to collect.
        let wearable = enroll_mobile(space, charter, 40);
        let duplicate = enroll_mobile(space, charter, 26);
        for proposal in [&wearable, &duplicate] {
            assert_eq!(
                hold(&hub_replica, proposal).await,
                Err(ProposalRejection::NotAnchor)
            );
        }
        // Only the anchor collects them, and no one else can settle them on its behalf.
        assert!(
            client::forward(
                &transport,
                &phone_ids(),
                &[(wearable.hash(), ProposalRejection::UnknownDevice)]
            )
            .await
            .expect("forward")
            .is_empty()
        );
        let forwarded = client::forward(&transport, &laptop_ids(), &[])
            .await
            .expect("forward");
        assert_eq!(forwarded, vec![wearable.clone(), duplicate.clone()]);
        let mut conn = acquire(&laptop.pool).await;
        let rejected = authority::sequence_forwarded(
            &laptop.engine,
            &mut conn,
            &laptop.ctx,
            &mut laptop.writer.local(),
            &forwarded,
            &Default::default(),
            &Default::default(),
            NOW_MS,
        )
        .await
        .expect("sequence forwarded");
        drop(conn);
        commit_sequenced(&mut laptop).await;
        assert_eq!(
            rejected,
            vec![(duplicate.hash(), ProposalRejection::AlreadyEnrolled)]
        );

        laptop
            .exchange(&transport, &laptop_ids())
            .await
            .expect("push the entry");
        hub_replica.apply().await;
        assert!(
            client::forward(&transport, &laptop_ids(), &rejected)
                .await
                .expect("forward")
                .is_empty(),
            "the chain holds one proposal and the anchor rejected the other"
        );
        // The hub answers each sender from what it learned.
        assert!(
            hold(&hub_replica, &wearable)
                .await
                .is_ok_and(|revision| revision > handover)
        );
        assert_eq!(
            hold(&hub_replica, &duplicate).await,
            Err(ProposalRejection::AlreadyEnrolled)
        );

        // A member that learned the handover exchanges with the new anchor's member listener
        // directly, and what that listener reports storing counts as anchor marks, while the
        // same report attributed to the old anchor counts for nothing.
        let mut phone = Replica::new("phone-handover", PHONE_DEVICE).await;
        phone
            .exchange(&transport, &phone_ids())
            .await
            .expect("pull the handover");
        phone.apply().await;
        let direct = super::member_hub(&laptop);
        let exchanged = match phone
            .exchange(&direct, &phone_ids())
            .await
            .expect("exchange with the new anchor")
        {
            client::Exchange::Done(done) => done,
            client::Exchange::Fork(fork) | client::Exchange::UnprovenFork(fork) => {
                panic!("unexpected fork: {fork:?}")
            }
        };
        phone.apply().await;
        let mut conn = acquire(&phone.pool).await;
        assert!(
            !phone
                .engine
                .record_anchor_marks(&mut conn, &phone.ctx, HUB_DEVICE, &exchanged.hub)
                .await
                .expect("marks of the old anchor")
        );
        assert!(
            phone
                .engine
                .record_anchor_marks(&mut conn, &phone.ctx, LAPTOP_DEVICE, &exchanged.hub)
                .await
                .expect("marks of the new anchor")
        );
        drop(conn);
        phone.close().await;
        hub_replica.close().await;
        laptop.close().await;
    });
}

/// A hub that sequenced two enrollments its database then lost to a backup restore, with a
/// phone that pulled them before the restore. The hub runs the writer check on the restored
/// database and continues with the successor it plans.
async fn restored_hub(label: &str) -> (Replica, Replica) {
    let mut hub_replica = Replica::new(&format!("hub-{label}"), HUB_DEVICE).await;
    let mut phone = Replica::new(&format!("phone-{label}"), PHONE_DEVICE).await;
    let charter = hub_replica.charter().await;
    let space = hub_replica.ctx.space;
    sequence_here(&mut hub_replica, &enroll_mobile(space, charter, 50)).await;
    let backup = hub_replica.directory.path().join("backup.sqlite");
    sqlx::query("VACUUM INTO ?")
        .bind(backup.to_string_lossy().into_owned())
        .execute(&hub_replica.pool)
        .await
        .expect("back up the hub");
    sequence_here(&mut hub_replica, &enroll_mobile(space, charter, 51)).await;
    sequence_here(&mut hub_replica, &enroll_mobile(space, charter, 52)).await;
    phone
        .exchange(&forwarding_hub(&hub_replica), &phone_ids())
        .await
        .expect("pull the entries");
    phone.apply().await;

    hub_replica.pool = hub_replica
        .registry
        .connect_path(&backup)
        .await
        .expect("open the restored database");
    let files = hub_replica.directory.files();
    let keys = hub_replica.directory.keys();
    let stored = read_stored_writer(&files, &keys).expect("read stored writer");
    let check = {
        let mut conn = acquire(&hub_replica.pool).await;
        check_writer(
            &hub_replica.engine,
            &mut conn,
            &hub_replica.ctx,
            &files,
            (HUB_DEVICE, &device_key(HUB_DEVICE).public_key()),
            stored,
        )
        .await
        .expect("check writer")
    };
    let WriterCheck::Successor(plan) = check else {
        panic!("the restored hub keeps no writer that sealed the lost entries");
    };
    let old_writer = hub_replica.writer.id();
    hub_replica.writer = create_writer(
        &files,
        &keys,
        plan,
        &device_key(HUB_DEVICE),
        HUB_DEVICE,
        NOW_MS,
    )
    .expect("create successor");
    assert_ne!(hub_replica.writer.id(), old_writer);
    let mut conn = acquire(&hub_replica.pool).await;
    assert!(matches!(
        authority::restore_check(
            &hub_replica.engine,
            &mut conn,
            &hub_replica.ctx,
            hub_replica.writer.record()
        )
        .await
        .expect("restore check"),
        SequencedCheck::Restored { .. }
    ));
    drop(conn);
    (hub_replica, phone)
}

async fn view_of(replica: &Replica) -> ganbaru_sync::AuthorizationView {
    let mut conn = acquire(&replica.pool).await;
    replica
        .engine
        .authorization(&mut conn, &replica.ctx)
        .await
        .expect("read authorization")
        .expect("charter")
}

#[test]
fn a_restored_anchor_takes_back_the_entries_members_return_within_its_window() {
    block_on(async {
        let (mut hub_replica, phone) = restored_hub("restore-returned").await;
        let lost = view_of(&phone).await;
        phone
            .exchange(&forwarding_hub(&hub_replica), &phone_ids())
            .await
            .expect("return the entries");
        hub_replica.apply().await;
        let mut conn = acquire(&hub_replica.pool).await;
        assert_eq!(
            authority::restore_check(
                &hub_replica.engine,
                &mut conn,
                &hub_replica.ctx,
                hub_replica.writer.record()
            )
            .await
            .expect("restore check"),
            SequencedCheck::Current,
            "the returned entries cover the high-water, so no handover is needed"
        );
        drop(conn);
        assert_eq!(view_of(&hub_replica).await, lost);
        hub_replica.close().await;
        phone.close().await;
    });
}

#[test]
fn a_restored_anchor_hands_over_under_a_successor_that_members_accept() {
    block_on(async {
        let (mut hub_replica, mut phone) = restored_hub("restore-handover").await;
        let stored_before = phone.stored().await;
        let mut conn = acquire(&hub_replica.pool).await;
        let revision = authority::seal_handover_here(
            &hub_replica.engine,
            &mut conn,
            &hub_replica.ctx,
            &hub_keys().admin,
            &mut hub_replica.writer.local(),
            None,
            NOW_MS,
        )
        .await
        .expect("seal handover")
        .expect("the restored anchor hands over to itself");
        drop(conn);
        commit_sequenced(&mut hub_replica).await;

        // The phone returns the lost entries late and takes the handover; the successor never
        // sealed at a sequence the lost entries used, so nothing forks.
        phone
            .exchange(&forwarding_hub(&hub_replica), &phone_ids())
            .await
            .expect("exchange");
        hub_replica.apply().await;
        phone.apply().await;
        let (hub_view, phone_view) = (view_of(&hub_replica).await, view_of(&phone).await);
        assert_eq!(hub_view, phone_view);
        assert_eq!(
            (
                phone_view.epoch,
                phone_view.revision,
                phone_view.anchor_device_id.as_str()
            ),
            (1, revision, HUB_DEVICE)
        );
        assert_eq!(phone.stored().await, hub_replica.stored().await);
        assert!(
            phone.stored().await.dominates(&stored_before),
            "the phone keeps every operation it held"
        );
        let mut conn = acquire(&phone.pool).await;
        assert!(
            phone
                .engine
                .own_forks(&mut conn, &phone.ctx)
                .await
                .expect("own forks")
                .is_empty()
        );
        drop(conn);
        hub_replica.close().await;
        phone.close().await;
    });
}

#[test]
fn a_proposal_the_old_anchor_sequenced_after_the_handover_point_is_sequenced_again() {
    block_on(async {
        let mut hub_replica = Replica::new("hub-handover-race", HUB_DEVICE).await;
        let mut laptop = Replica::new("laptop-handover-race", LAPTOP_DEVICE).await;
        let laptop_admin = AdminKeyPair::from_seed(&[35; 32]).expect("admin seed");
        let charter = hub_replica.charter().await;
        let space = hub_replica.ctx.space;
        let enroll = authority::propose(
            space,
            charter,
            &hub_keys().admin,
            authority::enroll_entry(Enrollment {
                device_id: LAPTOP_DEVICE.to_string(),
                device_key: device_key(LAPTOP_DEVICE).public_key(),
                tls_fingerprint: [27; 32],
                label: "Laptop".to_string(),
                device_kind: DeviceKind::Desktop,
            }),
            NOW_MS,
        )
        .expect("sign enrollment");
        sequence_here(&mut hub_replica, &enroll).await;
        let promote = authority::propose(
            space,
            charter,
            &hub_keys().admin,
            authority::promote_entry(LAPTOP_DEVICE, laptop_admin.public_key()),
            NOW_MS,
        )
        .expect("sign promotion");
        sequence_here(&mut hub_replica, &promote).await;
        let transport = forwarding_hub(&hub_replica);
        laptop
            .exchange(&transport, &laptop_ids())
            .await
            .expect("pull the log");
        laptop.apply().await;
        let stored = laptop.stored().await;

        // The old anchor sequences one more proposal from its outbox after the laptop's exchange.
        let late = enroll_mobile(space, charter, 37);
        let outbox_path = hub_replica.directory.files().outbox_path();
        let mut outbox = Outbox::load(&outbox_path).expect("outbox");
        outbox.add(late.clone()).expect("queue");
        {
            let mut conn = acquire(&hub_replica.pool).await;
            authority::sequence_outbox(
                &hub_replica.engine,
                &mut conn,
                &hub_replica.ctx,
                &mut hub_replica.writer.local(),
                &mut outbox,
                &Default::default(),
                &Default::default(),
                NOW_MS,
            )
            .await
            .expect("sequence outbox");
        }
        commit_sequenced(&mut hub_replica).await;
        let held = Outbox::load(&outbox_path).expect("outbox");
        assert_eq!(held.entries().len(), 1, "the held proposal stays");
        assert!(held.pending().is_empty());

        // The laptop takes the anchor from the head it knew, superseding the late entry.
        let mut conn = acquire(&laptop.pool).await;
        authority::seal_handover_here(
            &laptop.engine,
            &mut conn,
            &laptop.ctx,
            &laptop_admin,
            &mut laptop.writer.local(),
            Some(stored),
            NOW_MS,
        )
        .await
        .expect("seal handover")
        .expect("the promoted desktop takes the anchor");
        drop(conn);
        commit_sequenced(&mut laptop).await;
        laptop
            .exchange(&transport, &laptop_ids())
            .await
            .expect("push the handover");
        hub_replica.apply().await;
        laptop.apply().await;
        assert!(
            !view_of(&laptop)
                .await
                .devices
                .iter()
                .any(|device| device.device_id == seeded_device(37)),
            "the handover superseded the late entry"
        );

        // The hub forwards the superseded proposal, and the new anchor sequences it.
        let forwarded = client::forward(&transport, &laptop_ids(), &[])
            .await
            .expect("forward");
        assert_eq!(forwarded, vec![late]);
        let mut conn = acquire(&laptop.pool).await;
        let rejected = authority::sequence_forwarded(
            &laptop.engine,
            &mut conn,
            &laptop.ctx,
            &mut laptop.writer.local(),
            &forwarded,
            &Default::default(),
            &Default::default(),
            NOW_MS,
        )
        .await
        .expect("sequence forwarded");
        drop(conn);
        assert!(rejected.is_empty());
        commit_sequenced(&mut laptop).await;
        assert!(
            view_of(&laptop)
                .await
                .devices
                .iter()
                .any(|device| device.device_id == seeded_device(37))
        );
        hub_replica.close().await;
        laptop.close().await;
    });
}

/// Enrolls and promotes [`seeded_device`] `seed` as a desktop through the hub's writer and
/// returns its replica and admin key, with the log pulled.
async fn promoted_desktop(hub_replica: &mut Replica, seed: u8) -> (Replica, AdminKeyPair) {
    let device_id = seeded_device(seed);
    let device_id = device_id.as_str();
    let desktop = Replica::new(&format!("{device_id}-promoted"), device_id).await;
    let admin = AdminKeyPair::from_seed(&[seed; 32]).expect("admin seed");
    let charter = hub_replica.charter().await;
    let space = hub_replica.ctx.space;
    for entry in [
        authority::enroll_entry(Enrollment {
            device_id: device_id.to_string(),
            device_key: device_key(device_id).public_key(),
            tls_fingerprint: [seed; 32],
            label: device_id.to_string(),
            device_kind: DeviceKind::Desktop,
        }),
        authority::promote_entry(device_id, admin.public_key()),
    ] {
        let proposal = authority::propose(space, charter, &hub_keys().admin, entry, NOW_MS)
            .expect("sign proposal");
        sequence_here(hub_replica, &proposal).await;
    }
    let ids = PeerIds {
        vault_id: VAULT_ID.to_string(),
        space_id: ganbaru_sync_contracts::SpaceId::personal(VAULT_ID).to_hex(),
        device_id: device_id.to_string(),
    };
    desktop
        .exchange(&forwarding_hub(hub_replica), &ids)
        .await
        .expect("pull the log");
    let mut desktop = desktop;
    desktop.apply().await;
    (desktop, admin)
}

/// A hub that no longer anchors as the app's does: proposals devices send wait in its outbox
/// for the anchor to collect.
fn holding_hub(replica: &Replica) -> DirectTransport {
    let (pool, ctx) = (replica.pool.clone(), replica.ctx.clone());
    let path = replica.directory.files().outbox_path();
    let DirectTransport(hub) = forwarding_hub(replica);
    let proposals: HubProposals = Arc::new(move |_, proposal| {
        let (pool, ctx, path) = (pool.clone(), ctx.clone(), path.clone());
        Box::pin(async move {
            let mut outbox = Outbox::load(&path)?;
            let mut conn = acquire(&pool).await;
            authority::hold_for_anchor(&Engine::vault(), &mut conn, &ctx, &mut outbox, proposal)
                .await
        })
    });
    DirectTransport(hub.with_proposals(proposals))
}

#[test]
fn a_members_proposal_the_handover_superseded_reaches_the_new_anchor() {
    block_on(async {
        let mut hub_replica = Replica::new("hub-member-race", HUB_DEVICE).await;
        let (mut laptop, laptop_admin) = promoted_desktop(&mut hub_replica, 27).await;
        let mut phone = Replica::new("phone-member-race", PHONE_DEVICE).await;
        let charter = hub_replica.charter().await;
        let space = hub_replica.ctx.space;
        let laptop_stored = laptop.stored().await;

        // The phone's proposal reaches the hub, still anchor, after the laptop's exchange.
        let late = enroll_mobile(space, charter, 46);
        let phone_outbox = phone.directory.files().outbox_path();
        let mut outbox = Outbox::load(&phone_outbox).expect("phone outbox");
        outbox.add(late.clone()).expect("queue");
        sequence_here(&mut hub_replica, &late).await;
        phone
            .exchange(&forwarding_hub(&hub_replica), &phone_ids())
            .await
            .expect("pull the entry");
        phone.apply().await;
        let replayed = client::prune_and_replay_outbox(
            &phone.engine,
            &phone.pool,
            &phone.ctx,
            &forwarding_hub(&hub_replica),
            &phone_ids(),
            &mut outbox,
            HUB_DEVICE,
        )
        .await
        .expect("prune");
        assert_eq!(replayed, 0);
        assert!(
            outbox.pending().is_empty(),
            "the phone holds the sequenced proposal"
        );

        // The laptop takes the anchor from the head it knew.
        let mut conn = acquire(&laptop.pool).await;
        authority::seal_handover_here(
            &laptop.engine,
            &mut conn,
            &laptop.ctx,
            &laptop_admin,
            &mut laptop.writer.local(),
            Some(laptop_stored),
            NOW_MS,
        )
        .await
        .expect("seal handover")
        .expect("the promoted desktop takes the anchor");
        drop(conn);
        commit_sequenced(&mut laptop).await;
        let transport = holding_hub(&hub_replica);
        laptop
            .exchange(&transport, &laptop_ids())
            .await
            .expect("push the handover");
        hub_replica.apply().await;

        // The phone learns of the handover, its held proposal waits again, and it sends it.
        phone
            .exchange(&transport, &phone_ids())
            .await
            .expect("pull the handover");
        phone.apply().await;
        client::prune_and_replay_outbox(
            &phone.engine,
            &phone.pool,
            &phone.ctx,
            &transport,
            &phone_ids(),
            &mut outbox,
            HUB_DEVICE,
        )
        .await
        .expect("replay");
        let forwarded = client::forward(&transport, &laptop_ids(), &[])
            .await
            .expect("forward");
        assert_eq!(forwarded, vec![late]);
        let mut conn = acquire(&laptop.pool).await;
        authority::sequence_forwarded(
            &laptop.engine,
            &mut conn,
            &laptop.ctx,
            &mut laptop.writer.local(),
            &forwarded,
            &Default::default(),
            &Default::default(),
            NOW_MS,
        )
        .await
        .expect("sequence forwarded");
        drop(conn);
        commit_sequenced(&mut laptop).await;
        assert!(
            view_of(&laptop)
                .await
                .devices
                .iter()
                .any(|device| device.device_id == seeded_device(46))
        );
        hub_replica.close().await;
        laptop.close().await;
        phone.close().await;
    });
}

#[test]
fn a_new_anchor_catches_up_with_the_hubs_writers_but_not_quarantined_ones() {
    block_on(async {
        let mut hub_replica = Replica::new("hub-catch-up", HUB_DEVICE).await;
        let (mut laptop, laptop_admin) = promoted_desktop(&mut hub_replica, 27).await;
        let (mut desk, desk_admin) = promoted_desktop(&mut hub_replica, 48).await;
        let mut phone = Replica::new("phone-catch-up", PHONE_DEVICE).await;
        phone.seal_note("note-phone").await;
        phone
            .exchange(&forwarding_hub(&hub_replica), &phone_ids())
            .await
            .expect("push");
        let hub_stored = hub_replica.stored().await;
        let phone_writer = phone.writer.id();
        assert!(hub_stored.get(&phone_writer) > 0);

        // Both desktops lack the phone's writer the hub stores. The laptop names it in the old
        // anchor vector; the desk quarantined the phone and leaves its writers out.
        let mut quarantined = VersionVector::new();
        quarantined.advance(phone_writer, hub_stored.get(&phone_writer));
        for (replica, admin, excluded) in [
            (&mut laptop, &laptop_admin, VersionVector::new()),
            (&mut desk, &desk_admin, quarantined),
        ] {
            let mut old_anchor = replica.stored().await;
            old_anchor.merge(&authority::without_writers(&hub_stored, &excluded));
            let charter = replica.charter().await;
            let space = replica.ctx.space;
            let mut conn = acquire(&replica.pool).await;
            authority::seal_handover_here(
                &replica.engine,
                &mut conn,
                &replica.ctx,
                admin,
                &mut replica.writer.local(),
                Some(old_anchor),
                NOW_MS,
            )
            .await
            .expect("seal handover")
            .expect("take the anchor");
            let remove_phone = authority::propose(
                space,
                charter,
                admin,
                authority::remove_entry(PHONE_DEVICE),
                NOW_MS + 2,
            )
            .expect("sign removal");
            let outcome = authority::sequence(
                &replica.engine,
                &mut conn,
                &replica.ctx,
                &mut replica.writer.local(),
                &remove_phone,
                NOW_MS,
            )
            .await
            .expect("sequence removal");
            drop(conn);
            if excluded.is_empty() {
                assert_eq!(
                    outcome,
                    Err(ProposalRejection::CatchingUp),
                    "the laptop lacks a writer the coordinator stored"
                );
            } else {
                assert!(
                    outcome.is_ok(),
                    "the quarantined writer does not block removal"
                );
            }
        }
        hub_replica.close().await;
        laptop.close().await;
        desk.close().await;
        phone.close().await;
    });
}

#[test]
fn only_the_anchor_finalizes_a_rejection() {
    block_on(async {
        let mut hub_replica = Replica::new("hub-final-rejection", HUB_DEVICE).await;
        let (laptop, _) = promoted_desktop(&mut hub_replica, 27).await;
        let mut phone = Replica::new("phone-final-rejection", PHONE_DEVICE).await;
        let charter = hub_replica.charter().await;
        let space = hub_replica.ctx.space;
        phone
            .exchange(&forwarding_hub(&hub_replica), &phone_ids())
            .await
            .expect("pull the log");
        phone.apply().await;

        // The anchor would reject this enrollment as a duplicate, but a member hub that does
        // not anchor answers only that it cannot sequence, so the proposal keeps waiting.
        let duplicate = enroll_mobile(space, charter, 26);
        let mut outbox =
            Outbox::load(&phone.directory.files().outbox_path()).expect("phone outbox");
        outbox.add(duplicate.clone()).expect("queue");
        let member = super::member_hub(&laptop);
        let sequenced = client::replay_outbox(&member, &phone_ids(), &mut outbox, false)
            .await
            .expect("replay to a member hub");
        assert_eq!(sequenced, 0);
        let entry = outbox.get(&duplicate.hash()).expect("still in the outbox");
        assert!(entry.pending(), "{entry:?}");

        // A hub holding the proposal for the anchor answers no final rejection either, and a
        // device the log does not name as anchor cannot settle one through a forward.
        let tablet_ids = PeerIds {
            vault_id: VAULT_ID.to_string(),
            space_id: ganbaru_sync_contracts::SpaceId::personal(VAULT_ID).to_hex(),
            device_id: TABLET_DEVICE.to_string(),
        };
        assert_eq!(
            hold(&hub_replica, &duplicate).await,
            Err(ProposalRejection::NotAnchor)
        );
        client::forward(
            &forwarding_hub(&hub_replica),
            &tablet_ids,
            &[(duplicate.hash(), ProposalRejection::AlreadyEnrolled)],
        )
        .await
        .expect("forward");
        assert_eq!(
            hold(&hub_replica, &duplicate).await,
            Err(ProposalRejection::NotAnchor)
        );
        hub_replica.close().await;
        laptop.close().await;
        phone.close().await;
    });
}

mod recovery_kit;
