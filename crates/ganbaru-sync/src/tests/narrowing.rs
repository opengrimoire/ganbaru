//! Narrowing a person's access: the narrowing entry cuts every writer of the person's devices,
//! so a demoted writer that keeps stamping revisions before the narrowing applies nothing past
//! its cutoff on any replica, which list the same late changes; the device continues with a
//! fresh writer judged at the new level, a fresh writer stamping a revision before its floor is
//! cut too unless only a newer build can read it, a widening cuts nothing, and resolving the
//! late changes clears them. The narrowed device keeps every own edit past the cutoff, and an
//! end date ends the writer like a removal.

use ganbaru_contacts::PersonKeyPair;
use ganbaru_sync_contracts::{
    AccessLevel, Capabilities, ChangeAction, Content, Entry, Envelope, LateResolution, LateRow,
    ResolveLate, RowKey, SpaceId, WriterId,
};

use super::authorization::{forge, view};
use super::block_on;
use super::exclusion::late_changes;
use super::people::{
    access, admit, device_named, end_expired, guest, inheriting_child, join, mirror, person_device,
    propose, propose_in_child,
};
use super::projects::{project_sql, task_sql};
use super::replica::{
    ANCHOR_DEVICE_ID, Identity, Replica, anchor_device_key, device_id, device_key, person,
    sealed_change,
};
use super::space_keys::TestKeys;
use crate::manifest::vault::projects::TASKS_TABLE;
use crate::{MAX_EXCLUDED_PER_WRITER, WriterRetirement};

const SALT: u64 = 641;
const HOUR_MS: u64 = 3_600_000;
const TITLES: &str = "SELECT id || ':' || title FROM project_tasks ORDER BY id";
const CUTOFFS: &str = "SELECT count(*) FROM sync_narrowing_cutoffs";

/// A person admitted with `capabilities` and the installation of their device `index`, which
/// holds the anchor's log.
async fn member(
    anchor: &mut Replica,
    seed: u8,
    index: usize,
    capabilities: Capabilities,
) -> (PersonKeyPair, Replica) {
    let holder = guest(seed);
    let owner = anchor_device_key(&person());
    propose(
        anchor,
        &owner,
        admit(&holder.public_key(), capabilities, None),
    )
    .await
    .unwrap();
    let label = format!("guest-{seed}.desktop");
    join(anchor, &holder, &label, index).await;
    let device = device_named(&label);
    let mut replica = Replica::new(index, SALT).await;
    replica.act_as(&holder, [seed; 32], &device);
    replica.pull(anchor).await;
    (holder, replica)
}

async fn titles(replica: &mut Replica) -> Vec<String> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(TITLES))
        .fetch_all(&mut replica.conn)
        .await
        .unwrap()
}

async fn retirement(replica: &mut Replica, writer: WriterId) -> Option<WriterRetirement> {
    replica
        .engine
        .writer_retirement(&mut replica.conn, &replica.ctx, writer)
        .await
        .unwrap()
}

/// An anchor with a task, an editor that renamed it, and a follower holding both.
async fn edited() -> (Replica, PersonKeyPair, Replica, Replica) {
    let mut anchor = Replica::anchor(0, SALT).await;
    anchor
        .exec(&format!(
            "{}{}",
            project_sql(),
            task_sql("task-a", "First", 1)
        ))
        .await;
    anchor.seal().await.unwrap();
    let editing = AccessLevel::CanEdit.capabilities();
    let (holder, mut editor) = member(&mut anchor, 0x81, 1, editing).await;
    editor
        .exec("UPDATE project_tasks SET title = 'Edited' WHERE id = 'task-a'")
        .await;
    assert_eq!(editor.seal().await.unwrap().changes, 1);
    anchor.pull(&mut editor).await;
    let mut follower = Replica::new(2, SALT).await;
    follower.pull(&mut anchor).await;
    assert_eq!(titles(&mut follower).await, vec!["task-a:Edited"]);
    (anchor, holder, editor, follower)
}

#[test]
fn a_demoted_writer_stamping_old_revisions_applies_nothing_past_its_cutoff_on_any_replica() {
    block_on(async {
        let (mut anchor, holder, mut editor, mut follower) = edited().await;
        let owner = anchor_device_key(&person());
        let demoted = editor.writer();

        // A widening cuts nothing.
        let wider = AccessLevel::CanEdit
            .capabilities()
            .union(Capabilities::MANAGE_CHANNELS);
        propose(&mut anchor, &owner, access(&holder.public_key(), wider))
            .await
            .unwrap();
        assert_eq!(anchor.count(CUTOFFS).await, 0);

        let viewing = AccessLevel::CanView.capabilities();
        let narrowed = propose(&mut anchor, &owner, access(&holder.public_key(), viewing))
            .await
            .unwrap();
        assert_eq!(anchor.count(CUTOFFS).await, 1);
        follower.pull(&mut anchor).await;

        // The editor never learns of the narrowing and keeps sealing at the old revision.
        let before = view(&mut editor).await.revision;
        assert!(before < narrowed);
        for title in ["Hostile", "Hostile again"] {
            editor
                .exec(&format!(
                    "UPDATE project_tasks SET title = '{title}' WHERE id = 'task-a'"
                ))
                .await;
            assert_eq!(editor.seal().await.unwrap().changes, 1);
        }
        anchor.pull(&mut editor).await;
        follower.pull(&mut editor).await;
        follower.pull(&mut anchor).await;
        for replica in [&mut anchor, &mut follower] {
            assert_eq!(titles(replica).await, vec!["task-a:Edited"]);
            assert_eq!(
                retirement(replica, demoted).await,
                Some(WriterRetirement::Narrowed)
            );
        }
        let listed = late_changes(&mut anchor).await;
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].removal_revision, narrowed);
        assert_eq!(listed[0].row_key, "task-a");
        assert_eq!(late_changes(&mut follower).await, listed);
        assert_eq!(anchor.domain_dump().await, follower.domain_dump().await);

        // Once the editor learns of the narrowing it continues with a fresh writer, which the
        // write rules judge at the new level.
        editor.pull(&mut anchor).await;
        assert_eq!(
            retirement(&mut editor, demoted).await,
            Some(WriterRetirement::Narrowed)
        );
        editor
            .exec("UPDATE project_tasks SET title = 'Denied' WHERE id = 'task-a'")
            .await;
        let report = editor.seal_rotating().await.unwrap();
        assert_ne!(editor.writer(), demoted);
        assert_eq!((report.changes, report.denied_changes), (0, 1));
        anchor.pull(&mut editor).await;
        follower.pull(&mut anchor).await;
        for replica in [&mut anchor, &mut follower] {
            assert_eq!(titles(replica).await, vec!["task-a:Edited"]);
        }

        // Resolving the late changes at the narrowing revision clears them everywhere.
        anchor
            .sequence(Entry::ResolveLate(ResolveLate {
                removal_revision: narrowed,
                rows: vec![LateRow {
                    table: TASKS_TABLE,
                    row: RowKey::new("task-a").unwrap(),
                    resolution: LateResolution::Restore,
                }],
            }))
            .await
            .unwrap()
            .unwrap();
        anchor.apply_all().await.unwrap();
        follower.pull(&mut anchor).await;
        for replica in [&mut anchor, &mut follower] {
            assert!(late_changes(replica).await.is_empty());
        }
        assert_eq!(anchor.domain_dump().await, follower.domain_dump().await);
    });
}

#[test]
fn a_fresh_writer_stamping_a_revision_before_its_floor_is_cut_on_every_replica() {
    block_on(async {
        let (mut anchor, holder, mut editor, mut follower) = edited().await;
        let owner = anchor_device_key(&person());
        let demoted = editor.writer();
        let before = view(&mut anchor).await.revision;
        let commenting = AccessLevel::CanComment.capabilities();
        propose(
            &mut anchor,
            &owner,
            access(&holder.public_key(), commenting),
        )
        .await
        .unwrap();
        follower.pull(&mut anchor).await;
        editor.pull(&mut anchor).await;
        editor
            .exec("UPDATE project_tasks SET title = 'Denied' WHERE id = 'task-a'")
            .await;
        editor.seal_rotating().await.unwrap();
        let fresh = editor.writer();
        assert_ne!(fresh, demoted);
        assert!(!editor.own_ops().await.is_empty());
        anchor.pull(&mut editor).await;
        follower.pull(&mut anchor).await;
        for replica in [&mut anchor, &mut follower] {
            assert_eq!(retirement(replica, fresh).await, None);
        }

        // A modified client signs a rename with the fresh writer at the revision the person
        // still held editing at. The owner installation that never shares seals the rename.
        let mut source = Replica::new(4, SALT).await;
        source.pull(&mut anchor).await;
        source
            .exec("UPDATE project_tasks SET title = 'Forged' WHERE id = 'task-a'")
            .await;
        source.seal().await.unwrap();
        let rename = sealed_change(&mut source, TASKS_TABLE, "task-a", ChangeAction::Write).await;
        let forged = forge(&mut editor, Content::Changes(vec![rename]), before).await;
        for replica in [&mut anchor, &mut follower] {
            replica.receive(std::slice::from_ref(&forged)).await;
            replica.apply_all().await.unwrap();
            assert_eq!(titles(replica).await, vec!["task-a:Edited"]);
            assert_eq!(
                retirement(replica, fresh).await,
                Some(WriterRetirement::Narrowed)
            );
        }
        assert_eq!(
            late_changes(&mut anchor).await,
            late_changes(&mut follower).await
        );
        assert_eq!(anchor.domain_dump().await, follower.domain_dump().await);
    });
}

#[test]
fn an_operation_held_for_a_newer_manifest_is_never_cut_by_the_floor() {
    block_on(async {
        let (mut anchor, holder, mut editor, mut follower) = edited().await;
        let owner = anchor_device_key(&person());
        let before = view(&mut anchor).await.revision;
        let commenting = AccessLevel::CanComment.capabilities();
        propose(
            &mut anchor,
            &owner,
            access(&holder.public_key(), commenting),
        )
        .await
        .unwrap();
        follower.pull(&mut anchor).await;
        editor.pull(&mut anchor).await;
        editor
            .exec("UPDATE project_tasks SET title = 'Denied' WHERE id = 'task-a'")
            .await;
        editor.seal_rotating().await.unwrap();
        let fresh = editor.writer();
        anchor.pull(&mut editor).await;
        follower.pull(&mut anchor).await;

        // An update this build cannot read claims a revision before the fresh writer's floor;
        // only a build that reads it may judge it, so storing it cuts nothing.
        let mut source = Replica::new(4, SALT).await;
        source.pull(&mut anchor).await;
        source
            .exec("UPDATE project_tasks SET title = 'Newer' WHERE id = 'task-a'")
            .await;
        source.seal().await.unwrap();
        let rename = sealed_change(&mut source, TASKS_TABLE, "task-a", ChangeAction::Write).await;
        let sealed = forge(&mut editor, Content::Changes(vec![rename]), before).await;
        let mut operation = Envelope::decode(&sealed).unwrap().operation().unwrap();
        operation.header.manifest_version += 1;
        let newer = operation.seal(&editor.identity.key).unwrap().into_bytes();
        for replica in [&mut anchor, &mut follower] {
            replica.receive(std::slice::from_ref(&newer)).await;
            replica.apply_all().await.unwrap();
            assert_eq!(titles(replica).await, vec!["task-a:Edited"]);
            assert_eq!(retirement(replica, fresh).await, None);
            assert!(late_changes(replica).await.is_empty());
        }
    });
}

/// The operations `replica` stores for `writer`.
async fn stored(replica: &mut Replica, writer: WriterId) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM sync_ops WHERE writer_id = ?")
        .bind(writer.as_bytes().as_slice())
        .fetch_one(&mut replica.conn)
        .await
        .unwrap()
}

#[test]
fn a_narrowed_device_keeps_every_own_edit_past_the_excluded_bound() {
    block_on(async {
        let (mut anchor, holder, mut editor, _) = edited().await;
        let owner = anchor_device_key(&person());
        let demoted = editor.writer();
        let viewing = AccessLevel::CanView.capabilities();
        propose(&mut anchor, &owner, access(&holder.public_key(), viewing))
            .await
            .unwrap();

        // The editor seals past the bound other replicas keep before it learns the narrowing.
        for write in 0..=MAX_EXCLUDED_PER_WRITER {
            editor
                .exec(&format!(
                    "UPDATE project_tasks SET title = 'Late {write}' WHERE id = 'task-a'"
                ))
                .await;
            assert_eq!(editor.seal().await.unwrap().sealed_ops, 1);
        }
        let sealed = stored(&mut editor, demoted).await;
        assert!(sealed > i64::try_from(MAX_EXCLUDED_PER_WRITER).unwrap());
        editor.pull(&mut anchor).await;
        assert_eq!(
            retirement(&mut editor, demoted).await,
            Some(WriterRetirement::Narrowed)
        );
        assert_eq!(stored(&mut editor, demoted).await, sealed);
        let listed = late_changes(&mut editor).await;
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].row_key, "task-a");
    });
}

#[test]
fn an_end_date_ends_the_writer_and_nothing_it_seals_later_applies() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        anchor.identity.keys = Some(TestKeys::new(anchor_device_key(&person())));
        anchor
            .exec(&format!(
                "{}{}",
                project_sql(),
                task_sql("task-a", "First", 1)
            ))
            .await;
        anchor.seal().await.unwrap();
        let owner = anchor_device_key(&person());
        let holder = guest(0x82);
        let ends = anchor.now_ms + HOUR_MS;
        propose(
            &mut anchor,
            &owner,
            admit(
                &holder.public_key(),
                AccessLevel::CanEdit.capabilities(),
                Some(i64::try_from(ends).unwrap()),
            ),
        )
        .await
        .unwrap();
        let device = "guest-ends.desktop";
        join(&mut anchor, &holder, device, 1).await;
        let mut editor = Replica::new(1, SALT).await;
        editor.act_as(&holder, [0x82; 32], &device_named(device));
        editor.pull(&mut anchor).await;
        let writer = editor.writer();
        assert_eq!(end_expired(&mut anchor, ends).await.unwrap().len(), 1);
        let mut follower = Replica::new(2, SALT).await;
        follower.pull(&mut anchor).await;

        // The editor never learns its access ended and keeps editing.
        editor
            .exec("UPDATE project_tasks SET title = 'Ended' WHERE id = 'task-a'")
            .await;
        assert_eq!(editor.seal().await.unwrap().changes, 1);
        anchor.pull(&mut editor).await;
        follower.pull(&mut editor).await;
        for replica in [&mut anchor, &mut follower] {
            assert_eq!(titles(replica).await, vec!["task-a:First"]);
            assert_eq!(
                retirement(replica, writer).await,
                Some(WriterRetirement::Removed)
            );
        }
        assert_eq!(anchor.domain_dump().await, follower.domain_dump().await);
    });
}

/// Stores what `from` holds of `space` on `to` and applies it there.
async fn pull_space(to: &mut Replica, from: &mut Replica, space: SpaceId) {
    let (home, from_home) = (to.ctx.space, from.ctx.space);
    to.enter(space);
    from.enter(space);
    to.pull(from).await;
    to.enter(home);
    from.enter(from_home);
}

/// A narrowing in the parent mirrored into an inheriting child cuts the narrowed person's
/// writer in the child too: what it seals there past the cutoff applies nowhere and is the
/// same late change on every replica.
#[test]
fn a_mirrored_narrowing_cuts_the_persons_writer_in_the_child_space() {
    block_on(async {
        let mut anchor = Replica::anchor(0, SALT).await;
        let owner = anchor_device_key(&person());
        let mut child = inheriting_child(&mut anchor, 69).await;
        let space = child.ctx.space;
        anchor.apply_all().await.unwrap();
        let editing = AccessLevel::CanEdit.capabilities();
        let (holder, mut editor) = member(&mut anchor, 0x83, 1, editing).await;
        let label = format!("guest-{}.desktop", 0x83);
        let device = device_named(&label);
        assert_eq!(mirror(&mut anchor, &mut child).await.unwrap().len(), 1);
        let holder_device = device_key(&holder, 1);
        propose_in_child(
            &mut anchor,
            &mut child,
            &holder_device,
            person_device(&holder, &label, 1),
        )
        .await
        .unwrap();
        anchor.hold(
            child.ctx.clone(),
            Identity::new([0x84; 32], &owner, ANCHOR_DEVICE_ID, None),
        );
        // The anchor restates the bound task in the child before anyone edits it there.
        let home = anchor.ctx.space;
        anchor.enter(space);
        let restated = anchor.seal().await.unwrap();
        assert!(restated.changes >= 2, "{restated:?}");
        anchor.enter(home);
        child
            .install_on(
                &mut editor,
                Identity::new([0x85; 32], &holder_device, &device, None),
            )
            .await;
        let mut follower = Replica::new(2, SALT).await;
        follower.pull(&mut anchor).await;
        child
            .install_on(
                &mut follower,
                Identity::new([0x86; 32], &device_key(&person(), 2), &device_id(2), None),
            )
            .await;
        pull_space(&mut editor, &mut anchor, space).await;

        // The editor renames the task in the child, then keeps editing after the narrowing it
        // never learns of.
        editor.enter(space);
        let writer = editor.writer();
        editor
            .exec("UPDATE project_tasks SET title = 'Edited' WHERE id = 'task-a'")
            .await;
        assert_eq!(editor.seal().await.unwrap().changes, 1);
        pull_space(&mut anchor, &mut editor, space).await;
        let viewing = AccessLevel::CanView.capabilities();
        propose(&mut anchor, &owner, access(&holder.public_key(), viewing))
            .await
            .unwrap();
        assert_eq!(mirror(&mut anchor, &mut child).await.unwrap().len(), 1);
        editor
            .exec("UPDATE project_tasks SET title = 'Hostile' WHERE id = 'task-a'")
            .await;
        assert_eq!(editor.seal().await.unwrap().changes, 1);
        pull_space(&mut anchor, &mut editor, space).await;
        follower.pull(&mut anchor).await;
        pull_space(&mut follower, &mut anchor, space).await;

        let mut listed = None;
        for replica in [&mut anchor, &mut follower] {
            assert_eq!(titles(replica).await, vec!["task-a:Edited"]);
            replica.enter(space);
            assert_eq!(
                retirement(replica, writer).await,
                Some(WriterRetirement::Narrowed)
            );
            let late = late_changes(replica).await;
            assert_eq!(late.len(), 1, "replica {}", replica.index);
            assert_eq!(late[0].row_key, "task-a");
            assert_eq!(listed.get_or_insert_with(|| late.clone()), &late);
            replica.check_invariants().await;
        }
        assert_eq!(anchor.domain_dump().await, follower.domain_dump().await);
    });
}
