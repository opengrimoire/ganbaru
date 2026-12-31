//! The seal firewall: captures seal only into the space their row lives in, captures under a
//! pending scope root wait for the bind, a row never moves across spaces by a seal, a row whose
//! two resolutions disagree is refused, a change that reaches a seal outside its space aborts
//! the seal, and captures homed in a space that removed the device are discarded.

use ganbaru_contacts::PersonKeyPair;
use ganbaru_sync_contracts::{
    Change, ChangeAction, Content, DeviceRole, Digest32, Entry, Envelope, Proposal, Remove, RowKey,
    ScopeKind, ScopeRoot, SignedCharter, SpaceId, SpaceKind, TableId, VersionVector, derived_key,
    sign_charter, sign_proposal,
};
use sqlx::Connection;

use super::block_on;
use super::calendar::{calendar_sql, event_sql};
use super::notes::CREATED;
use super::projects::{PROJECT, project_sql, task_sql};
use super::replica::{
    ANCHOR_DEVICE_ID, Identity, Replica, VAULT_ID, anchor_admin, anchor_device_key, device_id,
    device_key, enroll_entry, install_bound_charter, quoted, rank, test_charter,
};
use super::write_rules::{CONVERSATION, conversation_sql};
use crate::manifest::vault::calendar::EVENTS_TABLE;
use crate::manifest::vault::chat::{
    CHANNELS_TABLE, CONVERSATIONS_TABLE, MEMBERSHIP_KEY_PREFIX, MEMBERSHIPS_TABLE,
};
use crate::manifest::vault::{projects, quick_notes};
use crate::merge::{self, Batch};
use crate::seal::{SealReport, SealSlot};
use crate::{SpaceContext, SyncError, SyncResult, sql};

const PROJECT_B: &str = "project-b";
/// The channel [`conversation_sql`] creates.
pub(super) const CHANNEL: &str = "channel-shared";

/// A shared space of the replica's vault rooted at a project, with the replica's device
/// enrolled and a writer of its own.
pub(super) struct Shared {
    pub(super) ctx: SpaceContext,
    pub(super) writer: Identity,
    /// The writer that sequences the space's authorization log.
    pub(super) anchor: Identity,
    pub(super) charter: Digest32,
    signed: SignedCharter,
}

impl Shared {
    /// Founds the space of project `root`, records it, and enrolls the replica's device.
    pub(super) async fn found(replica: &mut Replica, root: &str, salt: u8) -> Self {
        let root = ScopeRoot {
            kind: ScopeKind::Project,
            key: RowKey::new(root).unwrap(),
        };
        Self::found_root(replica, root, salt).await
    }

    /// Founds the space of `root`, records it, and enrolls the replica's device.
    pub(super) async fn found_root(replica: &mut Replica, root: ScopeRoot, salt: u8) -> Self {
        let parent = replica.ctx.space;
        Self::found_under(replica, parent, root, salt).await
    }

    /// As [`Self::found_root`], with `parent` in place of the replica's own space.
    pub(super) async fn found_under(
        replica: &mut Replica,
        parent: SpaceId,
        root: ScopeRoot,
        salt: u8,
    ) -> Self {
        let person: &PersonKeyPair = &replica.person;
        let mut charter = test_charter(person, replica.ctx.space).charter;
        charter.kind = SpaceKind::Shared { parent, root };
        charter.space = charter.shared_space_id().unwrap();
        let charter = sign_charter(&charter, person).unwrap();
        let ctx = SpaceContext {
            space: charter.charter.space,
            person_key: person.public_key(),
        };
        sqlx::query(
            "INSERT INTO sync_spaces (space_id, vault_id, kind, parent_space_id, created_at_ms)
             VALUES (?, ?, 'shared', ?, 1)",
        )
        .bind(ctx.space.as_bytes().as_slice())
        .bind(VAULT_ID)
        .bind(parent.as_bytes().as_slice())
        .execute(&mut replica.conn)
        .await
        .unwrap();
        install_bound_charter(&replica.engine, &mut replica.conn, &ctx, &charter).await;
        let admin = anchor_admin(person);
        let proposal = sign_proposal(
            &Proposal {
                space: ctx.space,
                charter: charter.hash(),
                author: admin.public_key(),
                created_at_ms: replica.now_ms as i64,
                entry: enroll_entry(person, replica.index, DeviceRole::Member),
            },
            &admin,
        )
        .unwrap();
        let mut anchor = Identity::new(
            [salt; 32],
            &anchor_device_key(person),
            ANCHOR_DEVICE_ID,
            None,
        );
        replica
            .engine
            .sequence_proposal(
                &mut replica.conn,
                &ctx,
                &proposal,
                [0; 32],
                &mut anchor.local(),
                replica.now_ms,
            )
            .await
            .unwrap()
            .unwrap();
        let writer = Identity::new(
            [salt.wrapping_add(1); 32],
            &device_key(person, replica.index),
            &device_id(replica.index),
            None,
        );
        Self {
            ctx,
            writer,
            anchor,
            charter: charter.hash(),
            signed: charter,
        }
    }

    /// Records the space on another installation of the vault, as an invitation carries its
    /// charter, and holds it there with `writer`.
    pub(super) async fn install_on(&self, replica: &mut Replica, writer: Identity) {
        let SpaceKind::Shared { parent, .. } = &self.signed.charter.kind else {
            unreachable!("the space is shared");
        };
        sqlx::query(
            "INSERT INTO sync_spaces (space_id, vault_id, kind, parent_space_id, created_at_ms)
             VALUES (?, ?, 'shared', ?, 1) ON CONFLICT (space_id) DO NOTHING",
        )
        .bind(self.ctx.space.as_bytes().as_slice())
        .bind(VAULT_ID)
        .bind(parent.as_bytes().as_slice())
        .execute(&mut replica.conn)
        .await
        .unwrap();
        install_bound_charter(&replica.engine, &mut replica.conn, &self.ctx, &self.signed).await;
        replica.hold(self.ctx.clone(), writer);
    }

    /// Sequences `entry` in the space, signed by the admin key of its owner.
    pub(super) async fn sequence_as_admin(&mut self, replica: &mut Replica, entry: Entry) {
        let admin = anchor_admin(&replica.person);
        let proposal = sign_proposal(
            &Proposal {
                space: self.ctx.space,
                charter: self.charter,
                author: admin.public_key(),
                created_at_ms: replica.now_ms as i64,
                entry,
            },
            &admin,
        )
        .unwrap();
        replica
            .engine
            .sequence_proposal(
                &mut replica.conn,
                &self.ctx,
                &proposal,
                [0; 32],
                &mut self.anchor.local(),
                replica.now_ms,
            )
            .await
            .unwrap()
            .unwrap();
    }

    /// Enrolls device `index` as a member of the space and returns a writer of that device.
    pub(super) async fn enroll(
        &mut self,
        replica: &mut Replica,
        index: usize,
        seed: u8,
    ) -> Identity {
        self.enroll_as(replica, index, seed, DeviceRole::Member)
            .await
    }

    /// Enrolls device `index` in the space with `role` and returns a writer of that device.
    pub(super) async fn enroll_as(
        &mut self,
        replica: &mut Replica,
        index: usize,
        seed: u8,
        role: DeviceRole,
    ) -> Identity {
        let entry = enroll_entry(&replica.person, index, role);
        self.sequence_as_admin(replica, entry).await;
        Identity::new(
            [seed; 32],
            &device_key(&replica.person, index),
            &device_id(index),
            None,
        )
    }

    /// Records the space's root as `state`, active or pending.
    pub(super) async fn root(&self, replica: &mut Replica, key: &str, state: &str) {
        let revision = (state == "active").then_some(1_i64);
        sqlx::query(
            "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
             VALUES ('project', ?, ?, ?, ?)",
        )
        .bind(key)
        .bind(self.ctx.space.as_bytes().as_slice())
        .bind(state)
        .bind(revision)
        .execute(&mut replica.conn)
        .await
        .unwrap();
    }

    /// Seals the replica's captures for the space: as the space's anchor on the device that
    /// anchors it, which emits the baseline, and as [`Self::writer`] elsewhere.
    pub(super) async fn seal(&mut self, replica: &mut Replica) -> SealReport {
        let writer = match replica.device_id == ANCHOR_DEVICE_ID {
            true => &mut self.anchor,
            false => &mut self.writer,
        };
        replica
            .engine
            .seal(
                &mut replica.conn,
                &self.ctx,
                &mut writer.local(),
                replica.now_ms,
            )
            .await
            .unwrap()
    }

    /// Removes `device_id` from the space as its anchor.
    async fn remove(&mut self, replica: &mut Replica, device_id: &str) {
        let admin = anchor_admin(&replica.person);
        let proposal = sign_proposal(
            &Proposal {
                space: self.ctx.space,
                charter: self.charter,
                author: admin.public_key(),
                created_at_ms: replica.now_ms as i64,
                entry: Entry::Remove(Remove {
                    device_id: device_id.to_owned(),
                }),
            },
            &admin,
        )
        .unwrap();
        replica
            .engine
            .sequence_proposal(
                &mut replica.conn,
                &self.ctx,
                &proposal,
                [8; 32],
                &mut self.anchor.local(),
                replica.now_ms,
            )
            .await
            .unwrap()
            .unwrap();
    }
}

/// A second project in the group of [`project_sql`], with one section, one status, and a task.
pub(super) fn project_b_sql() -> String {
    let created = quoted("2027-01-01T00:00:00.000Z");
    let first = quoted(&rank(1));
    format!(
        "INSERT INTO projects (id, name, created_at, updated_at) VALUES ('project-b', 'Second', {created}, {created}); INSERT INTO collaboration_placements (id, group_id, order_key) VALUES ('project-b', 'group-shared', {second});
         INSERT INTO project_sections (id, project_id, name, created_at, updated_at, order_key)
         VALUES ('section-b-1', 'project-b', 'Backlog', {created}, {created}, {first});
         INSERT INTO project_statuses
             (id, project_id, name, category, terminal, created_at, updated_at, order_key)
         VALUES ('status-b-1', 'project-b', 'Open', 'not_started', 0, {created}, {created},
                 {first});
         INSERT INTO project_tasks
             (id, project_id, section_id, status_id, title, section_order_key, status_order_key,
              created_at, updated_at)
         VALUES ('task-b', 'project-b', 'section-b-1', 'status-b-1', 'Plan', {first}, {first},
                 {created}, {created});",
        second = quoted(&rank(2)),
    )
}

pub(super) const NOTE_SQL: &str =
    "INSERT INTO quick_notes (id, title, order_key) VALUES ('note-1', 'Groceries', 'a0');";

/// The recorded home of a row.
pub(super) async fn row_space(replica: &mut Replica, table: TableId, key: &str) -> Option<SpaceId> {
    let space: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT space_id FROM sync_rows WHERE table_id = ? AND row_key = ?")
            .bind(merge::table_param(table))
            .bind(key)
            .fetch_optional(&mut replica.conn)
            .await
            .unwrap();
    space.map(|bytes| SpaceId::from_slice(&bytes).unwrap())
}

async fn captured(replica: &mut Replica, table: TableId, key: &str) -> bool {
    replica
        .count(&format!(
            "SELECT COUNT(*) FROM sync_capture WHERE table_id = {} AND row_key = '{key}'",
            table.0
        ))
        .await
        == 1
}

/// Change operations sealed into `space`.
async fn change_ops(replica: &mut Replica, space: SpaceId) -> i64 {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM sync_ops o JOIN sync_writers w
           ON w.space_id = o.space_id AND w.writer_id = o.writer_id
         WHERE o.space_id = ? AND w.device_id = ? AND o.seq > 1",
    )
    .bind(space.as_bytes().as_slice())
    .bind(&replica.device_id)
    .fetch_one(&mut replica.conn)
    .await
    .unwrap()
}

#[test]
fn seal_captures_across_three_spaces_seal_into_three_batches() {
    block_on(async {
        let mut replica = Replica::new(0, 401).await;
        let mut first = Shared::found(&mut replica, PROJECT, 40).await;
        let mut second = Shared::found(&mut replica, PROJECT_B, 50).await;
        first.root(&mut replica, PROJECT, "active").await;
        second.root(&mut replica, PROJECT_B, "active").await;
        replica
            .exec(&format!(
                "{NOTE_SQL}{}{}{}",
                project_sql(),
                task_sql("task-a", "Write", 1),
                project_b_sql()
            ))
            .await;

        let personal = replica.seal().await.unwrap();
        assert!(personal.sealed_ops >= 1, "{personal:?}");
        assert!(personal.invalid_rows.is_empty(), "{personal:?}");
        assert!(personal.other_space_rows > 0, "{personal:?}");
        assert_eq!(
            row_space(&mut replica, quick_notes::NOTES_TABLE, "note-1").await,
            Some(replica.ctx.space)
        );
        assert_eq!(
            row_space(&mut replica, projects::GROUPS_TABLE, "group-shared").await,
            Some(replica.ctx.space)
        );
        assert_eq!(
            row_space(&mut replica, projects::TASKS_TABLE, "task-a").await,
            None
        );
        assert!(captured(&mut replica, projects::TASKS_TABLE, "task-a").await);

        let sealed_first = first.seal(&mut replica).await;
        assert!(sealed_first.sealed_ops >= 1, "{sealed_first:?}");
        assert!(sealed_first.invalid_rows.is_empty(), "{sealed_first:?}");
        let sealed_second = second.seal(&mut replica).await;
        assert!(sealed_second.sealed_ops >= 1, "{sealed_second:?}");
        assert!(sealed_second.invalid_rows.is_empty(), "{sealed_second:?}");

        assert_eq!(replica.count("SELECT COUNT(*) FROM sync_capture").await, 0);
        for (table, key, space) in [
            (projects::PROJECTS_TABLE, PROJECT, first.ctx.space),
            (projects::TASKS_TABLE, "task-a", first.ctx.space),
            (projects::SECTIONS_TABLE, "section-a", first.ctx.space),
            (projects::PROJECTS_TABLE, PROJECT_B, second.ctx.space),
            (projects::TASKS_TABLE, "task-b", second.ctx.space),
            (projects::STATUSES_TABLE, "status-b-1", second.ctx.space),
        ] {
            assert_eq!(
                row_space(&mut replica, table, key).await,
                Some(space),
                "{key}"
            );
        }
        for space in [replica.ctx.space, first.ctx.space, second.ctx.space] {
            assert!(change_ops(&mut replica, space).await >= 1);
        }
    });
}

#[test]
fn seal_captures_under_a_pending_root_wait_for_the_bind() {
    block_on(async {
        let mut replica = Replica::new(0, 402).await;
        let mut shared = Shared::found(&mut replica, PROJECT, 60).await;
        shared.root(&mut replica, PROJECT, "pending").await;
        replica
            .exec(&format!(
                "{}{}",
                project_sql(),
                task_sql("task-a", "Write", 1)
            ))
            .await;

        let personal = replica.seal().await.unwrap();
        assert!(personal.pending_scope_rows > 0, "{personal:?}");
        assert!(personal.invalid_rows.is_empty(), "{personal:?}");
        let pending = shared.seal(&mut replica).await;
        assert_eq!(pending.changes, 0, "{pending:?}");
        assert!(pending.pending_scope_rows > 0, "{pending:?}");
        for (table, key) in [
            (projects::PROJECTS_TABLE, PROJECT),
            (projects::TASKS_TABLE, "task-a"),
        ] {
            assert!(captured(&mut replica, table, key).await, "{key}");
            assert_eq!(row_space(&mut replica, table, key).await, None, "{key}");
        }

        replica
            .exec("UPDATE sync_scopes SET state = 'active', bound_revision = 1")
            .await;
        let bound = shared.seal(&mut replica).await;
        assert_eq!(bound.pending_scope_rows, 0, "{bound:?}");
        assert_eq!(
            row_space(&mut replica, projects::TASKS_TABLE, "task-a").await,
            Some(shared.ctx.space)
        );
    });
}

#[test]
fn seal_discards_captures_homed_in_a_space_that_removed_the_device() {
    block_on(async {
        let mut replica = Replica::new(0, 403).await;
        let mut shared = Shared::found(&mut replica, PROJECT, 70).await;
        shared.root(&mut replica, PROJECT, "active").await;
        replica
            .exec(&format!(
                "{NOTE_SQL}{}{}",
                project_sql(),
                task_sql("task-a", "Write", 1)
            ))
            .await;
        replica.seal().await.unwrap();
        let sealed = shared.seal(&mut replica).await;
        assert!(sealed.sealed_ops >= 1, "{sealed:?}");
        assert_eq!(replica.count("SELECT COUNT(*) FROM sync_capture").await, 0);

        let device = replica.device_id.clone();
        shared.remove(&mut replica, &device).await;
        // The installation sequenced the removal as the space's anchor; its own writer applying
        // the space records its device as the local one again.
        replica
            .engine
            .apply(
                &mut replica.conn,
                &shared.ctx,
                Some(&mut shared.writer.local()),
                replica.now_ms,
            )
            .await
            .unwrap();
        replica
            .exec(&format!(
                "UPDATE project_tasks SET title = 'Late' WHERE id = 'task-a';
                 UPDATE quick_notes SET title = 'Market' WHERE id = 'note-1';
                 {}",
                task_sql("task-new", "New", 2)
            ))
            .await;
        let personal = replica.seal().await.unwrap();
        assert!(personal.removed_space_rows >= 2, "{personal:?}");
        assert!(personal.invalid_rows.is_empty(), "{personal:?}");
        assert_eq!(personal.other_space_rows, 0, "{personal:?}");
        assert_eq!(replica.count("SELECT COUNT(*) FROM sync_capture").await, 0);
        assert_eq!(
            row_space(&mut replica, quick_notes::NOTES_TABLE, "note-1").await,
            Some(replica.ctx.space)
        );
        assert_eq!(
            row_space(&mut replica, projects::TASKS_TABLE, "task-new").await,
            None
        );
    });
}

#[test]
fn seal_refuses_a_capture_that_moves_its_row_across_spaces() {
    block_on(async {
        let mut replica = Replica::new(0, 403).await;
        replica
            .exec(&format!(
                "{}{}",
                project_sql(),
                task_sql("task-a", "Write", 1)
            ))
            .await;
        replica.seal().await.unwrap();
        let mut shared = Shared::found(&mut replica, PROJECT, 70).await;
        shared.root(&mut replica, PROJECT, "active").await;
        replica
            .exec("UPDATE project_tasks SET title = 'Rewrite' WHERE id = 'task-a'")
            .await;

        for report in [
            shared.seal(&mut replica).await,
            replica.seal().await.unwrap(),
        ] {
            assert_eq!(report.changes, 0, "{report:?}");
            assert!(
                report
                    .invalid_rows
                    .iter()
                    .any(|row| row.row_key == "task-a" && row.reason == "row moves across spaces"),
                "{report:?}"
            );
        }
        assert!(captured(&mut replica, projects::TASKS_TABLE, "task-a").await);
        assert_eq!(
            row_space(&mut replica, projects::TASKS_TABLE, "task-a").await,
            Some(replica.ctx.space)
        );
    });
}

#[test]
fn seal_refuses_a_row_whose_home_walks_disagree() {
    block_on(async {
        let mut replica = Replica::new(0, 405).await;
        replica
            .exec(&format!(
                "{}{}",
                project_sql(),
                task_sql("task-a", "Write", 1)
            ))
            .await;
        replica.seal().await.unwrap();
        let mut shared = Shared::found(&mut replica, PROJECT, 90).await;
        shared.root(&mut replica, PROJECT, "active").await;
        // The task keeps its recorded personal home while its project now roots the shared
        // space, so the resolver places a new checklist item in the shared space and the
        // separate walk places it with the task.
        replica
            .exec(&format!(
                "INSERT INTO project_checklist_items (id, task_id, title, order_key)
                 VALUES ('item-a', 'task-a', 'Draft', {});",
                quoted(&rank(1)),
            ))
            .await;

        for report in [
            replica.seal().await.unwrap(),
            shared.seal(&mut replica).await,
        ] {
            assert!(
                report
                    .invalid_rows
                    .iter()
                    .any(|row| row.row_key == "item-a" && row.reason == "home walks disagree"),
                "{report:?}"
            );
        }
        assert!(captured(&mut replica, projects::CHECKLIST_TABLE, "item-a").await);
        assert_eq!(
            row_space(&mut replica, projects::CHECKLIST_TABLE, "item-a").await,
            None
        );
    });
}

#[test]
fn seal_does_not_hold_a_change_that_names_a_kept_row_with_sync_state() {
    block_on(async {
        let mut replica = Replica::new(0, 406).await;
        let mut shared = Shared::found(&mut replica, PROJECT, 100).await;
        shared.root(&mut replica, PROJECT, "active").await;
        replica.exec(&project_sql()).await;
        replica.seal().await.unwrap();
        shared.seal(&mut replica).await;
        assert_eq!(
            row_space(&mut replica, projects::PROJECTS_TABLE, PROJECT).await,
            Some(shared.ctx.space)
        );

        // A personal event names the shared project, whose rename waits for the shared seal.
        replica
            .exec(&format!(
                "UPDATE projects SET name = 'Renamed' WHERE id = {project};
                 {}{}
                 UPDATE calendar_events SET project_id = {project} WHERE id = 'event-a';",
                calendar_sql(),
                event_sql("event-a", "uid-a", "Standup"),
                project = quoted(PROJECT),
            ))
            .await;
        let personal = replica.seal().await.unwrap();
        assert!(personal.invalid_rows.is_empty(), "{personal:?}");
        assert!(personal.other_space_rows >= 1, "{personal:?}");
        assert!(captured(&mut replica, projects::PROJECTS_TABLE, PROJECT).await);
        assert!(!captured(&mut replica, EVENTS_TABLE, "event-a").await);
        assert_eq!(
            row_space(&mut replica, EVENTS_TABLE, "event-a").await,
            Some(replica.ctx.space)
        );
    });
}

/// Deleting the project of a channel shared through its own space cascades to the channel, its
/// conversation, and the conversation's derived-key memberships. Whichever of the two spaces
/// seals first, the channel space seals the same tombstones, none naming a project-space row,
/// so its members drop them too.
#[test]
fn seal_carries_a_cascade_across_spaces_in_either_seal_order() {
    let mut sealed_by_order = Vec::new();
    for project_first in [true, false] {
        sealed_by_order.push(block_on(async {
            let mut replica = Replica::new(0, 409).await;
            let member = replica.person.public_key().contact_id();
            let membership_key =
                derived_key(MEMBERSHIP_KEY_PREFIX, &[CONVERSATION, &member]).unwrap();
            let mut project = Shared::found(&mut replica, PROJECT, 140).await;
            project.root(&mut replica, PROJECT, "active").await;
            let root = ScopeRoot {
                kind: ScopeKind::ChatChannel,
                key: RowKey::new(CHANNEL).unwrap(),
            };
            let mut channel = Shared::found_root(&mut replica, root, 150).await;
            replica
                .exec(&format!(
                    "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
                     VALUES ('chat_channel', {channel}, X'{space}', 'active', 1);
                     {}{}
                     INSERT INTO chat_participants
                        (id, participant_kind, display_name, created_at, updated_at)
                     VALUES ({member}, 'human', 'Someone', {created}, {created});
                     INSERT INTO chat_conversation_memberships
                        (conversation_id, participant_id, sync_key, created_at, updated_at)
                     VALUES ({conversation}, {member}, {key}, {created}, {created});",
                    project_sql(),
                    conversation_sql(),
                    channel = quoted(CHANNEL),
                    space = hex(channel.ctx.space),
                    member = quoted(&member),
                    conversation = quoted(CONVERSATION),
                    key = quoted(membership_key.as_str()),
                    created = quoted(CREATED),
                ))
                .await;
            replica.seal().await.unwrap();
            project.seal(&mut replica).await;
            channel.seal(&mut replica).await;
            for (table, key) in [
                (CHANNELS_TABLE, CHANNEL),
                (CONVERSATIONS_TABLE, CONVERSATION),
                (MEMBERSHIPS_TABLE, membership_key.as_str()),
            ] {
                assert_eq!(
                    row_space(&mut replica, table, key).await,
                    Some(channel.ctx.space),
                    "{key}"
                );
            }
            let before = space_changes(&mut replica, &channel.ctx).await.len();

            replica
                .exec(&format!(
                    "DELETE FROM projects WHERE id = {}",
                    quoted(PROJECT)
                ))
                .await;
            let order = if project_first {
                [&mut project, &mut channel]
            } else {
                [&mut channel, &mut project]
            };
            for shared in order {
                let report = shared.seal(&mut replica).await;
                assert!(report.invalid_rows.is_empty(), "{report:?}");
            }

            assert_eq!(replica.count("SELECT COUNT(*) FROM sync_capture").await, 0);
            for (table, name, column, key) in [
                (CHANNELS_TABLE, "chat_channels", "id", CHANNEL),
                (CONVERSATIONS_TABLE, "chat_conversations", "id", CONVERSATION),
                (
                    MEMBERSHIPS_TABLE,
                    "chat_conversation_memberships",
                    "sync_key",
                    membership_key.as_str(),
                ),
            ] {
                assert_eq!(
                    replica
                        .count(&format!(
                            "SELECT COUNT(*) FROM {name} WHERE {column} = {}",
                            quoted(key)
                        ))
                        .await,
                    0,
                    "project first {project_first}: {key} stays deleted"
                );
                // The membership stays live in sync state, hidden by its conversation.
                let expected = match table == MEMBERSHIPS_TABLE {
                    true => merge::RowState::Live,
                    false => merge::RowState::Tombstoned,
                };
                assert_eq!(
                    merge::row_state(&mut replica.conn, table, key)
                        .await
                        .unwrap(),
                    Some(expected),
                    "project first {project_first}: {key}"
                );
            }
            let sealed: Vec<_> = space_changes(&mut replica, &channel.ctx)
                .await
                .into_iter()
                .skip(before)
                .map(|change| (change.table, change.row, change.action, change.cause))
                .collect();
            for (table, row, action, cause) in &sealed {
                assert_ne!(*table, projects::PROJECTS_TABLE, "{row:?}");
                if let Some(cause) = cause {
                    assert_eq!(
                        row_space(&mut replica, cause.table, cause.row.as_str()).await,
                        Some(channel.ctx.space),
                        "project first {project_first}: {row:?} {action:?} names a cause of its own space"
                    );
                }
            }
            for (table, key) in [
                (CHANNELS_TABLE, CHANNEL),
                (CONVERSATIONS_TABLE, CONVERSATION),
            ] {
                assert!(
                    sealed.iter().any(|(sealed_table, row, action, _)| *sealed_table == table
                        && row.as_str() == key
                        && *action == ChangeAction::Tombstone),
                    "project first {project_first}: the channel space seals {key}'s tombstone"
                );
            }
            sealed
        }));
    }
    assert_eq!(
        sealed_by_order[0], sealed_by_order[1],
        "both seal orders publish the same channel-space changes"
    );
}

/// Every change the operations of the space of `ctx` carry, in log order.
pub(super) async fn space_changes(replica: &mut Replica, ctx: &SpaceContext) -> Vec<Change> {
    let mut known = VersionVector::new();
    let mut changes = Vec::new();
    loop {
        let page = replica
            .engine
            .ops_after(&mut replica.conn, ctx, &known, 64 * 1024)
            .await
            .unwrap();
        for bytes in &page.ops {
            let envelope = Envelope::decode(bytes).unwrap();
            known.advance(envelope.writer, envelope.seq);
            if let Content::Changes(sealed) = envelope.operation().unwrap().content {
                changes.extend(sealed);
            }
        }
        if !page.more {
            return changes;
        }
    }
}

/// Uppercase hexadecimal of a space id, for SQL blob literals.
fn hex(space: SpaceId) -> String {
    space
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect()
}

#[test]
fn seal_verify_aborts_a_change_outside_the_sealed_space() {
    block_on(async {
        let mut replica = Replica::new(0, 407).await;
        let mut shared = Shared::found(&mut replica, PROJECT, 110).await;
        shared.root(&mut replica, PROJECT, "active").await;
        replica.exec(&format!("{NOTE_SQL}{}", project_sql())).await;
        replica.seal().await.unwrap();
        shared.seal(&mut replica).await;
        let before = change_ops(&mut replica, shared.ctx.space).await;

        let change = Change {
            table: quick_notes::NOTES_TABLE,
            row: RowKey::new("note-1").unwrap(),
            action: ChangeAction::Tombstone,
            groups: Vec::new(),
            replaced_by: None,
            cause: None,
        };
        let refused = seal_past_routing(&mut replica, &mut shared, vec![change]).await;
        assert!(
            matches!(
                &refused,
                Err(SyncError::SealFirewall { table, row_key })
                    if *table == quick_notes::NOTES_TABLE && row_key == "note-1"
            ),
            "{refused:?}"
        );

        assert_eq!(change_ops(&mut replica, shared.ctx.space).await, before);
        assert_eq!(
            replica
                .scalar_text(
                    "SELECT state FROM sync_rows WHERE table_id = 2 AND row_key = 'note-1'"
                )
                .await
                .as_deref(),
            Some("live")
        );
    });
}

#[test]
fn seal_verify_aborts_a_recorded_row_moved_under_a_parent_of_another_space() {
    block_on(async {
        let mut replica = Replica::new(0, 408).await;
        let mut first = Shared::found(&mut replica, PROJECT, 120).await;
        let mut second = Shared::found(&mut replica, PROJECT_B, 130).await;
        first.root(&mut replica, PROJECT, "active").await;
        second.root(&mut replica, PROJECT_B, "active").await;
        replica
            .exec(&format!(
                "{}{}{}",
                project_sql(),
                task_sql("task-a", "Write", 1),
                project_b_sql()
            ))
            .await;
        replica.seal().await.unwrap();
        first.seal(&mut replica).await;
        second.seal(&mut replica).await;
        let before = change_ops(&mut replica, first.ctx.space).await;

        // A write of the first space's task that carries the second project's id, as a repair
        // that routing never saw would carry it. Only the project group travels, since the
        // write rules already drop a task naming a section or status of another space.
        let mut change =
            sealed_create(&mut replica, &second.ctx, projects::TASKS_TABLE, "task-b").await;
        change.row = RowKey::new("task-a").unwrap();
        change.action = ChangeAction::Write;
        change.groups.retain(|value| value.group.get() == 0);
        let refused = seal_past_routing(&mut replica, &mut first, vec![change]).await;
        assert!(
            matches!(
                &refused,
                Err(SyncError::SealFirewall { table, row_key })
                    if *table == projects::TASKS_TABLE && row_key == "task-a"
            ),
            "{refused:?}"
        );
        assert_eq!(change_ops(&mut replica, first.ctx.space).await, before);
    });
}

/// Seals `changes` into `shared` past routing, the way a repair or replay reaches a seal, and
/// rolls the transaction back.
async fn seal_past_routing(
    replica: &mut Replica,
    shared: &mut Shared,
    changes: Vec<Change>,
) -> SyncResult<()> {
    let mut tx = replica.conn.begin().await.unwrap();
    sql::begin_engine_write(&mut tx).await.unwrap();
    let mut batch = Batch::load(&mut tx, shared.ctx.space).await.unwrap();
    let mut writer = shared.writer.local();
    let mut slot = SealSlot::new(Some(&mut writer));
    let (sealer, writer) = slot
        .open(
            &replica.engine,
            &mut tx,
            &shared.ctx,
            &mut batch,
            replica.now_ms,
        )
        .await
        .unwrap()
        .unwrap();
    sealer
        .seal_changes(
            &replica.engine,
            &mut tx,
            &shared.ctx,
            &mut batch,
            writer,
            changes,
            None,
            replica.now_ms,
            &mut SealReport::default(),
        )
        .await
}

/// The create of row `key` of `table` sealed into the space of `ctx`.
pub(super) async fn sealed_create(
    replica: &mut Replica,
    ctx: &SpaceContext,
    table: TableId,
    key: &str,
) -> Change {
    let page = replica
        .engine
        .ops_after(&mut replica.conn, ctx, &VersionVector::new(), 1024 * 1024)
        .await
        .unwrap();
    page.ops
        .iter()
        .filter_map(|bytes| {
            match Envelope::decode(bytes)
                .unwrap()
                .operation()
                .unwrap()
                .content
            {
                Content::Changes(changes) => Some(changes),
                _ => None,
            }
        })
        .flatten()
        .find(|change| {
            change.table == table
                && change.row.as_str() == key
                && change.action == ChangeAction::Create
        })
        .expect("the row's create is sealed")
}
