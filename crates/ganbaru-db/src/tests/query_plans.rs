use super::helpers::{assert_plan_uses, migrated_memory_pool, query_plan};
use crate::test_support::plan_guard;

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
fn triggers_delete_search_rows_by_rowid() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        let search_tables: Vec<String> = sqlx::query_scalar(
            "SELECT name FROM sqlite_schema
             WHERE type = 'table' AND sql LIKE 'CREATE VIRTUAL TABLE%USING fts5%'",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        let triggers: Vec<(String, String)> =
            sqlx::query_as("SELECT name, sql FROM sqlite_schema WHERE type = 'trigger'")
                .fetch_all(&pool)
                .await
                .unwrap();
        let mut checked = 0;
        for (trigger, sql) in &triggers {
            for table in &search_tables {
                let start = format!("DELETE FROM {table}");
                for (position, _) in sql.match_indices(&start) {
                    let statement = sql[position..].split(';').next().unwrap();
                    let statement = statement
                        .split_whitespace()
                        .map(|word| {
                            let closing = word.trim_start_matches(|c: char| c != ')').len();
                            let (value, end) = word.split_at(word.len() - closing);
                            if value.starts_with("OLD.") || value.starts_with("NEW.") {
                                format!("?{end}")
                            } else {
                                word.to_string()
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(" ");
                    let plan = plan_guard::explain(&pool, &statement).await.unwrap();
                    assert_eq!(
                        plan_guard::unindexed_search_delete(&statement, &plan),
                        None,
                        "trigger {trigger} reads the whole search index: {statement}"
                    );
                    checked += 1;
                }
            }
        }
        assert!(checked >= 7, "only {checked} trigger deletes were checked");

        for table in ["quick_notes", "chat_communication", "music"] {
            let owner = match table {
                "quick_notes" => "note_id",
                "music" => "item_id",
                _ => "message_item_id",
            };
            let by_owner = format!("DELETE FROM {table}_search_fts WHERE {owner} = ?");
            let plan = plan_guard::explain(&pool, &by_owner).await.unwrap();
            assert!(
                plan_guard::unindexed_search_delete(&by_owner, &plan).is_some(),
                "a delete by {owner} must be reported: {plan:?}"
            );
        }
    });
}
