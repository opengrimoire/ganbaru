//! Purging a shared space from a device that left it: the space's rows leave the device without
//! an operation, the other spaces keep theirs, and the personal space, the anchor, and a parent
//! space are never purged, nor a space a row outside it still references.

use super::block_on;
use super::notes::CREATED;
use super::projects::{PROJECT, project_sql, task_sql};
use super::replica::quoted;
use super::replica::{ANCHOR_DEVICE_ID, Replica};
use super::seal_firewall::{CHANNEL, NOTE_SQL, Shared, row_space};
use super::write_rules::{CONVERSATION, conversation_sql};
use crate::manifest::vault::{chat, notes, projects, quick_notes};
use crate::{PurgeRefusal, PurgeReport, SpaceContext, SyncError};

async fn purge(
    replica: &mut Replica,
    ctx: &SpaceContext,
    device: &str,
) -> Result<PurgeReport, PurgeRefusal> {
    replica
        .engine
        .purge_space(&mut replica.conn, ctx, device)
        .await
        .unwrap()
}

#[test]
fn a_purge_deletes_the_rows_the_space_homes_without_capturing_them() {
    block_on(async {
        let mut replica = Replica::new(0, 653).await;
        let mut shared = Shared::found(&mut replica, PROJECT, 81).await;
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
        let personal = replica.ctx.clone();
        let personal_ops_sql = format!(
            "SELECT COUNT(*) FROM sync_ops WHERE space_id = x'{}'",
            hex(personal.space.as_bytes())
        );
        let personal_ops = replica.count(&personal_ops_sql).await;
        let device = replica.device_id.clone();

        assert_eq!(
            purge(&mut replica, &personal, &device).await,
            Err(PurgeRefusal::Personal)
        );
        assert_eq!(
            purge(&mut replica, &shared.ctx, ANCHOR_DEVICE_ID).await,
            Err(PurgeRefusal::Anchor)
        );
        let homed = replica
            .count(&format!(
                "SELECT COUNT(*) FROM sync_rows WHERE space_id = x'{}'",
                hex(shared.ctx.space.as_bytes())
            ))
            .await;
        assert!(homed >= 2, "{homed}");

        let report = purge(&mut replica, &shared.ctx, &device).await.unwrap();
        assert_eq!(usize::try_from(homed).unwrap(), report.rows);
        assert_eq!(report.unknown_table_rows, 0);
        for table in ["projects", "project_tasks"] {
            assert!(report.tables.contains(table), "{:?}", report.tables);
        }
        assert!(!report.tables.contains("quick_notes"));
        assert_eq!(
            replica
                .count(&format!(
                    "SELECT COUNT(*) FROM projects WHERE id = '{PROJECT}'"
                ))
                .await,
            0
        );
        assert_eq!(
            replica
                .count("SELECT COUNT(*) FROM project_tasks WHERE id = 'task-a'")
                .await,
            0
        );
        assert_eq!(
            row_space(&mut replica, projects::TASKS_TABLE, "task-a").await,
            None
        );
        // The personal space keeps its rows and records nothing of the purge.
        assert_eq!(
            replica
                .count("SELECT COUNT(*) FROM quick_notes WHERE id = 'note-1'")
                .await,
            1
        );
        assert_eq!(
            row_space(&mut replica, quick_notes::NOTES_TABLE, "note-1").await,
            Some(personal.space)
        );
        assert_eq!(replica.count("SELECT COUNT(*) FROM sync_capture").await, 0);
        for table in [
            "sync_spaces",
            "sync_writers",
            "sync_scopes",
            "sync_auth_envelopes",
        ] {
            assert_eq!(
                replica
                    .count(&format!(
                        "SELECT COUNT(*) FROM {table} WHERE space_id = x'{}'",
                        hex(shared.ctx.space.as_bytes())
                    ))
                    .await,
                0,
                "{table}"
            );
        }
        assert_eq!(replica.count(&personal_ops_sql).await, personal_ops);
        assert!(matches!(
            replica
                .engine
                .purge_space(&mut replica.conn, &shared.ctx, &device)
                .await,
            Err(SyncError::UnknownSpace)
        ));
    });
}

#[test]
fn a_space_that_parents_another_is_purged_only_after_its_child() {
    block_on(async {
        let mut replica = Replica::new(0, 654).await;
        let shared = Shared::found(&mut replica, PROJECT, 82).await;
        let child = Shared::found(&mut replica, "project-b", 83).await;
        replica
            .exec(&format!(
                "UPDATE sync_spaces SET parent_space_id = x'{}' WHERE space_id = x'{}'",
                hex(shared.ctx.space.as_bytes()),
                hex(child.ctx.space.as_bytes())
            ))
            .await;
        let device = replica.device_id.clone();
        assert_eq!(
            purge(&mut replica, &shared.ctx, &device).await,
            Err(PurgeRefusal::HasChildren)
        );
        purge(&mut replica, &child.ctx, &device).await.unwrap();
        purge(&mut replica, &shared.ctx, &device).await.unwrap();
    });
}

#[test]
fn a_purge_is_refused_while_a_row_outside_the_space_references_a_row_it_homes() {
    block_on(async {
        let mut replica = Replica::new(0, 655).await;
        let mut shared = Shared::found(&mut replica, PROJECT, 84).await;
        shared.root(&mut replica, PROJECT, "active").await;
        replica
            .exec(&format!(
                "{}{}",
                project_sql(),
                task_sql("task-a", "Write", 1)
            ))
            .await;
        replica.seal().await.unwrap();
        shared.seal(&mut replica).await;
        // A personal page linked to the shared project, which the purge would clear silently.
        replica
            .exec(&format!(
                "INSERT INTO notes_pages (id, parent_type, project_id, title)
                 VALUES ('linked-page', 'workspace', '{PROJECT}', 'Linked');"
            ))
            .await;
        let device = replica.device_id.clone();
        let homed_sql = format!(
            "SELECT COUNT(*) FROM sync_rows WHERE space_id = x'{}'",
            hex(shared.ctx.space.as_bytes())
        );
        let homed = replica.count(&homed_sql).await;

        // Unhomed, and then homed in another space, the page refuses the purge alike.
        assert_eq!(
            purge(&mut replica, &shared.ctx, &device).await,
            Err(PurgeRefusal::ReferencedFrom("notes_pages"))
        );
        replica
            .exec(&format!(
                "INSERT INTO sync_rows (table_id, row_key, space_id, state)
                 VALUES ({}, 'linked-page', x'{}', 'live');",
                notes::PAGES_TABLE.0,
                hex(replica.ctx.space.as_bytes())
            ))
            .await;
        assert_eq!(
            purge(&mut replica, &shared.ctx, &device).await,
            Err(PurgeRefusal::ReferencedFrom("notes_pages"))
        );
        assert_eq!(replica.count(&homed_sql).await, homed);
        assert_eq!(
            replica
                .count(&format!(
                    "SELECT COUNT(*) FROM notes_pages WHERE project_id = '{PROJECT}'"
                ))
                .await,
            1,
            "a refused purge changes nothing"
        );

        // Once the link is cleared as an ordinary edit, the purge goes ahead. The space's own
        // task references its project from inside the space and never refuses it.
        replica
            .exec(
                "UPDATE notes_pages SET project_id = NULL WHERE id = 'linked-page';
                 UPDATE project_tasks SET title = 'Unsealed' WHERE id = 'task-a';",
            )
            .await;
        let report = purge(&mut replica, &shared.ctx, &device).await.unwrap();
        assert_eq!(report.unsealed_rows, 1, "{report:?}");
        assert_eq!(report.recovery_rows, 0, "{report:?}");
        assert_eq!(
            replica
                .count("SELECT COUNT(*) FROM notes_pages WHERE id = 'linked-page'")
                .await,
            1
        );
    });
}

#[test]
fn a_purge_deletes_personal_rows_that_cascade_from_the_space_as_captured_edits() {
    block_on(async {
        let mut replica = Replica::new(0, 656).await;
        let mut shared = Shared::found(&mut replica, PROJECT, 85).await;
        shared.root(&mut replica, PROJECT, "active").await;
        replica
            .exec(&format!("{}{}", project_sql(), conversation_sql()))
            .await;
        replica.seal().await.unwrap();
        shared.seal(&mut replica).await;
        assert_eq!(
            row_space(&mut replica, chat::CHANNELS_TABLE, CHANNEL).await,
            Some(shared.ctx.space)
        );
        // The person's own scheduled message to the shared channel and read cursor of its
        // conversation live in the personal space and cascade from the space's rows.
        replica
            .exec(&format!(
                "INSERT INTO chat_participants
                    (id, participant_kind, display_name, created_at, updated_at)
                 VALUES ('person-a', 'human', 'Ana', {created}, {created});
                 INSERT INTO chat_conversation_read_cursors
                    (conversation_id, participant_id, sync_key, updated_at)
                 VALUES ({conversation}, 'person-a', 'cursor-a', {created});
                 INSERT INTO chat_scheduled_messages
                    (id, client_command_id, channel_id, executing_device_id, request_data,
                     scheduled_for, created_at, updated_at)
                 VALUES ('scheduled-a', 'command-a', '{CHANNEL}', 'device-1', '{{}}',
                         {created}, {created}, {created});",
                conversation = quoted(CONVERSATION),
                created = quoted(CREATED),
            ))
            .await;
        replica.seal().await.unwrap();
        assert_eq!(
            row_space(&mut replica, chat::SCHEDULED_TABLE, "scheduled-a").await,
            Some(replica.ctx.space)
        );
        let device = replica.device_id.clone();

        let report = purge(&mut replica, &shared.ctx, &device).await.unwrap();

        assert_eq!(report.cleared_personal_rows, 2, "{report:?}");
        assert!(report.tables.contains("chat_channels"), "{report:?}");
        for (table, key) in [
            (chat::SCHEDULED_TABLE, "scheduled-a"),
            (chat::CONVERSATION_CURSORS_TABLE, "cursor-a"),
        ] {
            assert_eq!(
                replica
                    .count(&format!(
                        "SELECT COUNT(*) FROM sync_capture
                         WHERE table_id = {} AND row_key = '{key}'",
                        table.0
                    ))
                    .await,
                1,
                "{key} is deleted as an edit the person's other devices receive"
            );
        }
        assert_eq!(
            replica
                .count("SELECT COUNT(*) FROM chat_scheduled_messages")
                .await,
            0
        );
        assert_eq!(
            replica
                .count("SELECT COUNT(*) FROM chat_participants WHERE id = 'person-a'")
                .await,
            1
        );
        replica.seal().await.unwrap();
        assert_eq!(replica.count("SELECT COUNT(*) FROM sync_capture").await, 0);
    });
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn a_purge_removes_the_late_changes_of_its_space_and_no_others() {
    block_on(async {
        let mut replica = Replica::new(0, 654).await;
        let mut shared = Shared::found(&mut replica, PROJECT, 83).await;
        shared.root(&mut replica, PROJECT, "active").await;
        replica.exec(&format!("{NOTE_SQL}{}", project_sql())).await;
        replica.seal().await.unwrap();
        shared.seal(&mut replica).await;
        // The shared space keeps one entry of a row it homes and one of a row that never landed.
        let entries = [
            (shared.ctx.space, projects::PROJECTS_TABLE, PROJECT),
            (shared.ctx.space, projects::TASKS_TABLE, "task-never"),
            (replica.ctx.space, quick_notes::NOTES_TABLE, "note-1"),
        ];
        for (space, table, key) in entries {
            replica
                .exec(&format!(
                    "INSERT INTO sync_late_changes
                         (space_id, removal_revision, table_id, row_key, change)
                     VALUES (x'{}', 2, {}, '{key}', 'values')",
                    hex(space.as_bytes()),
                    table.0
                ))
                .await;
        }
        let device = replica.device_id.clone();

        purge(&mut replica, &shared.ctx, &device).await.unwrap();

        assert_eq!(
            replica
                .scalar_text("SELECT group_concat(row_key) FROM sync_late_changes")
                .await
                .as_deref(),
            Some("note-1")
        );
    });
}
