//! Containment at apply: an operation of a shared space that writes, deletes, or creates a row
//! outside that space is held, a creation of a key another space holds is skipped and recorded
//! as a key collision together with the changes it covers, a `ReferencedBy` parent keeps one
//! referrer its writer saw, a
//! concurrent second referrer converges in either order, rows whose parents resolve in the space
//! and roots with outward references apply, versions written outside the batch's space are base
//! versions any home version displaces, and unique classes are per space.

use ganbaru_sync_contracts::{
    Change, ChangeAction, Content, Envelope, Field, GroupValue, Header, HlcClock, Operation,
    RowKey, Seq, SpaceId, Value, VersionVector, WriterId,
};

use super::block_on;
use super::engine::replicas;
use super::projects::{PROJECT, project_sql, task_sql};
use super::replica::{Identity, Replica, VAULT_ID, committed, converge, quoted};
use super::seal_firewall::{NOTE_SQL, Shared, project_b_sql, row_space, sealed_create};
use crate::manifest::MergeKind;
use crate::manifest::vault::{chat, projects, quick_notes};
use crate::{ApplyReport, SpaceContext, SpaceRecovery, StoreOutcome};

const CONVERSATION: &str = "conversation-1";
const CHANNEL: &str = "channel-1";

/// A conversation of [`PROJECT`] and the channel that names it.
fn channel_sql() -> String {
    let created = quoted("2027-01-01T00:00:00.000Z");
    format!(
        "INSERT INTO chat_conversations
            (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         VALUES ('{CONVERSATION}', '{PROJECT}', 'channel', {created}, {created}, {created});
         INSERT INTO chat_channels (id, project_id, conversation_id, name, created_at, updated_at)
         VALUES ('{CHANNEL}', '{PROJECT}', '{CONVERSATION}', 'design', {created}, {created});"
    )
}

/// A replica whose personal space holds a note and a second project, and whose shared space of
/// [`PROJECT`] holds the project, a task, and a channel with its conversation, all sealed.
pub(super) async fn shared_vault(salt: u8) -> (Replica, Shared) {
    let mut replica = Replica::new(0, u64::from(salt)).await;
    let mut shared = Shared::found(&mut replica, PROJECT, salt).await;
    shared.root(&mut replica, PROJECT, "active").await;
    replica
        .exec(&format!(
            "{NOTE_SQL}{}{}{}{}",
            project_sql(),
            task_sql("task-a", "Write", 1),
            project_b_sql(),
            channel_sql()
        ))
        .await;
    let personal = replica.seal().await.unwrap();
    assert!(personal.invalid_rows.is_empty(), "{personal:?}");
    let sealed = shared.seal(&mut replica).await;
    assert!(sealed.invalid_rows.is_empty(), "{sealed:?}");
    assert_eq!(
        row_space(&mut replica, chat::CHANNELS_TABLE, CHANNEL).await,
        Some(shared.ctx.space)
    );
    (replica, shared)
}

/// The last operation `writer` sealed into `ctx`, as `source` holds it.
async fn last_op(source: &mut Replica, ctx: &SpaceContext, writer: WriterId) -> Vec<u8> {
    let page = source
        .engine
        .ops_after(&mut source.conn, ctx, &VersionVector::new(), 1024 * 1024)
        .await
        .unwrap();
    page.ops
        .into_iter()
        .filter_map(|bytes| {
            let operation = Envelope::decode(&bytes).unwrap().operation().unwrap();
            (operation.writer == writer).then_some((operation.seq, bytes))
        })
        .max_by_key(|(seq, _)| *seq)
        .expect("the writer sealed an operation")
        .1
}

/// The operations `writer` sealed into `ctx`, as `source` holds them, in sequence order.
async fn ops_of(source: &mut Replica, ctx: &SpaceContext, writer: WriterId) -> Vec<Vec<u8>> {
    let page = source
        .engine
        .ops_after(&mut source.conn, ctx, &VersionVector::new(), 1024 * 1024)
        .await
        .unwrap();
    let mut ops: Vec<(Seq, Vec<u8>)> = page
        .ops
        .into_iter()
        .filter_map(|bytes| {
            let operation = Envelope::decode(&bytes).unwrap().operation().unwrap();
            (operation.writer == writer).then_some((operation.seq, bytes))
        })
        .collect();
    ops.sort_by_key(|(seq, _)| *seq);
    ops.into_iter().map(|(_, bytes)| bytes).collect()
}

/// The next operation of `writer` after its last on `source`, carrying `changes` and depending
/// on `dependencies`.
pub(super) async fn next_op(
    source: &mut Replica,
    ctx: &SpaceContext,
    writer: &Identity,
    changes: Vec<Change>,
    dependencies: Vec<(WriterId, Seq)>,
) -> Vec<u8> {
    let last = last_op(source, ctx, writer.id()).await;
    let envelope = Envelope::decode(&last).unwrap();
    let previous = envelope.operation().unwrap();
    Operation {
        space: previous.space,
        writer: previous.writer,
        seq: previous.seq + 1,
        previous_hash: envelope.hash(),
        header: Header {
            clock: HlcClock::new(previous.header.clock).tick(source.now_ms + 1),
            manifest_version: previous.header.manifest_version,
            authorization_revision: previous.header.authorization_revision,
            key_epoch: 0,
            group_continues: false,
            dependencies,
        },
        content: Content::Changes(changes),
    }
    .seal(&writer.key)
    .unwrap()
    .into_bytes()
}

/// Stores `ops` on `receiver` and applies them.
pub(super) async fn receive(
    receiver: &mut Replica,
    ctx: &SpaceContext,
    ops: &[Vec<u8>],
) -> ApplyReport {
    let outcomes = receiver
        .engine
        .store_many(&mut receiver.conn, ctx, ops, receiver.now_ms + 1)
        .await
        .unwrap();
    assert!(
        outcomes.iter().all(|outcome| matches!(
            outcome,
            StoreOutcome::Stored { held: None } | StoreOutcome::Duplicate
        )),
        "{outcomes:?}"
    );
    receiver
        .engine
        .apply(&mut receiver.conn, ctx, None, receiver.now_ms + 1)
        .await
        .unwrap()
}

/// Applies `changes` from the shared space's writer on a fresh installation of `replica`.
async fn receive_on_clone(
    replica: &mut Replica,
    shared: &Shared,
    index: usize,
    changes: Vec<Change>,
) -> (Replica, ApplyReport) {
    let bytes = next_op(replica, &shared.ctx, &shared.writer, changes, Vec::new()).await;
    let mut receiver = replica.clone_installation(index).await;
    let report = receive(&mut receiver, &shared.ctx, &[bytes]).await;
    (receiver, report)
}

/// Enrolls device `index` in the shared space and returns an installation of that device whose
/// writer has sealed a task under the root into the space.
async fn member(
    replica: &mut Replica,
    shared: &mut Shared,
    index: usize,
    seed: u8,
) -> (Replica, Identity) {
    let mut writer = shared.enroll(replica, index, seed).await;
    let mut device = replica.clone_installation(index).await;
    device.exec(&task_sql("task-m", "Review", 2)).await;
    let sealed = device
        .engine
        .seal(
            &mut device.conn,
            &shared.ctx,
            &mut writer.local(),
            device.now_ms,
        )
        .await
        .unwrap();
    assert!(sealed.sealed_ops >= 1, "{sealed:?}");
    assert!(sealed.invalid_rows.is_empty(), "{sealed:?}");
    (device, writer)
}

/// The shared writer's latest operation as a dependency.
async fn after_shared(replica: &mut Replica, shared: &Shared) -> Vec<(WriterId, Seq)> {
    let last = last_op(replica, &shared.ctx, shared.writer.id()).await;
    let seq = Envelope::decode(&last).unwrap().operation().unwrap().seq;
    vec![(shared.writer.id(), seq)]
}

fn renamed(mut change: Change, key: &str) -> Change {
    change.row = RowKey::new(key).unwrap();
    change
}

/// `channel` renamed to `key` and naming `conversation`.
fn naming(channel: Change, key: &str, conversation: &str) -> Change {
    let mut change = renamed(channel, key);
    for group in &mut change.groups {
        let fields = group
            .value
            .fields()
            .iter()
            .map(|field| match field {
                Field::Text(text) if text == CONVERSATION => Field::Text(conversation.into()),
                other => other.clone(),
            })
            .collect();
        *group = GroupValue::new(
            chat::CHANNELS_TABLE,
            group.group,
            Value::new(fields).unwrap(),
        );
    }
    change
}

/// SQL for a conversation of [`PROJECT`] with key `key`.
fn conversation_sql(key: &str) -> String {
    format!(
        "INSERT INTO chat_conversations
            (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         VALUES ('{key}', '{PROJECT}', 'channel', {created}, {created}, {created});",
        created = quoted("2027-01-01T00:00:00.000Z")
    )
}

/// SQL for a channel `key` of [`PROJECT`] naming `conversation`.
fn named_channel_sql(key: &str, conversation: &str) -> String {
    format!(
        "INSERT INTO chat_channels (id, project_id, conversation_id, name, created_at, updated_at)
         VALUES ('{key}', '{PROJECT}', '{conversation}', '{key}', {created}, {created});",
        created = quoted("2027-01-01T00:00:00.000Z")
    )
}

/// A shared vault whose writer sealed `conversation-2`, which no channel names, and a member
/// installation that has seen it.
async fn unnamed_conversation(salt: u8) -> (Replica, Shared, Replica, Identity) {
    let (mut replica, mut shared) = shared_vault(salt).await;
    replica.exec(&conversation_sql("conversation-2")).await;
    let sealed = shared.seal(&mut replica).await;
    assert!(sealed.invalid_rows.is_empty(), "{sealed:?}");
    let (device, member) = member(&mut replica, &mut shared, 7, salt.wrapping_add(10)).await;
    (replica, shared, device, member)
}

async fn channels_named(replica: &mut Replica, conversation: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM chat_channels WHERE conversation_id = ?")
        .bind(conversation)
        .fetch_one(&mut replica.conn)
        .await
        .unwrap()
}

#[test]
fn apply_holds_a_member_create_of_an_existing_conversation_with_a_channel_naming_it() {
    block_on(async {
        let (mut replica, shared, mut device, member) = unnamed_conversation(84).await;
        let conversation = sealed_create(
            &mut replica,
            &shared.ctx,
            chat::CONVERSATIONS_TABLE,
            "conversation-2",
        )
        .await;
        let channel = sealed_create(&mut replica, &shared.ctx, chat::CHANNELS_TABLE, CHANNEL).await;
        let seen = after_shared(&mut replica, &shared).await;
        let bytes = next_op(
            &mut device,
            &shared.ctx,
            &member,
            vec![conversation, naming(channel, "channel-2", "conversation-2")],
            seen,
        )
        .await;
        let mut receiver = device.clone_installation(9).await;
        let report = receive(&mut receiver, &shared.ctx, &[bytes]).await;
        assert_eq!(report.applied, 0, "{report:?}");
        assert!(report.held >= 1, "{report:?}");
        assert_eq!(channels_named(&mut receiver, "conversation-2").await, 0);
    });
}

#[test]
fn apply_holds_a_member_channel_naming_a_conversation_it_created_after_another_writer() {
    block_on(async {
        let (mut replica, shared, mut device, member) = unnamed_conversation(85).await;
        let conversation = sealed_create(
            &mut replica,
            &shared.ctx,
            chat::CONVERSATIONS_TABLE,
            "conversation-2",
        )
        .await;
        let channel = sealed_create(&mut replica, &shared.ctx, chat::CHANNELS_TABLE, CHANNEL).await;
        let seen = after_shared(&mut replica, &shared).await;
        let mut receiver = device.clone_installation(9).await;
        let create = next_op(&mut device, &shared.ctx, &member, vec![conversation], seen).await;
        let report = receive(&mut receiver, &shared.ctx, &[create]).await;
        assert_eq!(report.held, 0, "{report:?}");
        assert_eq!(report.applied, 1, "{report:?}");

        let claim = next_op(
            &mut receiver,
            &shared.ctx,
            &member,
            vec![naming(channel, "channel-2", "conversation-2")],
            Vec::new(),
        )
        .await;
        let report = receive(&mut receiver, &shared.ctx, &[claim]).await;
        assert_eq!(report.applied, 0, "{report:?}");
        assert!(report.held >= 1, "{report:?}");
        assert_eq!(channels_named(&mut receiver, "conversation-2").await, 0);
    });
}

#[test]
fn apply_admits_a_channel_naming_a_conversation_its_writer_created_earlier() {
    block_on(async {
        let (mut replica, shared, _, _) = unnamed_conversation(86).await;
        let channel = sealed_create(&mut replica, &shared.ctx, chat::CHANNELS_TABLE, CHANNEL).await;
        let (mut receiver, report) = receive_on_clone(
            &mut replica,
            &shared,
            2,
            vec![naming(channel, "channel-2", "conversation-2")],
        )
        .await;
        assert_eq!(
            report.held, 0,
            "a group split by its writer applies: {report:?}"
        );
        assert_eq!(channels_named(&mut receiver, "conversation-2").await, 1);
    });
}

/// The channels, conversations, tasks, and recorded homes of a replica.
async fn chat_state(replica: &mut Replica) -> Vec<(i64, String, Option<Vec<u8>>, String)> {
    sqlx::query_as(
        "SELECT r.table_id, r.row_key, r.space_id, COALESCE(c.conversation_id, '')
         FROM sync_rows r LEFT JOIN chat_channels c ON r.row_key = c.id
         ORDER BY r.table_id, r.row_key",
    )
    .fetch_all(&mut replica.conn)
    .await
    .unwrap()
}

#[test]
fn apply_converges_concurrent_referrers_of_one_conversation_in_either_order() {
    block_on(async {
        let (mut replica, mut shared) = shared_vault(87).await;
        let (mut device, mut member) = member(&mut replica, &mut shared, 7, 97).await;
        let mut first = replica.clone_installation(1).await;
        let mut second = replica.clone_installation(2).await;
        receive(
            &mut first,
            &shared.ctx,
            &ops_of(&mut device, &shared.ctx, member.id()).await,
        )
        .await;
        receive(
            &mut second,
            &shared.ctx,
            &ops_of(&mut device, &shared.ctx, member.id()).await,
        )
        .await;

        for (source, channel, task) in [
            (&mut replica, "channel-a", "task-w2"),
            (&mut device, "channel-b", "task-m2"),
        ] {
            source
                .exec(&format!(
                    "{}{}",
                    conversation_sql("conversation-3"),
                    named_channel_sql(channel, "conversation-3")
                ))
                .await;
            let writer = if channel == "channel-a" {
                &mut shared.writer
            } else {
                &mut member
            };
            let sealed = source
                .engine
                .seal(
                    &mut source.conn,
                    &shared.ctx,
                    &mut writer.local(),
                    source.now_ms,
                )
                .await
                .unwrap();
            assert!(sealed.invalid_rows.is_empty(), "{sealed:?}");
            source.exec(&task_sql(task, "Follow up", 3)).await;
            let sealed = source
                .engine
                .seal(
                    &mut source.conn,
                    &shared.ctx,
                    &mut writer.local(),
                    source.now_ms,
                )
                .await
                .unwrap();
            assert!(sealed.invalid_rows.is_empty(), "{sealed:?}");
        }
        let from_shared = ops_of(&mut replica, &shared.ctx, shared.writer.id()).await;
        let from_member = ops_of(&mut device, &shared.ctx, member.id()).await;

        for (receiver, order) in [
            (&mut first, [&from_shared, &from_member]),
            (&mut second, [&from_member, &from_shared]),
        ] {
            for ops in order {
                let report = receive(receiver, &shared.ctx, ops).await;
                assert_eq!(report.held, 0, "{report:?}");
            }
            for task in ["task-w2", "task-m2"] {
                let count: i64 =
                    sqlx::query_scalar("SELECT COUNT(*) FROM project_tasks WHERE id = ?")
                        .bind(task)
                        .fetch_one(&mut receiver.conn)
                        .await
                        .unwrap();
                assert_eq!(count, 1, "{task} applies, so its writer is not blocked");
            }
        }
        assert_eq!(chat_state(&mut first).await, chat_state(&mut second).await);
    });
}

/// `change` as a tombstone, or as a write of its groups that are not immutable.
pub(super) fn acting(replica: &Replica, mut change: Change, action: ChangeAction) -> Change {
    change.action = action;
    match action {
        ChangeAction::Tombstone => change.groups.clear(),
        ChangeAction::Write => {
            let table = replica.engine.manifest().table(change.table).unwrap();
            change.groups.retain(|carried| {
                table
                    .groups
                    .iter()
                    .any(|group| group.id == carried.group && group.kind != MergeKind::Immutable)
            });
        }
        ChangeAction::Create => {}
    }
    change
}

#[test]
fn apply_holds_shared_space_changes_to_rows_outside_the_space() {
    block_on(async {
        let (mut replica, shared) = shared_vault(81).await;
        let personal = replica.ctx.clone();
        let note = sealed_create(&mut replica, &personal, quick_notes::NOTES_TABLE, "note-1").await;
        let task_b = sealed_create(&mut replica, &personal, projects::TASKS_TABLE, "task-b").await;
        let channel = sealed_create(&mut replica, &shared.ctx, chat::CHANNELS_TABLE, CHANNEL).await;
        let cases = [
            (
                "write of a personal row",
                acting(&replica, note.clone(), ChangeAction::Write),
            ),
            (
                "tombstone of a personal row",
                acting(&replica, note.clone(), ChangeAction::Tombstone),
            ),
            ("create under a personal parent", renamed(task_b, "task-x")),
            (
                "second referrer of a conversation",
                renamed(channel, "channel-2"),
            ),
        ];
        for (index, (case, change)) in (1..).zip(cases) {
            let (mut receiver, report) =
                receive_on_clone(&mut replica, &shared, index, vec![change]).await;
            assert_eq!(report.applied, 0, "{case}: {report:?}");
            assert!(report.held >= 1, "{case}: {report:?}");
            assert_eq!(
                receiver
                    .count("SELECT COUNT(*) FROM chat_channels WHERE id = 'channel-2'")
                    .await,
                0,
                "{case}"
            );
            assert_eq!(
                receiver
                    .count("SELECT COUNT(*) FROM project_tasks WHERE id = 'task-x'")
                    .await,
                0,
                "{case}"
            );
            assert_eq!(
                row_space(&mut receiver, quick_notes::NOTES_TABLE, "note-1").await,
                Some(personal.space),
                "{case}"
            );
        }
    });
}

/// The key collisions `replica` records, as `(table, key)` pairs in order.
async fn collisions(replica: &mut Replica) -> Vec<(u16, String)> {
    replica
        .engine
        .space_recoveries(&mut replica.conn)
        .await
        .unwrap()
        .into_iter()
        .filter_map(|entry| match entry {
            SpaceRecovery::KeyCollision { table, row_key, .. } => Some((table.0, row_key)),
            _ => None,
        })
        .collect()
}

fn sequence(bytes: &[u8]) -> Seq {
    Envelope::decode(bytes).unwrap().operation().unwrap().seq
}

#[test]
fn apply_skips_a_shared_space_create_of_a_personal_key_and_the_changes_it_covers() {
    block_on(async {
        let (mut replica, shared) = shared_vault(86).await;
        let personal = replica.ctx.clone();
        let note = sealed_create(&mut replica, &personal, quick_notes::NOTES_TABLE, "note-1").await;
        let project_b = sealed_create(
            &mut replica,
            &personal,
            projects::PROJECTS_TABLE,
            "project-b",
        )
        .await;
        let task_b = sealed_create(&mut replica, &personal, projects::TASKS_TABLE, "task-b").await;
        let first = next_op(
            &mut replica,
            &shared.ctx,
            &shared.writer,
            vec![note.clone(), project_b, renamed(task_b, "task-x")],
            Vec::new(),
        )
        .await;
        let mut receiver = replica.clone_installation(1).await;
        let report = receive(&mut receiver, &shared.ctx, std::slice::from_ref(&first)).await;
        assert_eq!((report.applied, report.held), (1, 0), "{report:?}");
        assert_eq!(
            row_space(&mut receiver, quick_notes::NOTES_TABLE, "note-1").await,
            Some(personal.space)
        );
        assert_eq!(
            row_space(&mut receiver, projects::PROJECTS_TABLE, "project-b").await,
            Some(personal.space)
        );
        assert_eq!(
            receiver
                .count("SELECT COUNT(*) FROM project_tasks WHERE id = 'task-x'")
                .await,
            0
        );
        let mut expected = vec![
            (quick_notes::NOTES_TABLE.0, "note-1".to_string()),
            (projects::PROJECTS_TABLE.0, "project-b".to_string()),
            (projects::TASKS_TABLE.0, "task-x".to_string()),
        ];
        expected.sort();
        assert_eq!(collisions(&mut receiver).await, expected);

        // The colliding writer's later write of the key is skipped too.
        let change = acting(&receiver, note, ChangeAction::Write);
        let write = next_op(
            &mut receiver,
            &shared.ctx,
            &shared.writer,
            vec![change],
            Vec::new(),
        )
        .await;
        let report = receive(&mut receiver, &shared.ctx, &[write]).await;
        assert_eq!((report.applied, report.held), (1, 0), "{report:?}");
        assert_eq!(
            row_space(&mut receiver, quick_notes::NOTES_TABLE, "note-1").await,
            Some(personal.space)
        );
        assert_eq!(collisions(&mut receiver).await, expected);
    });
}

#[test]
fn apply_holds_a_write_of_a_collided_key_whose_writer_did_not_see_the_collision() {
    block_on(async {
        let (mut replica, mut shared) = shared_vault(87).await;
        let personal = replica.ctx.clone();
        let note = sealed_create(&mut replica, &personal, quick_notes::NOTES_TABLE, "note-1").await;
        let (mut device, member) = member(&mut replica, &mut shared, 7, 97).await;
        let first = next_op(
            &mut replica,
            &shared.ctx,
            &shared.writer,
            vec![note.clone()],
            Vec::new(),
        )
        .await;
        let mut ops = vec![first.clone()];
        ops.extend(ops_of(&mut device, &shared.ctx, member.id()).await);
        let seen = vec![(shared.writer.id(), sequence(&first))];
        for (saw, dependencies) in [(false, Vec::new()), (true, seen)] {
            let change = acting(&device, note.clone(), ChangeAction::Write);
            let write = next_op(
                &mut device,
                &shared.ctx,
                &member,
                vec![change],
                dependencies,
            )
            .await;
            let mut receiver = replica.clone_installation(if saw { 2 } else { 1 }).await;
            let mut received = ops.clone();
            received.push(write);
            let report = receive(&mut receiver, &shared.ctx, &received).await;
            assert_eq!(report.held, usize::from(!saw), "saw {saw}: {report:?}");
            assert_eq!(
                row_space(&mut receiver, quick_notes::NOTES_TABLE, "note-1").await,
                Some(personal.space),
                "saw {saw}"
            );
        }
    });
}

#[test]
fn apply_admits_rows_under_the_root_and_a_root_with_outward_references() {
    block_on(async {
        let (mut replica, shared) = shared_vault(83).await;
        let space = shared.ctx.space;
        let task = sealed_create(&mut replica, &shared.ctx, projects::TASKS_TABLE, "task-a").await;
        let project =
            sealed_create(&mut replica, &shared.ctx, projects::PROJECTS_TABLE, PROJECT).await;
        let changes = vec![
            acting(&replica, project, ChangeAction::Write),
            renamed(task, "task-new"),
        ];
        let (mut receiver, report) = receive_on_clone(&mut replica, &shared, 1, changes).await;
        assert_eq!(report.held, 0, "{report:?}");
        assert_eq!(report.applied, 1, "{report:?}");
        assert_eq!(
            row_space(&mut receiver, projects::TASKS_TABLE, "task-new").await,
            Some(space)
        );
        assert_eq!(
            receiver
                .count("SELECT COUNT(*) FROM project_tasks WHERE id = 'task-new'")
                .await,
            1
        );
    });
}

#[test]
fn merge_displaces_a_base_version_written_outside_the_batch_space() {
    block_on(async {
        let mut pair = replicas(2).await;
        pair[0]
            .exec("INSERT INTO quick_notes (id, title, order_key) VALUES ('note-1', 'One', 'a0')")
            .await;
        converge(&mut pair).await;
        let foreign = quoted_blob(&[0xAA; 16]);
        pair[1]
            .exec(&format!(
                "UPDATE sync_register_versions SET writer_id = {foreign}
                 WHERE table_id = {} AND row_key = 'note-1'",
                quick_notes::NOTES_TABLE.0
            ))
            .await;
        pair[0]
            .exec("UPDATE quick_notes SET title = 'Rewritten' WHERE id = 'note-1'")
            .await;
        pair[0].seal().await.unwrap();
        let foreign_versions =
            format!("SELECT COUNT(*) FROM sync_register_versions WHERE writer_id = {foreign}");
        let before = pair[1].count(&foreign_versions).await;
        let (first, rest) = pair.split_at_mut(1);
        rest[0].pull(&mut first[0]).await;
        let receiver = &mut rest[0];
        assert!(receiver.count(&foreign_versions).await < before);
        assert_eq!(
            receiver
                .scalar_text("SELECT title FROM quick_notes WHERE id = 'note-1'")
                .await
                .as_deref(),
            Some("Rewritten")
        );
        assert_eq!(
            receiver
                .count("SELECT COUNT(*) FROM sync_rows WHERE conflict_mask <> 0")
                .await,
            0
        );
    });
}

#[test]
fn repair_keeps_one_unique_class_per_space() {
    block_on(async {
        let mut replica = Replica::new(0, 84).await;
        replica
            .exec(
                "INSERT INTO quick_note_tags (id, name, order_key) VALUES ('tag-a', 'Work', 'a0')",
            )
            .await;
        replica.seal().await.unwrap();
        let other = SpaceId::from_slice(&[0x5A; 16]).unwrap();
        let other_blob = quoted_blob(other.as_bytes());
        let personal = quoted_blob(replica.ctx.space.as_bytes());
        let table = quick_notes::TAGS_TABLE.0;
        let copy = |key: &str, space: &str| {
            format!(
                "INSERT INTO sync_rows (table_id, row_key, space_id, state)
                 SELECT table_id, '{key}', {space}, state FROM sync_rows
                 WHERE table_id = {table} AND row_key = 'tag-a';
                 INSERT INTO sync_register_versions
                    (table_id, row_key, group_id, writer_id, seq, clock, value_hash, value)
                 SELECT table_id, '{key}', group_id, writer_id, seq, clock, value_hash, value
                 FROM sync_register_versions WHERE table_id = {table} AND row_key = 'tag-a';"
            )
        };
        replica
            .exec(&format!(
                "INSERT INTO sync_spaces (space_id, vault_id, kind, parent_space_id, created_at_ms)
                 VALUES ({other_blob}, '{VAULT_ID}', 'shared', {personal}, 1);
                 {}",
                copy("tag-b", &other_blob)
            ))
            .await;
        let (entries, contested) =
            crate::repair::recompute_classes(&replica.engine, &mut replica.conn)
                .await
                .unwrap();
        assert!(contested.is_empty(), "{contested:?}");
        let tag_classes: Vec<_> = entries
            .iter()
            .filter(|((table_id, _, _), _)| *table_id == i64::from(table))
            .collect();
        assert_eq!(tag_classes.len(), 2, "{tag_classes:?}");
        assert_ne!(tag_classes[0].0, tag_classes[1].0);

        replica.exec(&copy("tag-c", &personal)).await;
        let (_, contested) = crate::repair::recompute_classes(&replica.engine, &mut replica.conn)
            .await
            .unwrap();
        assert_eq!(contested.len(), 1, "{contested:?}");
    });
}

/// A SQL blob literal.
fn quoted_blob(bytes: &[u8]) -> String {
    let hex: String = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
    format!("X'{hex}'")
}

/// The keys `author` creates the message `item-b`, its first revision, and its reference
/// `ref-b` under.
fn outside_reference_keys(author: &str) -> (String, String, String) {
    let item = committed("item-b", author);
    let revision = format!("{item}:0");
    (item, revision, committed("ref-b", author))
}

/// SQL posting, in [`CONVERSATION`] and as `author`, a message whose reference `ref-b` names
/// the channel `channel-b` of the second project, which lives in the personal space.
fn outside_reference_sql(author: &str) -> String {
    let created = quoted("2027-01-02T00:00:00.000Z");
    let (item, revision, reference) = outside_reference_keys(author);
    let author = quoted(author);
    format!(
        "INSERT INTO chat_conversations
            (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         VALUES ('conversation-b', 'project-b', 'channel', {created}, {created}, {created});
         INSERT INTO chat_channels (id, project_id, conversation_id, name, created_at, updated_at)
         VALUES ('channel-b', 'project-b', 'conversation-b', 'private', {created}, {created});
         INSERT INTO chat_participants
            (id, participant_kind, display_name, created_at, updated_at)
         VALUES ({author}, 'human', 'Founder', {created}, {created});
         INSERT INTO chat_conversation_items
            (id, conversation_id, reply_thread_id, item_kind, order_key, created_at)
         VALUES ('{item}', '{CONVERSATION}', NULL, 'message', 'c001', {created});
         INSERT INTO chat_communication_messages
            (item_id, author_participant_id, created_at, author_label_snapshot)
         VALUES ('{item}', {author}, {created}, 'Founder');
         INSERT INTO chat_communication_message_revisions
            (id, message_item_id, normalized_markdown, created_at)
         VALUES ('{revision}', '{item}', '#private', {created});
         INSERT INTO chat_message_references
            (id, message_revision_id, reference_kind, label_snapshot, plain_text_projection,
             start_offset, end_offset, ordinal, created_at)
         VALUES ('{reference}', '{revision}', 'channel', '#private', '#private', 0, 8, 0,
                 {created});
         INSERT INTO chat_channel_reference_targets
            (reference_id, channel_id, source_conversation_id, destination_conversation_id)
         VALUES ('{reference}', 'channel-b', 'conversation-b', '{CONVERSATION}');
         UPDATE chat_communication_messages SET current_revision_id = '{revision}'
         WHERE item_id = '{item}';"
    )
}

#[test]
fn a_chat_reference_to_a_channel_of_another_space_stays_out_of_the_space() {
    block_on(async {
        let (mut replica, mut shared) = shared_vault(0x5d).await;
        let author = replica.person.public_key().contact_id();
        let (_, revision, reference) = outside_reference_keys(&author);
        replica.exec(&outside_reference_sql(&author)).await;
        replica.seal().await.unwrap();
        let sealed = shared.seal(&mut replica).await;
        assert!(sealed.denied_changes >= 1, "{sealed:?}");
        assert_eq!(
            row_space(&mut replica, chat::REVISIONS_TABLE, &revision).await,
            Some(shared.ctx.space)
        );
        assert_ne!(
            row_space(&mut replica, chat::CHANNEL_TARGETS_TABLE, &reference).await,
            Some(shared.ctx.space)
        );
    });
}
