use super::helpers::{migrated_memory_pool, unseeded_memory_pool};

const ICON_FILE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.png";

#[test]
fn schema_creates_project_custom_emojis() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        let path = format!("project-icons/{ICON_FILE}");

        sqlx::query(
            "INSERT INTO project_custom_emojis (id, name, asset_path, asset_byte_size, order_key)
             VALUES ('emoji-1', 'Rocket', ?, 120, 'a0')",
        )
        .bind(&path)
        .execute(&pool)
        .await
        .unwrap();

        let asset_path: String =
            sqlx::query_scalar("SELECT asset_path FROM project_custom_emojis WHERE id = 'emoji-1'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(asset_path, path);

        let bad_file = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb.png";
        for (id, name, asset_path, size, order_key) in [
            (
                "bad-name",
                "",
                format!("project-icons/{bad_file}"),
                Some(1),
                "a1",
            ),
            (
                "bad-prefix",
                "Bad",
                format!("other/{bad_file}"),
                Some(1),
                "a1",
            ),
            (
                "bad-parent",
                "Bad",
                format!("project-icons/../{bad_file}"),
                Some(1),
                "a1",
            ),
            (
                "bad-nested",
                "Bad",
                format!("project-icons/nested/{bad_file}"),
                Some(1),
                "a1",
            ),
            (
                "bad-order",
                "Bad",
                format!("project-icons/{bad_file}"),
                Some(1),
                "",
            ),
            (
                "bad-no-size",
                "Bad",
                format!("project-icons/{bad_file}"),
                None,
                "a1",
            ),
            (
                "bad-empty",
                "Bad",
                format!("project-icons/{bad_file}"),
                Some(0),
                "a1",
            ),
            (
                "bad-large",
                "Bad",
                format!("project-icons/{bad_file}"),
                Some(3_145_729),
                "a1",
            ),
        ] {
            assert!(
                sqlx::query(
                    "INSERT INTO project_custom_emojis (id, name, asset_path, asset_byte_size, order_key)
                     VALUES (?, ?, ?, ?, ?)",
                )
                .bind(id)
                .bind(name)
                .bind(asset_path)
                .bind(size)
                .bind(order_key)
                .execute(&pool)
                .await
                .is_err(),
                "{id} should fail"
            );
        }
    });
}

#[test]
fn project_images_need_a_managed_file_with_its_size_and_a_bounded_crop() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        let path = format!("project-icons/{ICON_FILE}");
        for (table, columns, values) in [
            (
                "project_groups",
                "id, name, order_key",
                "'row-1', 'Work', 'a0'",
            ),
            ("projects", "id, name", "'row-1', 'Work'"),
        ] {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "INSERT INTO {table} ({columns}) VALUES ({values})"
            )))
            .execute(&pool)
            .await
            .unwrap();
            let update = |set: String| {
                sqlx::query(sqlx::AssertSqlSafe(format!(
                    "UPDATE {table} SET {set} WHERE id = 'row-1'"
                )))
            };
            for refused in [
                format!("image_path = '{path}'"),
                format!("image_path = '{path}', image_byte_size = 0"),
                format!("image_path = '{path}', image_byte_size = 3145729"),
                format!("image_path = 'asset:{path}', image_byte_size = 64"),
                "image_byte_size = 64".to_string(),
                "image_center_x = -1".to_string(),
                "image_center_y = 10001".to_string(),
                "image_zoom = 9999".to_string(),
                "image_zoom = 40001".to_string(),
                "image_enabled = 2".to_string(),
                "icon_enabled = 2".to_string(),
                "icon_enabled = NULL".to_string(),
                format!("icon_name = '{}'", "a".repeat(65)),
            ] {
                let message = format!("{table} {refused}");
                assert!(update(refused).execute(&pool).await.is_err(), "{message}");
            }
            for accepted in [
                format!(
                    "image_path = '{path}', image_byte_size = 3145728, image_center_x = 0,
                     image_center_y = 10000, image_zoom = 40000, image_enabled = 0"
                ),
                "image_path = NULL, image_byte_size = NULL".to_string(),
                "icon_name = 'rocket', icon_enabled = 1, image_enabled = 1".to_string(),
            ] {
                update(accepted).execute(&pool).await.unwrap();
            }
        }
    });
}

#[test]
fn project_views_allow_merged_content_views_and_cascade_their_preferences() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        sqlx::raw_sql(
            "INSERT INTO project_groups (id, name, order_key) VALUES ('group-1', 'Work', 'a0');
             INSERT INTO projects (id, name) VALUES ('project-1', 'Launch'); INSERT INTO collab_placements (id, group_id, order_key) VALUES ('project-1', 'group-1', 'a0');
             INSERT INTO project_views (id, project_id, view_type, order_key) VALUES
                ('view-list-a', 'project-1', 'list', 'a0'),
                ('view-list-b', 'project-1', 'list', 'a1'),
                ('view-notes', 'project-1', 'notes', 'a2');
             INSERT INTO project_view_preferences (view_id, preference_key, preference_value, sync_key)
             VALUES ('view-list-b', 'list-presentation', '{}', 'view-preference:1');",
        )
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO project_views (id, project_id, view_type, order_key)
             VALUES ('view-notes-2', 'project-1', 'notes', 'a3')",
        )
        .execute(&pool)
        .await
        .expect("two devices may each add a Notes view");

        let blank_name = sqlx::query(
            "INSERT INTO project_views (id, project_id, view_type, name, order_key)
             VALUES ('view-blank', 'project-1', 'kanban', '  ', 'a4')",
        )
        .execute(&pool)
        .await;
        assert!(blank_name.is_err(), "a renamed view needs a visible name");
        let missing_key = sqlx::query(
            "INSERT INTO project_views (id, project_id, view_type) VALUES ('view-x', 'project-1', 'kanban')",
        )
        .execute(&pool)
        .await;
        assert!(missing_key.is_err(), "a view needs an order key");

        sqlx::query("DELETE FROM project_views WHERE id = 'view-list-b'")
            .execute(&pool)
            .await
            .unwrap();
        let preferences: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM project_view_preferences")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(preferences, 0);

        sqlx::query("DELETE FROM projects WHERE id = 'project-1'")
            .execute(&pool)
            .await
            .unwrap();
        let views: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM project_views WHERE project_id = 'project-1'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(views, 0);
    });
}

#[test]
fn a_fresh_vault_holds_no_groups_and_no_projects() {
    super::block_on(async {
        let pool = unseeded_memory_pool().await;
        for table in [
            "project_groups",
            "projects",
            "collab_placements",
            "project_working_folders",
            "chat_execution_environments",
        ] {
            let rows: i64 =
                sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}")))
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(rows, 0, "{table}");
        }
    });
}

#[test]
fn task_revision_changes_only_when_a_command_writes_it() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_with_task(&pool).await;
        sqlx::query(
            "UPDATE project_tasks SET title = 'Renamed', section_order_key = 'a5' WHERE id = 'task-1'",
        )
        .execute(&pool)
        .await
        .unwrap();
        let revision: i64 =
            sqlx::query_scalar("SELECT revision FROM project_tasks WHERE id = 'task-1'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(revision, 0);
    });
}

#[test]
fn select_values_own_their_options_through_the_value_sync_key() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_with_task(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO project_custom_fields (id, project_id, name, field_type, order_key)
             VALUES ('field-select', 'project-1', 'Area', 'multi_select', 'a0');
             INSERT INTO project_custom_field_options (id, field_id, name, order_key)
             VALUES ('option-a', 'field-select', 'A', 'a0'), ('option-b', 'field-select', 'B', 'a1');
             INSERT INTO project_custom_field_values (task_id, field_id, sync_key)
             VALUES ('task-1', 'field-select', 'pending:1');
             INSERT INTO project_custom_field_option_values (value_key, ordinal, option_id)
             VALUES ('pending:1', 0, 'option-b'), ('pending:1', 1, 'option-a');
             UPDATE project_custom_field_values SET sync_key = 'value:final' WHERE sync_key = 'pending:1';",
        )
        .execute(&pool)
        .await
        .unwrap();
        let carried: Vec<(String, i64, String)> = sqlx::query_as(
            "SELECT value_key, ordinal, option_id FROM project_custom_field_option_values ORDER BY ordinal",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            carried,
            vec![
                ("value:final".to_string(), 0, "option-b".to_string()),
                ("value:final".to_string(), 1, "option-a".to_string()),
            ]
        );

        sqlx::query(
            "INSERT INTO project_custom_fields (id, project_id, name, field_type, order_key)
             VALUES ('field-text', 'project-1', 'Note', 'text', 'a1')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let two_scalars = sqlx::query(
            "INSERT INTO project_custom_field_values (task_id, field_id, sync_key, text_value, number_value)
             VALUES ('task-1', 'field-text', 'value:other', 'x', 1)",
        )
        .execute(&pool)
        .await;
        assert!(two_scalars.is_err());
        let real_number = sqlx::query(
            "UPDATE project_custom_field_values SET number_value = 1.5 WHERE sync_key = 'value:final'",
        )
        .execute(&pool)
        .await;
        assert!(real_number.is_err(), "numbers are integer millionths");

        sqlx::query("DELETE FROM project_custom_field_values WHERE sync_key = 'value:final'")
            .execute(&pool)
            .await
            .unwrap();
        let owned: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM project_custom_field_option_values")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(owned, 0);
    });
}

#[test]
fn person_values_own_their_entries_through_the_value_sync_key() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_with_task(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO project_custom_fields (id, project_id, name, field_type, order_key)
             VALUES ('field-person', 'project-1', 'Owner', 'person', 'a0');
             INSERT INTO project_custom_field_values (task_id, field_id, sync_key)
             VALUES ('task-1', 'field-person', 'pending:1');
             INSERT INTO project_custom_field_person_values (value_key, ordinal, person_id, name)
             VALUES ('pending:1', 0, NULL, 'Dana'), ('pending:1', 1, 'person:x', NULL);
             UPDATE project_custom_field_values SET sync_key = 'value:final' WHERE sync_key = 'pending:1';",
        )
        .execute(&pool)
        .await
        .unwrap();
        let carried: Vec<(String, i64, Option<String>, Option<String>)> = sqlx::query_as(
            "SELECT value_key, ordinal, person_id, name FROM project_custom_field_person_values
             ORDER BY ordinal",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            carried,
            vec![
                ("value:final".to_string(), 0, None, Some("Dana".to_string())),
                (
                    "value:final".to_string(),
                    1,
                    Some("person:x".to_string()),
                    None
                ),
            ]
        );

        sqlx::query("DELETE FROM project_custom_field_values WHERE sync_key = 'value:final'")
            .execute(&pool)
            .await
            .unwrap();
        let owned: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM project_custom_field_person_values")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(owned, 0);
    });
}

#[test]
fn project_tables_store_order_keys_and_exact_numbers() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        let real_columns: Vec<String> = sqlx::query_scalar(
            "SELECT m.name || '.' || p.name FROM sqlite_schema AS m
             JOIN pragma_table_info(m.name) AS p
             WHERE m.type = 'table' AND m.name LIKE 'project%' AND upper(p.type) = 'REAL'",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert!(real_columns.is_empty(), "{real_columns:?}");
        let sort_columns: Vec<String> = sqlx::query_scalar(
            "SELECT m.name || '.' || p.name FROM sqlite_schema AS m
             JOIN pragma_table_info(m.name) AS p
             WHERE m.type = 'table' AND m.name LIKE 'project%'
               AND p.name LIKE '%sort_order' AND m.name <> 'project_working_folders'",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert!(sort_columns.is_empty(), "{sort_columns:?}");
    });
}

async fn insert_project_with_task(pool: &sqlx::SqlitePool) {
    sqlx::raw_sql(
        "INSERT INTO project_groups (id, name, order_key) VALUES ('group-1', 'Work', 'a0');
         INSERT INTO projects (id, name) VALUES ('project-1', 'Launch'); INSERT INTO collab_placements (id, group_id, order_key) VALUES ('project-1', 'group-1', 'a0');
         INSERT INTO project_sections (id, project_id, name, order_key)
         VALUES ('section-1', 'project-1', 'Now', 'a0');
         INSERT INTO project_statuses (id, project_id, name, category, order_key)
         VALUES ('status-1', 'project-1', 'To do', 'not_started', 'a0');
         INSERT INTO project_tasks (id, project_id, section_id, status_id, title, section_order_key, status_order_key)
         VALUES ('task-1', 'project-1', 'section-1', 'status-1', 'Plan', 'a0', 'a0');",
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn chat_row_count(pool: &sqlx::SqlitePool) -> i64 {
    sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM chat_channels)
              + (SELECT count(*) FROM chat_execution_environments)",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn primary_row(pool: &sqlx::SqlitePool, project_id: &str) -> Option<(String, i64, String)> {
    sqlx::query_as(
        "SELECT working_folder_id, revision, created_at
         FROM project_primary_working_folders WHERE project_id = ?",
    )
    .bind(project_id)
    .fetch_optional(pool)
    .await
    .unwrap()
}

#[test]
fn primary_working_folders_only_reference_projects_and_create_no_chat_rows() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        sqlx::raw_sql(
            "INSERT INTO project_groups (id, name, order_key) VALUES ('group-folders', 'Folders', 'a0');
             INSERT INTO projects (id, name) VALUES ('project-folders', 'Folders'); INSERT INTO collab_placements (id, group_id, order_key) VALUES ('project-folders', 'group-folders', 'a0');
             INSERT INTO project_working_folders
                 (id, project_id, display_name, kind, managed_relative_path)
             VALUES ('working-folder:project-folders', 'project-folders', 'Folders', 'managed',
                     'projects/project-folders');
             INSERT INTO project_primary_working_folders
                 (project_id, working_folder_id, created_at, updated_at)
             VALUES ('project-folders', 'working-folder:project-folders',
                     '2026-10-23T00:00:00.000Z', '2026-10-23T00:00:00.000Z');",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert!(primary_row(&pool, "project-folders").await.is_some());

        let triggers: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM sqlite_master WHERE type = 'trigger' AND name IN (
                'chat_channels_create_project_general',
                'project_working_folders_create_chat_environment',
                'project_primary_working_folder_prevent_archive',
                'project_primary_working_folder_active_insert',
                'project_primary_working_folder_active_update'
             )",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(triggers, 0);
        let parents: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT \"table\" FROM pragma_foreign_key_list('project_primary_working_folders')",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(parents, vec!["projects".to_string()]);

        let chat_rows_before = chat_row_count(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO projects (id, name) VALUES ('project-replicated', 'Replicated'); INSERT INTO collab_placements (id, group_id, order_key) VALUES ('project-replicated', 'group-folders', 'a1');
             INSERT INTO project_primary_working_folders
                 (project_id, working_folder_id, created_at, updated_at)
             VALUES ('project-replicated', 'working-folder:not-yet-arrived',
                     '2026-10-23T00:00:00.000Z', '2026-10-23T00:00:00.000Z');
             INSERT INTO project_working_folders
                 (id, project_id, display_name, kind, managed_relative_path)
             VALUES ('working-folder:project-replicated', 'project-replicated', 'Replicated',
                     'managed', 'projects/project-replicated');
             INSERT INTO project_working_folders (id, project_id, display_name, kind)
             VALUES ('working-folder:external', 'project-folders', 'External', 'external');
             UPDATE project_primary_working_folders
             SET working_folder_id = 'working-folder:external'
             WHERE project_id = 'project-folders';
             UPDATE project_working_folders
             SET archived_at = '2026-10-23T00:00:00.000Z'
             WHERE id = 'working-folder:external';",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(chat_row_count(&pool).await, chat_rows_before);

        sqlx::query("DELETE FROM projects WHERE id = 'project-replicated'")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(primary_row(&pool, "project-replicated").await, None);
    });
}

/// The project agents migration starts each personal project with the agents of this vault that
/// its channels hold or its tasks name, and leaves shared projects and unknown agents out.
#[test]
fn project_agents_start_with_the_agents_personal_projects_already_use() {
    const BEFORE: i64 = 20261203230000;
    const IN_CHANNEL: &str = "agent:00000000000000000000000000000001";
    const ON_TASK: &str = "agent:00000000000000000000000000000002";
    const UNKNOWN: &str = "agent:00000000000000000000000000000003";
    const UNUSED: &str = "agent:00000000000000000000000000000004";
    super::block_on(async {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::raw_sql("PRAGMA foreign_keys=ON")
            .execute(&pool)
            .await
            .unwrap();
        crate::MIGRATOR.run_to(BEFORE, &pool).await.unwrap();
        let at = "2026-12-01T00:00:00.000Z";
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "INSERT INTO project_groups (id, name, order_key) VALUES ('group', 'G', 'a0');
             INSERT INTO projects (id, name) VALUES ('solo', 'Solo'), ('shared', 'Shared');
             INSERT INTO collab_placements (id, group_id, order_key) VALUES ('solo', 'group', 'a0'), ('shared', 'group', 'a1');
             INSERT INTO project_sections (id, project_id, name, order_key) VALUES ('section', 'solo', 'S', 'a0'), ('section-shared', 'shared', 'S', 'a0');
             INSERT INTO project_statuses (id, project_id, name, category, order_key) VALUES ('status', 'solo', 'To do', 'not_started', 'a0'), ('status-shared', 'shared', 'To do', 'not_started', 'a0');
             INSERT INTO project_tasks (id, project_id, section_id, status_id, title, section_order_key, status_order_key)
                 VALUES ('task', 'solo', 'section', 'status', 'T', 'a0', 'a0'), ('task-shared', 'shared', 'section-shared', 'status-shared', 'T', 'a0', 'a0');
             INSERT INTO chat_participants (id, participant_kind, display_name, created_at, updated_at)
                 VALUES ('{IN_CHANNEL}', 'ai_agent', 'One', '{at}', '{at}'), ('{ON_TASK}', 'ai_agent', 'Two', '{at}', '{at}'),
                        ('{UNUSED}', 'ai_agent', 'Four', '{at}', '{at}');
             INSERT INTO chat_agents (participant_id, provider_family_id, created_at, updated_at)
                 VALUES ('{IN_CHANNEL}', 'codex', '{at}', '{at}'), ('{ON_TASK}', 'codex', '{at}', '{at}'), ('{UNUSED}', 'codex', '{at}', '{at}');
             INSERT INTO chat_conversations (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
                 VALUES ('conversation', 'solo', 'channel', '{at}', '{at}', '{at}');
             INSERT INTO chat_channels (id, project_id, conversation_id, name, created_at, updated_at)
                 VALUES ('channel', 'solo', 'conversation', 'general', '{at}', '{at}');
             INSERT INTO chat_conversation_memberships (conversation_id, participant_id, sync_key, created_at, updated_at)
                 VALUES ('conversation', '{IN_CHANNEL}', 'membership-key', '{at}', '{at}');
             INSERT INTO project_task_people (task_id, role, participant_id, sync_key)
                 VALUES ('task', 'assignee', '{ON_TASK}', 'pending:a:1'), ('task', 'reviewer', '{UNKNOWN}', 'pending:a:2'),
                        ('task-shared', 'assignee', '{ON_TASK}', 'pending:a:3');
             INSERT INTO sync_spaces (space_id, vault_id, created_at_ms) VALUES (zeroblob(16), 'vault', 0);
             INSERT INTO sync_spaces (space_id, vault_id, kind, parent_space_id, created_at_ms)
                 VALUES (X'00000000000000000000000000000001', 'vault', 'shared', zeroblob(16), 0);
             INSERT INTO sync_scopes (scope_kind, root_key, space_id, state)
                 VALUES ('project', 'shared', X'00000000000000000000000000000001', 'pending');"
        )))
        .execute(&pool)
        .await
        .unwrap();

        crate::MIGRATOR.run(&pool).await.unwrap();

        let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
            "SELECT project_id, agent_id, added_by_person_id FROM project_agents
             ORDER BY project_id, agent_id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            rows,
            [
                ("solo".to_string(), IN_CHANNEL.to_string(), None),
                ("solo".to_string(), ON_TASK.to_string(), None),
            ]
        );
        let keys: Vec<String> =
            sqlx::query_scalar("SELECT sync_key FROM project_agents ORDER BY sync_key")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert!(
            keys.iter()
                .all(|key| key.starts_with("pending:project-agent:")),
            "{keys:?}"
        );
    });
}
