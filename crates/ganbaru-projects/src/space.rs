//! Whether a task belongs to a shared project.
//!
//! A project roots its own space once a share records it in `sync_scopes`. A root still binding
//! counts as shared, since its rows move to the space when the bind applies. Scheduling a task on
//! the Calendar is each person's own planning: on a shared project it writes only personal rows
//! (the event and the task to event link), never the task's dates or its activity, which every
//! member of the space reads.

use sqlx::SqliteConnection;

/// Whether the project of task `task_id` roots a shared space, binding or bound. A missing task
/// reads as not shared, so the caller's own lookup reports it.
///
/// # Errors
///
/// Returns a message when the scope read fails.
pub(crate) async fn task_project_is_shared(
    conn: &mut SqliteConnection,
    task_id: &str,
) -> Result<bool, String> {
    sqlx::query_scalar(
        "SELECT EXISTS(
             SELECT 1 FROM project_tasks task
             JOIN sync_scopes scope
               ON scope.scope_kind = 'project' AND scope.root_key = task.project_id
             WHERE task.id = ?)",
    )
    .bind(task_id)
    .fetch_one(conn)
    .await
    .map_err(|e| format!("load project task space: {e}"))
}
