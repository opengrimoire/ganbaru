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

/// The relation link definition that resolves pairs over every relation property of the vault.
/// `notes_relation_links` must return the same rows while reading only the properties of one link.
const LINKS_THROUGH_EVERY_PAIR: &str = "SELECT
        edge.source_page_id, property.data_source_id, edge.source_property_id, property.name,
        edge.target_page_id, target_page.parent_data_source_id, edge.created_time
     FROM notes_relation_edges AS edge
     JOIN notes_pages AS source_page ON source_page.id = edge.source_page_id
     JOIN notes_pages AS target_page ON target_page.id = edge.target_page_id
     JOIN notes_data_source_properties AS property
       ON property.data_source_id = source_page.parent_data_source_id
      AND property.property_id = edge.source_property_id
      AND property.type = 'relation'
     WHERE target_page.parent_data_source_id = json_extract(property.config, '$.relation.data_source_id')
     UNION ALL
     SELECT
        edge.target_page_id, peer.data_source_id, peer.property_id, peer.name,
        edge.source_page_id, property.data_source_id, edge.created_time
     FROM notes_relation_edges AS edge
     JOIN notes_pages AS source_page ON source_page.id = edge.source_page_id
     JOIN notes_pages AS target_page ON target_page.id = edge.target_page_id
     JOIN notes_data_source_properties AS property
       ON property.data_source_id = source_page.parent_data_source_id
      AND property.property_id = edge.source_property_id
      AND property.type = 'relation'
     JOIN notes_relation_pairs AS pair
       ON pair.data_source_id = property.data_source_id
      AND pair.property_id = property.property_id
     JOIN notes_data_source_properties AS peer
       ON peer.data_source_id = pair.peer_data_source_id
      AND peer.property_id = pair.peer_property_id
     WHERE peer.data_source_id = target_page.parent_data_source_id
       AND NOT (peer.data_source_id = property.data_source_id
            AND peer.property_id = property.property_id
            AND edge.source_page_id = edge.target_page_id)
     ORDER BY 1, 2, 3, 5, 6, 7";

/// A small deterministic generator, so a failing relation schema can be rebuilt from its seed.
struct RelationSchemaSeed(u64);

impl RelationSchemaSeed {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % limit as u64).unwrap()
    }
}

#[test]
fn relation_links_equal_the_links_of_every_pair_on_random_schemas() {
    const SOURCES: [&str; 3] = ["a", "b", "c"];
    const PROPERTIES: [&str; 4] = ["p", "q", "r", "s"];
    const PAGES: [&str; 8] = ["x0", "x1", "x2", "x3", "x4", "x5", "x6", "x7"];
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        sqlx::raw_sql("PRAGMA foreign_keys=OFF; PRAGMA ignore_check_constraints=ON")
            .execute(&pool)
            .await
            .unwrap();
        let triggers: Vec<String> =
            sqlx::query_scalar("SELECT name FROM sqlite_schema WHERE type = 'trigger'")
                .fetch_all(&pool)
                .await
                .unwrap();
        for trigger in triggers {
            sqlx::query(sqlx::AssertSqlSafe(format!("DROP TRIGGER \"{trigger}\"")))
                .execute(&pool)
                .await
                .unwrap();
        }
        let mut compared = 0;
        for seed in 1..=150_u64 {
            let mut random = RelationSchemaSeed(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            sqlx::raw_sql(
                "DELETE FROM notes_relation_edges;
                 DELETE FROM notes_data_source_properties;
                 DELETE FROM notes_pages;",
            )
            .execute(&pool)
            .await
            .unwrap();
            let sources = &SOURCES[..=random.below(SOURCES.len())];
            for source in sources {
                for property in &PROPERTIES[..=random.below(PROPERTIES.len())] {
                    let target = sources[random.below(sources.len())];
                    let synced = PROPERTIES[random.below(PROPERTIES.len())];
                    let (kind, config) = match random.below(8) {
                        0 => ("number", "{}".to_string()),
                        1 | 2 => (
                            "relation",
                            format!(r#"{{"relation":{{"data_source_id":"{target}"}}}}"#),
                        ),
                        _ => (
                            "relation",
                            format!(
                                r#"{{"relation":{{"data_source_id":"{target}","dual_property":{{"synced_property_id":"{synced}"}}}}}}"#
                            ),
                        ),
                    };
                    sqlx::query(
                        "INSERT INTO notes_data_source_properties
                            (data_source_id, property_id, sync_key, name, type, config, order_key)
                         VALUES (?1, ?2, ?3, ?3, ?4, ?5, 'a0')",
                    )
                    .bind(source)
                    .bind(property)
                    .bind(format!("{source}{property}"))
                    .bind(kind)
                    .bind(config)
                    .execute(&pool)
                    .await
                    .unwrap();
                }
            }
            for page in PAGES {
                sqlx::query(
                    "INSERT INTO notes_pages (id, parent_type, parent_data_source_id)
                     VALUES (?, 'data_source_id', ?)",
                )
                .bind(page)
                .bind(sources[random.below(sources.len())])
                .execute(&pool)
                .await
                .unwrap();
            }
            for edge in 0..40 {
                sqlx::query(
                    "INSERT OR IGNORE INTO notes_relation_edges
                        (source_page_id, source_property_id, target_page_id, sync_key, created_time)
                     VALUES (?, ?, ?, ?, ?)",
                )
                .bind(PAGES[random.below(PAGES.len())])
                .bind(PROPERTIES[random.below(PROPERTIES.len())])
                .bind(PAGES[random.below(PAGES.len())])
                .bind(format!("edge-{edge}"))
                .bind(format!("2026-12-14T00:00:{edge:02}.000Z"))
                .execute(&pool)
                .await
                .unwrap();
            }
            type Link = (String, String, String, String, String, String, String);
            let expected: Vec<Link> = sqlx::query_as(LINKS_THROUGH_EVERY_PAIR)
                .fetch_all(&pool)
                .await
                .unwrap();
            let links: Vec<Link> = sqlx::query_as(
                "SELECT source_page_id, source_data_source_id, source_property_id,
                        source_property_name, target_page_id, target_data_source_id, created_time
                 FROM notes_relation_links
                 ORDER BY 1, 2, 3, 5, 6, 7",
            )
            .fetch_all(&pool)
            .await
            .unwrap();
            assert_eq!(links, expected, "seed {seed}");
            compared += links.len();
        }
        assert!(compared > 1_000, "only {compared} links were compared");
    });
}
