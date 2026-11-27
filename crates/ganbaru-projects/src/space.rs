//! Whether a project, or the project of a task, is shared.
//!
//! A project roots its own space once a share records it in `sync_scopes`. A root still binding
//! counts as shared, since its rows move to the space when the bind applies. Stop sharing keeps
//! the space and its scope, so a project that was ever shared stays shared here: a later share
//! admits people to the space history, which must not hold planning written in between.
//!
//! Scheduling a task on the Calendar is each person's own planning: on a shared project it writes
//! only personal rows (the event and the task to event link), never the task's dates or its
//! activity, which every member of the space reads. For the same reason the personal links never
//! protect a shared task from a dependency cascade.

use sqlx::SqliteConnection;

/// Whether project `project_id` roots a shared space, binding or bound. A missing project reads
/// as not shared, so the caller's own lookup reports it.
///
/// # Errors
///
/// Returns a message when the scope read fails.
pub(crate) async fn project_is_shared(
    conn: &mut SqliteConnection,
    project_id: &str,
) -> Result<bool, String> {
    sqlx::query_scalar(
        "SELECT EXISTS(
             SELECT 1 FROM sync_scopes WHERE scope_kind = 'project' AND root_key = ?)",
    )
    .bind(project_id)
    .fetch_one(conn)
    .await
    .map_err(|e| format!("load project space: {e}"))
}

/// Whether the project of task `task_id` roots a shared space, binding or bound. A missing task
/// reads as not shared, so the caller's own lookup reports it.
///
/// # Errors
///
/// Returns a message when the task or scope read fails.
pub(crate) async fn task_project_is_shared(
    conn: &mut SqliteConnection,
    task_id: &str,
) -> Result<bool, String> {
    let project_id: Option<String> =
        sqlx::query_scalar("SELECT project_id FROM project_tasks WHERE id = ?")
            .bind(task_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(|e| format!("load project task space: {e}"))?;
    match project_id {
        Some(project_id) => project_is_shared(conn, &project_id).await,
        None => Ok(false),
    }
}

/// Deletes the task activity that names Calendar events in project `project_id`: the `scheduled`
/// and `event_unlinked` rows a personal project records when a task is linked to or unlinked from
/// an event. Sharing a project calls it before the share and again once the space is founded, so
/// the space baseline never restates a person's event ids. Deleting is safe in either order
/// against the bind: a row deleted before the bind is never restated, and a device of the
/// founder deleting a restated row seals the deletion at once. Returns the number of rows
/// deleted.
///
/// The dates a scheduled task took on a personal project stay: they are the task's own visible
/// planning fields, which the person edits like any other date before or after the share.
///
/// # Errors
///
/// Returns a message when the delete fails.
pub async fn forget_event_activity(
    conn: &mut SqliteConnection,
    project_id: &str,
) -> Result<u64, String> {
    sqlx::query(
        "DELETE FROM project_task_change_events
         WHERE event_type IN ('scheduled', 'event_unlinked')
           AND field_name = 'event_id'
           AND task_id IN (SELECT id FROM project_tasks WHERE project_id = ?)",
    )
    .bind(project_id)
    .execute(conn)
    .await
    .map(|done| done.rows_affected())
    .map_err(|e| format!("forget project event activity: {e}"))
}
