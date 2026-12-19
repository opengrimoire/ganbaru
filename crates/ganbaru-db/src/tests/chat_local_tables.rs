use super::helpers::{load_project_chat_graph, migrated_memory_pool};
use sqlx::{AssertSqlSafe, SqlitePool};

/// A queued access revocation job for the fixture authorization.
const REVOCATION_JOB: &str = "INSERT INTO chat_access_revocation_jobs
    (id, agent_id, conversation_id, authorization_revision_id, reason,
     available_at, created_at, updated_at)
VALUES ('revocation-1', 'participant-agent', 'conversation-general', 'authorization-1',
        'Access was reduced', '2026-10-23T00:00:00.000Z', '2026-10-23T00:00:00.000Z',
        '2026-10-23T00:00:00.000Z');";

/// Tables whose foreign keys follow their organizational parents.
const REBUILT_TABLES: [&str; 11] = [
    "chat_access_revocation_jobs",
    "chat_assignment_authorization_revisions",
    "chat_agent_runs",
    "chat_assignment_authorized_channel_sources",
    "chat_assignment_context_packages",
    "chat_host_tool_returned_message_revisions",
    "chat_scratch_generation_sources",
    "chat_scratch_scopes",
    "chat_threads",
    "chat_execution_environment_reference_targets",
    "chat_scheduled_message_references",
];

/// Columns that carry no foreign key, as (table, column), so the id stays unchecked.
const UNCHECKED_COLUMNS: [(&str, &str); 2] = [
    (
        "chat_execution_environment_reference_targets",
        "execution_environment_id",
    ),
    (
        "chat_scheduled_message_references",
        "execution_environment_id",
    ),
];

/// Foreign keys that do not cascade, as (table, parent).
const NON_CASCADING_FOREIGN_KEYS: [(&str, &str); 3] = [
    (
        "chat_access_revocation_jobs",
        "chat_assignment_authorization_revisions",
    ),
    ("chat_scheduled_message_references", "chat_participants"),
    ("chat_scheduled_message_references", "chat_channels"),
];

/// Triggers that stand down while the sync engine applies remote rows.
const GATED_TRIGGERS: [&str; 17] = [
    "chat_reply_threads_root_item_insert",
    "chat_communication_message_current_revision_update",
    "chat_agent_channel_membership_push_approvals_update",
    "chat_channels_default_name_insert",
    "chat_channels_default_protected_update",
    "chat_agent_channel_membership_push_approvals_delete",
    "chat_conversation_create_audience_state",
    "chat_generic_membership_audience_insert",
    "chat_generic_membership_audience_update",
    "chat_generic_membership_audience_delete",
    "chat_agent_channel_membership_audience_insert",
    "chat_agent_channel_membership_audience_update",
    "chat_agent_channel_membership_audience_delete",
    "chat_communication_search_insert",
    "chat_agent_channel_membership_remembered_approvals_delete",
    "chat_agent_channel_membership_remembered_approvals_update",
    "chat_participant_remembered_approvals_archive",
];

const APPLY_GATE: &str = "(SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0";

/// Chat tables that replicate; every other Chat table is device-local.
const REPLICATED_CHAT_TABLES: [&str; 30] = [
    "chat_participants",
    "chat_agent_app_settings",
    "chat_project_agent_settings",
    "chat_agents",
    "chat_agent_policy_revisions",
    "chat_conversations",
    "chat_conversation_memberships",
    "chat_agent_channel_memberships",
    "chat_push_approvals",
    "chat_remembered_approvals",
    "chat_channels",
    "chat_reply_threads",
    "chat_conversation_items",
    "chat_communication_messages",
    "chat_communication_message_revisions",
    "chat_message_references",
    "chat_channel_reference_targets",
    "chat_execution_environment_reference_targets",
    "chat_participant_reference_targets",
    "chat_working_folder_reference_targets",
    "chat_workspace_path_reference_targets",
    "chat_conversation_read_cursors",
    "chat_reply_thread_read_cursors",
    "chat_communication_attachment_references",
    "chat_scheduled_messages",
    "chat_scheduled_message_attachment_references",
    "chat_scheduled_message_references",
    "chat_work_assignments",
    "chat_work_assignment_inputs",
    "chat_work_semantic_updates",
];

async fn load_seeded_graph(pool: &SqlitePool) {
    load_project_chat_graph(pool).await;
    sqlx::raw_sql(REVOCATION_JOB).execute(pool).await.unwrap();
}

/// Every foreign key of a table as (parent, child column, delete action).
async fn foreign_keys(pool: &SqlitePool, table: &str) -> Vec<(String, String, String)> {
    sqlx::query_as(
        "SELECT \"table\", \"from\", on_delete FROM pragma_foreign_key_list(?)
         ORDER BY id, seq",
    )
    .bind(table)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn foreign_key_violations(pool: &SqlitePool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM pragma_foreign_key_check")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn count_where(pool: &SqlitePool, table: &str, filter: &str) -> i64 {
    sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT count(*) FROM {table} WHERE {filter}"
    )))
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn set_applying(pool: &SqlitePool, applying: bool) {
    sqlx::query("UPDATE sync_apply_state SET applying = ? WHERE singleton = 1")
        .bind(i64::from(applying))
        .execute(pool)
        .await
        .unwrap();
}

#[test]
fn chat_local_tables_cascade_from_organizational_rows_and_gated_triggers_stand_down() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        load_seeded_graph(&pool).await;

        for table in REBUILT_TABLES {
            for (parent, column, action) in foreign_keys(&pool, table).await {
                assert!(
                    !UNCHECKED_COLUMNS.contains(&(table, column.as_str())),
                    "{table}.{column} carries no foreign key"
                );
                if !NON_CASCADING_FOREIGN_KEYS.contains(&(table, parent.as_str())) {
                    assert_eq!(action, "CASCADE", "{table}.{column} -> {parent}");
                }
            }
        }

        for trigger in GATED_TRIGGERS {
            let sql: String = sqlx::query_scalar(
                "SELECT sql FROM sqlite_schema WHERE type = 'trigger' AND name = ?",
            )
            .bind(trigger)
            .fetch_one(&pool)
            .await
            .unwrap();
            assert!(
                sql.contains(APPLY_GATE),
                "{trigger} stands down during apply"
            );
        }
        let removal_columns: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pragma_table_info('chat_agent_channel_memberships')
             WHERE name = 'removed_at'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(removal_columns, 1);

        sqlx::query("DELETE FROM chat_conversations WHERE id = 'conversation-general'")
            .execute(&pool)
            .await
            .unwrap();
        for table in [
            "chat_access_revocation_jobs",
            "chat_assignment_authorization_revisions",
            "chat_agent_runs",
            "chat_assignment_authorized_channel_sources",
            "chat_scratch_generation_sources",
            "chat_scratch_scopes",
        ] {
            assert_eq!(
                count_where(&pool, table, "1 = 1").await,
                0,
                "{table} rows follow the deleted conversation"
            );
        }
        assert_scratch_chain_removed(&pool).await;
        assert_eq!(foreign_key_violations(&pool).await, 0);
    });
}

/// Asserts that the fixture's scratch generation, environment, thread, turn, and run are gone
/// while the folder-bound thread stays.
async fn assert_scratch_chain_removed(pool: &SqlitePool) {
    for (table, filter) in [
        ("chat_scratch_generations", "id = 'scratch-generation'"),
        ("chat_execution_environments", "id = 'scratch-environment'"),
        ("chat_threads", "id = 'thread-scratch'"),
        ("chat_turns", "id = 'turn-scratch'"),
        ("chat_agent_runs", "id = 'run-scratch'"),
    ] {
        assert_eq!(
            count_where(pool, table, filter).await,
            0,
            "{table} follows its scratch scope"
        );
    }
    assert_eq!(
        count_where(pool, "chat_threads", "id = 'thread-managed'").await,
        1
    );
}

#[test]
fn deleting_a_reply_thread_removes_its_scratch_work_and_keeps_the_conversation() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        load_seeded_graph(&pool).await;

        sqlx::query("DELETE FROM chat_reply_threads WHERE id = 'reply-thread'")
            .execute(&pool)
            .await
            .unwrap();

        for table in [
            "chat_scratch_scopes",
            "chat_assignment_authorization_revisions",
        ] {
            assert_eq!(count_where(&pool, table, "1 = 1").await, 0, "{table}");
        }
        assert_scratch_chain_removed(&pool).await;
        assert_eq!(
            count_where(&pool, "chat_conversations", "id = 'conversation-general'").await,
            1
        );
        assert_eq!(
            count_where(
                &pool,
                "chat_execution_environment_reference_targets",
                "execution_environment_id = 'scratch-environment'"
            )
            .await,
            1,
            "an organizational mention keeps the unchecked environment id"
        );
        assert_eq!(
            count_where(
                &pool,
                "chat_scheduled_message_references",
                "execution_environment_id = 'scratch-environment'"
            )
            .await,
            1,
            "a scheduled mention keeps the unchecked environment id"
        );
        assert_eq!(foreign_key_violations(&pool).await, 0);
    });
}

/// The queued cleanup of deleted runs, as (kind, id) in key order.
async fn deleted_run_cleanup(pool: &SqlitePool) -> Vec<(String, String)> {
    sqlx::query_as(
        "SELECT target_kind, target_id FROM chat_deleted_run_cleanup_jobs
         ORDER BY target_kind, target_id",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

#[test]
fn a_deleted_conversation_queues_what_its_runs_leave_behind_also_while_sync_applies() {
    super::block_on(async {
        for applying in [false, true] {
            let pool = migrated_memory_pool().await;
            load_seeded_graph(&pool).await;
            assert_eq!(deleted_run_cleanup(&pool).await, []);

            set_applying(&pool, applying).await;
            sqlx::query("DELETE FROM chat_conversations WHERE id = 'conversation-general'")
                .execute(&pool)
                .await
                .unwrap();

            assert_eq!(
                deleted_run_cleanup(&pool).await,
                [
                    ("scratch_generation", "scratch-generation"),
                    ("thread", "thread-managed"),
                    ("thread", "thread-scratch"),
                ]
                .map(|(kind, id)| (kind.to_string(), id.to_string())),
                "applying: {applying}"
            );
        }
    });
}

#[test]
fn a_message_deleted_while_sync_applies_leaves_the_search_index() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        load_seeded_graph(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO chat_conversation_items (id, conversation_id, item_kind, order_key, created_at)
             VALUES ('item-reply', 'conversation-general', 'message', 'c001', '2026-10-24T00:00:00.000Z');
             INSERT INTO chat_communication_messages (item_id, author_participant_id, created_at)
             VALUES ('item-reply', 'person:S7Bvjk46dxXSAdVz0KpCN2LlXavWGiwC', '2026-10-24T00:00:00.000Z');
             INSERT INTO chat_communication_message_revisions
                 (id, message_item_id, normalized_markdown, created_at)
             VALUES ('message-revision-reply', 'item-reply', 'Searchable reply',
                     '2026-10-24T00:00:00.000Z');
             UPDATE chat_communication_messages SET current_revision_id = 'message-revision-reply'
             WHERE item_id = 'item-reply';",
        )
        .execute(&pool)
        .await
        .unwrap();
        let indexed = "message_item_id = 'item-reply'";
        assert_eq!(
            count_where(&pool, "chat_communication_search_fts", indexed).await,
            1
        );

        set_applying(&pool, true).await;
        sqlx::query("DELETE FROM chat_communication_messages WHERE item_id = 'item-reply'")
            .execute(&pool)
            .await
            .unwrap();
        set_applying(&pool, false).await;

        assert_eq!(
            count_where(&pool, "chat_communication_search_fts", indexed).await,
            0,
            "the device-local search index drops a message deleted by sync"
        );
    });
}

#[test]
fn derived_state_triggers_run_for_commands_and_stand_down_while_sync_applies() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        load_seeded_graph(&pool).await;
        assert_eq!(
            count_where(
                &pool,
                "chat_conversation_audience_state",
                "conversation_id = 'conversation-general'"
            )
            .await,
            1,
            "a conversation created by a command gets its audience state"
        );

        set_applying(&pool, true).await;
        sqlx::raw_sql(
            "INSERT INTO chat_conversations
                (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
             VALUES ('conversation-synced', 'project-chat', 'direct_message',
                     '2026-10-24T00:00:00.000Z', '2026-10-24T00:00:00.000Z',
                     '2026-10-24T00:00:00.000Z');",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(
            count_where(
                &pool,
                "chat_conversation_audience_state",
                "conversation_id = 'conversation-synced'"
            )
            .await,
            0,
            "the materialize hook derives state for applied rows"
        );
        set_applying(&pool, false).await;

        sqlx::raw_sql(
            "INSERT INTO chat_conversations
                (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
             VALUES ('conversation-local', 'project-chat', 'direct_message',
                     '2026-10-24T00:00:00.000Z', '2026-10-24T00:00:00.000Z',
                     '2026-10-24T00:00:00.000Z');",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(
            count_where(
                &pool,
                "chat_conversation_audience_state",
                "conversation_id = 'conversation-local'"
            )
            .await,
            1
        );
    });
}

/// Device-local `NO ACTION` edges, as (child, column), whose child row always cascades from the same
/// root as its parent. SQLite checks `NO ACTION` at the end of the statement, so these never stop a
/// delete: a restore operation and its checkpoint both cascade from their thread.
const SAME_ROOT_NO_ACTION_EDGES: [(&str, &str); 1] = [("chat_restore_operations", "checkpoint_id")];

/// Walks every foreign key chain that a replicated Chat delete can start and returns the edges
/// that would stop it or that would let a device-local delete remove a replicated row.
async fn blocking_foreign_key_edges(pool: &SqlitePool) -> Vec<String> {
    let edges: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT child.name, foreign_key.\"table\", foreign_key.\"from\", foreign_key.on_delete
         FROM sqlite_schema child
         JOIN pragma_foreign_key_list(child.name) foreign_key
         WHERE child.type = 'table'
         ORDER BY child.name, foreign_key.id, foreign_key.seq",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let mut reached: Vec<String> = REPLICATED_CHAT_TABLES.map(String::from).to_vec();
    let mut next = 0;
    let mut blocking = Vec::new();
    while next < reached.len() {
        let parent = reached[next].clone();
        next += 1;
        let parent_is_replicated = REPLICATED_CHAT_TABLES.contains(&parent.as_str());
        for (child, _, column, action) in edges.iter().filter(|edge| edge.1 == parent) {
            let child_is_replicated = REPLICATED_CHAT_TABLES.contains(&child.as_str());
            let edge = format!("{child}.{column} -> {parent} ON DELETE {action}");
            match action.as_str() {
                "CASCADE" if !parent_is_replicated && child_is_replicated => blocking.push(edge),
                "CASCADE" => {
                    if !reached.contains(child) {
                        reached.push(child.clone());
                    }
                }
                "SET NULL" | "SET DEFAULT" => {}
                _ if parent_is_replicated && child_is_replicated => {}
                _ if SAME_ROOT_NO_ACTION_EDGES.contains(&(child.as_str(), column.as_str())) => {}
                _ => blocking.push(edge),
            }
        }
    }
    blocking
}

#[test]
fn replicated_chat_deletes_never_stop_on_a_device_local_foreign_key() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        assert_eq!(
            blocking_foreign_key_edges(&pool).await,
            Vec::<String>::new()
        );
    });
}

#[test]
fn secret_requests_hold_no_value_and_follow_their_run() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        load_project_chat_graph(&pool).await;
        let insert = |id: &str, state: &str, label: &str| {
            sqlx::query(
                "INSERT INTO chat_secret_requests
                    (id, run_id, assignment_id, label, purpose, state, created_at, expires_at)
                 VALUES (?, 'run-1', 'assignment-1', ?, 'Call the staging API', ?,
                         '2026-10-23T00:00:00.000Z', '2026-10-23T00:30:00.000Z')",
            )
            .bind(id.to_owned())
            .bind(label.to_owned())
            .bind(state.to_owned())
            .execute(&pool)
        };
        insert("request-1", "pending", "API key").await.unwrap();
        assert!(insert("request-2", "revealed", "API key").await.is_err());
        assert!(insert("request-3", "pending", "   ").await.is_err());
        assert!(
            insert("request-4", "pending", &"k".repeat(121))
                .await
                .is_err()
        );

        let columns: Vec<String> =
            sqlx::query_scalar("SELECT name FROM pragma_table_info('chat_secret_requests')")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert!(
            columns
                .iter()
                .all(|column| !column.contains("value") && !column.contains("secret")),
            "{columns:?}"
        );

        sqlx::query("DELETE FROM chat_agent_runs WHERE id = 'run-1'")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(count_where(&pool, "chat_secret_requests", "1 = 1").await, 0);
        assert_eq!(foreign_key_violations(&pool).await, 0);
    });
}

#[test]
fn context_packages_record_channel_notes() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        load_project_chat_graph(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO chat_assignment_context_packages
                (id, assignment_id, revision, triggering_message_item_id, serialized_text,
                 serialized_bytes, sha256, created_at)
             VALUES ('context-1', 'assignment-1', 1, 'item-root', '', 0,
                     'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
                     '2026-10-23T00:00:00.000Z');",
        )
        .execute(&pool)
        .await
        .unwrap();
        let excluded: i64 = sqlx::query_scalar(
            "SELECT excluded_channel_note_count FROM chat_assignment_context_packages
             WHERE id = 'context-1'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(excluded, 0);
        let insert_source = |kind: &str, id: &str, ordinal: i64| {
            sqlx::query(
                "INSERT INTO chat_assignment_context_sources
                    (context_package_id, source_kind, source_id, content_sha256, ordinal)
                 VALUES ('context-1', ?, ?, ?, ?)",
            )
            .bind(kind.to_owned())
            .bind(id.to_owned())
            .bind("a".repeat(64))
            .bind(ordinal)
            .execute(&pool)
        };
        insert_source("channel_note", "note-1", 0).await.unwrap();
        assert!(insert_source("note", "note-2", 1).await.is_err());

        let kept: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT source_kind, source_id, ordinal FROM chat_assignment_context_sources",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            kept,
            [("channel_note".to_string(), "note-1".to_string(), 0)]
        );
        assert!(insert_source("channel_note", "note-1", 1).await.is_err());
        assert!(insert_source("trigger", "item-root", 0).await.is_err());
        sqlx::query("DELETE FROM chat_assignment_context_packages WHERE id = 'context-1'")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(
            count_where(&pool, "chat_assignment_context_sources", "1 = 1").await,
            0,
            "sources follow their package"
        );
        assert_eq!(foreign_key_violations(&pool).await, 0);
    });
}
