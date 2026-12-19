//! The proposal outbox and the anchor's sequencing of it.

use super::{
    DEVICE_ID, NOW_MS, TestDirectory, VAULT_ID, acquire, anchor_keys, block_on, check, context,
    create_vault, device,
};
use crate::authority::{self, Enrollment, enroll_entry, propose, remove_entry};
use crate::outbox::{
    ChainFacts, IllegalOutboxMove, MAX_OUTBOX_PROPOSALS, Outbox, OutboxEntry, OutboxEvent,
    OutboxState, is_final,
};
use crate::writer::{
    MemoryKeyStore, RestorePhase, SelectedHead, SequencedCheck, SequencedEntry, SuccessorPlan,
    WriterCheck, create_writer, read_record, restore_phase, sequenced_check,
};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ganbaru_db::DatabasePoolRegistry;
use ganbaru_sync::Engine;
use ganbaru_sync_contracts::{
    DeviceKeyPair, DeviceKind, Digest32, ProposalRejection, SignedProposal, SpaceId,
};

/// The ids of the devices the seeds 30, 31, 32, 41, and 33 enroll.
const PHONE: &str = "d-epmsnbnrabc7cgj1hd14bj41dhec769e";
const TABLET: &str = "d-rfhqwp8qkxckr1kxp0wb5v886cej1rzf";
const WATCH: &str = "d-qvsp1pmwad4pmma7908en6ymewyzfpq2";
const LAPTOP: &str = "d-0t0vpzz6amt3abg512b3g4ayf1b06547";
const TV: &str = "d-arf7228n5yrvtv5bgn0nvqm5qv2qeafj";

fn enrollment(device_id: &str, seed: u8) -> Enrollment {
    Enrollment {
        device_id: device_id.to_string(),
        device_key: DeviceKeyPair::from_seed(&[seed; 32])
            .expect("device seed")
            .public_key(),
        tls_fingerprint: [seed; 32],
        label: device_id.to_string(),
        device_kind: DeviceKind::Mobile,
    }
}

/// Charter hash of proposals in tests that never sequence them.
const ANY_CHARTER: Digest32 = [0; 32];

fn enroll_proposal(device_id: &str, seed: u8, now_ms: u64) -> SignedProposal {
    enroll_proposal_under(ANY_CHARTER, device_id, seed, now_ms)
}

fn enroll_proposal_under(
    charter: Digest32,
    device_id: &str,
    seed: u8,
    now_ms: u64,
) -> SignedProposal {
    propose(
        SpaceId::personal(VAULT_ID),
        charter,
        &anchor_keys().admin,
        enroll_entry(enrollment(device_id, seed)),
        now_ms,
    )
    .expect("sign proposal")
}

#[test]
fn the_outbox_keeps_waiting_proposals_and_final_rejections_across_reloads() {
    let directory = TestDirectory::new("outbox-file");
    let path = directory.files().outbox_path();
    let mut outbox = Outbox::load(&path).expect("missing outbox is empty");
    assert!(outbox.entries().is_empty());

    let first = enroll_proposal(PHONE, 30, NOW_MS);
    let second = enroll_proposal(TABLET, 31, NOW_MS);
    assert!(outbox.add(first.clone()).expect("add first"));
    assert!(!outbox.add(first.clone()).expect("same proposal again"));
    assert!(outbox.add(second.clone()).expect("add second"));

    // A revision or a rejection that is not final leaves a proposal waiting.
    outbox
        .settle(&first.hash(), Ok(4))
        .expect("settle revision");
    outbox
        .settle(&first.hash(), Err(ProposalRejection::NotAnchor))
        .expect("settle not anchor");
    outbox
        .settle(&second.hash(), Err(ProposalRejection::AlreadyEnrolled))
        .expect("settle final");
    assert_eq!(outbox.pending(), vec![first.clone()]);

    let reloaded = Outbox::load(&path).expect("reload");
    assert_eq!(reloaded.entries(), outbox.entries());
    assert_eq!(
        reloaded.entries()[1].rejection(),
        Some(ProposalRejection::AlreadyEnrolled)
    );
    assert!(
        reloaded
            .find(|entry| *entry == second.proposal.entry)
            .is_some(),
        "a rejected proposal still counts as proposed"
    );
}

#[test]
fn the_outbox_refuses_files_it_did_not_write() {
    let directory = TestDirectory::new("outbox-refuse");
    let path = directory.files().outbox_path();
    std::fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
    let proposal = URL_SAFE_NO_PAD.encode(enroll_proposal(PHONE, 30, NOW_MS).encode());
    let mut forged = enroll_proposal(PHONE, 30, NOW_MS).encode();
    let last = forged.len() - 1;
    forged[last] ^= 1;
    let handover = URL_SAFE_NO_PAD.encode([9_u8; 32]);
    let cases = [
        r#"{"schemaVersion":2,"proposals":[]}"#.to_string(),
        r#"{"schemaVersion":1,"proposals":[],"extra":true}"#.to_string(),
        format!(r#"{{"schemaVersion":1,"proposals":[{{"proposal":"{proposal}","rejection":0}}]}}"#),
        format!(
            r#"{{"schemaVersion":1,"proposals":[{{"proposal":"{proposal}","rejection":99}}]}}"#
        ),
        format!(
            r#"{{"schemaVersion":1,"proposals":[{{"proposal":"{}"}}]}}"#,
            URL_SAFE_NO_PAD.encode(forged)
        ),
        format!(
            r#"{{"schemaVersion":1,"proposals":[{{"proposal":"{proposal}","rejection":5,"held":1}}]}}"#
        ),
        format!(
            r#"{{"schemaVersion":1,"proposals":[{{"proposal":"{proposal}","after":"{handover}","held":1}}]}}"#
        ),
        format!(
            r#"{{"schemaVersion":1,"proposals":[{{"proposal":"{proposal}","after":"{handover}","rejection":5}}]}}"#
        ),
        format!(
            r#"{{"schemaVersion":1,"proposals":[{{"proposal":"{proposal}","after":"{handover}","releasedFrom":"{handover}"}}]}}"#
        ),
        format!(
            r#"{{"schemaVersion":1,"proposals":[{{"proposal":"{proposal}","awaitsAnchorUpdate":true,"rejection":5}}]}}"#
        ),
        format!(
            r#"{{"schemaVersion":1,"proposals":[{{"proposal":"{proposal}","awaitsAnchorUpdate":true,"held":1}}]}}"#
        ),
    ];
    for case in cases {
        std::fs::write(&path, &case).expect("write outbox");
        assert!(Outbox::load(&path).is_err(), "accepted {case}");
    }
    // Each state alone, with the handover that released it where it keeps one, loads.
    assert_eq!(
        ProposalRejection::from_u8(5).map(is_final),
        Some(true),
        "the cases above name a final rejection"
    );
    for fields in [
        String::new(),
        format!(r#","releasedFrom":"{handover}""#),
        format!(r#","after":"{handover}""#),
        r#","held":1"#.to_string(),
        format!(r#","held":1,"releasedFrom":"{handover}""#),
        r#","rejection":5"#.to_string(),
        format!(r#","rejection":5,"releasedFrom":"{handover}""#),
        r#","awaitsAnchorUpdate":true"#.to_string(),
        format!(r#","awaitsAnchorUpdate":true,"releasedFrom":"{handover}""#),
    ] {
        let case =
            format!(r#"{{"schemaVersion":1,"proposals":[{{"proposal":"{proposal}"{fields}}}]}}"#);
        std::fs::write(&path, &case).expect("write outbox");
        assert!(Outbox::load(&path).is_ok(), "refused {case}");
    }
}

#[test]
fn the_outbox_is_bounded() {
    let directory = TestDirectory::new("outbox-bound");
    let mut outbox = Outbox::load(&directory.files().outbox_path()).expect("load");
    for index in 0..MAX_OUTBOX_PROPOSALS {
        let now = NOW_MS + u64::try_from(index).expect("index");
        outbox
            .add(enroll_proposal(PHONE, 30, now))
            .expect("add within bound");
    }
    let extra = enroll_proposal(PHONE, 30, NOW_MS + 10_000);
    assert!(!outbox.has_room());
    assert!(outbox.add(extra.clone()).is_err());

    // Full of waiting proposals, reconciliation leaves its changes for a later pass.
    let admin = anchor_keys().admin;
    let space = SpaceId::personal(VAULT_ID);
    let deferred = authority::queue_reconciliation(
        &mut outbox,
        space,
        ANY_CHARTER,
        &admin,
        authority::Reconciliation {
            enroll: vec![enrollment(LAPTOP, 41)],
            remove: vec![TABLET.to_string()],
        },
        NOW_MS + 20_000,
    )
    .expect("a full outbox does not fail the pass");
    assert_eq!(deferred, 0);

    // Final rejections make room, oldest first, and waiting proposals stay.
    let oldest = outbox.entries()[0].proposal.hash();
    let later = outbox.entries()[1].proposal.hash();
    outbox
        .settle(&later, Err(ProposalRejection::DeviceRemoved))
        .expect("settle later");
    outbox
        .settle(&oldest, Err(ProposalRejection::DeviceRemoved))
        .expect("settle oldest");
    assert!(outbox.has_room());
    assert!(outbox.add(extra.clone()).expect("add over a rejection"));
    assert!(
        outbox
            .entries()
            .iter()
            .all(|entry| entry.proposal.hash() != oldest)
    );
    assert!(
        outbox
            .entries()
            .iter()
            .any(|entry| entry.proposal.hash() == later)
    );
    assert_eq!(outbox.entries().len(), MAX_OUTBOX_PROPOSALS);
    let reloaded = Outbox::load(&directory.files().outbox_path()).expect("reload");
    assert_eq!(reloaded.entries().len(), MAX_OUTBOX_PROPOSALS);
    assert!(
        reloaded
            .entries()
            .iter()
            .any(|entry| entry.proposal.hash() == extra.hash())
    );
}

#[test]
fn a_gated_proposal_is_neither_pending_nor_evictable() {
    let directory = TestDirectory::new("outbox-gated-bound");
    let path = directory.files().outbox_path();
    let mut outbox = Outbox::load(&path).expect("load");
    for index in 0..MAX_OUTBOX_PROPOSALS - 1 {
        let now = NOW_MS + u64::try_from(index).expect("index");
        outbox
            .add(enroll_proposal(PHONE, 30, now))
            .expect("add within bound");
    }
    let handover: Digest32 = [9; 32];
    let gated = enroll_proposal(WATCH, 32, NOW_MS + 10_000);
    outbox
        .add_gated(vec![gated.clone()], handover)
        .expect("add gated");
    assert!(!outbox.pending().contains(&gated), "a gated proposal waits");
    assert_eq!(outbox.forced_incomplete(&handover), 1);
    assert_eq!(outbox.forced_incomplete(&[8; 32]), 0);
    assert!(!outbox.has_room(), "a gated proposal makes no room");

    // A full outbox refuses the whole batch and keeps what it held.
    let before = outbox.entries().to_vec();
    let refused = outbox.add_gated(
        vec![
            enroll_proposal(TABLET, 31, NOW_MS + 20_000),
            enroll_proposal(TV, 33, NOW_MS + 20_000),
        ],
        handover,
    );
    assert!(refused.is_err());
    assert_eq!(outbox.entries(), before.as_slice());
    let reloaded = Outbox::load(&path).expect("reload");
    assert_eq!(reloaded.entries(), before.as_slice());
    assert_eq!(
        reloaded.get(&gated.hash()).and_then(|entry| entry.after()),
        Some(handover),
        "the gate survives a reload"
    );

    outbox.withdraw_gated().expect("withdraw");
    assert!(outbox.get(&gated.hash()).is_none());
    assert_eq!(outbox.entries().len(), MAX_OUTBOX_PROPOSALS - 1);
}

#[test]
fn a_gated_proposal_runs_once_the_chain_holds_its_handover() {
    block_on(async {
        let directory = TestDirectory::new("outbox-gated-release");
        let registry = DatabasePoolRegistry::default();
        let engine = Engine::vault();
        let files = directory.files();
        let keys = MemoryKeyStore::default();
        let pool = create_vault(&registry, &directory.path().join("vault.sqlite")).await;
        let mut conn = acquire(&pool).await;
        let ctx = context(&mut conn).await;
        let mut writer = create_writer(
            &files,
            &keys,
            SuccessorPlan::default(),
            &device(),
            DEVICE_ID,
            NOW_MS,
        )
        .expect("create writer");
        let charter = authority::charter_hash(&engine, &mut conn, &ctx)
            .await
            .expect("charter");
        let first = enroll_proposal_under(charter, PHONE, 30, NOW_MS);
        let gated = enroll_proposal_under(charter, WATCH, 32, NOW_MS);
        let mut outbox = Outbox::load(&files.outbox_path()).expect("load");
        outbox
            .add_gated(vec![gated.clone()], first.hash())
            .expect("add gated");

        // Until the chain holds the proposal it waits for, nothing is sequenced.
        let sequenced = authority::sequence_outbox(
            &engine,
            &mut conn,
            &ctx,
            &mut writer.local(),
            &mut outbox,
            &Default::default(),
            &Default::default(),
            NOW_MS,
        )
        .await
        .expect("sequence outbox");
        assert_eq!(sequenced, 0);
        assert_eq!(
            outbox.get(&gated.hash()).and_then(|entry| entry.after()),
            Some(first.hash())
        );

        outbox.add(first.clone()).expect("add first");
        for _ in 0..2 {
            authority::sequence_outbox(
                &engine,
                &mut conn,
                &ctx,
                &mut writer.local(),
                &mut outbox,
                &Default::default(),
                &Default::default(),
                NOW_MS,
            )
            .await
            .expect("sequence outbox");
        }
        assert!(
            engine
                .proposal_revision(&mut conn, &ctx, &gated.hash())
                .await
                .expect("read revision")
                .is_some(),
            "the released proposal is sequenced"
        );
        let released = outbox.get(&gated.hash()).expect("held entry");
        assert_eq!(
            (released.after(), released.released_from()),
            (None, Some(first.hash()))
        );
        assert_eq!(outbox.forced_incomplete(&first.hash()), 0);
        drop(conn);
        registry.close_all().await.expect("close pools");
    });
}

#[test]
fn only_a_moved_chain_ends_a_waiting_proposal() {
    let waiting = [
        ProposalRejection::NotAnchor,
        ProposalRejection::EpochFrozen,
        ProposalRejection::HandoverConflict,
        ProposalRejection::CatchingUp,
        ProposalRejection::DeviceQuarantined,
        ProposalRejection::KeyUnavailable,
        ProposalRejection::RotationPending,
        ProposalRejection::NewerEntry,
    ];
    for rejection in ProposalRejection::ALL {
        assert_eq!(
            is_final(rejection),
            !waiting.contains(&rejection),
            "{rejection}"
        );
    }
}

#[test]
fn the_anchor_sequences_its_outbox_reserves_each_entry_and_keeps_final_rejections() {
    block_on(async {
        let directory = TestDirectory::new("outbox-anchor");
        let registry = DatabasePoolRegistry::default();
        let engine = Engine::vault();
        let files = directory.files();
        let keys = MemoryKeyStore::default();
        let pool = create_vault(&registry, &directory.path().join("vault.sqlite")).await;
        let mut conn = acquire(&pool).await;
        let ctx = context(&mut conn).await;
        let mut writer = create_writer(
            &files,
            &keys,
            SuccessorPlan::default(),
            &device(),
            DEVICE_ID,
            NOW_MS,
        )
        .expect("create writer");

        let mut outbox = Outbox::load(&files.outbox_path()).expect("load");
        let charter = authority::charter_hash(&engine, &mut conn, &ctx)
            .await
            .expect("charter");
        let enroll = enroll_proposal_under(charter, PHONE, 30, NOW_MS);
        let remove_anchor = propose(
            ctx.space,
            charter,
            &anchor_keys().admin,
            remove_entry(DEVICE_ID),
            NOW_MS,
        )
        .expect("sign removal");
        outbox.add(enroll.clone()).expect("add enroll");
        outbox.add(remove_anchor.clone()).expect("add removal");

        let sequenced = authority::sequence_outbox(
            &engine,
            &mut conn,
            &ctx,
            &mut writer.local(),
            &mut outbox,
            &Default::default(),
            &Default::default(),
            NOW_MS,
        )
        .await
        .expect("sequence outbox");
        assert_eq!(sequenced, 1);
        let revision = engine
            .proposal_revision(&mut conn, &ctx, &enroll.hash())
            .await
            .expect("read revision")
            .expect("the chain holds the enrollment");
        assert_eq!(outbox.entries().len(), 2);
        assert_eq!(
            (
                outbox.entries()[0].proposal.clone(),
                outbox.entries()[0].held()
            ),
            (enroll.clone(), Some(0)),
            "the held proposal stays until a later epoch keeps it"
        );
        assert_eq!(outbox.entries()[1].proposal, remove_anchor);
        assert_eq!(
            outbox.entries()[1].rejection(),
            Some(ProposalRejection::NamesAnchor)
        );
        assert!(outbox.pending().is_empty());

        // The writer record names the last sequenced entry before it was signed.
        let record = read_record(&files.record_path())
            .expect("read record")
            .expect("record");
        let sequenced_entry = record.sequenced.expect("sequenced entry");
        assert_eq!(sequenced_entry.revision, revision);
        assert!(sequenced_entry.hash().is_some());
        assert_eq!(sequenced_entry.charter(), Some(charter));
        assert_eq!(sequenced_entry.epoch, 0);
        assert_eq!(
            sequenced_check(
                Some(&sequenced_entry),
                SelectedHead {
                    charter,
                    epoch: 0,
                    revision
                }
            ),
            SequencedCheck::Current
        );

        // Replaying a sequenced proposal returns its revision without sealing again.
        let replayed = authority::sequence(
            &engine,
            &mut conn,
            &ctx,
            &mut writer.local(),
            &enroll,
            NOW_MS,
        )
        .await
        .expect("replay");
        assert_eq!(replayed, Ok(revision));
        let again = read_record(&files.record_path())
            .expect("read record")
            .expect("record");
        assert_eq!(again.sequenced.map(|entry| entry.revision), Some(revision));
        drop(conn);
        registry.close_all().await.expect("close pools");
    });
}

#[test]
fn a_record_one_entry_ahead_is_a_rolled_back_seal_and_further_ahead_is_a_restore() {
    let at = |epoch: u32, revision: u64| SequencedEntry {
        charter: URL_SAFE_NO_PAD.encode([1; 32]),
        epoch,
        revision,
        entry_hash: URL_SAFE_NO_PAD.encode([2; 32]),
        restored_at_ms: None,
    };
    let head = |epoch: u32, revision: u64| SelectedHead {
        charter: [1; 32],
        epoch,
        revision,
    };
    assert_eq!(sequenced_check(None, head(0, 7)), SequencedCheck::Current);
    assert_eq!(
        sequenced_check(Some(&at(0, 7)), head(0, 7)),
        SequencedCheck::Current
    );
    assert_eq!(
        sequenced_check(Some(&at(0, 5)), head(1, 7)),
        SequencedCheck::Current,
        "a log another anchor extended is not a restore"
    );
    assert_eq!(
        sequenced_check(Some(&at(0, 9)), head(1, 7)),
        SequencedCheck::Current,
        "entries a handover superseded past its starting revision were not lost"
    );
    assert_eq!(
        sequenced_check(
            Some(&SequencedEntry {
                restored_at_ms: Some(1),
                ..at(0, 8)
            }),
            head(1, 7)
        ),
        SequencedCheck::Current
    );
    assert_eq!(
        sequenced_check(Some(&at(0, 8)), head(0, 7)),
        SequencedCheck::RolledBack
    );
    let restored = SequencedEntry {
        restored_at_ms: Some(1),
        ..at(0, 8)
    };
    assert_eq!(
        sequenced_check(Some(&restored), head(0, 7)),
        SequencedCheck::Restored { recorded: 8 },
        "one entry ahead after the writer lost part of its chain is a restore"
    );
    assert_eq!(
        sequenced_check(Some(&at(0, 9)), head(0, 7)),
        SequencedCheck::Restored { recorded: 9 }
    );
    assert_eq!(
        sequenced_check(Some(&at(2, 6)), head(1, 7)),
        SequencedCheck::Restored { recorded: 6 },
        "a database that lost an epoch this installation sealed was restored"
    );
    assert_eq!(
        sequenced_check(
            Some(&at(0, 9)),
            SelectedHead {
                charter: [3; 32],
                epoch: 0,
                revision: 1
            }
        ),
        SequencedCheck::Current,
        "a record of a charter a Reset cleared is not a restore"
    );
}

#[test]
fn a_restored_anchor_sees_its_lost_entries_and_hands_over_to_itself() {
    block_on(async {
        let directory = TestDirectory::new("outbox-restore");
        let registry = DatabasePoolRegistry::default();
        let engine = Engine::vault();
        let files = directory.files();
        let keys = directory.keys();
        let admin = anchor_keys().admin;
        let pool = create_vault(&registry, &directory.path().join("vault.sqlite")).await;
        let mut conn = acquire(&pool).await;
        let ctx = context(&mut conn).await;
        let mut writer = create_writer(
            &files,
            &keys,
            SuccessorPlan::default(),
            &device(),
            DEVICE_ID,
            NOW_MS,
        )
        .expect("create writer");
        for (index, (device_id, seed)) in [(PHONE, 30), (TABLET, 31), (WATCH, 32)]
            .into_iter()
            .enumerate()
        {
            if index == 1 {
                let backup = directory.path().join("backup.sqlite");
                sqlx::query("VACUUM INTO ?")
                    .bind(backup.to_string_lossy().into_owned())
                    .execute(&mut *conn)
                    .await
                    .expect("back up the vault");
            }
            authority::enroll(
                &engine,
                &mut conn,
                &ctx,
                &admin,
                &mut writer.local(),
                enrollment(device_id, seed),
                NOW_MS,
            )
            .await
            .expect("enroll");
        }
        assert_eq!(
            authority::restore_check(&engine, &mut conn, &ctx, writer.record())
                .await
                .expect("check"),
            SequencedCheck::Current
        );
        drop(writer);
        drop(conn);

        // The backup holds revision 1; the record names revision 3.
        let restored = registry
            .connect_path(&directory.path().join("backup.sqlite"))
            .await
            .expect("open backup");
        let mut conn = acquire(&restored).await;
        // No commit was recorded after sequencing, so the backup's shorter chain still matches
        // the record; the high-water still retires the writer, because members may hold the
        // lost entries at its later sequences.
        let WriterCheck::Successor(plan) = check(&engine, &mut conn, &ctx, &directory).await else {
            panic!("a database behind the high-water keeps no writer");
        };
        assert!(plan.sequenced().is_some_and(SequencedEntry::restored));
        let old_writer = read_record(&files.record_path())
            .expect("read record")
            .expect("record")
            .writer_id;
        let mut writer = create_writer(&files, &keys, plan, &device(), DEVICE_ID, NOW_MS)
            .expect("create successor");
        assert_ne!(writer.id().to_hex(), old_writer);

        // The start of the catch-up window is persisted with the successor, so a restart
        // checks the writer again and keeps it instead of restarting the window.
        let since = writer
            .record()
            .sequenced
            .as_ref()
            .and_then(|entry| entry.restored_at_ms)
            .expect("the successor keeps when the restore was found");
        let persisted = read_record(&files.record_path())
            .expect("read record")
            .expect("record");
        assert_eq!(
            persisted
                .sequenced
                .as_ref()
                .and_then(|entry| entry.restored_at_ms),
            Some(since)
        );
        let WriterCheck::Ready(after_restart) = check(&engine, &mut conn, &ctx, &directory).await
        else {
            panic!("the restore's successor is kept across a restart");
        };
        assert_eq!(after_restart.id(), writer.id());
        assert_eq!(
            after_restart
                .record()
                .sequenced
                .as_ref()
                .and_then(|entry| entry.restored_at_ms),
            Some(since)
        );
        drop(after_restart);
        // Restored again after the successor committed operations, its own chain is gone too,
        // so it is retired, still counting from the first restore.
        let mut lost = persisted.clone();
        lost.last_committed_seq = 3;
        lost.reserved_through = 3;
        crate::writer::write_record(&files.record_path(), &lost).expect("write record");
        let WriterCheck::Successor(after_second) =
            check(&engine, &mut conn, &ctx, &directory).await
        else {
            panic!("a successor that lost its chain is replaced");
        };
        assert_eq!(
            after_second
                .sequenced()
                .and_then(|entry| entry.restored_at_ms),
            Some(since)
        );
        crate::writer::write_record(&files.record_path(), &persisted).expect("write record");
        assert_eq!(
            SuccessorPlan::after_restore(&writer, since + 10)
                .sequenced()
                .and_then(|entry| entry.restored_at_ms),
            Some(since),
            "a later rotation keeps the first restore"
        );
        let restored_check = SequencedCheck::Restored { recorded: 3 };
        assert_eq!(
            restore_phase(
                restored_check,
                persisted.sequenced.as_ref(),
                since + WINDOW - 1,
                true,
                WINDOW
            ),
            RestorePhase::CatchingUp {
                recorded: 3,
                since_ms: since
            }
        );
        assert_eq!(
            restore_phase(
                restored_check,
                persisted.sequenced.as_ref(),
                since + WINDOW,
                true,
                WINDOW
            ),
            RestorePhase::HandOver { recorded: 3 }
        );
        assert_eq!(
            authority::restore_check(&engine, &mut conn, &ctx, writer.record())
                .await
                .expect("check"),
            SequencedCheck::Restored { recorded: 3 }
        );

        let revision = authority::seal_handover_here(
            &engine,
            &mut conn,
            &ctx,
            &admin,
            &mut writer.local(),
            None,
            NOW_MS,
        )
        .await
        .expect("seal handover")
        .expect("the anchor hands over to itself");
        assert_eq!(revision, 2);
        let view = engine
            .authorization(&mut conn, &ctx)
            .await
            .expect("read authorization")
            .expect("charter");
        assert_eq!((view.epoch, view.anchor_device_id.as_str()), (1, DEVICE_ID));
        assert_eq!(
            authority::restore_check(&engine, &mut conn, &ctx, writer.record())
                .await
                .expect("check"),
            SequencedCheck::Current,
            "the handover opened an epoch the lost entries never reached"
        );

        // The new epoch outranks the lost one, and sequencing continues in it.
        let enrolled = authority::enroll(
            &engine,
            &mut conn,
            &ctx,
            &admin,
            &mut writer.local(),
            enrollment(TABLET, 31),
            NOW_MS,
        )
        .await
        .expect("enroll again");
        assert_eq!(enrolled, 3);
        drop(conn);
        registry.close_all().await.expect("close pools");
    });
}

#[test]
fn a_restore_that_loses_one_recorded_entry_is_not_a_rolled_back_seal() {
    block_on(async {
        let directory = TestDirectory::new("outbox-restore-one");
        let registry = DatabasePoolRegistry::default();
        let engine = Engine::vault();
        let files = directory.files();
        let keys = directory.keys();
        let admin = anchor_keys().admin;
        let pool = create_vault(&registry, &directory.path().join("vault.sqlite")).await;
        let mut conn = acquire(&pool).await;
        let ctx = context(&mut conn).await;
        let mut writer = create_writer(
            &files,
            &keys,
            SuccessorPlan::default(),
            &device(),
            DEVICE_ID,
            NOW_MS,
        )
        .expect("create writer");
        for (index, (device_id, seed)) in [(PHONE, 30), (TABLET, 31)].into_iter().enumerate() {
            if index == 1 {
                sqlx::query("VACUUM INTO ?")
                    .bind(
                        directory
                            .path()
                            .join("backup.sqlite")
                            .to_string_lossy()
                            .into_owned(),
                    )
                    .execute(&mut *conn)
                    .await
                    .expect("back up the vault");
            }
            authority::enroll(
                &engine,
                &mut conn,
                &ctx,
                &admin,
                &mut writer.local(),
                enrollment(device_id, seed),
                NOW_MS,
            )
            .await
            .expect("enroll");
            // The service records the commit after every sequencing step.
            let seq = engine
                .stored_vector(&mut conn, &ctx)
                .await
                .expect("stored vector")
                .get(&writer.id());
            writer.committed(seq).expect("record commit");
        }
        drop(writer);
        drop(conn);

        // The backup lacks only revision 2, which a rolled back seal would look like, but the
        // writer's recorded chain is gone too.
        let restored = registry
            .connect_path(&directory.path().join("backup.sqlite"))
            .await
            .expect("open backup");
        let mut conn = acquire(&restored).await;
        let WriterCheck::Successor(plan) = check(&engine, &mut conn, &ctx, &directory).await else {
            panic!("the restored database lost the writer's committed chain");
        };
        let writer = create_writer(&files, &keys, plan, &device(), DEVICE_ID, NOW_MS)
            .expect("create successor");
        assert_eq!(
            authority::restore_check(&engine, &mut conn, &ctx, writer.record())
                .await
                .expect("check"),
            SequencedCheck::Restored { recorded: 2 }
        );
        drop(conn);
        registry.close_all().await.expect("close pools");
    });
}

#[test]
fn the_anchor_removes_an_enrolled_device_once() {
    block_on(async {
        let directory = TestDirectory::new("outbox-removal");
        let registry = DatabasePoolRegistry::default();
        let engine = Engine::vault();
        let files = directory.files();
        let keys = MemoryKeyStore::default();
        let pool = create_vault(&registry, &directory.path().join("vault.sqlite")).await;
        let mut conn = acquire(&pool).await;
        let ctx = context(&mut conn).await;
        let mut writer = create_writer(
            &files,
            &keys,
            SuccessorPlan::default(),
            &device(),
            DEVICE_ID,
            NOW_MS,
        )
        .expect("create writer");
        let admin = anchor_keys().admin;
        let enrolled = authority::enroll(
            &engine,
            &mut conn,
            &ctx,
            &admin,
            &mut writer.local(),
            enrollment(PHONE, 30),
            NOW_MS,
        )
        .await
        .expect("enroll");
        let removed = authority::remove(
            &engine,
            &mut conn,
            &ctx,
            &admin,
            &mut writer.local(),
            PHONE,
            NOW_MS + 1,
        )
        .await
        .expect("remove");
        assert!(removed > enrolled);
        let view = engine
            .authorization(&mut conn, &ctx)
            .await
            .expect("read authorization")
            .expect("charter");
        let phone = view
            .devices
            .iter()
            .find(|device| device.device_id == PHONE)
            .expect("phone");
        assert_eq!(phone.removed_revision, Some(removed));
        let error = authority::remove(
            &engine,
            &mut conn,
            &ctx,
            &admin,
            &mut writer.local(),
            PHONE,
            NOW_MS + 2,
        )
        .await
        .expect_err("a removed device cannot be removed again");
        assert!(error.contains("device_removed"), "{error}");
        drop(conn);
        registry.close_all().await.expect("close pools");
    });
}

#[test]
fn reconciliation_proposes_each_membership_change_once() {
    let directory = TestDirectory::new("outbox-reconcile");
    let path = directory.files().outbox_path();
    let mut outbox = Outbox::load(&path).expect("empty outbox");
    let admin = anchor_keys().admin;
    let space = SpaceId::personal(VAULT_ID);
    let changes = || authority::Reconciliation {
        enroll: vec![enrollment(PHONE, 30)],
        remove: vec![TABLET.to_string()],
    };

    let added =
        authority::queue_reconciliation(&mut outbox, space, ANY_CHARTER, &admin, changes(), NOW_MS)
            .expect("queue changes");
    assert_eq!(added, 2);
    // A later pass signs at a new time, which is a new proposal hash, yet proposes nothing.
    let again = authority::queue_reconciliation(
        &mut outbox,
        space,
        ANY_CHARTER,
        &admin,
        changes(),
        NOW_MS + 1,
    )
    .expect("queue again");
    assert_eq!(again, 0);

    // A finally rejected change is never proposed again, even with a new label.
    let enroll = outbox
        .find(|entry| *entry == enroll_entry(enrollment(PHONE, 30)))
        .expect("enrollment queued")
        .proposal
        .hash();
    outbox
        .settle(&enroll, Err(ProposalRejection::DeviceRemoved))
        .expect("settle final");
    let mut relabeled = enrollment(PHONE, 30);
    relabeled.label = "renamed phone".to_string();
    let re_enrolled = authority::queue_reconciliation(
        &mut outbox,
        space,
        ANY_CHARTER,
        &admin,
        authority::Reconciliation {
            enroll: vec![relabeled, enrollment(LAPTOP, 41)],
            remove: Vec::new(),
        },
        NOW_MS + 2,
    )
    .expect("queue re_enrolled");
    assert_eq!(re_enrolled, 1, "only the new device is proposed");

    let reloaded = Outbox::load(&path).expect("reload");
    assert_eq!(reloaded.entries().len(), 3);
    assert!(
        reloaded
            .find(|entry| *entry == remove_entry(TABLET))
            .is_some_and(|entry| entry.pending())
    );
}

#[test]
fn a_writer_record_is_read_only_from_a_bounded_regular_file() {
    let directory = TestDirectory::new("writer-record");
    let missing = directory.path().join("missing.json");
    assert_eq!(read_record(&missing).expect("missing record"), None);

    let large = directory.path().join("large.json");
    std::fs::write(&large, vec![b' '; 1024 * 1024 + 1]).expect("write large record");
    assert!(
        read_record(&large).is_err(),
        "an oversized record is refused"
    );

    #[cfg(unix)]
    {
        let target = directory.path().join("target.json");
        std::fs::write(&target, b"{}").expect("write link target");
        let link = directory.path().join("link.json");
        std::os::unix::fs::symlink(&target, &link).expect("link record");
        let error = read_record(&link).expect_err("a linked record is refused");
        assert!(!error.contains("parse"), "refused before parsing: {error}");
    }
}

#[test]
fn reading_the_admin_key_never_creates_one() {
    let keys = MemoryKeyStore::default();
    assert!(
        authority::read_admin_key(&keys, VAULT_ID, &SpaceId::personal(VAULT_ID))
            .expect("read")
            .is_none()
    );
    assert!(
        authority::read_admin_key(&keys, VAULT_ID, &SpaceId::personal(VAULT_ID))
            .expect("read again")
            .is_none(),
        "a read leaves no key behind"
    );
    let created =
        authority::ensure_admin_key(&keys, VAULT_ID, &SpaceId::personal(VAULT_ID)).expect("create");
    let read = authority::read_admin_key(&keys, VAULT_ID, &SpaceId::personal(VAULT_ID))
        .expect("read created")
        .expect("created key");
    assert_eq!(read.public_key(), created.public_key());
}

/// Every outbox state, each with and without the handover that released it where it keeps one.
fn outbox_states() -> Vec<OutboxState> {
    let released = [None, Some([7; 32])];
    let mut states = vec![OutboxState::Gated { after: [9; 32] }, OutboxState::Lapsed];
    for released_from in released {
        states.push(OutboxState::Pending { released_from });
        states.push(OutboxState::AwaitingAnchorUpdate { released_from });
        states.push(OutboxState::Held {
            epoch: 2,
            released_from,
        });
        states.push(OutboxState::Rejected {
            rejection: ProposalRejection::AlreadyEnrolled,
            released_from,
        });
    }
    states
}

fn released_from(state: OutboxState) -> Option<Digest32> {
    match state {
        OutboxState::Gated { .. } | OutboxState::Lapsed => None,
        OutboxState::Pending { released_from }
        | OutboxState::AwaitingAnchorUpdate { released_from }
        | OutboxState::Held { released_from, .. }
        | OutboxState::Rejected { released_from, .. } => released_from,
    }
}

#[test]
fn an_outdated_anchor_makes_a_sent_proposal_wait_for_its_update_and_never_ends_it() {
    for state in outbox_states() {
        let expected = match state {
            OutboxState::Gated { .. } => Err(IllegalOutboxMove::RejectedWhileGated),
            OutboxState::Pending { released_from } => {
                Ok(Some(OutboxState::AwaitingAnchorUpdate { released_from }))
            }
            OutboxState::Lapsed => Ok(Some(OutboxState::AwaitingAnchorUpdate {
                released_from: None,
            })),
            kept => Ok(Some(kept)),
        };
        assert_eq!(
            state.transition(OutboxEvent::AnchorOutdated),
            expected,
            "{state:?}"
        );
    }
    assert!(!is_final(ProposalRejection::NewerEntry));
    assert!(is_final(ProposalRejection::UnsupportedEntry));
    assert!(is_final(ProposalRejection::Malformed));
}

#[test]
fn a_proposal_waiting_for_the_anchors_update_is_sent_again_and_settles_like_any_other() {
    let directory = TestDirectory::new("outbox-newer");
    let path = directory.files().outbox_path();
    let mut outbox = Outbox::load(&path).expect("load");
    let proposal = enroll_proposal(WATCH, 32, NOW_MS);
    outbox.add(proposal.clone()).expect("add");
    outbox
        .settle(&proposal.hash(), Err(ProposalRejection::NewerEntry))
        .expect("settle newer");
    let entry = outbox.get(&proposal.hash()).expect("kept");
    assert!(entry.awaits_anchor_update() && entry.pending() && !entry.ended());
    assert_eq!(outbox.pending(), vec![proposal.clone()], "sent again");
    // Age never ends it, and the state survives a reload.
    outbox.lapse(|_| false).expect("lapse");
    let reloaded = Outbox::load(&path).expect("reload");
    assert_eq!(reloaded.entries(), outbox.entries());
    assert!(reloaded.entries()[0].awaits_anchor_update());
    // An updated anchor that refuses it for a final reason ends it.
    outbox
        .settle(&proposal.hash(), Err(ProposalRejection::AlreadyEnrolled))
        .expect("settle final");
    assert_eq!(
        outbox
            .get(&proposal.hash())
            .and_then(OutboxEntry::rejection),
        Some(ProposalRejection::AlreadyEnrolled)
    );
}

#[test]
fn a_final_rejection_rejects_every_sent_proposal_and_nothing_gated() {
    for state in outbox_states() {
        for rejection in ProposalRejection::ALL {
            let moved = state.transition(OutboxEvent::Rejected(rejection));
            let expected = if !is_final(rejection) {
                Err(IllegalOutboxMove::NotFinal(rejection))
            } else if matches!(state, OutboxState::Gated { .. }) {
                Err(IllegalOutboxMove::RejectedWhileGated)
            } else {
                Ok(Some(OutboxState::Rejected {
                    rejection,
                    released_from: released_from(state),
                }))
            };
            assert_eq!(moved, expected, "{state:?} rejected as {rejection}");
        }
    }
}

#[test]
fn following_the_chain_holds_drops_or_waits_and_keeps_rejections_and_closed_gates() {
    let epochs = [None, Some(1), Some(2), Some(3)];
    for state in outbox_states() {
        for epoch in epochs {
            for held_at in epochs {
                for gate_sealed in [false, true] {
                    let facts = ChainFacts {
                        epoch,
                        gate_sealed,
                        held_at,
                    };
                    let moved = state
                        .transition(OutboxEvent::Followed(facts))
                        .expect("following never fails");
                    let gate_closed = matches!(state, OutboxState::Gated { .. }) && !gate_sealed;
                    let awaiting = matches!(state, OutboxState::AwaitingAnchorUpdate { .. });
                    let lapsed = matches!(state, OutboxState::Lapsed) && held_at.is_none();
                    let rejected = matches!(state, OutboxState::Rejected { .. });
                    let expected = if rejected || lapsed || gate_closed {
                        Some(state)
                    } else {
                        let released_from = match state {
                            OutboxState::Gated { after } => Some(after),
                            _ => released_from(state),
                        };
                        match held_at {
                            Some(at) if epoch.is_some_and(|epoch| epoch > at) => None,
                            Some(epoch) => Some(OutboxState::Held {
                                epoch,
                                released_from,
                            }),
                            None if awaiting => {
                                Some(OutboxState::AwaitingAnchorUpdate { released_from })
                            }
                            None => Some(OutboxState::Pending { released_from }),
                        }
                    };
                    assert_eq!(moved, expected, "{state:?} following {facts:?}");
                }
            }
        }
    }
}

#[test]
fn a_lapse_ends_waiting_proposals_alone_and_never_the_follow_ups_of_a_handover() {
    for state in outbox_states() {
        let expected = match state {
            OutboxState::Pending {
                released_from: None,
            } => OutboxState::Lapsed,
            kept => kept,
        };
        assert_eq!(state.transition(OutboxEvent::Lapsed), Ok(Some(expected)));
    }
}

#[test]
fn lapsed_proposals_leave_room_in_a_full_outbox_and_survive_a_reload() {
    let directory = TestDirectory::new("outbox-lapse");
    let path = directory.files().outbox_path();
    let mut outbox = Outbox::load(&path).expect("load");
    for index in 0..MAX_OUTBOX_PROPOSALS {
        let at = NOW_MS + u64::try_from(index).expect("index");
        assert!(outbox.add(enroll_proposal(WATCH, 32, at)).expect("add"));
    }
    let fresh = enroll_proposal(WATCH, 32, NOW_MS + 100_000);
    assert!(outbox.add(fresh.clone()).is_err(), "full of waiting ones");
    let first = i64::try_from(NOW_MS).expect("time");
    outbox.lapse(|created| created > first).expect("lapse");
    assert_eq!(outbox.pending().len(), MAX_OUTBOX_PROPOSALS - 1);
    assert_eq!(
        Outbox::load(&path).expect("reload").entries(),
        outbox.entries()
    );
    assert!(outbox.add(fresh).expect("the lapsed one makes room"));
}

#[test]
fn settling_a_gated_proposal_changes_nothing() {
    let directory = TestDirectory::new("outbox-settle-states");
    let path = directory.files().outbox_path();
    let mut outbox = Outbox::load(&path).expect("load");
    let gated = enroll_proposal(WATCH, 32, NOW_MS);
    outbox
        .add_gated(vec![gated.clone()], [9; 32])
        .expect("add gated");
    outbox
        .settle(&gated.hash(), Err(ProposalRejection::AlreadyEnrolled))
        .expect("settle gated");
    assert_eq!(
        outbox.get(&gated.hash()).map(|entry| entry.state),
        Some(OutboxState::Gated { after: [9; 32] }),
        "a gated proposal was never sent, so no answer rejects it"
    );
    assert_eq!(
        Outbox::load(&path).expect("reload").entries(),
        outbox.entries()
    );
}

const WINDOW: u64 = 1_000;

#[test]
fn a_restored_anchor_rotates_once_then_catches_up_until_the_window_or_no_member_is_left() {
    let entry = |restored_at_ms: Option<u64>| SequencedEntry {
        charter: URL_SAFE_NO_PAD.encode([1; 32]),
        epoch: 0,
        revision: 8,
        entry_hash: URL_SAFE_NO_PAD.encode([2; 32]),
        restored_at_ms,
    };
    let since = 5_000;
    let restored = SequencedCheck::Restored { recorded: 8 };
    for check in [
        SequencedCheck::Current,
        SequencedCheck::RolledBack,
        restored,
    ] {
        for sequenced in [None, Some(entry(None)), Some(entry(Some(since)))] {
            for now in [
                0,
                since - 1,
                since,
                since + WINDOW - 1,
                since + WINDOW,
                u64::MAX,
            ] {
                for reachable in [false, true] {
                    let expected = match (check, sequenced.as_ref().and_then(|e| e.restored_at_ms))
                    {
                        (SequencedCheck::Restored { recorded }, None) => {
                            RestorePhase::Rotate { recorded }
                        }
                        (SequencedCheck::Restored { recorded }, Some(start))
                            if reachable && now.saturating_sub(start) < WINDOW =>
                        {
                            RestorePhase::CatchingUp {
                                recorded,
                                since_ms: start,
                            }
                        }
                        (SequencedCheck::Restored { recorded }, Some(_)) => {
                            RestorePhase::HandOver { recorded }
                        }
                        _ => RestorePhase::Ready,
                    };
                    assert_eq!(
                        restore_phase(check, sequenced.as_ref(), now, reachable, WINDOW),
                        expected,
                        "{check:?} {sequenced:?} {now} {reachable}"
                    );
                }
            }
        }
    }
    // Spot checks of the rules the table encodes.
    let started = Some(entry(Some(since)));
    assert_eq!(
        restore_phase(restored, started.as_ref(), since - 1, true, WINDOW),
        RestorePhase::CatchingUp {
            recorded: 8,
            since_ms: since
        },
        "a clock set back before the start counts as no time passed"
    );
    assert_eq!(
        restore_phase(restored, started.as_ref(), since, false, WINDOW),
        RestorePhase::HandOver { recorded: 8 },
        "without members to return the log the anchor hands over at once"
    );
    assert_eq!(
        restore_phase(
            SequencedCheck::Current,
            started.as_ref(),
            since,
            true,
            WINDOW
        ),
        RestorePhase::Ready,
        "a log that caught up is ready even while the record keeps the restore"
    );
}
