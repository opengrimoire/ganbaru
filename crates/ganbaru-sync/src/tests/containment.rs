//! Containment at apply: an operation of a shared space that writes, deletes, or creates a row
//! outside that space is held, a `ReferencedBy` parent keeps one referrer, rows whose parents
//! resolve in the space and roots with outward references apply, versions written outside the
//! batch's space are base versions any home version displaces, and unique classes are per space.

use ganbaru_sync_contracts::{
    Change, ChangeAction, Content, Envelope, Field, GroupValue, RowKey, SpaceId, Value,
    VersionVector,
};

use super::authorization::seal_after;
use super::block_on;
use super::engine::replicas;
use super::projects::{PROJECT, project_sql, task_sql};
use super::replica::{Replica, VAULT_ID, converge, quoted};
use super::seal_firewall::{NOTE_SQL, Shared, project_b_sql, row_space, sealed_create};
use crate::manifest::MergeKind;
use crate::manifest::vault::{chat, projects, quick_notes};
use crate::{ApplyReport, StoreOutcome};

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
async fn shared_vault(salt: u8) -> (Replica, Shared) {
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

/// The next operation of the shared space's writer carrying `changes`.
async fn forged(replica: &mut Replica, shared: &Shared, changes: Vec<Change>) -> Vec<u8> {
    let page = replica
        .engine
        .ops_after(
            &mut replica.conn,
            &shared.ctx,
            &VersionVector::new(),
            1024 * 1024,
        )
        .await
        .unwrap();
    let last = page
        .ops
        .iter()
        .filter_map(|bytes| {
            let operation = Envelope::decode(bytes).unwrap().operation().unwrap();
            (operation.writer == shared.writer.id()).then_some((operation.seq, bytes))
        })
        .max_by_key(|(seq, _)| *seq)
        .expect("the shared writer sealed an operation")
        .1
        .clone();
    let revision = Envelope::decode(&last)
        .unwrap()
        .operation()
        .unwrap()
        .header
        .authorization_revision;
    seal_after(
        &last,
        &shared.writer.key,
        Content::Changes(changes),
        revision,
        replica.now_ms + 1,
    )
}

/// Applies `changes` from the shared space's writer on a fresh installation of `replica`, after
/// running `prepare` there.
async fn receive_on_clone(
    replica: &mut Replica,
    shared: &Shared,
    index: usize,
    prepare: &str,
    changes: Vec<Change>,
) -> (Replica, ApplyReport) {
    let bytes = forged(replica, shared, changes).await;
    let mut receiver = replica.clone_installation(index).await;
    if !prepare.is_empty() {
        receiver.exec(prepare).await;
    }
    let outcomes = receiver
        .engine
        .store_many(
            &mut receiver.conn,
            &shared.ctx,
            &[bytes],
            receiver.now_ms + 1,
        )
        .await
        .unwrap();
    assert!(
        matches!(outcomes[..], [StoreOutcome::Stored { held: None }]),
        "{outcomes:?}"
    );
    let report = receiver
        .engine
        .apply(&mut receiver.conn, &shared.ctx, None, receiver.now_ms + 1)
        .await
        .unwrap();
    (receiver, report)
}

fn renamed(mut change: Change, key: &str) -> Change {
    change.row = RowKey::new(key).unwrap();
    change
}

/// `change` as a tombstone, or as a write of its groups that are not immutable.
fn acting(replica: &Replica, mut change: Change, action: ChangeAction) -> Change {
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
            ("create of a key the personal space holds", note),
            ("create under a personal parent", renamed(task_b, "task-x")),
            (
                "second referrer of a conversation",
                renamed(channel, "channel-2"),
            ),
        ];
        for (index, (case, change)) in (1..).zip(cases) {
            let (mut receiver, report) =
                receive_on_clone(&mut replica, &shared, index, "", vec![change]).await;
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

#[test]
fn apply_holds_a_channel_create_naming_an_existing_conversation() {
    block_on(async {
        let (mut replica, shared) = shared_vault(82).await;
        replica
            .exec(&format!(
                "INSERT INTO chat_conversations
                    (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
                 VALUES ('conversation-2', '{PROJECT}', 'channel', {created}, {created},
                         {created});",
                created = quoted("2027-01-01T00:00:00.000Z")
            ))
            .await;
        let mut shared = shared;
        let sealed = shared.seal(&mut replica).await;
        assert!(sealed.invalid_rows.is_empty(), "{sealed:?}");
        let channel = sealed_create(&mut replica, &shared.ctx, chat::CHANNELS_TABLE, CHANNEL).await;
        let mut change = renamed(channel, "channel-2");
        for group in &mut change.groups {
            let fields = group
                .value
                .fields()
                .iter()
                .map(|field| match field {
                    Field::Text(text) if text == CONVERSATION => {
                        Field::Text("conversation-2".into())
                    }
                    other => other.clone(),
                })
                .collect();
            *group = GroupValue::new(
                chat::CHANNELS_TABLE,
                group.group,
                Value::new(fields).unwrap(),
            );
        }
        let created_elsewhere = format!(
            "UPDATE sync_row_creations SET writer_id = {}
             WHERE table_id = {} AND row_key = 'conversation-2'",
            quoted_blob(&[0xAA; 16]),
            chat::CONVERSATIONS_TABLE.0
        );
        let (mut receiver, report) = receive_on_clone(
            &mut replica,
            &shared,
            1,
            &created_elsewhere,
            vec![change.clone()],
        )
        .await;
        assert_eq!(report.applied, 0, "{report:?}");
        assert!(report.held >= 1, "{report:?}");
        assert_eq!(
            receiver
                .count("SELECT COUNT(*) FROM chat_channels WHERE id = 'channel-2'")
                .await,
            0
        );

        let (mut receiver, report) =
            receive_on_clone(&mut replica, &shared, 2, "", vec![change]).await;
        assert_eq!(
            report.held, 0,
            "a group split by its writer applies: {report:?}"
        );
        assert_eq!(
            receiver
                .count("SELECT COUNT(*) FROM chat_channels WHERE id = 'channel-2'")
                .await,
            1
        );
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
        let (mut receiver, report) = receive_on_clone(&mut replica, &shared, 1, "", changes).await;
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
