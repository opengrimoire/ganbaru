use super::*;
use ganbaru_db::run_migrations;
use sqlx::SqlitePool;
use std::future::Future;

fn block_on<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("create projects test runtime")
        .block_on(future)
}

pub(super) async fn migrated_memory_pool() -> SqlitePool {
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
    pool
}

/// The image value of a project or group that has none.
pub(super) fn no_image() -> ProjectImage {
    ProjectImage {
        path: None,
        center_x: 5_000,
        center_y: 5_000,
        zoom: 10_000,
        enabled: true,
    }
}

/// The icon value of a project or group that has none.
pub(super) fn no_icon() -> ProjectPictureIcon {
    ProjectPictureIcon {
        name: None,
        enabled: false,
    }
}

pub(super) async fn insert_project_graph_fixture(pool: &SqlitePool) {
    sqlx::query(
        "INSERT INTO project_groups (id, name, order_key)
         VALUES ('group-a', 'Group A', 'a1')",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO projects (id, name) VALUES ('project-a', 'Project A'); INSERT INTO collaboration_placements (id, group_id, order_key) VALUES ('project-a', 'group-a', 'a1')",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO project_sections (id, project_id, name, order_key)
         VALUES ('section-a', 'project-a', 'General', 'a1')",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO project_statuses (id, project_id, name, category, order_key, terminal)
         VALUES ('status-a', 'project-a', 'To do', 'not_started', 'a1', 0)",
    )
    .execute(pool)
    .await
    .unwrap();
    for (task_id, order_key) in [("task-a", "a1"), ("task-b", "a2"), ("task-c", "a3")] {
        sqlx::query(
            "INSERT INTO project_tasks
                (id, project_id, section_id, status_id, title, section_order_key, status_order_key)
             VALUES (?, 'project-a', 'section-a', 'status-a', ?, ?, ?)",
        )
        .bind(task_id)
        .bind(task_id)
        .bind(order_key)
        .bind(order_key)
        .execute(pool)
        .await
        .unwrap();
    }
}

/// Moves a task of the project graph fixture into a done status, which completes it.
pub(super) async fn complete_fixture_task(pool: &SqlitePool, task_id: &str, completed_at: &str) {
    sqlx::query(
        "INSERT OR IGNORE INTO project_statuses (id, project_id, name, category, order_key, terminal)
         VALUES ('status-done', 'project-a', 'Done', 'done', 'a9', 1)",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE project_tasks SET status_id = 'status-done', completed_at = ? WHERE id = ?",
    )
    .bind(completed_at)
    .bind(task_id)
    .execute(pool)
    .await
    .unwrap();
}

/// Records `project_id` as the root of a shared space, binding (`pending`) or bound (`active`).
pub(super) async fn share_project_fixture(pool: &SqlitePool, project_id: &str, state: &str) {
    sqlx::raw_sql(
        "INSERT OR IGNORE INTO sync_spaces (space_id, vault_id, created_at_ms)
         VALUES (zeroblob(16), 'vault', 0);
         INSERT INTO sync_spaces (space_id, vault_id, kind, parent_space_id, created_at_ms)
         VALUES (x'0123456789abcdef0123456789abcdef', 'vault', 'shared',
                 (SELECT space_id FROM sync_spaces WHERE kind = 'personal'), 0);",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
         VALUES ('project', ?, x'0123456789abcdef0123456789abcdef', ?,
                 CASE ? WHEN 'active' THEN 1 END)",
    )
    .bind(project_id)
    .bind(state)
    .bind(state)
    .execute(pool)
    .await
    .unwrap();
}

pub(super) fn task_update_from_row(task: &ProjectTaskRow) -> ProjectTaskUpdate {
    ProjectTaskUpdate {
        id: task.id.clone(),
        section_id: task.section_id.clone(),
        status_id: task.status_id.clone(),
        parent_task_id: task.parent_task_id.clone(),
        title: task.title.clone(),
        description: task.description.clone(),
        priority: task.priority.clone(),
        task_type: task.task_type.clone(),
        section_placement: None,
        status_placement: None,
        estimate_minutes: task.estimate_minutes,
        due_date: task.due_date.clone(),
        due_time: task.due_time.clone(),
        due_reminder_minutes: task.due_reminder_minutes,
        start_date: task.start_date.clone(),
        start_time: task.start_time.clone(),
        start_reminder_minutes: task.start_reminder_minutes,
        target_end_date: task.target_end_date.clone(),
        blocker_reason: task.blocker_reason.clone(),
        milestone: task.milestone != 0,
        change_reason: None,
        expected_revision: None,
    }
}

mod custom_fields;
mod dependency_cascade;
mod emojis;
mod event_defaults;
mod images;
mod placement;
mod project_agents;
mod project_lifecycle;
mod project_working_folders;
mod relationships;
mod reorder;
mod structure;
mod sync_keys;
mod task_bulk;
mod task_completion;
mod task_copy;
mod task_lifecycle;
mod task_people;
mod task_reminders;
mod task_summaries;
mod task_views;
mod views;
