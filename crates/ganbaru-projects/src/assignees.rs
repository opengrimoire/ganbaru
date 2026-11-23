//! Task assignees: the people a task is assigned to, by person id.
//!
//! Whether an assignee belongs to the space that holds the task is checked where spaces are
//! known; this module accepts any well-formed person id.

use sqlx::SqlitePool;

use super::history::insert_task_change_event;
use super::keys::task_assignee_key;
use super::models::{ProjectMutationRemoval, ProjectTaskAssigneeRow, ProjectsMutationRows};
use super::mutations::latest_task_change_events;
use super::person::validate_person_id;
use super::validation::require_non_empty;

/// The assignees of a task, oldest first.
pub async fn list_task_assignees(
    pool: &SqlitePool,
    task_id: &str,
) -> Result<Vec<ProjectTaskAssigneeRow>, String> {
    sqlx::query_as::<_, ProjectTaskAssigneeRow>(
        "SELECT task_id, person_id, created_at
         FROM project_task_assignees
         WHERE task_id = ?
         ORDER BY created_at ASC, person_id ASC",
    )
    .bind(task_id.trim())
    .fetch_all(pool)
    .await
    .map_err(|e| format!("load project task assignees: {e}"))
}

/// Assigns a person to a task. Assigning a person who already holds the task succeeds without a
/// new history entry.
pub async fn assign_task_person(
    pool: &SqlitePool,
    task_id: String,
    person_id: String,
) -> Result<ProjectsMutationRows, String> {
    require_non_empty(&task_id, "task_id")?;
    let task_id = task_id.trim();
    let person_id = validate_person_id(&person_id, "person_id")?;
    let sync_key = task_assignee_key(task_id, person_id)?;
    let mut tx = pool.begin().await.map_err(|e| format!("begin: {e}"))?;
    let task_exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM project_tasks WHERE id = ?")
        .bind(task_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| format!("load project task: {e}"))?;
    if task_exists.is_none() {
        return Err("project task not found".to_string());
    }
    let inserted = sqlx::query(
        "INSERT INTO project_task_assignees (task_id, person_id, sync_key)
         VALUES (?, ?, ?)
         ON CONFLICT DO NOTHING",
    )
    .bind(task_id)
    .bind(person_id)
    .bind(&sync_key)
    .execute(&mut *tx)
    .await
    .map_err(|e| format!("assign project task: {e}"))?
    .rows_affected();
    if inserted > 0 {
        insert_task_change_event(
            &mut tx,
            task_id,
            "updated",
            Some("assignees"),
            None,
            Some(person_id),
        )
        .await?;
    }
    tx.commit().await.map_err(|e| format!("commit: {e}"))?;
    let task_assignees = sqlx::query_as::<_, ProjectTaskAssigneeRow>(
        "SELECT task_id, person_id, created_at
         FROM project_task_assignees
         WHERE task_id = ? AND person_id = ?",
    )
    .bind(task_id)
    .bind(person_id)
    .fetch_all(pool)
    .await
    .map_err(|e| format!("load project task assignee mutation result: {e}"))?;
    Ok(ProjectsMutationRows {
        task_assignees,
        task_change_events: latest_task_change_events(pool, task_id).await?,
        ..ProjectsMutationRows::default()
    })
}

/// Removes a person from a task. Removing a person who is not assigned succeeds and still
/// reports the removal.
pub async fn unassign_task_person(
    pool: &SqlitePool,
    task_id: String,
    person_id: String,
) -> Result<ProjectsMutationRows, String> {
    require_non_empty(&task_id, "task_id")?;
    let task_id = task_id.trim();
    let person_id = validate_person_id(&person_id, "person_id")?;
    let mut tx = pool.begin().await.map_err(|e| format!("begin: {e}"))?;
    let deleted =
        sqlx::query("DELETE FROM project_task_assignees WHERE task_id = ? AND person_id = ?")
            .bind(task_id)
            .bind(person_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| format!("unassign project task: {e}"))?
            .rows_affected();
    if deleted > 0 {
        insert_task_change_event(
            &mut tx,
            task_id,
            "updated",
            Some("assignees"),
            Some(person_id),
            None,
        )
        .await?;
    }
    tx.commit().await.map_err(|e| format!("commit: {e}"))?;
    let task_change_events = if deleted > 0 {
        latest_task_change_events(pool, task_id).await?
    } else {
        Vec::new()
    };
    Ok(ProjectsMutationRows {
        task_change_events,
        removals: vec![ProjectMutationRemoval::TaskAssignee {
            task_id: task_id.to_string(),
            person_id: person_id.to_string(),
        }],
        ..ProjectsMutationRows::default()
    })
}
