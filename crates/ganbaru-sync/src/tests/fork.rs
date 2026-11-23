//! Fork evidence: verification, exclusion of both branches past the shared prefix on every
//! replica but the forked writer's device, honest dependents across a fork, re-sealing from
//! received evidence, and the freeze of an anchor epoch whose writer forked. Removals beyond the
//! bound of stored excluded operations are covered here too, since the same readiness rule and
//! branch drop serve both causes.

use std::collections::BTreeSet;

use ganbaru_sync_contracts::op::OPERATION_MAGIC;
use ganbaru_sync_contracts::{Content, DeviceRole, Envelope, ProposalRejection, WriterKeyPair};

use super::authorization::{admin_entry, forge_handover, remove_entry, superseded, view};
use super::block_on;
use super::chat::seed_owner;
use super::exclusion::{
    created_versions, deliver, displaced, edit, late_changes, note, own_head, title,
};
use super::projects::{MANAGED_FOLDER, PROJECT, folder_tombstone, managed_folder_sql, project_sql};
use super::replica::{
    ANCHOR_DEVICE_ID, Replica, anchor_admin, converge, device_admin, device_id, enroll_entry,
    forge_change, pair, person, proposal, quoted,
};
use crate::{
    EvidenceOutcome, EvidenceRefusal, MAX_EXCLUDED_PER_WRITER, StoreOutcome, StoreRefusal,
};

const REVOKED: StoreOutcome = StoreOutcome::Refused(StoreRefusal::Revoked);

/// A writer's installation that sealed a shared prefix of two notes, and a clone of it on the
/// same device, as a restored copy of the vault folder would be.
async fn installation(salt: u64) -> (Replica, Replica) {
    let mut original = Replica::new(1, salt).await;
    edit(
        &mut original,
        &format!(
            "{}{}",
            note("note-1", "Draft", 0),
            note("note-2", "Other", 1)
        ),
    )
    .await;
    let clone = original.clone_device().await;
    (original, clone)
}

/// The original and the clone each seal their own title for `note-1` at the same sequence.
async fn diverge(original: &mut Replica, clone: &mut Replica) {
    edit(
        original,
        "UPDATE quick_notes SET title = 'Original' WHERE id = 'note-1'",
    )
    .await;
    edit(
        clone,
        "UPDATE quick_notes SET title = 'Clone' WHERE id = 'note-1'",
    )
    .await;
}

async fn offer(replica: &mut Replica, first: &[u8], second: &[u8]) -> EvidenceOutcome {
    replica
        .engine
        .store_fork_evidence(
            &mut replica.conn,
            &replica.ctx,
            first,
            second,
            replica.now_ms,
        )
        .await
        .unwrap()
}

/// Offers `to` every operation `from` sealed, including those at sequences `to` already stores
/// from another branch, then delivers the rest. Delivery by version vector alone never offers an
/// operation at a sequence the receiver already holds.
async fn cross(to: &mut Replica, from: &mut Replica) {
    let own = from.own_ops().await;
    to.receive(&own).await;
    deliver(to, from).await;
}

/// Stores `ops` and applies them.
async fn take(replica: &mut Replica, ops: &[Vec<u8>]) -> Vec<StoreOutcome> {
    let outcomes = replica.receive(ops).await;
    replica.apply_all().await.unwrap();
    outcomes
}

#[test]
fn fork_evidence_is_verified_before_it_is_stored() {
    block_on(async {
        let (mut original, mut clone) = installation(301).await;
        diverge(&mut original, &mut clone).await;
        let ours = original.own_ops().await;
        let theirs = clone.own_ops().await;
        assert_eq!(ours[..2], theirs[..2]);
        assert_ne!(ours[2], theirs[2]);
        let refused = |refusal| EvidenceOutcome::Refused(refusal);

        let mut member = Replica::new(2, 301).await;
        assert_eq!(
            offer(&mut member, &ours[2], &theirs[2]).await,
            refused(EvidenceRefusal::UnknownWriter),
            "the writer key is unknown before its genesis is stored"
        );
        take(&mut member, &ours[..2]).await;
        edit(&mut member, &note("note-member", "Member", 2)).await;
        let own = member.own_ops().await;
        assert_eq!(
            offer(&mut member, b"not an envelope", &theirs[2]).await,
            refused(EvidenceRefusal::Malformed)
        );
        assert_eq!(
            offer(&mut member, &ours[2], &ours[2]).await,
            refused(EvidenceRefusal::SameOperation)
        );
        assert_eq!(
            offer(&mut member, &ours[1], &theirs[2]).await,
            refused(EvidenceRefusal::Mismatched),
            "different sequences"
        );
        assert_eq!(
            offer(&mut member, &ours[1], &own[1]).await,
            refused(EvidenceRefusal::Mismatched),
            "different writers"
        );
        let mut forged = theirs[2].clone();
        *forged.last_mut().unwrap() ^= 1;
        assert_eq!(
            offer(&mut member, &ours[2], &forged).await,
            refused(EvidenceRefusal::BadSignature)
        );
        let other = Replica::with_space(3, 301, "vault-other", person()).await;
        let mut moved = Envelope::decode(&theirs[2]).unwrap().operation().unwrap();
        moved.space = other.ctx.space;
        let moved = moved.seal(&clone.identity.key).unwrap().into_bytes();
        assert_eq!(
            offer(&mut member, &ours[2], &moved).await,
            refused(EvidenceRefusal::WrongSpace)
        );
        assert!(member.evidence().await.is_empty());

        assert_eq!(
            offer(&mut member, &ours[2], &theirs[2]).await,
            EvidenceOutcome::Stored
        );
        assert_eq!(
            offer(&mut member, &theirs[2], &ours[2]).await,
            EvidenceOutcome::Known
        );
        let evidence = member.evidence().await;
        assert_eq!(evidence.len(), 1);
        let evidence = &evidence[0];
        assert_eq!(
            (evidence.writer, evidence.seq, evidence.keep_through()),
            (original.writer(), 3, 2)
        );
        let first = Envelope::decode(&evidence.first).unwrap().hash();
        let second = Envelope::decode(&evidence.second).unwrap().hash();
        assert!(first < second);
        assert_eq!(
            member
                .engine
                .forked_writers(&mut member.conn, &member.ctx)
                .await
                .unwrap(),
            vec![(original.writer(), 3)]
        );
        assert_eq!(member.receive(&ours[2..]).await, vec![REVOKED]);
        assert_eq!(member.receive(&theirs[2..]).await, vec![REVOKED]);
        member.check_invariants().await;
    });
}

#[test]
fn evidence_before_or_after_either_branch_leaves_what_never_storing_them_leaves() {
    block_on(async {
        let (mut original, mut clone) = installation(302).await;
        let prefix = original.own_ops().await;
        diverge(&mut original, &mut clone).await;
        edit(&mut clone, &note("note-clone", "Clone", 2)).await;
        let ours = original.own_ops().await;
        let theirs = clone.own_ops().await;
        let writer = original.writer();

        let mut replicas = Vec::new();
        for index in 2..7 {
            let mut replica = Replica::new(index, 302).await;
            take(&mut replica, &prefix).await;
            replicas.push(replica);
        }
        let expected = replicas[0].domain_dump().await;
        let [never, early, after_ours, after_theirs, detects] = &mut replicas[..] else {
            unreachable!()
        };

        assert_eq!(
            offer(early, &ours[2], &theirs[2]).await,
            EvidenceOutcome::Stored
        );
        assert_eq!(take(early, &ours[2..]).await, vec![REVOKED]);
        assert_eq!(take(early, &theirs[2..]).await, vec![REVOKED; 2]);

        take(after_ours, &ours[2..]).await;
        assert_eq!(
            title(after_ours, "note-1").await.as_deref(),
            Some("Original")
        );
        assert_eq!(
            offer(after_ours, &ours[2], &theirs[2]).await,
            EvidenceOutcome::Stored
        );

        take(after_theirs, &theirs[2..]).await;
        assert_eq!(
            title(after_theirs, "note-clone").await.as_deref(),
            Some("Clone")
        );
        assert_eq!(
            offer(after_theirs, &theirs[2], &ours[2]).await,
            EvidenceOutcome::Stored
        );

        take(detects, &ours[2..]).await;
        assert_eq!(
            take(detects, &theirs[2..]).await,
            vec![StoreOutcome::Refused(StoreRefusal::Fork { seq: 3 })],
            "storing the other branch records the evidence"
        );

        for replica in [never, early, after_ours, after_theirs, detects] {
            replica.apply_all().await.unwrap();
            assert_eq!(
                replica.domain_dump().await,
                expected,
                "replica {}",
                replica.index
            );
            assert_eq!(replica.stored_vector().await.get(&writer), 2);
            assert_eq!(replica.applied_vector().await.get(&writer), 2);
            assert_eq!(displaced(replica).await, 0);
            assert!(late_changes(replica).await.is_empty(), "a fork leaves none");
            replica.check_invariants().await;
        }
    });
}

#[test]
fn excluding_both_branches_restores_the_versions_they_displaced() {
    block_on(async {
        let (mut original, mut clone) = installation(303).await;
        let mut honest = Replica::new(2, 303).await;
        deliver(&mut honest, &mut original).await;
        edit(
            &mut honest,
            "UPDATE quick_notes SET title = 'Honest' WHERE id = 'note-1'",
        )
        .await;
        deliver(&mut original, &mut honest).await;
        deliver(&mut clone, &mut honest).await;
        edit(
            &mut original,
            "UPDATE quick_notes SET title = 'Original' WHERE id = 'note-1';
             DELETE FROM quick_notes WHERE id = 'note-2';",
        )
        .await;
        edit(
            &mut clone,
            "UPDATE quick_notes SET title = 'Clone' WHERE id = 'note-2'",
        )
        .await;

        let mut observer = Replica::new(3, 303).await;
        deliver(&mut observer, &mut honest).await;
        let expected = observer.domain_dump().await;

        let mut member = Replica::new(4, 303).await;
        deliver(&mut member, &mut honest).await;
        deliver(&mut member, &mut original).await;
        assert_eq!(
            title(&mut member, "note-1").await.as_deref(),
            Some("Original")
        );
        assert_eq!(title(&mut member, "note-2").await, None);
        assert!(displaced(&mut member).await > 0);
        let theirs = clone.own_ops().await;
        assert_eq!(
            take(&mut member, &theirs[2..]).await,
            vec![StoreOutcome::Refused(StoreRefusal::Fork { seq: 3 })]
        );
        assert_eq!(
            member.domain_dump().await,
            expected,
            "excluding applied branches leaves what never applying them leaves"
        );
        assert_eq!(
            title(&mut member, "note-1").await.as_deref(),
            Some("Honest")
        );
        assert_eq!(displaced(&mut member).await, displaced(&mut observer).await);
        member.check_invariants().await;
    });
}

#[test]
fn honest_dependents_of_a_forked_operation_end_the_same_whenever_the_fork_was_learned() {
    block_on(async {
        let (mut original, mut clone) = installation(304).await;
        let prefix = original.own_ops().await;
        diverge(&mut original, &mut clone).await;
        let ours = original.own_ops().await;
        let theirs = clone.own_ops().await;
        let writer = original.writer();

        // The honest member applies the original's branch and edits on top of it.
        let mut honest = Replica::new(2, 304).await;
        take(&mut honest, &ours).await;
        edit(
            &mut honest,
            "UPDATE quick_notes SET title = 'Honest' WHERE id = 'note-1';
             UPDATE quick_notes SET title = 'Dependent' WHERE id = 'note-2';",
        )
        .await;
        let dependent = honest.own_ops().await;

        // A stored and applied the forked operation, then learned of the fork; B learned of it
        // first and refused the operation; C never saw the operation.
        let mut a = Replica::new(3, 304).await;
        let mut b = Replica::new(4, 304).await;
        let mut c = Replica::new(5, 304).await;
        take(&mut a, &ours).await;
        assert_eq!(title(&mut a, "note-1").await.as_deref(), Some("Original"));
        for replica in [&mut b, &mut c] {
            take(replica, &prefix).await;
        }
        assert_eq!(
            offer(&mut b, &ours[2], &theirs[2]).await,
            EvidenceOutcome::Stored
        );
        assert_eq!(take(&mut b, &ours[2..]).await, vec![REVOKED]);
        assert_eq!(
            offer(&mut a, &theirs[2], &ours[2]).await,
            EvidenceOutcome::Stored
        );
        a.apply_all().await.unwrap();

        // The honest dependent arrives everywhere. C holds it until it learns of the fork.
        for replica in [&mut a, &mut b, &mut c] {
            take(replica, &dependent).await;
        }
        assert!(
            c.applied_vector().await.get(&honest.writer())
                < c.stored_vector().await.get(&honest.writer()),
            "the dependent waits for an operation C does not know is excluded"
        );
        assert_eq!(
            offer(&mut c, &ours[2], &theirs[2]).await,
            EvidenceOutcome::Stored
        );
        c.apply_all().await.unwrap();

        let expected = a.domain_dump().await;
        for replica in [&mut a, &mut b, &mut c] {
            assert_eq!(replica.domain_dump().await, expected);
            assert_eq!(
                replica.applied_vector().await.get(&honest.writer()),
                honest.stored_vector().await.get(&honest.writer())
            );
            assert_eq!(replica.stored_vector().await.get(&writer), 2);
            assert_eq!(title(replica, "note-1").await.as_deref(), Some("Honest"));
            assert_eq!(title(replica, "note-2").await.as_deref(), Some("Dependent"));
            replica.check_invariants().await;
        }
        assert_eq!(
            offer(&mut honest, &ours[2], &theirs[2]).await,
            EvidenceOutcome::Stored
        );
        honest.apply_all().await.unwrap();
        assert_eq!(honest.domain_dump().await, expected);

        // Both installations re-seal their branch, and every replica ends the same.
        let mut replicas = vec![original, clone, honest, a, b, c];
        converge(&mut replicas).await;
        let settled = replicas[0].domain_dump().await;
        for replica in &mut replicas {
            assert_eq!(replica.domain_dump().await, settled);
            assert_eq!(replica.stored_vector().await.get(&writer), 2);
            assert!(replica.evidence().await.len() == 1);
        }
    });
}

#[test]
fn a_fork_learned_after_the_anchor_confirmed_a_branch_converges_on_the_anchor_without_the_clone() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 305).await;
        let (mut original, mut clone) = installation(305).await;
        let mut honest = Replica::new(2, 305).await;
        deliver(&mut honest, &mut original).await;
        edit(
            &mut honest,
            "UPDATE quick_notes SET title = 'Honest', color = 3 WHERE id = 'note-1'",
        )
        .await;
        deliver(&mut original, &mut honest).await;
        deliver(&mut clone, &mut honest).await;
        let mut never = Replica::new(3, 305).await;
        deliver(&mut never, &mut honest).await;
        let before = never.domain_dump().await;
        diverge(&mut original, &mut clone).await;

        // The anchor and a member apply the original's branch, and the member learns that the
        // anchor stored it, which releases what it displaced.
        let mut member = Replica::new(4, 305).await;
        for replica in [&mut anchor, &mut member] {
            deliver(replica, &mut honest).await;
            deliver(replica, &mut original).await;
            assert_eq!(title(replica, "note-1").await.as_deref(), Some("Original"));
        }
        let confirmed = anchor.stored_vector().await;
        assert!(
            member
                .engine
                .record_anchor_marks(&mut member.conn, &member.ctx, ANCHOR_DEVICE_ID, &confirmed)
                .await
                .unwrap()
        );
        assert_eq!(displaced(&mut member).await, 0);

        // One member receives only the clone's branch and another receives both, which stores
        // the evidence on it.
        let mut cloned = Replica::new(5, 305).await;
        deliver(&mut cloned, &mut honest).await;
        deliver(&mut cloned, &mut clone).await;
        assert_eq!(title(&mut cloned, "note-1").await.as_deref(), Some("Clone"));
        let mut both = Replica::new(6, 305).await;
        deliver(&mut both, &mut honest).await;
        cross(&mut both, &mut original).await;
        cross(&mut both, &mut clone).await;
        assert_eq!(both.evidence().await.len(), 1);

        // Evidence reaches the anchor and the member. Nothing they displaced is left to
        // restore, so the title group keeps no version and the branch value, while the color
        // stays. The anchor captured the group to publish it again.
        cross(&mut anchor, &mut clone).await;
        deliver(&mut member, &mut anchor).await;
        for replica in [&mut anchor, &mut member] {
            assert_eq!(replica.evidence().await.len(), 1);
            replica.check_invariants().await;
            assert_eq!(
                replica
                    .count("SELECT count(*) FROM quick_notes WHERE id = 'note-1' AND color = 3")
                    .await,
                1
            );
            assert_eq!(title(replica, "note-1").await.as_deref(), Some("Original"));
        }
        assert_eq!(never.domain_dump().await, before);
        assert_eq!(
            anchor
                .count("SELECT count(*) FROM sync_capture WHERE row_key = 'note-1'")
                .await,
            1
        );
        assert_eq!(member.count("SELECT count(*) FROM sync_capture").await, 0);

        // The clone is destroyed before it re-seals. The anchor's own operation settles every
        // other replica on its state, original included once it re-seals its branch.
        drop(clone);
        assert!(anchor.seal().await.unwrap().sealed_ops > 0);
        let mut replicas = vec![anchor, honest, never, member, cloned, both];
        converge(&mut replicas).await;
        let settled = replicas[0].dump().await;
        for replica in &mut replicas {
            assert_eq!(replica.dump().await, settled, "replica {}", replica.index);
            assert_eq!(title(replica, "note-1").await.as_deref(), Some("Original"));
            assert!(late_changes(replica).await.is_empty());
            assert_eq!(
                replica
                    .count("SELECT count(*) FROM sync_ops WHERE state != 'applied'")
                    .await,
                0
            );
        }
        replicas.push(original);
        converge(&mut replicas).await;
        let settled = replicas[0].dump().await;
        for replica in &mut replicas {
            assert_eq!(replica.dump().await, settled, "replica {}", replica.index);
            assert!(late_changes(replica).await.is_empty());
        }
    });
}

#[test]
fn the_current_and_a_former_anchor_resealing_one_forked_group_converge() {
    block_on(async {
        let mut charter = Replica::anchor(0, 308).await;
        charter.sequence(admin_entry(20)).await.unwrap().unwrap();
        let mut successor = Replica::new(20, 308).await;
        let (mut original, mut clone) = installation(308).await;
        let mut honest = Replica::new(2, 308).await;
        deliver(&mut charter, &mut original).await;
        deliver(&mut successor, &mut charter).await;
        deliver(&mut honest, &mut charter).await;
        let before_fork = charter.stored_vector().await;
        diverge(&mut original, &mut clone).await;

        // The charter anchor applies the original's branch and keeps nothing it displaced. A
        // handover that never saw the branch installs the successor, which applies the clone's.
        deliver(&mut charter, &mut original).await;
        let signed = successor.handover_proposal(&device_admin(20)).await;
        successor
            .seal_handover(&signed, Some(before_fork))
            .await
            .unwrap()
            .unwrap();
        deliver(&mut charter, &mut successor).await;
        deliver(&mut successor, &mut clone).await;
        assert_eq!(
            title(&mut charter, "note-1").await.as_deref(),
            Some("Original")
        );
        assert_eq!(
            title(&mut successor, "note-1").await.as_deref(),
            Some("Clone")
        );

        // Evidence reaches both. The successor re-seals as the anchor of a handed over epoch and
        // the charter as the former anchor that released what the branch displaced.
        let heads = [own_head(&mut charter).await, own_head(&mut successor).await];
        cross(&mut successor, &mut original).await;
        cross(&mut charter, &mut clone).await;
        for (replica, before) in [&mut charter, &mut successor].into_iter().zip(heads) {
            assert_eq!(replica.evidence().await.len(), 1);
            replica.seal().await.unwrap();
            assert!(
                own_head(replica).await > before,
                "{} re-seals",
                replica.device_id
            );
        }
        drop(original);
        drop(clone);
        let mut replicas = vec![charter, successor, honest];
        converge(&mut replicas).await;
        let settled = replicas[0].domain_dump().await;
        let kept = title(&mut replicas[0], "note-1").await;
        assert!(kept.is_some());
        for replica in &mut replicas {
            assert_eq!(
                replica.domain_dump().await,
                settled,
                "{}",
                replica.device_id
            );
            assert_eq!(title(replica, "note-1").await, kept);
            replica.check_invariants().await;
        }
    });
}

#[test]
fn a_branch_the_anchor_stored_without_applying_is_published_again_from_the_anchor() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 307).await;
        let (mut original, mut clone) = installation(307).await;
        let mut honest = Replica::new(2, 307).await;
        deliver(&mut honest, &mut original).await;
        edit(
            &mut honest,
            "UPDATE quick_notes SET title = 'Honest' WHERE id = 'note-1'",
        )
        .await;
        deliver(&mut original, &mut honest).await;
        deliver(&mut clone, &mut honest).await;
        diverge(&mut original, &mut clone).await;

        // The anchor stores the original's branch without applying it, and its stored vector
        // releases what the branch displaced on a member that applied it.
        deliver(&mut anchor, &mut honest).await;
        let branch = original.ops_since(&anchor.stored_vector().await).await;
        anchor.receive(&branch).await;
        let mut member = Replica::new(4, 307).await;
        deliver(&mut member, &mut honest).await;
        deliver(&mut member, &mut original).await;
        let confirmed = anchor.stored_vector().await;
        assert!(
            member
                .engine
                .record_anchor_marks(&mut member.conn, &member.ctx, ANCHOR_DEVICE_ID, &confirmed)
                .await
                .unwrap()
        );
        assert_eq!(displaced(&mut member).await, 0);

        // Evidence reaches both before the anchor applies. The anchor keeps the honest title,
        // the member keeps the branch value, and the anchor's operation settles the member.
        cross(&mut anchor, &mut clone).await;
        deliver(&mut member, &mut anchor).await;
        assert_eq!(
            title(&mut anchor, "note-1").await.as_deref(),
            Some("Honest")
        );
        assert_eq!(
            title(&mut member, "note-1").await.as_deref(),
            Some("Original")
        );
        drop(clone);
        drop(original);
        let mut replicas = vec![anchor, honest, member];
        converge(&mut replicas).await;
        let settled = replicas[0].dump().await;
        for replica in &mut replicas {
            assert_eq!(replica.dump().await, settled, "replica {}", replica.index);
            assert_eq!(title(replica, "note-1").await.as_deref(), Some("Honest"));
        }
    });
}

/// The anchor applies the original's branch, which creates `note-3`, and changes that note with
/// `statement`. A member learns of the fork before it stores the branch and applies the anchor's
/// change to a hidden row waiting for a creation; the anchor hides the row the same way once
/// evidence reaches it. The original re-seals its branch, which creates the note again: an
/// observer that applies the re-sealed creation before the anchor's change ends on the same
/// state, and every replica shows `expected`.
async fn change_branch_row_on_the_anchor(space: u64, statement: &str, expected: Option<&str>) {
    let mut anchor = Replica::anchor(0, space).await;
    let (mut original, mut clone) = installation(space).await;
    let mut member = Replica::new(2, space).await;
    let mut observer = Replica::new(3, space).await;
    for replica in [&mut anchor, &mut member, &mut observer] {
        deliver(replica, &mut original).await;
    }
    edit(&mut original, &note("note-3", "Branch", 2)).await;
    edit(
        &mut clone,
        "UPDATE quick_notes SET title = 'Clone' WHERE id = 'note-1'",
    )
    .await;
    let ours = original.own_ops().await;
    let theirs = clone.own_ops().await;

    deliver(&mut anchor, &mut original).await;
    edit(&mut anchor, statement).await;
    assert_eq!(
        offer(&mut member, &ours[2], &theirs[2]).await,
        EvidenceOutcome::Stored
    );
    deliver(&mut member, &mut anchor).await;
    assert_eq!(
        member.applied_vector().await.get(&anchor.writer()),
        anchor.stored_vector().await.get(&anchor.writer()),
        "the anchor's change applies to a row waiting for a creation"
    );
    assert_eq!(
        member
            .count("SELECT count(*) FROM sync_ops WHERE state != 'applied'")
            .await,
        0
    );
    assert_eq!(title(&mut member, "note-3").await, None);

    // Evidence reaches the anchor, which hides the note only the branch created.
    cross(&mut anchor, &mut clone).await;
    anchor.seal().await.unwrap();
    assert_eq!(title(&mut anchor, "note-3").await, None);

    // The original re-seals its branch, and the observer applies it before the anchor's change.
    deliver(&mut original, &mut anchor).await;
    assert_eq!(
        offer(&mut observer, &ours[2], &theirs[2]).await,
        EvidenceOutcome::Stored
    );
    deliver(&mut observer, &mut original).await;
    drop(clone);
    let mut replicas = vec![anchor, member, original, observer];
    converge(&mut replicas).await;
    let settled = replicas[0].dump().await;
    for replica in &mut replicas {
        assert_eq!(replica.dump().await, settled, "replica {}", replica.index);
        assert_eq!(
            replica
                .count("SELECT count(*) FROM sync_ops WHERE state != 'applied'")
                .await,
            0
        );
        assert_eq!(
            replica
                .count("SELECT count(*) FROM sync_rows WHERE creation_pending = 1")
                .await,
            0
        );
        assert_eq!(title(replica, "note-3").await.as_deref(), expected);
        if expected.is_some() {
            assert_eq!(
                created_versions(replica, "note-3").await,
                1,
                "the re-sealed creation fills the Immutable group"
            );
        }
        replica.check_invariants().await;
    }
}

/// A managed folder its live project keeps after a tombstone is still live to the anchor, so a
/// fork's edit of it is captured to be published again like an edit of any live row.
#[test]
fn the_anchor_captures_a_forked_edit_of_a_kept_folder_again() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 312).await;
        let mut original = Replica::new(1, 312).await;
        seed_owner(&mut original).await;
        edit(
            &mut original,
            &format!("{}{}", project_sql(), managed_folder_sql()),
        )
        .await;
        let mut clone = original.clone_device().await;
        let mut forger = Replica::new(2, 312).await;
        deliver(&mut forger, &mut original).await;
        edit(
            &mut forger,
            &format!(
                "UPDATE projects SET name = 'Unrelated' WHERE id = {}",
                quoted(PROJECT)
            ),
        )
        .await;
        let forged = forge_change(&mut forger, folder_tombstone(MANAGED_FOLDER)).await;
        deliver(&mut anchor, &mut forger).await;
        take(&mut anchor, &[forged]).await;
        let kept = format!(
            "SELECT count(*) FROM project_working_folders WHERE id = {}",
            quoted(MANAGED_FOLDER)
        );
        assert_eq!(anchor.count(&kept).await, 1);

        for (replica, name) in [(&mut original, "Original"), (&mut clone, "Clone")] {
            edit(
                replica,
                &format!(
                    "UPDATE project_working_folders SET display_name = '{name}' WHERE id = {}",
                    quoted(MANAGED_FOLDER)
                ),
            )
            .await;
        }
        deliver(&mut anchor, &mut original).await;
        cross(&mut anchor, &mut clone).await;
        assert_eq!(anchor.evidence().await.len(), 1);
        assert_eq!(anchor.count(&kept).await, 1);
        assert_eq!(
            anchor
                .count(&format!(
                    "SELECT count(*) FROM sync_capture WHERE row_key = {}",
                    quoted(MANAGED_FOLDER)
                ))
                .await,
            1
        );
        assert!(anchor.seal().await.unwrap().sealed_ops > 0);
        anchor.check_invariants().await;
    });
}

#[test]
fn a_change_to_a_row_only_a_forked_branch_created_waits_for_its_re_sealed_creation() {
    block_on(change_branch_row_on_the_anchor(
        308,
        "UPDATE quick_notes SET title = 'Anchor' WHERE id = 'note-3'",
        Some("Anchor"),
    ));
}

#[test]
fn a_delete_of_a_row_only_a_forked_branch_created_survives_its_re_sealed_creation() {
    block_on(change_branch_row_on_the_anchor(
        309,
        "DELETE FROM quick_notes WHERE id = 'note-3'",
        None,
    ));
}

#[test]
fn both_copies_reseal_from_received_evidence_and_a_successor_can_fork_again() {
    block_on(async {
        let (mut original, mut clone) = installation(306).await;
        let mut hub = Replica::new(2, 306).await;
        let observer = Replica::new(3, 306).await;
        let forked = original.writer();
        diverge(&mut original, &mut clone).await;
        deliver(&mut hub, &mut original).await;
        cross(&mut hub, &mut clone).await;
        assert_eq!(hub.evidence().await.len(), 1);

        // Each installation learns of the fork from the hub and re-seals its own copy.
        deliver(&mut original, &mut hub).await;
        deliver(&mut clone, &mut hub).await;
        assert_ne!(original.writer(), forked);
        assert_ne!(clone.writer(), forked);
        assert_ne!(original.writer(), clone.writer());
        for installation in [&mut original, &mut clone] {
            assert!(
                installation
                    .engine
                    .own_forks(&mut installation.conn, &installation.ctx)
                    .await
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(installation.stored_vector().await.get(&forked), 2);
        }
        let successors = [original.writer(), clone.writer()];
        let mut replicas = vec![hub, observer, original, clone];
        converge(&mut replicas).await;
        let settled = replicas[0].domain_dump().await;
        for replica in &mut replicas {
            assert_eq!(replica.domain_dump().await, settled);
            let stored = replica.stored_vector().await;
            assert_eq!(stored.get(&forked), 2);
            for successor in successors {
                assert!(stored.get(&successor) > 1, "both successors are admitted");
            }
        }
        assert_eq!(
            replicas[0]
                .count("SELECT count(*) FROM quick_notes WHERE id = 'note-1'")
                .await,
            1
        );

        // A copy of the original made after its re-seal forks the successor the same way.
        let mut second = replicas[2].clone_device().await;
        let successor = replicas[2].writer();
        edit(
            &mut replicas[2],
            "UPDATE quick_notes SET title = 'Again' WHERE id = 'note-2'",
        )
        .await;
        edit(
            &mut second,
            "UPDATE quick_notes SET title = 'Copy' WHERE id = 'note-2'",
        )
        .await;
        cross(&mut replicas[0], &mut second).await;
        let (hub, first) = pair(&mut replicas, 0, 2);
        cross(hub, first).await;
        assert_eq!(replicas[0].evidence().await.len(), 2);
        replicas.push(second);
        converge(&mut replicas).await;
        let settled = replicas[0].domain_dump().await;
        let mut writers = Vec::new();
        for replica in &mut replicas {
            assert_eq!(replica.domain_dump().await, settled);
            assert_eq!(replica.evidence().await.len(), 2);
            writers.push(replica.writer());
            replica.check_invariants().await;
        }
        writers.sort();
        writers.dedup();
        assert_eq!(writers.len(), replicas.len());
        assert!(!writers.contains(&successor));
    });
}

#[test]
fn a_copy_of_a_branch_its_own_device_stored_without_applying_is_excluded() {
    block_on(async {
        let (mut original, mut clone) = installation(310).await;
        // A backup restored at the shared prefix, on the same device, writing with a new writer.
        let mut restored = original.clone_device().await;
        restored.rotate();
        let mut hub = Replica::new(2, 310).await;
        let forked = original.writer();
        diverge(&mut original, &mut clone).await;
        deliver(&mut hub, &mut original).await;
        cross(&mut hub, &mut clone).await;
        assert_eq!(hub.evidence().await.len(), 1);

        // The restored copy stores the original's branch without applying it, then learns of
        // the fork. The branch is no copy it applied, so nothing would ever re-seal it, and it is
        // dropped as on every other replica.
        let branch = original.ops_since(&restored.stored_vector().await).await;
        restored.receive(&branch).await;
        assert_eq!(restored.stored_vector().await.get(&forked), 3);
        deliver(&mut restored, &mut hub).await;
        assert_eq!(restored.stored_vector().await.get(&forked), 2);
        assert!(
            restored
                .engine
                .own_forks(&mut restored.conn, &restored.ctx)
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            title(&mut restored, "note-1").await.as_deref(),
            Some("Draft")
        );
        restored.check_invariants().await;

        let mut replicas = vec![hub, restored, original, clone];
        converge(&mut replicas).await;
        let settled = replicas[0].domain_dump().await;
        for replica in &mut replicas {
            assert_eq!(replica.domain_dump().await, settled);
            assert_eq!(replica.stored_vector().await.get(&forked), 2);
        }
    });
}

#[test]
fn a_partly_applied_copy_of_an_own_branch_is_sealed_again_up_to_what_it_applied() {
    block_on(async {
        let (mut original, mut clone) = installation(311).await;
        // A backup restored at the shared prefix, on the same device, writing with a new writer.
        let mut restored = original.clone_device().await;
        restored.rotate();
        let mut hub = Replica::new(2, 311).await;
        let forked = original.writer();
        diverge(&mut original, &mut clone).await;
        edit(
            &mut original,
            "UPDATE quick_notes SET title = 'Later' WHERE id = 'note-2'",
        )
        .await;
        deliver(&mut hub, &mut original).await;
        cross(&mut hub, &mut clone).await;
        assert_eq!(hub.evidence().await.len(), 1);

        // The restored copy applies the first operation of the branch and only stores the
        // second before it learns of the fork.
        let branch = original.ops_since(&restored.stored_vector().await).await;
        assert_eq!(branch.len(), 2);
        take(&mut restored, &branch[..1]).await;
        restored.receive(&branch[1..]).await;
        assert_eq!(restored.stored_vector().await.get(&forked), 4);

        // The evidence settles the copy, and the apply pass re-seals the applied operation under
        // a new writer and drops the stored one, which would never apply past the cutoff.
        deliver(&mut restored, &mut hub).await;
        assert_eq!(restored.stored_vector().await.get(&forked), 2);
        assert!(
            restored
                .engine
                .own_forks(&mut restored.conn, &restored.ctx)
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            title(&mut restored, "note-1").await.as_deref(),
            Some("Original")
        );
        restored.check_invariants().await;

        let mut replicas = vec![hub, restored, original, clone];
        converge(&mut replicas).await;
        let settled = replicas[0].domain_dump().await;
        for replica in &mut replicas {
            assert_eq!(replica.domain_dump().await, settled);
            assert_eq!(replica.stored_vector().await.get(&forked), 2);
        }
    });
}

#[test]
fn a_forked_anchor_freezes_its_epoch_until_a_handover() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 307).await;
        anchor.sequence(admin_entry(20)).await.unwrap().unwrap();
        let mut successor = Replica::new(20, 307).await;
        let mut member = Replica::new(2, 307).await;
        deliver(&mut successor, &mut anchor).await;
        deliver(&mut member, &mut anchor).await;
        let base = view(&mut member).await.revision;
        assert_eq!(view(&mut member).await.frozen_at, None);

        // Both copies of the anchor sequence an entry at the same revision.
        let mut copy = anchor.clone_device().await;
        anchor
            .sequence(enroll_entry(&person(), 21, DeviceRole::Member))
            .await
            .unwrap()
            .unwrap();
        copy.sequence(enroll_entry(&person(), 22, DeviceRole::Member))
            .await
            .unwrap()
            .unwrap();
        deliver(&mut member, &mut anchor).await;
        assert_eq!(view(&mut member).await.revision, base + 1);
        cross(&mut member, &mut copy).await;
        let frozen = view(&mut member).await;
        assert_eq!(
            frozen.revision, base,
            "entries past the fork are superseded"
        );
        assert_eq!(frozen.frozen_at, Some(base));
        assert!(
            !frozen.devices.iter().any(
                |device| device.device_id.ends_with("-21") || device.device_id.ends_with("-22")
            )
        );

        // Each anchor copy learns of the fork, re-seals its domain operations only, and refuses
        // to sequence in the frozen epoch.
        for replica in [&mut anchor, &mut copy] {
            deliver(replica, &mut member).await;
            assert_eq!(view(replica).await, frozen);
            assert_eq!(
                replica
                    .sequence(enroll_entry(&person(), 23, DeviceRole::Member))
                    .await
                    .unwrap(),
                Err(ProposalRejection::EpochFrozen)
            );
            replica.check_invariants().await;
        }

        // A handover continues the log in a new epoch.
        deliver(&mut successor, &mut member).await;
        edit(&mut successor, &note("note-successor", "Successor", 0)).await;
        let (_, handover) = forge_handover(&mut successor, 20).await;
        assert_eq!(
            successor.receive(&[handover]).await,
            vec![StoreOutcome::Stored { held: None }]
        );
        successor.apply_all().await.unwrap();
        deliver(&mut member, &mut successor).await;
        let continued = view(&mut member).await;
        assert_eq!(continued.epoch, frozen.epoch + 1);
        assert_eq!(continued.revision, base + 1);
        assert_eq!(continued.frozen_at, None);
        deliver(&mut anchor, &mut member).await;
        assert_eq!(view(&mut anchor).await, continued);
        assert_eq!(
            anchor
                .sequence(enroll_entry(&person(), 23, DeviceRole::Member))
                .await
                .unwrap(),
            Err(ProposalRejection::NotAnchor)
        );
    });
}

/// Seals, past `cutoff`, the creation of `note-bound`, [`MAX_EXCLUDED_PER_WRITER`] minus one
/// edits of it, and then the creation of `note-late` in the first operation past the bound.
/// Returns the operations past `cutoff`.
async fn seal_past_bound(removed: &mut Replica, cutoff: u64) -> Vec<Vec<u8>> {
    edit(removed, &note("note-bound", "Bound", 5)).await;
    for index in 1..MAX_EXCLUDED_PER_WRITER {
        edit(
            removed,
            &format!("UPDATE quick_notes SET title = 'Bound {index}' WHERE id = 'note-bound'"),
        )
        .await;
    }
    edit(removed, &note("note-late", "Late", 6)).await;
    let ops = removed.own_ops().await;
    let past = ops[usize::try_from(cutoff).unwrap()..].to_vec();
    assert_eq!(past.len() as u64, MAX_EXCLUDED_PER_WRITER + 1);
    past
}

#[test]
fn a_removal_beyond_the_bound_ends_the_same_whether_the_operation_applied_was_refused_or_never_seen()
 {
    block_on(async {
        let mut anchor = Replica::anchor(0, 311).await;
        let mut removed = Replica::new(1, 311).await;
        let mut honest = Replica::new(2, 311).await;
        edit(&mut removed, &note("note-early", "Early", 0)).await;
        deliver(&mut anchor, &mut removed).await;
        deliver(&mut honest, &mut anchor).await;
        let mut replicas = Vec::new();
        for index in 3..6 {
            let mut replica = Replica::new(index, 311).await;
            deliver(&mut replica, &mut anchor).await;
            replicas.push(replica);
        }
        let writer = removed.writer();
        let cutoff = anchor.stored_vector().await.get(&writer);
        anchor.remove(&removed.device_id).await.unwrap();
        let late = seal_past_bound(&mut removed, cutoff).await;

        // The honest member applies the creation past the bound and edits the row it created.
        take(&mut honest, &late).await;
        edit(
            &mut honest,
            "UPDATE quick_notes SET title = 'Honest' WHERE id = 'note-late'",
        )
        .await;
        let dependent = honest.own_ops().await;

        // A stored and applied the operation past the bound, then learned of the removal; B
        // learned first and refused it; C never saw any operation past the cutoff.
        let [a, b, c] = &mut replicas[..] else {
            unreachable!()
        };
        take(a, &late).await;
        assert_eq!(title(a, "note-late").await.as_deref(), Some("Late"));
        deliver(a, &mut anchor).await;
        deliver(b, &mut anchor).await;
        assert_eq!(take(b, &late).await.last(), Some(&REVOKED));
        deliver(c, &mut anchor).await;
        for replica in [&mut *a, &mut *b] {
            assert_eq!(
                replica.stored_vector().await.get(&writer),
                cutoff + MAX_EXCLUDED_PER_WRITER,
                "no replica stores an excluded operation past the bound"
            );
        }

        for replica in [&mut *a, &mut *b, &mut *c] {
            take(replica, &dependent).await;
            assert_eq!(
                replica.applied_vector().await.get(&honest.writer()),
                honest.stored_vector().await.get(&honest.writer()),
                "the honest dependent applies"
            );
        }
        deliver(&mut honest, &mut anchor).await;
        let expected = c.domain_dump().await;
        for replica in [a, b, c, &mut honest] {
            assert_eq!(replica.domain_dump().await, expected);
            assert_eq!(title(replica, "note-early").await.as_deref(), Some("Early"));
            assert_eq!(title(replica, "note-bound").await, None);
            replica.check_invariants().await;
        }
    });
}

#[test]
fn an_authorization_entry_past_the_removal_bound_is_stored_where_a_domain_operation_is_not() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 314).await;
        let mut removed = Replica::new(1, 314).await;
        edit(&mut removed, &note("note-early", "Early", 0)).await;
        deliver(&mut anchor, &mut removed).await;
        let writer = removed.writer();
        let cutoff = anchor.stored_vector().await.get(&writer);
        anchor.remove(&removed.device_id).await.unwrap();
        edit(&mut removed, &note("note-bound", "Bound", 5)).await;
        for index in 1..MAX_EXCLUDED_PER_WRITER {
            edit(
                &mut removed,
                &format!("UPDATE quick_notes SET title = 'Bound {index}' WHERE id = 'note-bound'"),
            )
            .await;
        }
        let excluded = removed.own_ops().await[usize::try_from(cutoff).unwrap()..].to_vec();
        assert_eq!(excluded.len() as u64, MAX_EXCLUDED_PER_WRITER);

        // The same next sequence carries a domain operation on one copy of the device and an
        // authorization entry on the other.
        let mut copy = removed.clone_device().await;
        edit(&mut removed, &note("note-late", "Late", 6)).await;
        let domain = removed.own_ops().await.pop().unwrap();
        let (_, entry) = forge_handover(&mut copy, 1).await;

        let mut refusing = Replica::new(3, 314).await;
        let mut keeping = Replica::new(4, 314).await;
        for replica in [&mut refusing, &mut keeping] {
            deliver(replica, &mut anchor).await;
            take(replica, &excluded).await;
        }
        assert_eq!(take(&mut refusing, &[domain]).await, vec![REVOKED]);
        assert!(matches!(
            take(&mut keeping, &[entry]).await[..],
            [StoreOutcome::Stored { .. }]
        ));
        assert_eq!(
            refusing.stored_vector().await.get(&writer),
            cutoff + MAX_EXCLUDED_PER_WRITER
        );
        assert_eq!(
            keeping.stored_vector().await.get(&writer),
            cutoff + MAX_EXCLUDED_PER_WRITER + 1
        );
        for replica in [&mut refusing, &mut keeping] {
            assert_eq!(title(replica, "note-late").await, None);
            replica.check_invariants().await;
        }
    });
}

#[test]
fn a_removed_device_keeps_the_lowest_writers_its_removal_does_not_name_in_any_order() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 313).await;
        let mut removed = Replica::new(1, 313).await;
        let mut a = Replica::new(3, 313).await;
        let mut ascending = Replica::new(4, 313).await;
        let mut descending = Replica::new(5, 313).await;
        // The anchor never stores the device's writers, so its removal names none of them.
        let mut writers = Vec::new();
        for (position, id) in ["note-first", "note-second", "note-third"]
            .into_iter()
            .enumerate()
        {
            if position > 0 {
                removed.rotate();
            }
            edit(&mut removed, &note(id, "Late", 0)).await;
            edit(
                &mut removed,
                &format!("UPDATE quick_notes SET title = 'Later' WHERE id = '{id}'"),
            )
            .await;
            writers.push((removed.writer(), removed.own_ops().await, id));
        }
        writers.sort_by_key(|(writer, _, _)| *writer);
        let distinct: BTreeSet<_> = writers.iter().map(|(writer, _, _)| *writer).collect();
        assert_eq!(distinct.len(), writers.len());
        anchor.remove(&removed.device_id).await.unwrap();

        // A stored every writer before the removal; the others learned of the removal first
        // and receive the writers in ascending and in descending id order.
        for (_, ops, _) in &writers {
            take(&mut a, ops).await;
        }
        deliver(&mut a, &mut anchor).await;
        deliver(&mut ascending, &mut anchor).await;
        deliver(&mut descending, &mut anchor).await;
        let (kept, rest) = writers.split_at(2);
        let (surplus, surplus_ops, _) = &rest[0];
        for (_, ops, _) in &writers {
            take(&mut ascending, ops).await;
        }
        for (_, ops, _) in writers.iter().rev() {
            take(&mut descending, ops).await;
        }
        for replica in [&mut ascending, &mut descending] {
            assert_eq!(
                take(replica, &surplus_ops[1..]).await.first(),
                Some(&REVOKED),
                "a surplus writer keeps only its genesis"
            );
        }
        for replica in [&mut a, &mut ascending, &mut descending] {
            assert_eq!(
                replica.stored_vector().await.get(surplus),
                1,
                "every replica stores the surplus genesis"
            );
        }
        for (writer, ops, _) in kept {
            for replica in [&mut a, &mut ascending, &mut descending] {
                assert_eq!(
                    replica.stored_vector().await.get(writer),
                    ops.len() as u64,
                    "an unnamed writer among the lowest keeps its excluded operations"
                );
            }
        }

        let expected_late = late_changes(&mut a).await;
        let rows: BTreeSet<_> = expected_late
            .iter()
            .map(|late| late.row_key.as_str())
            .collect();
        let kept_rows: BTreeSet<_> = kept.iter().map(|(_, _, id)| *id).collect();
        assert_eq!(rows, kept_rows);
        let expected = anchor.domain_dump().await;
        for replica in [&mut a, &mut ascending, &mut descending] {
            assert_eq!(late_changes(replica).await, expected_late);
            assert_eq!(replica.domain_dump().await, expected);
            for id in ["note-first", "note-second", "note-third"] {
                assert_eq!(title(replica, id).await, None);
            }
            replica.check_invariants().await;
        }
    });
}

#[test]
fn a_creation_beyond_the_bound_is_offered_again_after_a_reselection_reverts_the_removal() {
    block_on(async {
        let mut space = superseded(312).await;
        let writer = space.member.writer();
        space.hub.pull(&mut space.member).await;
        let cutoff = space.hub.stored_vector().await.get(&writer);
        space
            .hub
            .sequence(remove_entry(&device_id(1)))
            .await
            .unwrap()
            .unwrap();
        let late = seal_past_bound(&mut space.member, cutoff).await;
        let chain = space.contender.own_ops().await;

        let mut reverted = Replica::new(2, 312).await;
        reverted.pull(&mut space.hub).await;
        assert_eq!(take(&mut reverted, &late).await.last(), Some(&REVOKED));
        assert_eq!(
            reverted.stored_vector().await.get(&writer),
            cutoff + MAX_EXCLUDED_PER_WRITER
        );
        take(&mut reverted, &chain).await;
        assert_eq!(view(&mut reverted).await.anchor_device_id, device_id(20));

        // A refused operation never counts as delivered, so the next exchange offers it again.
        let again = reverted.pull(&mut space.member).await;
        assert_eq!(again.len(), 1);
        assert!(matches!(again[0], StoreOutcome::Stored { .. }));
        assert_eq!(
            title(&mut reverted, "note-late").await.as_deref(),
            Some("Late")
        );

        let mut direct = Replica::new(3, 312).await;
        direct.pull(&mut space.hub).await;
        take(&mut direct, &chain).await;
        take(&mut direct, &late).await;
        assert_eq!(reverted.domain_dump().await, direct.domain_dump().await);
        assert!(late_changes(&mut reverted).await.is_empty());
        for replica in [&mut reverted, &mut direct] {
            replica.check_invariants().await;
        }
    });
}

#[test]
fn a_forked_anchor_continues_its_log_through_a_handover_to_itself() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 311).await;
        let mut member = Replica::new(2, 311).await;
        deliver(&mut member, &mut anchor).await;
        let base = view(&mut member).await.revision;
        let mut copy = anchor.clone_device().await;
        anchor
            .sequence(enroll_entry(&person(), 21, DeviceRole::Member))
            .await
            .unwrap()
            .unwrap();
        copy.sequence(enroll_entry(&person(), 22, DeviceRole::Member))
            .await
            .unwrap()
            .unwrap();
        deliver(&mut member, &mut anchor).await;
        cross(&mut member, &mut copy).await;
        deliver(&mut anchor, &mut member).await;
        let frozen = view(&mut anchor).await;
        assert_eq!(frozen.frozen_at, Some(base));

        // The anchor's own admin key hands the anchor to the same device in the next epoch,
        // which lifts the freeze there and on every member.
        let signed = anchor.handover_proposal(&anchor_admin(&person())).await;
        anchor.seal_handover(&signed, None).await.unwrap().unwrap();
        let continued = view(&mut anchor).await;
        assert_eq!(
            (continued.epoch, continued.frozen_at),
            (frozen.epoch + 1, None)
        );
        assert_eq!(continued.anchor_device_id, ANCHOR_DEVICE_ID);
        anchor
            .sequence(enroll_entry(&person(), 23, DeviceRole::Member))
            .await
            .unwrap()
            .unwrap();
        deliver(&mut member, &mut anchor).await;
        assert_eq!(view(&mut member).await, view(&mut anchor).await);
    });
}

/// A second operation of the writer `key` signs at the sequence of `bytes`: an acknowledgement
/// that claims `revision` and continues from the same previous operation.
fn twin(bytes: &[u8], key: &WriterKeyPair, revision: u64) -> Vec<u8> {
    let mut operation = Envelope::decode(bytes).unwrap().operation().unwrap();
    operation.content = Content::Acknowledgement;
    operation.header.authorization_revision = revision;
    operation.header.group_continues = false;
    operation.seal(key).unwrap().into_bytes()
}

/// `bytes` with a format version newer than this build, signed again by `key`: the envelope
/// decodes and verifies, but its operation does not.
fn unreadable(bytes: &[u8], key: &WriterKeyPair) -> Vec<u8> {
    let envelope = Envelope::decode(bytes).unwrap();
    let signed = envelope.signed.len();
    let mut forged = bytes.to_vec();
    forged[OPERATION_MAGIC.len()] = u8::MAX;
    let signature = key.sign_operation(&forged[..signed]);
    let start = forged.len() - signature.len();
    forged[start..].copy_from_slice(&signature);
    forged
}

/// An anchor that enrolled admin 20 and sealed two notes after it, so its last two operations
/// claim the revision that enrolled 20, and admin 20's replica holding all of it. Returns both
/// and the anchor's operations.
async fn sealed_past_enrollment(salt: u64) -> (Replica, Replica, Vec<Vec<u8>>) {
    let mut anchor = Replica::anchor(0, salt).await;
    anchor.sequence(admin_entry(20)).await.unwrap().unwrap();
    anchor
        .sequence(enroll_entry(&person(), 21, DeviceRole::Member))
        .await
        .unwrap()
        .unwrap();
    edit(&mut anchor, &note("note-1", "First", 0)).await;
    edit(&mut anchor, &note("note-2", "Second", 1)).await;
    let mut admin = Replica::new(20, salt).await;
    deliver(&mut admin, &mut anchor).await;
    let ops = anchor.own_ops().await;
    (anchor, admin, ops)
}

/// Asserts that `bad`, a second copy of the anchor's last operation, is refused as fork evidence
/// whichever copy is offered first and whichever copy a replica stored first, and that no
/// replica freezes or loses an entry over it.
async fn assert_refused_as_evidence(salt: u64, bad: impl Fn(&[u8], &WriterKeyPair) -> Vec<u8>) {
    for stored_first in [true, false] {
        let (anchor, mut admin, ops) = sealed_past_enrollment(salt).await;
        let honest = ops.last().unwrap().clone();
        let bad = bad(&honest, &anchor.identity.key);
        let before = view(&mut admin).await;
        assert_eq!(before.frozen_at, None);
        for (first, second) in [(&honest, &bad), (&bad, &honest)] {
            assert!(matches!(
                offer(&mut admin, first, second).await,
                EvidenceOutcome::Refused(_)
            ));
        }
        let mut member = Replica::new(21, salt).await;
        let (earlier, later) = if stored_first {
            (&honest, &bad)
        } else {
            (&bad, &honest)
        };
        let mut prefix = ops[..ops.len() - 1].to_vec();
        prefix.push(earlier.clone());
        member.receive(&prefix).await;
        member.receive(std::slice::from_ref(later)).await;
        member.apply_all().await.unwrap();
        for replica in [&mut admin, &mut member] {
            replica.apply_all().await.unwrap();
            assert!(replica.evidence().await.is_empty());
            let after = view(replica).await;
            assert_eq!(after.frozen_at, None);
            assert_eq!(after.revision, before.revision);
            assert_eq!(after.devices, before.devices);
        }
    }
}

#[test]
fn an_undecodable_second_operation_is_no_fork_evidence() {
    block_on(assert_refused_as_evidence(313, unreadable));
}

#[test]
fn a_second_operation_with_a_bad_signature_is_no_fork_evidence() {
    block_on(assert_refused_as_evidence(315, |honest, key| {
        let mut forged = twin(honest, key, 2);
        *forged.last_mut().unwrap() ^= 1;
        forged
    }));
}

#[test]
fn a_second_operation_claiming_a_revision_below_the_shared_prefix_is_no_fork_evidence() {
    block_on(assert_refused_as_evidence(317, |honest, key| {
        twin(honest, key, 0)
    }));
}

#[test]
fn a_second_operation_claiming_the_shared_prefix_revision_freezes_there() {
    block_on(async {
        let (anchor, mut admin, ops) = sealed_past_enrollment(319).await;
        let prefix = Envelope::decode(&ops[ops.len() - 2])
            .unwrap()
            .operation()
            .unwrap()
            .header
            .authorization_revision;
        let honest = ops.last().unwrap();
        let forked = twin(honest, &anchor.identity.key, prefix);
        assert_eq!(
            admin.receive(std::slice::from_ref(&forked)).await,
            vec![StoreOutcome::Refused(StoreRefusal::Fork {
                seq: u64::try_from(ops.len()).unwrap()
            })]
        );
        admin.apply_all().await.unwrap();
        assert_eq!(admin.evidence().await.len(), 1);
        assert_eq!(view(&mut admin).await.frozen_at, Some(prefix));
    });
}

#[test]
fn a_removed_old_anchors_fork_does_not_freeze_its_epoch_below_the_handover_out_of_it() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 321).await;
        anchor.sequence(admin_entry(20)).await.unwrap().unwrap();
        let mut successor = Replica::new(20, 321).await;
        deliver(&mut successor, &mut anchor).await;
        let signed = successor.handover_proposal(&device_admin(20)).await;
        successor
            .seal_handover(&signed, None)
            .await
            .unwrap()
            .unwrap();
        for entry in [
            remove_entry(ANCHOR_DEVICE_ID),
            enroll_entry(&person(), 21, DeviceRole::Member),
        ] {
            let signed = proposal(
                successor.ctx.space,
                &device_admin(20),
                successor.now_ms,
                entry,
            );
            successor.sequence_signed(&signed).await.unwrap().unwrap();
        }
        let before = view(&mut successor).await;
        assert_eq!(before.anchor_device_id, device_id(20));

        // The removed old anchor's key signs a second operation at its sequence 2, claiming the
        // revision its genesis claims, as a restored copy of it could.
        let ops = anchor.own_ops().await;
        let forked = twin(&ops[1], &anchor.identity.key, 0);
        successor.receive(&[forked]).await;
        successor.apply_all().await.unwrap();
        assert_eq!(view(&mut successor).await, before);
    });
}

async fn changed_rows(replica: &mut Replica) -> i64 {
    sqlx::query_scalar("SELECT total_changes()")
        .fetch_one(&mut replica.conn)
        .await
        .unwrap()
}

#[test]
fn check_reseal_fork_writes_nothing() {
    block_on(async {
        let (mut original, _clone) = installation(331).await;
        let writer = original.writer();
        let applied = original.applied_vector().await.get(&writer);
        assert!(
            applied >= 2,
            "the shared prefix holds operations past genesis"
        );
        let stranger = Replica::new(2, 331).await.writer();
        let stored = original.stored_vector().await;
        let dump = original.domain_dump().await;
        let changes = changed_rows(&mut original).await;

        let mut check = async |old, keep_through| {
            original
                .engine
                .check_reseal_fork(&mut original.conn, &original.ctx, old, keep_through)
                .await
        };
        assert!(check(writer, applied - 1).await.is_ok());
        assert!(check(writer, applied).await.is_ok());
        for (old, keep_through) in [(writer, applied + 1), (writer, 0), (stranger, 1)] {
            assert!(
                matches!(
                    check(old, keep_through).await,
                    Err(crate::SyncError::InvalidReseal(_))
                ),
                "{keep_through}"
            );
        }

        assert_eq!(changed_rows(&mut original).await, changes);
        assert_eq!(original.stored_vector().await, stored);
        assert_eq!(original.domain_dump().await, dump);
    });
}
