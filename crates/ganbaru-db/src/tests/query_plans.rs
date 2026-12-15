use super::helpers::{assert_plan_uses, migrated_memory_pool, query_plan};

#[test]
fn hot_domain_queries_use_expected_indexes() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        let cases = [
            (
                "project task summaries",
                "SELECT status_id, COUNT(*) FROM project_tasks WHERE project_id = 'project-1' GROUP BY status_id",
                "idx_project_tasks_project_status",
            ),
            (
                "project dependency relationships",
                "SELECT * FROM project_task_dependencies WHERE blocked_task_id = 'task-1'",
                "idx_project_task_dependencies_blocked",
            ),
            (
                "Notes sidebar",
                "SELECT id FROM notes_pages WHERE in_trash = 0 AND archived = 0 ORDER BY last_edited_time DESC, title ASC LIMIT 50",
                "idx_notes_pages_active",
            ),
            (
                "Notes block children",
                "SELECT id FROM notes_blocks WHERE parent_block_id = 'block-1' AND in_trash = 0 ORDER BY order_key, id",
                "idx_notes_blocks_parent_block",
            ),
            (
                "Music session checkpoint",
                "SELECT device_id FROM music_session_checkpoints WHERE device_id = 'device:a'",
                "sqlite_autoindex_music_session_checkpoints_1",
            ),
            (
                "Distractions usage window",
                "SELECT id FROM distractions_usage_samples WHERE local_date >= '2026-07-01' AND local_date <= '2026-07-11' ORDER BY local_date, source_type, source_key",
                "idx_distractions_usage_samples_date_source",
            ),
            (
                "open Pomodoro run",
                "SELECT id FROM pomodoro_runs WHERE ended_at IS NULL LIMIT 1",
                "idx_pomodoro_runs_open",
            ),
            (
                "active Pomodoro segment",
                "SELECT id FROM pomodoro_segments WHERE status = 'active' LIMIT 1",
                "idx_pomodoro_segments_active",
            ),
            (
                "active Quick notes",
                "SELECT id FROM quick_notes WHERE archived = 0 AND trashed_at IS NULL ORDER BY pinned DESC, order_key ASC, id ASC LIMIT 60",
                "idx_quick_notes_active",
            ),
            (
                "tagged Quick notes",
                "SELECT id FROM quick_notes WHERE tag_id = 'tag-1' AND archived = 0 AND trashed_at IS NULL ORDER BY pinned DESC, order_key ASC, id ASC LIMIT 60",
                "idx_quick_notes_tag_active",
            ),
            (
                "sync apply chain start",
                "SELECT seq FROM sync_ops WHERE space_id = zeroblob(16) AND writer_id = zeroblob(16) AND seq < 300 AND group_continues = 0 ORDER BY seq DESC LIMIT 1",
                "idx_sync_ops_chain_ends",
            ),
            (
                "sync latest storage order",
                "SELECT max(stored_order) FROM sync_ops WHERE space_id = zeroblob(16)",
                "idx_sync_ops_stored_order",
            ),
            (
                "Chat reply page",
                "SELECT id, order_key FROM chat_conversation_items WHERE reply_thread_id = 'reply-thread:a' AND item_kind = 'message' ORDER BY order_key DESC, id DESC LIMIT 50",
                "idx_chat_conversation_items_reply_thread",
            ),
            (
                "recent Chat messages",
                "SELECT id FROM chat_conversation_items WHERE item_kind = 'message' AND created_at >= '2026-12-07T00:00:00.000Z' ORDER BY created_at DESC, id DESC LIMIT 50",
                "idx_chat_conversation_items_message_created",
            ),
            (
                "Chat message revision number",
                "SELECT revision FROM chat_communication_message_revisions_numbered WHERE id = 'revision:a'",
                "idx_chat_communication_message_revisions_message",
            ),
            (
                "open Chat work",
                "SELECT thread.conversation_id, assignment.state FROM chat_work_assignments assignment CROSS JOIN chat_reply_threads thread ON thread.id = assignment.reply_thread_id WHERE assignment.state IN ('queued', 'working', 'waiting_for_answer', 'waiting_for_approval', 'ready_for_review')",
                "idx_chat_work_assignments_open",
            ),
        ];
        for (name, sql, expected) in cases {
            let plan = query_plan(&pool, sql).await;
            assert_plan_uses(&plan, expected);
            assert!(
                !plan.contains("USE TEMP B-TREE"),
                "{name} uses a temporary sort:\n{plan}"
            );
        }
    });
}

#[test]
fn assignment_attention_indexes_serve_the_review_queue_and_successor_probe() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        for index in [
            "idx_chat_work_assignments_attention",
            "idx_chat_work_assignments_previous",
        ] {
            let exists: Option<i64> =
                sqlx::query_scalar("SELECT 1 FROM sqlite_schema WHERE type = 'index' AND name = ?")
                    .bind(index)
                    .fetch_optional(&pool)
                    .await
                    .unwrap();
            assert_eq!(exists, Some(1), "{index} is missing");
        }

        let queue = query_plan(
            &pool,
            "SELECT id FROM chat_work_assignments
             WHERE state IN ('waiting_for_answer', 'waiting_for_approval', 'ready_for_review', 'failed')
             ORDER BY state, updated_at DESC, id",
        )
        .await;
        assert_plan_uses(&queue, "idx_chat_work_assignments_attention");

        let successor = query_plan(
            &pool,
            "SELECT 1 FROM chat_work_assignments WHERE previous_assignment_id = 'assignment:a'",
        )
        .await;
        assert_plan_uses(&successor, "idx_chat_work_assignments_previous");
    });
}

#[test]
fn conversion_passes_read_only_the_rows_that_need_them() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        for table in [
            "calendar_event_archive_import_objects",
            "chat_agent_channel_memberships",
            "chat_conversation_memberships",
            "chat_conversation_read_cursors",
            "chat_reply_thread_read_cursors",
            "notes_comment_reactions",
            "notes_data_source_properties",
            "notes_data_source_property_options",
            "notes_page_property_values",
            "notes_relation_edges",
            "project_agents",
            "project_custom_field_values",
            "project_priorities",
            "project_task_dependencies",
            "project_task_event_links",
            "project_task_people",
            "project_task_tag_links",
            "project_view_preferences",
        ] {
            let plan = query_plan(
                &pool,
                &format!("SELECT * FROM {table} WHERE sync_key >= ?1 AND sync_key < ?2"),
            )
            .await;
            assert!(
                plan.contains(&format!("SEARCH {table} USING")) && plan.contains("sync_key>?"),
                "{table} reads more than its placeholder keys:\n{plan}"
            );
        }
        let emojis = query_plan(
            &pool,
            "SELECT id, asset_path FROM project_custom_emojis WHERE asset_byte_size IS NULL
             ORDER BY id",
        )
        .await;
        assert_plan_uses(&emojis, "idx_project_custom_emojis_unsized");
    });
}

#[test]
fn the_sync_status_and_seal_reads_seek_their_rows() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;

        let clocks = query_plan(
            &pool,
            "SELECT writer_id, max(clock) FROM sync_register_versions WHERE clock >= ?
             GROUP BY writer_id ORDER BY writer_id",
        )
        .await;
        assert_plan_uses(&clocks, "idx_sync_register_versions_clock (clock>?)");

        let conflicts = query_plan(
            &pool,
            "SELECT r.table_id, count(*) FROM sync_rows r
             WHERE r.conflict_mask <> 0 GROUP BY r.table_id ORDER BY r.table_id",
        )
        .await;
        assert_plan_uses(&conflicts, "idx_sync_rows_conflicts");

        let flagged = query_plan(
            &pool,
            "SELECT EXISTS (SELECT 1 FROM sync_rows WHERE recovery = 1)",
        )
        .await;
        assert_plan_uses(&flagged, "idx_sync_rows_recovery");

        let captured = "SELECT c.table_id, c.row_key, r.state FROM sync_capture c
             LEFT JOIN sync_rows r ON r.table_id = c.table_id AND r.row_key = c.row_key";
        let head = query_plan(
            &pool,
            &format!(
                "{captured} WHERE c.table_id = ?
                 AND c.created = 1 AND c.deleted = 0 AND c.held_until_ms IS NULL
                 ORDER BY c.row_key LIMIT ?"
            ),
        )
        .await;
        assert_plan_uses(&head, "SEARCH c USING PRIMARY KEY (table_id=?)");
        assert!(!head.contains("TEMP B-TREE"), "the head sorts:\n{head}");

        let edits = query_plan(
            &pool,
            &format!(
                "{captured}
                 WHERE (c.created = 0 OR c.deleted = 1 OR c.held_until_ms IS NOT NULL)
                   AND (c.held_until_ms IS NULL OR c.held_until_ms <= ?)"
            ),
        )
        .await;
        assert_plan_uses(&edits, "idx_sync_capture_edits");
    });
}
