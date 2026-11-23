//! Scope binds: the anchor sequences a child space or scope bind with cutoffs, a taken scope is
//! rejected, every replica re-homes the rows under the root at the cutoffs whatever order it met
//! the bind and later operations in, a local edit past its cutoff is captured again for the
//! bound space, an operation whose writer knew the bind is held, and the bound space's
//! operations wait until the bind applies.

use ganbaru_sync_contracts::{
    ChangeAction, ChildSpace, Entry, Envelope, Header, HlcClock, Operation, ProposalRejection,
    RowKey, ScopeBind, ScopeKind, ScopeRoot, SpaceId, SpaceMembership, VersionVector,
};

use super::block_on;
use super::containment::{acting, receive};
use super::projects::{PROJECT, project_sql, task_sql};
use super::replica::Replica;
use super::seal_firewall::{Shared, project_b_sql, row_space, sealed_create};
use crate::manifest::vault::projects;

const TASK: &str = "task-a";

fn root(key: &str) -> ScopeRoot {
    ScopeRoot {
        kind: ScopeKind::Project,
        key: RowKey::new(key).unwrap(),
    }
}

/// The child space entry that binds [`PROJECT`] to `shared`.
fn child_entry(shared: &Shared) -> Entry {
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

async fn rename(replica: &mut Replica, title: &str) {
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
async fn vault(salt: u64, members: usize) -> (Replica, Vec<Replica>) {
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

        // The editor keeps its late edit and publishes it into the bound space.
        assert_eq!(title(&mut editor).await.as_deref(), Some("Late"));
        let captured = format!("SELECT COUNT(*) FROM sync_capture WHERE row_key = '{TASK}'");
        assert_eq!(editor.count(&captured).await, 1);
        let sealed = child.seal(&mut editor).await;
        assert!(sealed.invalid_rows.is_empty(), "{sealed:?}");
        assert!(sealed.changes >= 1, "{sealed:?}");
        assert_eq!(editor.count(&captured).await, 0);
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
