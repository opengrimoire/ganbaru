//! Scope binds: the anchor sequences a child space or scope bind with cutoffs, a taken scope is
//! rejected, every replica re-homes the rows under the root at the cutoffs whatever order it met
//! the bind and later operations in, a local edit past its cutoff is captured again for the
//! bound space, an operation whose writer knew the bind is held while an honest one applies, the
//! bound space's operations wait until the bind applies, and conflicting, superseded, or invalid
//! binds settle the same way on every replica.

use ganbaru_sync_contracts::{
    AccessLevel, AdminKeyPair, Change, ChangeAction, ChildSpace, DeviceRole, Digest32, Entry,
    Envelope, GroupValue, Handover, Header, HlcClock, Operation, Proposal, ProposalRejection,
    RowKey, ScopeBind, ScopeKind, ScopeRoot, SpaceId, SpaceKind, SpaceMembership, TableId,
    VersionVector, sign_charter, sign_proposal,
};

use super::authorization::head;
use super::block_on;
use super::checkpoint::{merge_state_in, try_build};
use super::containment::{acting, next_op, receive};
use super::people::{admit, device_named, guest, join, propose, stop_sharing};
use super::projects::{PROJECT, project_sql, task_sql};
use super::replica::{
    Replica, anchor_device_key, device_admin, person, quoted, rank, test_charter,
};
use super::seal_firewall::{Shared, project_b_sql, row_space, sealed_create};
use super::space_keys::TestKeys;
use crate::manifest::vault::{chat, notes, projects};
use crate::merge;
use crate::{SpaceContext, SyncError};

const TASK: &str = "task-a";
/// When the fixture rows were created.
const CREATED: &str = "2027-01-01T00:00:00.000Z";
/// A task another person created.
const GUEST_TASK: &str = "task-g";
/// A message in an agent's name.
pub(super) const MESSAGE: &str = "item-a";
const AGENT: &str = "agent-1";

/// SQL for a conversation of [`PROJECT`] holding [`MESSAGE`] in [`AGENT`]'s name.
pub(super) fn agent_message_sql() -> String {
    let created = quoted(CREATED);
    format!(
        "INSERT INTO chat_participants
            (id, participant_kind, display_name, created_at, updated_at)
         VALUES ('{AGENT}', 'ai_agent', 'Agent', {created}, {created});
         INSERT INTO chat_conversations
            (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         VALUES ('conversation-a', '{PROJECT}', 'channel', {created}, {created}, {created});
         INSERT INTO chat_conversation_items (id, conversation_id, item_kind, order_key, created_at)
         VALUES ('{MESSAGE}', 'conversation-a', 'message', {order}, {created});
         INSERT INTO chat_communication_messages
            (item_id, author_participant_id, created_at, author_label_snapshot)
         VALUES ('{MESSAGE}', '{AGENT}', {created}, 'Agent');",
        order = quoted(&rank(1)),
    )
}

fn root(key: &str) -> ScopeRoot {
    ScopeRoot {
        kind: ScopeKind::Project,
        key: RowKey::new(key).unwrap(),
    }
}

/// The child space entry that binds [`PROJECT`] to `shared`.
pub(super) fn child_entry(shared: &Shared) -> Entry {
    Entry::ChildSpace(ChildSpace {
        charter_digest: shared.charter,
        space: shared.ctx.space,
        root: root(PROJECT),
        membership: SpaceMembership::Explicit,
    })
}

/// `bytes` as SQLite's `hex()` spells them.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

async fn title(replica: &mut Replica) -> Option<String> {
    replica
        .scalar_text(&format!(
            "SELECT title FROM project_tasks WHERE id = '{TASK}'"
        ))
        .await
}

pub(super) async fn rename(replica: &mut Replica, title: &str) {
    replica
        .exec(&format!(
            "UPDATE project_tasks SET title = '{title}' WHERE id = '{TASK}'"
        ))
        .await;
    let report = replica.seal().await.unwrap();
    assert!(report.invalid_rows.is_empty(), "{report:?}");
}

/// An anchor that sealed [`PROJECT`] with [`TASK`] into the personal space, and members that
/// pulled it.
pub(super) async fn vault(salt: u64, members: usize) -> (Replica, Vec<Replica>) {
    let mut anchor = Replica::anchor(0, salt).await;
    anchor
        .exec(&format!("{}{}", project_sql(), task_sql(TASK, "Write", 1)))
        .await;
    anchor.seal().await.unwrap();
    let mut replicas = Vec::with_capacity(members);
    for index in 1..=members {
        let mut member = Replica::new(index, salt).await;
        member.pull(&mut anchor).await;
        assert_eq!(title(&mut member).await.as_deref(), Some("Write"));
        replicas.push(member);
    }
    (anchor, replicas)
}

#[test]
fn bind_rejects_a_taken_root_a_bound_space_and_the_log_space() {
    block_on(async {
        let (mut anchor, _) = vault(201, 0).await;
        anchor.exec(&project_b_sql()).await;
        anchor.seal().await.unwrap();
        let shared = Shared::found(&mut anchor, PROJECT, 201).await;
        anchor
            .sequence(child_entry(&shared))
            .await
            .unwrap()
            .unwrap();
        let other = SpaceId::from_bytes([9; 16]);
        let personal = anchor.ctx.space;
        let cases = [
            ("bound root", other, PROJECT),
            ("bound space", shared.ctx.space, "project-b"),
            ("own space", personal, "project-b"),
        ];
        for (case, space, key) in cases {
            let entry = Entry::ScopeBind(ScopeBind {
                space,
                root: root(key),
            });
            assert_eq!(
                anchor.sequence(entry).await.unwrap(),
                Err(ProposalRejection::ScopeTaken),
                "{case}"
            );
        }
        let other_root = Entry::ScopeBind(ScopeBind {
            space: other,
            root: root("project-b"),
        });
        anchor.sequence(other_root).await.unwrap().unwrap();
    });
}

#[test]
fn bind_rehomes_rows_at_their_cutoffs_in_either_order_and_recaptures_late_local_edits() {
    block_on(async {
        let (mut anchor, mut members) = vault(202, 2).await;
        let [mut editor, mut late] = <[Replica; 2]>::try_from(members.split_off(0)).ok().unwrap();
        let mut child = Shared::found(&mut editor, PROJECT, 202).await;
        rename(&mut editor, "Early").await;
        anchor.pull(&mut editor).await;
        let shared = Shared::found(&mut anchor, PROJECT, 202).await;
        assert_eq!(shared.ctx.space, child.ctx.space);
        anchor
            .sequence(child_entry(&shared))
            .await
            .unwrap()
            .unwrap();
        anchor.apply_all().await.unwrap();
        assert_eq!(
            row_space(&mut anchor, projects::TASKS_TABLE, TASK).await,
            Some(shared.ctx.space)
        );

        // The editor renames again before it meets the bind: past its cutoff.
        rename(&mut editor, "Late").await;
        late.pull(&mut editor).await;
        assert_eq!(title(&mut late).await.as_deref(), Some("Late"));
        anchor.pull(&mut editor).await;
        late.pull(&mut anchor).await;
        editor.pull(&mut anchor).await;

        for replica in [&mut anchor, &mut late] {
            assert_eq!(title(replica).await.as_deref(), Some("Early"));
        }
        for replica in [&mut anchor, &mut late, &mut editor] {
            for (table, key) in [
                (projects::TASKS_TABLE, TASK),
                (projects::PROJECTS_TABLE, PROJECT),
            ] {
                assert_eq!(
                    row_space(replica, table, key).await,
                    Some(shared.ctx.space),
                    "replica {} {key}",
                    replica.index
                );
            }
        }
        assert_eq!(anchor.full_derivation().await, late.full_derivation().await);

        // The editor keeps its late edit, held for the bound space until its baseline restates
        // the task, as `baseline_converges_the_sharers_other_device_and_keeps_its_offline_edit`
        // follows through.
        assert_eq!(title(&mut editor).await.as_deref(), Some("Late"));
        let captured = format!("SELECT COUNT(*) FROM sync_capture WHERE row_key = '{TASK}'");
        assert_eq!(editor.count(&captured).await, 1);
        let sealed = child.seal(&mut editor).await;
        assert!(sealed.invalid_rows.is_empty(), "{sealed:?}");
        assert_eq!(sealed.changes, 0, "{sealed:?}");
        assert!(sealed.baseline_rows >= 1, "{sealed:?}");
        assert_eq!(editor.count(&captured).await, 1);
        assert_eq!(title(&mut editor).await.as_deref(), Some("Late"));
    });
}

#[test]
fn bind_holds_an_operation_whose_writer_knew_the_bind() {
    block_on(async {
        let (mut anchor, mut members) = vault(203, 1).await;
        let mut member = members.remove(0);
        rename(&mut member, "Early").await;
        anchor.pull(&mut member).await;
        let shared = Shared::found(&mut anchor, PROJECT, 203).await;
        let revision = anchor
            .sequence(child_entry(&shared))
            .await
            .unwrap()
            .unwrap();
        anchor.apply_all().await.unwrap();
        member.pull(&mut anchor).await;
        let personal = anchor.ctx.clone();
        let task = sealed_create(&mut anchor, &personal, projects::TASKS_TABLE, TASK).await;
        let change = acting(&anchor, task, ChangeAction::Tombstone);
        let last = member.own_ops().await.pop();
        let bytes = match last {
            Some(last) => {
                let envelope = Envelope::decode(&last).unwrap();
                let previous = envelope.operation().unwrap();
                Operation {
                    space: previous.space,
                    writer: previous.writer,
                    seq: previous.seq + 1,
                    previous_hash: envelope.hash(),
                    header: Header {
                        clock: HlcClock::new(previous.header.clock).tick(member.now_ms + 1),
                        manifest_version: previous.header.manifest_version,
                        authorization_revision: revision,
                        key_epoch: 0,
                        group_continues: false,
                        dependencies: Vec::new(),
                    },
                    content: ganbaru_sync_contracts::Content::Changes(vec![change]),
                }
                .seal(&member.identity.key)
                .unwrap()
                .into_bytes()
            }
            None => panic!("the member sealed its first operation"),
        };
        let report = receive(&mut anchor, &personal, &[bytes]).await;
        assert_eq!(report.applied, 0, "{report:?}");
        assert!(report.held >= 1, "{report:?}");
        assert_eq!(title(&mut anchor).await.as_deref(), Some("Early"));
    });
}

#[test]
fn bind_space_operations_wait_until_the_bind_applies() {
    block_on(async {
        let (mut anchor, _) = vault(204, 0).await;
        let mut shared = Shared::found(&mut anchor, PROJECT, 204).await;
        let mut receiver = anchor.clone_device().await;
        shared.enroll(&mut anchor, 1, 7).await;
        let ops = anchor
            .engine
            .ops_after(
                &mut anchor.conn,
                &shared.ctx,
                &VersionVector::new(),
                1024 * 1024,
            )
            .await
            .unwrap()
            .ops;
        let report = receive(&mut receiver, &shared.ctx, &ops).await;
        assert_eq!(report.applied, 0, "{report:?}");
        let mut anchor = receiver;
        let waiting = |space: SpaceId| {
            format!(
                "SELECT COUNT(*) FROM sync_ops WHERE hex(space_id) = '{}' AND state = 'waiting'",
                hex(space.as_bytes())
            )
        };
        let scope = format!("SELECT state FROM sync_scopes WHERE root_key = '{PROJECT}'");
        let stored = anchor.count(&waiting(shared.ctx.space)).await;
        assert!(stored > 0, "the space's log holds operations to apply");
        let report = anchor
            .engine
            .apply(&mut anchor.conn, &shared.ctx, None, anchor.now_ms)
            .await
            .unwrap();
        assert_eq!(report.applied, 0, "{report:?}");
        assert_eq!(anchor.count(&waiting(shared.ctx.space)).await, stored);

        anchor
            .sequence(child_entry(&shared))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(anchor.scalar_text(&scope).await.as_deref(), Some("pending"));
        let report = anchor
            .engine
            .apply(&mut anchor.conn, &shared.ctx, None, anchor.now_ms)
            .await
            .unwrap();
        assert_eq!(report.applied, 0, "{report:?}");

        anchor.apply_all().await.unwrap();
        assert_eq!(anchor.scalar_text(&scope).await.as_deref(), Some("active"));
        let report = anchor
            .engine
            .apply(&mut anchor.conn, &shared.ctx, None, anchor.now_ms)
            .await
            .unwrap();
        assert!(report.applied > 0, "{report:?}");
        assert_eq!(anchor.count(&waiting(shared.ctx.space)).await, 0);
    });
}

/// [`vault`] with `project-b` and its task `task-b` sealed into the personal space too.
async fn vault_with_second_project(salt: u64, members: usize) -> (Replica, Vec<Replica>) {
    let (mut anchor, mut replicas) = vault(salt, members).await;
    anchor.exec(&project_b_sql()).await;
    anchor.seal().await.unwrap();
    for member in &mut replicas {
        member.pull(&mut anchor).await;
    }
    (anchor, replicas)
}

async fn folder_parent(replica: &mut Replica, folder: &str) -> Option<String> {
    replica
        .scalar_text(&format!(
            "SELECT parent_folder_id FROM notes_folders WHERE id = '{folder}'"
        ))
        .await
}

#[test]
fn bind_judges_a_concurrent_move_into_the_subtree_alike_in_either_arrival_order() {
    block_on(async {
        let (mut anchor, mut members) = vault(205, 2).await;
        anchor
            .exec(&format!(
                "INSERT INTO notes_folders (id, project_id, name) VALUES
                    ('folder-root', '{PROJECT}', 'Bound'), ('folder-b', '{PROJECT}', 'Moved')"
            ))
            .await;
        anchor.seal().await.unwrap();
        let bound = 0x55;
        let mut other = None;
        for replica in std::iter::once(&mut anchor).chain(members.iter_mut()) {
            other = Some(shared_space(replica, bound).await);
        }
        let other = other.unwrap();
        let [mut mover, mut early] = <[Replica; 2]>::try_from(members.split_off(0)).ok().unwrap();
        mover.pull(&mut anchor).await;
        early.pull(&mut anchor).await;
        let entry = Entry::ScopeBind(ScopeBind {
            space: other,
            root: ScopeRoot {
                kind: ScopeKind::NotesFolder,
                key: RowKey::new("folder-root").unwrap(),
            },
        });
        anchor.sequence(entry).await.unwrap().unwrap();
        anchor.apply_all().await.unwrap();
        assert_eq!(
            row_space(&mut anchor, notes::FOLDERS_TABLE, "folder-root").await,
            Some(other)
        );

        // The mover moves `folder-b` under the bound root before it meets the bind.
        mover
            .exec("UPDATE notes_folders SET parent_folder_id = 'folder-root' WHERE id = 'folder-b'")
            .await;
        let report = mover.seal().await.unwrap();
        assert!(report.invalid_rows.is_empty(), "{report:?}");
        // `early` meets the move before the bind, the anchor after it.
        early.pull(&mut mover).await;
        assert_eq!(
            folder_parent(&mut early, "folder-b").await.as_deref(),
            Some("folder-root")
        );
        anchor.pull(&mut mover).await;
        early.pull(&mut anchor).await;

        assert_eq!(
            anchor.full_derivation().await,
            early.full_derivation().await
        );
        let anchored = row_space(&mut anchor, notes::FOLDERS_TABLE, "folder-b").await;
        assert_eq!(
            row_space(&mut early, notes::FOLDERS_TABLE, "folder-b").await,
            anchored
        );
        assert_eq!(
            folder_parent(&mut anchor, "folder-b").await,
            folder_parent(&mut early, "folder-b").await
        );
        // The folder lived outside the root at the cutoffs, so the bind leaves it where it was.
        assert_eq!(anchored, Some(anchor.ctx.space));
    });
}

#[test]
fn bind_applies_an_honest_operation_of_a_writer_that_knew_the_bind() {
    block_on(async {
        let (mut anchor, mut members) = vault_with_second_project(206, 1).await;
        let mut member = members.remove(0);
        let shared = Shared::found(&mut anchor, PROJECT, 206).await;
        anchor
            .sequence(child_entry(&shared))
            .await
            .unwrap()
            .unwrap();
        anchor.apply_all().await.unwrap();
        member.pull(&mut anchor).await;

        member
            .exec("UPDATE project_tasks SET title = 'Planned' WHERE id = 'task-b'")
            .await;
        let report = member.seal().await.unwrap();
        assert!(report.invalid_rows.is_empty(), "{report:?}");
        anchor.pull(&mut member).await;
        let held = "SELECT COUNT(*) FROM sync_ops WHERE state = 'held'";
        assert_eq!(anchor.count(held).await, 0);
        assert_eq!(
            anchor
                .scalar_text("SELECT title FROM project_tasks WHERE id = 'task-b'")
                .await
                .as_deref(),
            Some("Planned")
        );
        assert_eq!(
            anchor.full_derivation().await,
            member.full_derivation().await
        );
    });
}

#[test]
fn bind_refuses_a_root_outside_the_log_space_and_a_charter_that_does_not_match() {
    block_on(async {
        let (mut anchor, _) = vault_with_second_project(207, 0).await;
        let shared = Shared::found(&mut anchor, PROJECT, 207).await;
        let other = SpaceId::from_bytes([9; 16]);
        let missing = Entry::ScopeBind(ScopeBind {
            space: other,
            root: root("missing"),
        });
        assert_eq!(
            anchor.sequence(missing).await.unwrap(),
            Err(ProposalRejection::WrongSpace)
        );
        let forged = Entry::ChildSpace(ChildSpace {
            charter_digest: [7; 32],
            space: shared.ctx.space,
            root: root(PROJECT),
            membership: SpaceMembership::Explicit,
        });
        assert_eq!(
            anchor.sequence(forged).await.unwrap(),
            Err(ProposalRejection::Malformed)
        );
        let moved_root = Entry::ChildSpace(ChildSpace {
            charter_digest: shared.charter,
            space: shared.ctx.space,
            root: root("project-b"),
            membership: SpaceMembership::Explicit,
        });
        assert_eq!(
            anchor.sequence(moved_root).await.unwrap(),
            Err(ProposalRejection::Malformed)
        );
        anchor
            .sequence(child_entry(&shared))
            .await
            .unwrap()
            .unwrap();
    });
}

#[test]
fn bind_scope_bind_records_no_parent_for_the_space_it_names() {
    block_on(async {
        let (mut anchor, _) = vault_with_second_project(208, 0).await;
        let other = SpaceId::from_bytes([9; 16]);
        let entry = Entry::ScopeBind(ScopeBind {
            space: other,
            root: root("project-b"),
        });
        anchor.sequence(entry).await.unwrap().unwrap();
        let recorded = format!(
            "SELECT COUNT(*) FROM sync_spaces WHERE hex(space_id) = '{}'",
            hex(other.as_bytes())
        );
        assert_eq!(anchor.count(&recorded).await, 0);
        let bound = "SELECT COUNT(*) FROM sync_binds WHERE charter_digest IS NULL";
        assert_eq!(anchor.count(bound).await, 1);
    });
}

#[test]
fn bind_waits_for_a_held_operation_through_its_cutoffs_that_may_still_apply() {
    block_on(async {
        let (mut anchor, _) = vault(209, 0).await;
        let shared = Shared::found(&mut anchor, PROJECT, 209).await;
        anchor
            .sequence(child_entry(&shared))
            .await
            .unwrap()
            .unwrap();
        let scope = format!("SELECT state FROM sync_scopes WHERE root_key = '{PROJECT}'");
        let first = format!(
            "hex(space_id) = '{}' AND seq = 1
                AND writer_id IN (SELECT writer_id FROM sync_bind_cutoffs)",
            hex(anchor.ctx.space.as_bytes())
        );
        for reason in ["newer_format", "newer_manifest"] {
            anchor
                .exec(&format!(
                    "UPDATE sync_ops SET state = 'held', hold_reason = '{reason}' WHERE {first}"
                ))
                .await;
            anchor.apply_all().await.unwrap();
            assert_eq!(
                anchor.scalar_text(&scope).await.as_deref(),
                Some("pending"),
                "{reason}"
            );
            assert_eq!(
                anchor
                    .scalar_text("SELECT outcome FROM sync_binds")
                    .await
                    .as_deref(),
                Some("pending"),
                "{reason}"
            );
            anchor
                .exec(&format!(
                    "UPDATE sync_ops SET state = 'applied', hold_reason = NULL WHERE {first}"
                ))
                .await;
        }
        anchor.apply_all().await.unwrap();
        assert_eq!(anchor.scalar_text(&scope).await.as_deref(), Some("active"));
    });
}

/// Records a shared space under the personal space of `replica`.
async fn shared_space(replica: &mut Replica, byte: u8) -> SpaceId {
    let space = SpaceId::from_bytes([byte; 16]);
    replica
        .exec(&format!(
            "INSERT INTO sync_spaces (space_id, vault_id, kind, parent_space_id, created_at_ms)
             SELECT X'{}', vault_id, 'shared', space_id, 1 FROM sync_spaces
             WHERE hex(space_id) = '{}'",
            hex(space.as_bytes()),
            hex(replica.ctx.space.as_bytes())
        ))
        .await;
    space
}

/// Records a pending bind of `log` that binds project `key` to `child`.
async fn pending_bind(
    replica: &mut Replica,
    log: SpaceId,
    revision: u64,
    child: SpaceId,
    key: &str,
) {
    replica
        .exec(&format!(
            "INSERT INTO sync_binds (space_id, revision, child_space_id, scope_kind, root_key)
             VALUES (X'{}', {revision}, X'{}', 'project', '{key}')",
            hex(log.as_bytes()),
            hex(child.as_bytes())
        ))
        .await;
}

/// The pending scopes as `root:space` pairs in root order, or `None` when there are none.
async fn pending_scopes(replica: &mut Replica) -> Option<String> {
    replica
        .scalar_text(
            "SELECT group_concat(root_key || ':' || hex(space_id), ' ') FROM (
                SELECT root_key, space_id FROM sync_scopes WHERE state = 'pending'
                ORDER BY root_key)",
        )
        .await
        .filter(|scopes| !scopes.is_empty())
}

#[test]
fn bind_pending_scopes_go_to_the_lowest_log_and_revision_and_leave_with_superseded_binds() {
    block_on(async {
        let (mut replica, _) = vault(210, 0).await;
        let low = shared_space(&mut replica, 0x10).await;
        let high = shared_space(&mut replica, 0x20).await;
        let first = shared_space(&mut replica, 0x30).await;
        let second = shared_space(&mut replica, 0x40).await;
        // One root named by two logs, and one bound space named by two roots of one log.
        pending_bind(&mut replica, high, 1, first, "root-x").await;
        pending_bind(&mut replica, low, 2, second, "root-x").await;
        pending_bind(&mut replica, high, 2, second, "root-y").await;
        pending_bind(&mut replica, high, 3, second, "root-z").await;
        crate::bind::refresh_scopes(&mut replica.conn)
            .await
            .unwrap();
        let expected = format!("root-x:{}", hex(second.as_bytes()));
        assert_eq!(pending_scopes(&mut replica).await, Some(expected));

        // A superseded chain drops the holder, and its pending scope goes with it.
        replica
            .exec(&format!(
                "DELETE FROM sync_binds WHERE hex(space_id) = '{}'",
                hex(low.as_bytes())
            ))
            .await;
        crate::bind::refresh_scopes(&mut replica.conn)
            .await
            .unwrap();
        let expected = format!(
            "root-x:{} root-y:{}",
            hex(first.as_bytes()),
            hex(second.as_bytes())
        );
        assert_eq!(pending_scopes(&mut replica).await, Some(expected));
        replica.exec("DELETE FROM sync_binds").await;
        crate::bind::refresh_scopes(&mut replica.conn)
            .await
            .unwrap();
        assert_eq!(pending_scopes(&mut replica).await, None);
    });
}

#[test]
fn bind_settle_voids_a_bind_of_a_taken_root_or_a_root_outside_the_log_space() {
    block_on(async {
        let (mut replica, _) = vault_with_second_project(211, 0).await;
        let personal = replica.ctx.clone();
        let taken = shared_space(&mut replica, 0x10).await;
        let elsewhere = shared_space(&mut replica, 0x20).await;
        let fresh = shared_space(&mut replica, 0x30).await;
        replica
            .exec(&format!(
                "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
                 VALUES ('project', 'project-b', X'{}', 'active', 1)",
                hex(taken.as_bytes())
            ))
            .await;
        pending_bind(&mut replica, personal.space, 1, elsewhere, "project-b").await;
        pending_bind(&mut replica, personal.space, 2, fresh, "missing").await;
        crate::bind::refresh_scopes(&mut replica.conn)
            .await
            .unwrap();

        let mut batch = crate::merge::Batch::load(&mut replica.conn, personal.space)
            .await
            .unwrap();
        let settled = crate::bind::settle(
            &replica.engine,
            &mut replica.conn,
            &personal,
            &mut batch,
            replica.now_ms,
        )
        .await
        .unwrap();
        assert!(settled);
        let outcomes = "SELECT group_concat(outcome, ' ') FROM (SELECT outcome FROM sync_binds ORDER BY revision)";
        assert_eq!(
            replica.scalar_text(outcomes).await.as_deref(),
            Some("void void")
        );
        assert_eq!(pending_scopes(&mut replica).await, None);
        let active = "SELECT COUNT(*) FROM sync_scopes WHERE state = 'active'";
        assert_eq!(replica.count(active).await, 1);
    });
}

async fn suspended(replica: &mut Replica, space: SpaceId) -> bool {
    replica
        .engine
        .space_suspended(&mut replica.conn, space)
        .await
        .unwrap()
}

#[test]
fn bind_superseded_after_it_applied_closes_the_bound_space_and_its_descendants() {
    block_on(async {
        let mut replica = Replica::new(0, 212).await;
        let personal = replica.ctx.clone();
        let mut shared = Shared::found(&mut replica, PROJECT, 212).await;
        shared.root(&mut replica, PROJECT, "active").await;
        replica
            .exec(&format!("{}{}", project_sql(), task_sql(TASK, "Write", 1)))
            .await;
        replica.seal().await.unwrap();
        let nested = SpaceId::from_bytes([0x51; 16]);
        replica
            .exec(&format!(
                "INSERT INTO sync_spaces (space_id, vault_id, kind, parent_space_id, created_at_ms)
                 SELECT X'{}', vault_id, 'shared', space_id, 1 FROM sync_spaces
                 WHERE hex(space_id) = '{}'",
                hex(nested.as_bytes()),
                hex(shared.ctx.space.as_bytes())
            ))
            .await;
        // An applied bind the personal chain does not order, as a dropped chain leaves it.
        replica
            .exec(&format!(
                "INSERT INTO sync_binds
                     (space_id, revision, child_space_id, scope_kind, root_key, outcome)
                 VALUES (X'{}', 7, X'{}', 'project', '{PROJECT}', 'applied')",
                hex(personal.space.as_bytes()),
                hex(shared.ctx.space.as_bytes())
            ))
            .await;
        assert!(!suspended(&mut replica, shared.ctx.space).await);
        crate::authorization::rederive(&mut replica.conn, personal.space)
            .await
            .unwrap();

        assert!(suspended(&mut replica, shared.ctx.space).await);
        assert!(suspended(&mut replica, nested).await);
        assert!(!suspended(&mut replica, personal.space).await);
        assert_eq!(
            replica
                .engine
                .space_recoveries(&mut replica.conn)
                .await
                .unwrap(),
            [crate::SpaceRecovery::SupersededBind {
                space: personal.space,
                revision: 7,
                child: shared.ctx.space,
                root: root(PROJECT),
            }]
        );
        replica.exec(&task_sql("task-late", "Late", 2)).await;
        let sealed = shared.seal(&mut replica).await;
        assert!(sealed.suspended, "{sealed:?}");
        assert_eq!(sealed.sealed_ops, 0, "{sealed:?}");
        let personal_seal = replica.seal().await.unwrap();
        assert!(!personal_seal.suspended, "{personal_seal:?}");
    });
}

#[test]
fn reseal_of_a_closed_space_is_refused_before_it_seals_anything() {
    block_on(async {
        let mut replica = Replica::new(0, 213).await;
        replica
            .exec(
                "INSERT INTO quick_note_tags (id, name, order_key) VALUES ('tag-1', 'Work', 'a0')",
            )
            .await;
        replica.seal().await.unwrap();
        replica
            .exec("UPDATE quick_note_tags SET name = 'Pending' WHERE id = 'tag-1'")
            .await;
        let space = replica.ctx.space;
        let parent = SpaceId::from_bytes([0x52; 16]);
        // A dropped applied bind that moved this space's rows, as a chain selection records it.
        replica
            .exec(&format!(
                "INSERT INTO sync_spaces (space_id, vault_id, kind, parent_space_id, created_at_ms)
                 SELECT X'{parent}', vault_id, 'shared', space_id, 1 FROM sync_spaces
                 WHERE hex(space_id) = '{space}';
                 INSERT INTO sync_superseded_binds
                     (space_id, revision, child_space_id, scope_kind, root_key)
                 VALUES (X'{parent}', 3, X'{space}', 'project', '{PROJECT}')",
                parent = hex(parent.as_bytes()),
                space = hex(space.as_bytes()),
            ))
            .await;
        assert!(suspended(&mut replica, space).await);
        let captured = replica.count("SELECT COUNT(*) FROM sync_capture").await;
        assert!(captured > 0);
        let ops = replica.count("SELECT COUNT(*) FROM sync_ops").await;

        let old = replica.writer();
        let checked = replica
            .engine
            .check_reseal_fork(&mut replica.conn, &replica.ctx, old, 1)
            .await;
        assert!(
            matches!(checked, Err(crate::SyncError::InvalidReseal(_))),
            "{checked:?}"
        );
        replica.rotate();
        let resealed = replica
            .engine
            .reseal_fork(
                &mut replica.conn,
                &replica.ctx,
                old,
                1,
                &mut replica.identity.local(),
                replica.now_ms,
            )
            .await;
        assert!(
            matches!(resealed, Err(crate::SyncError::InvalidReseal(_))),
            "{resealed:?}"
        );

        assert_eq!(replica.count("SELECT COUNT(*) FROM sync_ops").await, ops);
        assert_eq!(
            replica.count("SELECT COUNT(*) FROM sync_capture").await,
            captured
        );
        let name: String =
            sqlx::query_scalar("SELECT name FROM quick_note_tags WHERE id = 'tag-1'")
                .fetch_one(&mut replica.conn)
                .await
                .unwrap();
        assert_eq!(name, "Pending");
    });
}

#[test]
fn a_shared_charter_installs_only_as_the_parent_binds_it() {
    block_on(async {
        let (mut anchor, mut members) = vault(214, 1).await;
        let member = &mut members[0];
        let person = person();
        let mut charter = test_charter(&person, anchor.ctx.space).charter;
        charter.kind = SpaceKind::Shared {
            parent: anchor.ctx.space,
            root: root(PROJECT),
        };
        charter.space = charter.shared_space_id().unwrap();
        let founded = sign_charter(&charter, &person).unwrap();
        // Another holder of the person key signs the same space with its own admin key.
        charter.anchor_admin_key = AdminKeyPair::from_seed(&[0x6c; 32]).unwrap().public_key();
        assert_eq!(charter.shared_space_id(), Some(founded.charter.space));
        let swapped = sign_charter(&charter, &person).unwrap();
        let ctx = SpaceContext {
            space: founded.charter.space,
            person_key: person.public_key(),
        };

        anchor
            .sequence(Entry::ChildSpace(ChildSpace {
                charter_digest: founded.hash(),
                space: ctx.space,
                root: root(PROJECT),
                membership: SpaceMembership::Explicit,
            }))
            .await
            .unwrap()
            .unwrap();
        member.pull(&mut anchor).await;
        for replica in [&mut anchor, member] {
            let refused = replica
                .engine
                .install_charter(&mut replica.conn, &ctx, &swapped)
                .await;
            assert!(
                matches!(refused, Err(SyncError::InvalidCharter)),
                "{refused:?}"
            );
            replica
                .engine
                .install_charter(&mut replica.conn, &ctx, &founded)
                .await
                .unwrap();
            assert_eq!(
                replica
                    .engine
                    .charter(&mut replica.conn, &ctx)
                    .await
                    .unwrap(),
                Some(founded.clone())
            );
        }
    });
}

/// Reset sync state leaves the rows of a shared space as personal copies. Binding the space
/// again in the new personal log re-homes them, so the space's operations apply to them again
/// instead of meeting key collisions.
#[test]
fn a_rebind_after_reset_rehomes_the_personal_copy_and_the_space_applies_again() {
    block_on(async {
        let (mut anchor, _) = vault(215, 0).await;
        let mut shared = Shared::found(&mut anchor, PROJECT, 215).await;
        anchor
            .sequence(child_entry(&shared))
            .await
            .unwrap()
            .unwrap();
        anchor.apply_all().await.unwrap();
        anchor
            .exec(&format!(
                "UPDATE project_tasks SET title = 'Shared' WHERE id = '{TASK}'"
            ))
            .await;
        let sealed = shared.seal(&mut anchor).await;
        assert!(sealed.changes >= 1, "{sealed:?}");
        let charter = anchor
            .engine
            .charter(&mut anchor.conn, &shared.ctx)
            .await
            .unwrap()
            .unwrap();
        let space_ops = anchor
            .engine
            .ops_after(
                &mut anchor.conn,
                &shared.ctx,
                &VersionVector::new(),
                1024 * 1024,
            )
            .await
            .unwrap()
            .ops;

        crate::local::reset_sync_state(&mut anchor.conn)
            .await
            .unwrap();
        let personal = anchor.ctx.clone();
        anchor
            .engine
            .init_space(&mut anchor.conn, super::replica::VAULT_ID, anchor.now_ms)
            .await
            .unwrap();
        anchor
            .engine
            .refuse_unreadable_writers(&mut anchor.conn, &personal)
            .await
            .unwrap();
        anchor
            .engine
            .seed_captures(&mut anchor.conn, anchor.now_ms)
            .await
            .unwrap();
        anchor
            .engine
            .install_charter(
                &mut anchor.conn,
                &personal,
                &test_charter(&anchor.person, personal.space),
            )
            .await
            .unwrap();
        anchor.rotate();
        anchor.seal().await.unwrap();
        assert_eq!(
            row_space(&mut anchor, projects::TASKS_TABLE, TASK).await,
            Some(personal.space),
            "the reset republishes the shared rows as a personal copy"
        );
        let refused = anchor
            .engine
            .install_charter(&mut anchor.conn, &shared.ctx, &charter)
            .await;
        assert!(
            matches!(refused, Err(SyncError::UnknownSpace)),
            "the new personal log does not bind the space yet: {refused:?}"
        );

        anchor
            .sequence(child_entry(&shared))
            .await
            .unwrap()
            .unwrap();
        anchor
            .engine
            .install_charter(&mut anchor.conn, &shared.ctx, &charter)
            .await
            .unwrap();
        anchor.apply_all().await.unwrap();
        for (table, key) in [
            (projects::TASKS_TABLE, TASK),
            (projects::PROJECTS_TABLE, PROJECT),
        ] {
            assert_eq!(
                row_space(&mut anchor, table, key).await,
                Some(shared.ctx.space),
                "{key}"
            );
        }

        let report = receive(&mut anchor, &shared.ctx, &space_ops).await;
        assert!(report.applied > 0, "{report:?}");
        assert_eq!(
            anchor
                .count("SELECT COUNT(*) FROM sync_key_collisions")
                .await,
            0
        );
        assert_eq!(title(&mut anchor).await.as_deref(), Some("Shared"));
    });
}

/// The sharer's other device keeps its capture of a moved row until the anchor's baseline
/// arrives, applies the baseline without a duplicate row or losing its offline edit, then seals
/// the edit over it and ends with the anchor's merge state of the bound space.
#[test]
fn baseline_converges_the_sharers_other_device_and_keeps_its_offline_edit() {
    block_on(async {
        let (mut anchor, members) = vault(231, 1).await;
        let mut member = members.into_iter().next().unwrap();
        let mut shared = Shared::found(&mut anchor, PROJECT, 231).await;
        let space = shared.ctx.space;
        anchor
            .sequence(child_entry(&shared))
            .await
            .unwrap()
            .unwrap();
        anchor.apply_all().await.unwrap();
        rename(&mut member, "Offline").await;
        member.pull(&mut anchor).await;
        assert_eq!(
            row_space(&mut member, projects::TASKS_TABLE, TASK).await,
            Some(space)
        );
        assert_eq!(title(&mut member).await.as_deref(), Some("Offline"));
        let writer = shared.enroll(&mut anchor, 1, 0x31).await;
        shared.install_on(&mut member, writer).await;
        let Shared {
            ctx,
            anchor: emitter,
            ..
        } = shared;
        anchor.hold(ctx, emitter);
        anchor.enter(space);
        member.enter(space);
        member.pull(&mut anchor).await;

        // Before the baseline, the member seals nothing of the moved rows.
        let held = member.seal().await.unwrap();
        assert_eq!(held.changes, 0, "{held:?}");
        assert!(held.baseline_rows >= 1, "{held:?}");
        assert_eq!(title(&mut member).await.as_deref(), Some("Offline"));

        let restated = anchor.seal().await.unwrap();
        assert!(restated.invalid_rows.is_empty(), "{restated:?}");
        assert!(restated.changes >= 2, "{restated:?}");
        // Applying the baseline covers the task, and the same call seals the held edit over it.
        let captured = "SELECT count(*) FROM sync_capture";
        assert_eq!(member.count(captured).await, 1);
        member.pull(&mut anchor).await;
        assert_eq!(member.count(captured).await, 0);
        assert_eq!(title(&mut member).await.as_deref(), Some("Offline"));
        assert_eq!(member.count("SELECT count(*) FROM project_tasks").await, 1);
        let sealed = member.seal().await.unwrap();
        assert_eq!(sealed.changes, 0, "{sealed:?}");
        assert_eq!(sealed.baseline_rows, 0, "{sealed:?}");
        anchor.pull(&mut member).await;
        assert_eq!(title(&mut anchor).await.as_deref(), Some("Offline"));
        assert_eq!(
            merge_state_in(&mut anchor, space).await,
            merge_state_in(&mut member, space).await
        );
        // No version of the parent's log is left among the moved rows on either device.
        let base = format!(
            "SELECT count(*) FROM sync_register_versions v JOIN sync_rows r
                USING (table_id, row_key)
             WHERE r.space_id = X'{}' AND v.writer_id NOT IN
                (SELECT writer_id FROM sync_writers WHERE space_id = r.space_id)",
            hex(space.as_bytes())
        );
        for replica in [&mut anchor, &mut member] {
            assert_eq!(replica.count(&base).await, 0, "replica {}", replica.index);
            replica.check_invariants().await;
        }
    });
}

/// An external working folder of the shared project stays in the personal space through the
/// share and the baseline, and a later rename reaches the sharer's other device there.
#[test]
fn an_external_working_folder_stays_personal_through_the_share() {
    block_on(async {
        const FOLDER: &str = "folder-external";
        let folder_name =
            "SELECT display_name FROM project_working_folders WHERE id = 'folder-external'";
        let (mut anchor, members) = vault(234, 1).await;
        let mut member = members.into_iter().next().unwrap();
        let personal = anchor.ctx.space;
        anchor
            .exec(&format!(
                "INSERT INTO project_working_folders
                     (id, project_id, display_name, kind, created_at, updated_at)
                 VALUES ('{FOLDER}', '{PROJECT}', 'Checkout', 'external', '{CREATED}',
                         '{CREATED}');"
            ))
            .await;
        anchor.seal().await.unwrap();
        member.pull(&mut anchor).await;
        let mut shared = Shared::found(&mut anchor, PROJECT, 234).await;
        let space = shared.ctx.space;
        anchor
            .sequence(child_entry(&shared))
            .await
            .unwrap()
            .unwrap();
        anchor.apply_all().await.unwrap();
        let restated = shared.seal(&mut anchor).await;
        assert!(restated.invalid_rows.is_empty(), "{restated:?}");
        assert!(restated.changes >= 2, "{restated:?}");
        let contents = anchor
            .engine
            .scope_contents(&mut anchor.conn, &root(PROJECT))
            .await
            .unwrap()
            .unwrap();
        assert!(
            contents.rows.iter().any(|(_, key)| key == TASK),
            "{contents:?}"
        );
        assert!(
            contents.rows.iter().all(|(_, key)| key != FOLDER),
            "{contents:?}"
        );
        member.pull(&mut anchor).await;
        for replica in [&mut anchor, &mut member] {
            assert_eq!(
                row_space(replica, projects::FOLDERS_TABLE, FOLDER).await,
                Some(personal),
                "replica {}",
                replica.index
            );
            assert_eq!(
                row_space(replica, projects::TASKS_TABLE, TASK).await,
                Some(space)
            );
        }

        anchor
            .exec(&format!(
                "UPDATE project_working_folders SET display_name = 'Renamed' WHERE id = '{FOLDER}'"
            ))
            .await;
        let renamed = anchor.seal().await.unwrap();
        assert!(renamed.invalid_rows.is_empty(), "{renamed:?}");
        assert_eq!(renamed.changes, 1, "{renamed:?}");
        member.pull(&mut anchor).await;
        assert_eq!(
            member.scalar_text(folder_name).await.as_deref(),
            Some("Renamed")
        );
    });
}

/// Shares [`PROJECT`] from `anchor`, which also anchors the space, with the sharer's other
/// device `member`, which pulls the bind, enrolled, and enters the space on both. The baseline
/// is left to the caller.
async fn share_with_member(anchor: &mut Replica, member: &mut Replica, salt: u8) -> SpaceId {
    let mut shared = Shared::found(anchor, PROJECT, salt).await;
    let space = shared.ctx.space;
    anchor
        .sequence(child_entry(&shared))
        .await
        .unwrap()
        .unwrap();
    anchor.apply_all().await.unwrap();
    member.pull(anchor).await;
    let writer = shared.enroll(anchor, 1, salt.wrapping_add(1)).await;
    shared.install_on(member, writer).await;
    let Shared {
        ctx,
        anchor: emitter,
        ..
    } = shared;
    anchor.hold(ctx, emitter);
    anchor.enter(space);
    member.enter(space);
    space
}

/// A member applying one operation that creates a section and a task in it lands both rows in
/// the shared space.
#[test]
fn a_section_and_a_task_created_in_one_operation_both_land_on_a_member() {
    block_on(async {
        let (mut anchor, members) = vault(235, 1).await;
        let mut member = members.into_iter().next().unwrap();
        let space = share_with_member(&mut anchor, &mut member, 235).await;
        assert!(anchor.seal().await.unwrap().invalid_rows.is_empty());
        member.pull(&mut anchor).await;
        let ops = "SELECT count(*) FROM sync_ops";
        let before = member.count(ops).await;
        anchor
            .exec(&format!(
                "INSERT INTO project_sections (id, project_id, name, created_at, updated_at, order_key)
                 VALUES ('section-new', '{PROJECT}', 'Later', '{CREATED}', '{CREATED}', {order});
                 INSERT INTO project_tasks
                     (id, project_id, section_id, status_id, title, section_order_key,
                      status_order_key, created_at, updated_at)
                 SELECT 'task-new', '{PROJECT}', 'section-new', status_id, 'Plan', {order},
                        {order}, '{CREATED}', '{CREATED}'
                 FROM project_tasks WHERE id = '{TASK}';",
                order = quoted(&rank(9)),
            ))
            .await;
        let sealed = anchor.seal().await.unwrap();
        assert!(sealed.invalid_rows.is_empty(), "{sealed:?}");
        assert_eq!((sealed.sealed_ops, sealed.changes), (1, 2), "{sealed:?}");
        member.pull(&mut anchor).await;
        assert_eq!(member.count(ops).await, before + 1);
        assert_eq!(
            member
                .scalar_text("SELECT section_id FROM project_tasks WHERE id = 'task-new'")
                .await
                .as_deref(),
            Some("section-new")
        );
        for (table, key) in [
            (projects::SECTIONS_TABLE, "section-new"),
            (projects::TASKS_TABLE, "task-new"),
        ] {
            assert_eq!(row_space(&mut member, table, key).await, Some(space));
        }
        member.check_invariants().await;
    });
}

/// The project's Focus references and the task's dates and reminders on `replica`.
async fn personal_values(replica: &mut Replica) -> Vec<Option<String>> {
    let mut values = Vec::new();
    for sql in [
        format!(
            "SELECT coalesce(focus_playlist_id, '') || '|' || coalesce(break_playlist_id, '') || '|' \
             || coalesce(work_environment_id, '') || '|' || coalesce(blocker_ruleset_id, '')
             FROM projects WHERE id = '{PROJECT}'"
        ),
        format!(
            "SELECT coalesce(due_date, '') || '|' || coalesce(due_reminder_minutes, '') || '|' \
             || coalesce(start_date, '') || '|' || coalesce(start_reminder_minutes, '')
             FROM project_tasks WHERE id = '{TASK}'"
        ),
    ] {
        values.push(replica.scalar_text(&sql).await);
    }
    values
}

/// Sharing a project whose Focus references and task reminders were set before the share
/// restates it with those values empty, clears them on the sharer's devices, and a later date
/// edit seals with the reminder still empty; the space accepts every change.
#[test]
fn sharing_clears_withheld_values_set_before_the_share() {
    block_on(async {
        let (mut anchor, members) = vault(233, 1).await;
        let mut member = members.into_iter().next().unwrap();
        anchor
            .exec(&format!(
                "UPDATE projects SET focus_playlist_id = 'playlist-focus',
                     break_playlist_id = 'playlist-break', work_environment_id = 'environment-a',
                     blocker_ruleset_id = 'blocker-a' WHERE id = '{PROJECT}';
                 UPDATE project_tasks SET start_date = '2027-01-15', start_reminder_minutes = 15,
                     due_date = '2027-01-20', due_reminder_minutes = 30 WHERE id = '{TASK}';"
            ))
            .await;
        anchor.seal().await.unwrap();
        member.pull(&mut anchor).await;
        assert_eq!(
            personal_values(&mut member).await,
            [
                Some("playlist-focus|playlist-break|environment-a|blocker-a".into()),
                Some("2027-01-20|30|2027-01-15|15".into()),
            ]
        );
        let space = share_with_member(&mut anchor, &mut member, 233).await;

        let restated = anchor.seal().await.unwrap();
        assert!(restated.invalid_rows.is_empty(), "{restated:?}");
        assert_eq!(restated.denied_changes, 0, "{restated:?}");
        assert!(restated.changes >= 2, "{restated:?}");
        let cleared = [
            Some("|||".to_string()),
            Some("2027-01-20||2027-01-15|".into()),
        ];
        // The restatement clears the sharer's device at once.
        assert_eq!(personal_values(&mut anchor).await, cleared);
        member.pull(&mut anchor).await;
        anchor.pull(&mut member).await;
        assert_eq!(personal_values(&mut anchor).await, cleared);
        assert_eq!(personal_values(&mut member).await, cleared);

        anchor
            .exec(&format!(
                "UPDATE project_tasks SET due_date = '2027-01-25' WHERE id = '{TASK}'"
            ))
            .await;
        let edited = anchor.seal().await.unwrap();
        assert!(edited.invalid_rows.is_empty(), "{edited:?}");
        assert_eq!(edited.denied_changes, 0, "{edited:?}");
        member.pull(&mut anchor).await;
        let dated = [
            Some("|||".to_string()),
            Some("2027-01-25||2027-01-15|".into()),
        ];
        assert_eq!(personal_values(&mut anchor).await, dated);
        assert_eq!(personal_values(&mut member).await, dated);
        assert_eq!(
            merge_state_in(&mut anchor, space).await,
            merge_state_in(&mut member, space).await
        );
        for replica in [&mut anchor, &mut member] {
            replica.check_invariants().await;
        }
    });
}

/// Stopping sharing after the baseline closes the space and leaves every moved row, restated,
/// in place with its domain values.
#[test]
fn stopping_sharing_after_the_baseline_keeps_every_row_in_place() {
    block_on(async {
        let (mut anchor, _) = vault(232, 0).await;
        let mut shared = Shared::found(&mut anchor, PROJECT, 232).await;
        let space = shared.ctx.space;
        anchor
            .sequence(child_entry(&shared))
            .await
            .unwrap()
            .unwrap();
        anchor.apply_all().await.unwrap();
        assert!(shared.seal(&mut anchor).await.changes >= 2);
        let before = anchor.domain_dump().await;
        shared.anchor.keys = Some(TestKeys::new(anchor_device_key(&person())));
        let stopped = stop_sharing(&mut anchor, &mut shared).await;
        let Ok(crate::StopSharing::Closed(_)) = stopped else {
            panic!("a space nobody else holds closes in one step: {stopped:?}");
        };
        assert!(shared.seal(&mut anchor).await.suspended);
        assert_eq!(anchor.domain_dump().await, before);
        for (table, key) in [
            (projects::TASKS_TABLE, TASK),
            (projects::PROJECTS_TABLE, PROJECT),
        ] {
            assert_eq!(row_space(&mut anchor, table, key).await, Some(space));
        }
        assert_eq!(title(&mut anchor).await.as_deref(), Some("Write"));
    });
}

/// The rows a share of [`PROJECT`] by the anchor's person would leave out.
/// Whether `replica` owes the baseline of `space`.
async fn baseline_due(replica: &mut Replica, space: SpaceId) -> bool {
    let device = replica.device_id.clone();
    replica
        .engine
        .baseline_due(&mut replica.conn, space, &device)
        .await
        .unwrap()
}

async fn unrestatable(anchor: &mut Replica) -> Vec<(TableId, String, String)> {
    let parent = anchor.ctx.space;
    anchor
        .engine
        .unrestatable_rows(
            &mut anchor.conn,
            parent,
            &root(PROJECT),
            &person().public_key(),
        )
        .await
        .unwrap()
        .into_iter()
        .map(|row| (row.table, row.row_key, row.reason))
        .collect()
}

/// A moved task another person created and a message in an agent's name are rows the sharer's
/// baseline may not restate: the check before a share names them, and after the bind every
/// replica keeps them out of the space, so the space builds a checkpoint without them and no
/// writer of the space becomes their creator, not even with a forged exact restatement.
#[test]
fn baseline_leaves_out_rows_of_other_people_and_agents_and_names_them_before_the_share() {
    block_on(async {
        let (mut anchor, _) = vault(235, 0).await;
        let owner = anchor_device_key(&person());
        let holder = guest(0x35);
        let editing = AccessLevel::CanEdit.capabilities();
        propose(
            &mut anchor,
            &owner,
            admit(&holder.public_key(), editing, None),
        )
        .await
        .unwrap();
        let device = "guest-35.desktop";
        join(&mut anchor, &holder, device, 1).await;
        let mut editor = Replica::new(1, 235).await;
        editor.act_as(&holder, [0x35; 32], &device_named(device));
        editor.pull(&mut anchor).await;
        editor.exec(&task_sql(GUEST_TASK, "Theirs", 2)).await;
        assert_eq!(editor.seal().await.unwrap().changes, 1);
        anchor.pull(&mut editor).await;
        let parent = anchor.ctx.space;
        assert_eq!(unrestatable(&mut anchor).await.len(), 1);
        let refused = anchor
            .engine
            .check_shareable(
                &mut anchor.conn,
                parent,
                &root(PROJECT),
                &person().public_key(),
            )
            .await;
        match refused {
            Err(SyncError::Unrestatable(rows)) => {
                assert_eq!(rows.len(), 1, "{rows:?}");
                assert_eq!(
                    (rows[0].table, rows[0].row_key.as_str()),
                    (projects::TASKS_TABLE, GUEST_TASK)
                );
                assert_eq!(rows[0].reason, "row of another person");
            }
            other => panic!("expected the task to be named, got {other:?}"),
        }
        anchor.exec(&agent_message_sql()).await;
        let personal = anchor.seal().await.unwrap();
        assert!(personal.invalid_rows.is_empty(), "{personal:?}");
        let named = unrestatable(&mut anchor).await;
        assert!(
            named
                .iter()
                .any(|(table, key, _)| *table == chat::MESSAGES_TABLE && key == MESSAGE),
            "{named:?}"
        );
        assert!(
            named
                .iter()
                .all(|(_, key, _)| key != TASK && key != PROJECT),
            "{named:?}"
        );
        let refused = anchor
            .engine
            .check_shareable(
                &mut anchor.conn,
                parent,
                &root(PROJECT),
                &person().public_key(),
            )
            .await;
        match refused {
            Err(SyncError::Unrestatable(rows)) => assert!(
                rows.iter().any(|row| row.table == chat::MESSAGES_TABLE
                    && row.row_key == MESSAGE
                    && !row.reason.is_empty()),
                "{rows:?}"
            ),
            other => panic!("expected the message to be named, got {other:?}"),
        }

        let mut shared = Shared::found(&mut anchor, PROJECT, 235).await;
        let space = shared.ctx.space;
        anchor
            .sequence(child_entry(&shared))
            .await
            .unwrap()
            .unwrap();
        anchor.apply_all().await.unwrap();
        assert_eq!(
            row_space(&mut anchor, chat::MESSAGES_TABLE, MESSAGE).await,
            Some(space)
        );
        let mut clone = anchor.clone_installation(2).await;
        let restated = shared.seal(&mut anchor).await;
        assert!(restated.invalid_rows.is_empty(), "{restated:?}");
        let created = |table: TableId, key: &str| {
            format!(
                "SELECT count(*) FROM sync_row_creations c JOIN sync_writers w
                    USING (writer_id)
                 WHERE w.space_id = X'{}' AND c.table_id = {} AND c.row_key = '{key}'",
                hex(space.as_bytes()),
                table.0
            )
        };
        assert_eq!(anchor.count(&created(projects::TASKS_TABLE, TASK)).await, 1);
        for (table, key) in [
            (projects::TASKS_TABLE, GUEST_TASK),
            (chat::MESSAGES_TABLE, MESSAGE),
        ] {
            assert_eq!(anchor.count(&created(table, key)).await, 0, "{key}");
        }
        let recoveries = anchor
            .engine
            .space_recoveries(&mut anchor.conn)
            .await
            .unwrap();
        for (table, key) in [
            (projects::TASKS_TABLE, GUEST_TASK),
            (chat::MESSAGES_TABLE, MESSAGE),
        ] {
            assert!(
                recoveries.iter().any(|entry| matches!(
                    entry,
                    crate::SpaceRecovery::Unrestatable { space: at, table: t, row_key, .. }
                        if *at == space && *t == table && row_key == key
                )),
                "{key}: {recoveries:?}"
            );
        }
        try_build(&mut anchor, &shared).await.unwrap();
        // Rows judged unrestatable are not planned again.
        let again = shared.seal(&mut anchor).await;
        assert_eq!(again.changes, 0, "{again:?}");

        // An exact restatement of the other person's task, forged by the sharer's emitter,
        // never makes the sharer its creator on a replica that holds the base: it is skipped as
        // a key collision.
        let table = anchor
            .engine
            .manifest()
            .table(projects::TASKS_TABLE)
            .unwrap();
        let versions = merge::versions(&anchor.engine, &mut anchor.conn, table.id, GUEST_TASK)
            .await
            .unwrap();
        let groups = merge::winners(&anchor.engine, table, &versions)
            .into_values()
            .map(|version| GroupValue::new(table.id, version.group, version.value.clone()))
            .collect();
        let takeover = Change {
            table: table.id,
            row: RowKey::new(GUEST_TASK).unwrap(),
            action: ChangeAction::Create,
            groups,
            replaced_by: None,
            cause: None,
        };
        let mut ops = anchor
            .engine
            .ops_after(
                &mut anchor.conn,
                &shared.ctx,
                &VersionVector::new(),
                1 << 20,
            )
            .await
            .unwrap()
            .ops;
        ops.push(
            next_op(
                &mut anchor,
                &shared.ctx,
                &shared.anchor,
                vec![takeover],
                Vec::new(),
            )
            .await,
        );
        receive(&mut clone, &shared.ctx, &ops).await;
        assert_eq!(
            clone
                .count(&created(projects::TASKS_TABLE, GUEST_TASK))
                .await,
            0
        );
        assert_eq!(
            clone
                .count(&format!(
                    "SELECT count(*) FROM sync_key_collisions WHERE row_key = '{GUEST_TASK}'"
                ))
                .await,
            1
        );
        clone.check_invariants().await;
    });
}

/// A task person naming an agent only its person resolves refuses the share while it is set,
/// and once removed, though never tombstoned, it holds nothing anyone sees: the check before the
/// share passes, and the bound space keeps it out without a recovery entry naming it.
#[test]
fn a_removed_task_agent_neither_refuses_the_share_nor_reaches_the_space() {
    block_on(async {
        let (mut anchor, _) = vault(239, 0).await;
        let agent = "agent:0123456789abcdef0123456789abcdef";
        let key = ganbaru_projects::keys::task_person_key(TASK, "assignee", agent).unwrap();
        anchor
            .exec(&format!(
                "INSERT INTO project_task_people (task_id, role, participant_id, sync_key)
                 VALUES ('{TASK}', 'assignee', '{agent}', '{key}')"
            ))
            .await;
        assert!(anchor.seal().await.unwrap().invalid_rows.is_empty());
        let named = unrestatable(&mut anchor).await;
        assert_eq!(named.len(), 1, "{named:?}");
        assert_eq!(named[0].0, projects::TASK_PEOPLE_TABLE);
        anchor.exec("DELETE FROM project_task_people").await;
        assert_eq!(anchor.seal().await.unwrap().changes, 1);
        assert!(unrestatable(&mut anchor).await.is_empty());
        let parent = anchor.ctx.space;
        anchor
            .engine
            .check_shareable(
                &mut anchor.conn,
                parent,
                &root(PROJECT),
                &person().public_key(),
            )
            .await
            .unwrap();

        let mut shared = Shared::found(&mut anchor, PROJECT, 239).await;
        anchor
            .sequence(child_entry(&shared))
            .await
            .unwrap()
            .unwrap();
        anchor.apply_all().await.unwrap();
        let restated = shared.seal(&mut anchor).await;
        assert!(restated.invalid_rows.is_empty(), "{restated:?}");
        let recoveries = anchor
            .engine
            .space_recoveries(&mut anchor.conn)
            .await
            .unwrap();
        assert!(recoveries.is_empty(), "{recoveries:?}");
        try_build(&mut anchor, &shared).await.unwrap();
        assert_eq!(
            anchor
                .count("SELECT count(*) FROM project_task_people")
                .await,
            0
        );
    });
}

/// Enrolls the anchor's device `index`, which pulled the personal space, in `shared` as an
/// admin, holds the space there, and returns the replica in the space.
async fn admin_member(anchor: &mut Replica, shared: &mut Shared, member: &mut Replica, seed: u8) {
    let index = member.index;
    let admin = device_admin(index);
    let writer = shared
        .enroll_as(anchor, index, seed, DeviceRole::Admin(admin.public_key()))
        .await;
    shared.install_on(member, writer).await;
    member.enter(shared.ctx.space);
}

/// A handover of the anchor of `space`, founded under `charter`, to `member`, sealed there.
async fn hand_over(member: &mut Replica, space: SpaceId, charter: Digest32) {
    let (epoch, revision, hash) = head(member).await;
    let admin = device_admin(member.index);
    let signed = sign_proposal(
        &Proposal {
            space,
            charter,
            author: admin.public_key(),
            created_at_ms: member.now_ms as i64,
            entry: Entry::Handover(Handover {
                new_anchor_device_id: member.device_id.clone(),
                epoch: epoch + 1,
                continues_from_revision: revision,
                continues_from_hash: hash,
            }),
        },
        &admin,
    )
    .unwrap();
    member.seal_handover(&signed, None).await.unwrap().unwrap();
}

/// Rows of `space` holding a version only a log of another space carries.
fn base_versions_sql(space: SpaceId) -> String {
    format!(
        "SELECT count(*) FROM sync_register_versions v JOIN sync_rows r
            USING (table_id, row_key)
         WHERE r.space_id = X'{}' AND v.writer_id NOT IN
            (SELECT writer_id FROM sync_writers WHERE space_id = r.space_id)",
        hex(space.as_bytes())
    )
}

/// A row whose local delete is captured is not owed as a baseline restatement, since the seal
/// publishes its deletion instead, while an uncovered sibling without one still makes the
/// baseline due.
#[test]
fn a_captured_delete_does_not_make_the_baseline_due() {
    block_on(async {
        let (mut anchor, members) = vault(237, 1).await;
        let mut member = members.into_iter().next().unwrap();
        let mut shared = Shared::found(&mut anchor, PROJECT, 237).await;
        let space = shared.ctx.space;
        anchor
            .sequence(child_entry(&shared))
            .await
            .unwrap()
            .unwrap();
        anchor.apply_all().await.unwrap();
        member.pull(&mut anchor).await;
        admin_member(&mut anchor, &mut shared, &mut member, 0x37).await;
        let charter = shared.charter;
        let Shared {
            ctx,
            anchor: old_anchor,
            ..
        } = shared;
        anchor.hold(ctx, old_anchor);
        anchor.enter(space);
        member.pull(&mut anchor).await;
        hand_over(&mut member, space, charter).await;
        assert!(baseline_due(&mut member, space).await);

        let owed = format!(
            "SELECT r.table_id, r.row_key FROM sync_rows r
             WHERE r.space_id = X'{}' AND r.state = 'live' AND r.creation_pending = 0
                AND NOT EXISTS (SELECT 1 FROM sync_row_creations c JOIN sync_writers w
                    ON w.writer_id = c.writer_id AND w.space_id = r.space_id
                    WHERE c.table_id = r.table_id AND c.row_key = r.row_key)",
            hex(space.as_bytes())
        );
        assert!(
            member
                .count(&format!("SELECT count(*) FROM ({owed})"))
                .await
                >= 2
        );
        let first = format!("{owed} ORDER BY r.table_id, r.row_key LIMIT 1");
        // Every owed row but one carries a captured delete: the sibling keeps it due.
        member
            .exec(&format!(
                "INSERT INTO sync_capture (table_id, row_key, mask, created, deleted,
                    captured_at_ms)
                 SELECT table_id, row_key, 0, 0, 1, 0 FROM ({owed})
                 WHERE (table_id, row_key) NOT IN ({first})"
            ))
            .await;
        assert!(baseline_due(&mut member, space).await);
        // Once the last one carries a captured delete too, nothing is owed.
        member
            .exec(&format!(
                "INSERT INTO sync_capture (table_id, row_key, mask, created, deleted,
                    captured_at_ms)
                 SELECT table_id, row_key, 0, 0, 1, 0 FROM ({first})"
            ))
            .await;
        assert!(!baseline_due(&mut member, space).await);
    });
}

/// Once a handover makes another device of the sharer the space's anchor, that device emits
/// the baseline and the parent's anchor, no longer the space's, seals none.
#[test]
fn the_space_anchor_emits_the_baseline_when_the_parent_anchor_does_not_anchor_the_space() {
    block_on(async {
        let (mut anchor, members) = vault(236, 1).await;
        let mut member = members.into_iter().next().unwrap();
        let mut shared = Shared::found(&mut anchor, PROJECT, 236).await;
        let space = shared.ctx.space;
        anchor
            .sequence(child_entry(&shared))
            .await
            .unwrap()
            .unwrap();
        anchor.apply_all().await.unwrap();
        member.pull(&mut anchor).await;
        admin_member(&mut anchor, &mut shared, &mut member, 0x36).await;
        let charter = shared.charter;
        let Shared {
            ctx,
            anchor: old_anchor,
            ..
        } = shared;
        anchor.hold(ctx, old_anchor);
        anchor.enter(space);
        member.pull(&mut anchor).await;
        hand_over(&mut member, space, charter).await;
        anchor.pull(&mut member).await;

        // Only the space's anchor owes the baseline, with no capture pending anywhere.
        assert!(!baseline_due(&mut anchor, space).await);
        assert!(baseline_due(&mut member, space).await);
        let parent_anchor = anchor.seal().await.unwrap();
        assert_eq!(parent_anchor.changes, 0, "{parent_anchor:?}");
        let emitted = member.seal().await.unwrap();
        assert!(emitted.invalid_rows.is_empty(), "{emitted:?}");
        assert!(emitted.changes >= 2, "{emitted:?}");
        // Once sealed, the baseline is no longer owed.
        assert!(!baseline_due(&mut member, space).await);
        anchor.pull(&mut member).await;
        assert_eq!(
            merge_state_in(&mut anchor, space).await,
            merge_state_in(&mut member, space).await
        );
        let base = base_versions_sql(space);
        for replica in [&mut anchor, &mut member] {
            assert_eq!(replica.count(&base).await, 0, "replica {}", replica.index);
            replica.check_invariants().await;
        }
    });
}

/// The old anchor's baseline and the new anchor's, sealed on either side of a handover before
/// either reached the other, restate the same values and converge on both devices.
#[test]
fn baselines_sealed_on_either_side_of_a_handover_converge() {
    block_on(async {
        let (mut anchor, members) = vault(237, 1).await;
        let mut member = members.into_iter().next().unwrap();
        let mut shared = Shared::found(&mut anchor, PROJECT, 237).await;
        let space = shared.ctx.space;
        anchor
            .sequence(child_entry(&shared))
            .await
            .unwrap()
            .unwrap();
        anchor.apply_all().await.unwrap();
        member.pull(&mut anchor).await;
        admin_member(&mut anchor, &mut shared, &mut member, 0x37).await;
        let charter = shared.charter;
        let Shared {
            ctx,
            anchor: old_anchor,
            ..
        } = shared;
        anchor.hold(ctx, old_anchor);
        anchor.enter(space);
        member.pull(&mut anchor).await;
        hand_over(&mut member, space, charter).await;

        let old = anchor.seal().await.unwrap();
        assert!(old.changes >= 2, "{old:?}");
        let new = member.seal().await.unwrap();
        assert!(new.changes >= 2, "{new:?}");
        anchor.pull(&mut member).await;
        member.pull(&mut anchor).await;
        assert_eq!(
            merge_state_in(&mut anchor, space).await,
            merge_state_in(&mut member, space).await
        );
        let base = base_versions_sql(space);
        for replica in [&mut anchor, &mut member] {
            assert_eq!(title(replica).await.as_deref(), Some("Write"));
            assert_eq!(replica.count(&base).await, 0, "replica {}", replica.index);
            replica.check_invariants().await;
        }
    });
}

/// The attachment of the agent's message revision.
const EXCLUDED_DIGEST: &str = "1111111111111111111111111111111111111111111111111111111111111111";
/// The attachment of a person's message deleted before the share.
const DELETED_DIGEST: &str = "2222222222222222222222222222222222222222222222222222222222222222";
/// The person who wrote the deleted message.
const WRITER: &str = "person-d";

/// SQL for message `item` in `conversation-a` by `author`, whose revision `{item}:0` attaches
/// one image with digest `digest`.
fn attached_message_sql(item: &str, author: &str, order: u32, digest: &str) -> String {
    let created = quoted(CREATED);
    format!(
        "INSERT INTO chat_conversation_items (id, conversation_id, item_kind, order_key, created_at)
         VALUES ('{item}', 'conversation-a', 'message', {order}, {created});
         INSERT INTO chat_communication_messages
            (item_id, author_participant_id, created_at, author_label_snapshot)
         VALUES ('{item}', '{author}', {created}, 'Author');
         INSERT INTO chat_communication_message_revisions
            (id, message_item_id, normalized_markdown, created_at)
         VALUES ('{item}:0', '{item}', 'See the diagram', {created});
         UPDATE chat_communication_messages SET current_revision_id = '{item}:0'
         WHERE item_id = '{item}';
         INSERT INTO chat_communication_attachment_references
            (message_revision_id, ordinal, attachment_id, working_folder_id, kind,
             original_display_name, mime_type, byte_size, sha256)
         VALUES ('{item}:0', 0, 'attachment:{item}', 'folder-a', 'image', 'diagram.png',
             'image/png', 4096, '{digest}');",
        order = quoted(&rank(order)),
    )
}

fn attachment(digest: &str) -> crate::assets::AssetRef {
    crate::assets::AssetRef::new(
        &chat::ATTACHMENTS_CLASS,
        digest.to_owned(),
        "image/png".to_owned(),
        4096,
    )
    .unwrap()
}

/// Whether `replica` serves `asset` for `space`, by both reach reads.
async fn reaches(replica: &mut Replica, space: SpaceId, asset: &crate::assets::AssetRef) -> bool {
    let reachable = replica
        .engine
        .asset_reachable(&mut replica.conn, space, asset)
        .await
        .unwrap();
    let listed = replica
        .engine
        .space_assets(&mut replica.conn, space)
        .await
        .unwrap()
        .contains(asset);
    assert_eq!(reachable, listed, "both reach reads agree");
    reachable
}

/// A bind moves an excluded revision and a revision deleted before the share into the shared
/// space, and neither lets the space serve its attachment: the baseline never restates the
/// first, and the recovery of the second is offered in the personal log the space's members
/// never read.
#[test]
fn a_shared_space_never_serves_the_assets_of_excluded_rows_or_of_recoveries_it_never_sealed() {
    block_on(async {
        let (mut anchor, _) = vault(238, 0).await;
        let personal = anchor.ctx.space;
        let created = quoted(CREATED);
        anchor.exec(&agent_message_sql()).await;
        anchor
            .exec(&format!(
                "INSERT INTO chat_participants
                    (id, participant_kind, display_name, created_at, updated_at)
                 VALUES ('{WRITER}', 'human', 'Writer', {created}, {created});
                 {}{}",
                attached_message_sql("item-x", AGENT, 2, EXCLUDED_DIGEST),
                attached_message_sql("item-d", WRITER, 3, DELETED_DIGEST),
            ))
            .await;
        let sealed = anchor.seal().await.unwrap();
        assert!(sealed.invalid_rows.is_empty(), "{sealed:?}");
        anchor
            .exec("DELETE FROM chat_conversation_items WHERE id = 'item-d'")
            .await;
        anchor.seal().await.unwrap();
        // A concurrent edit on another device of the owner would offer the deleted revision
        // for recovery in the personal space.
        let flag = format!(
            "UPDATE sync_rows SET recovery = 1
             WHERE table_id = {} AND row_key = 'item-d:0' AND state = 'tombstoned'",
            chat::REVISIONS_TABLE.0
        );
        let flagged = format!(
            "SELECT count(*) FROM sync_rows
             WHERE table_id = {} AND row_key = 'item-d:0' AND recovery = 1",
            chat::REVISIONS_TABLE.0
        );
        anchor.exec(&flag).await;
        assert_eq!(anchor.count(&flagged).await, 1);
        assert!(reaches(&mut anchor, personal, &attachment(EXCLUDED_DIGEST)).await);
        assert!(reaches(&mut anchor, personal, &attachment(DELETED_DIGEST)).await);

        let mut shared = Shared::found(&mut anchor, PROJECT, 238).await;
        let space = shared.ctx.space;
        anchor
            .sequence(child_entry(&shared))
            .await
            .unwrap()
            .unwrap();
        anchor.apply_all().await.unwrap();
        let restated = shared.seal(&mut anchor).await;
        assert!(restated.invalid_rows.is_empty(), "{restated:?}");
        for key in ["item-x:0", "item-d:0"] {
            assert_eq!(
                row_space(&mut anchor, chat::REVISIONS_TABLE, key).await,
                Some(space),
                "{key}"
            );
        }
        let excluded = format!(
            "SELECT count(*) FROM sync_baseline_verdicts
             WHERE table_id = {} AND row_key = 'item-x:0' AND reason IS NOT NULL",
            chat::REVISIONS_TABLE.0
        );
        assert_eq!(anchor.count(&excluded).await, 1);
        anchor.exec(&flag).await;
        assert_eq!(anchor.count(&flagged).await, 1);

        assert!(!reaches(&mut anchor, space, &attachment(EXCLUDED_DIGEST)).await);
        assert!(!reaches(&mut anchor, space, &attachment(DELETED_DIGEST)).await);
        assert!(!reaches(&mut anchor, personal, &attachment(EXCLUDED_DIGEST)).await);
    });
}
