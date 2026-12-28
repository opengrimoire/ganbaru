//! Chat fixtures shared with the tests of the hosts that build on these services.

use ganbaru_chat_contracts::models::UtcTimestamp;

const NOW: &str = "2026-07-20T12:00:00Z";

/// An in-memory vault with one project, its working folder `workspace-1`, and the idle provider
/// thread `thread-1`.
pub(crate) async fn pool_with_thread() -> sqlx::SqlitePool {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::raw_sql("PRAGMA foreign_keys=ON")
        .execute(&pool)
        .await
        .unwrap();
    ganbaru_db::test_support::apply_migrated_template(&pool)
        .await
        .unwrap();
    ganbaru_db::test_support::seed_test_local_person(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO project_groups (id, name, order_key) VALUES ('group-chat', 'Chat', 'a1')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO projects (id, name) VALUES ('project-chat', 'Chat'); INSERT INTO collaboration_placements (id, group_id, order_key) VALUES ('project-chat', 'group-chat', 'a1')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO project_working_folders
            (id, project_id, display_name, kind, managed_relative_path,
             repository_kind, sort_order, created_at, updated_at)
         VALUES ('workspace-1', 'project-chat', 'Project files', 'managed',
                 'projects/project-chat', 'none', 0, ?, ?)",
    )
    .bind(NOW)
    .bind(NOW)
    .execute(&pool)
    .await
    .unwrap();
    let mut connection = pool.acquire().await.unwrap();
    ganbaru_chat::project_defaults::ensure_project_chat_defaults(
        &mut connection,
        "project-chat",
        &UtcTimestamp::new(NOW).unwrap(),
    )
    .await
    .unwrap();
    drop(connection);
    sqlx::query(
        "INSERT INTO chat_threads
            (id, project_id, working_folder_id, title, provider_family_id, provider_instance_id,
             continuation_group_id, safety_mode, interaction_mode, state,
             last_activity_at, created_at, updated_at)
         VALUES ('thread-1', 'project-chat', 'workspace-1', 'Chat', 'codex', 'codex-personal',
                 'continuation-1', 'ask_for_approval', 'build', 'idle', ?, ?, ?)",
    )
    .bind(NOW)
    .bind(NOW)
    .bind(NOW)
    .execute(&pool)
    .await
    .unwrap();
    pool
}
