//! Copies a task into another project, the form a move across spaces takes.
//!
//! A task cannot move into a project of another space, since a move cannot change who can see
//! a row. The interface copies it instead and archives the original once the copy commits. The
//! copy takes fresh ids and keeps only what the destination can hold: title, description, type,
//! estimate, dates, blocker reason, the milestone mark, the checklist, and the subtasks. Section,
//! status, priority, and tags map to the destination's own rows; assignees and reviewers, people
//! and agents alike, stay only when they may be named there. Custom field values, dependencies,
//! Calendar links, and history stay with the original, and reminders stay behind when the
//! destination is shared, as they are personal choices a shared project holds only empty.

use ganbaru_sync::manifest::vault::projects::{PROJECTS_TABLE, TASKS_TABLE};
use serde::{Deserialize, Serialize};
use sqlx::{Sqlite, SqlitePool, Transaction};

use super::guard;
use super::history::{current_timestamp, insert_task_change_event, status_is_terminal};
use super::keys::{new_row_id, task_tag_key};
use super::models::ProjectTaskRow;
use super::mutations::{
    ensure_priority_is_live, ensure_priority_matches_project,
    ensure_section_and_status_match_project, ensure_status_is_live, task_section_order,
    task_status_order,
};
use super::order::{OrderGroup, OrderPlacement};
use super::shared_writes::SharedWrite;
use super::space::project_is_shared;
use super::task_people::TaskPersonRole;
use super::validation::require_non_empty;

/// Priority a copied task takes when the destination has no priority of the same id.
const DEFAULT_PRIORITY: &str = "normal";

/// Refuses unless this person may change the original, which the copy replaces, and add tasks
/// to the destination, then copies it keeping only the assignees and reviewers the destination
/// allows.
pub async fn copy_task(
    pool: &SqlitePool,
    request: &ProjectTaskCopyRequest,
) -> Result<ProjectTaskCopy, String> {
    guard::require(
        pool,
        &[
            SharedWrite::row(TASKS_TABLE, request.task_id.trim()),
            SharedWrite::under(TASKS_TABLE, PROJECTS_TABLE, request.project_id.trim()),
        ],
    )
    .await?;
    let assignable = guard::assignable_in_project(pool, &request.project_id).await?;
    copy_task_to_project(pool, request, &assignable).await
}

/// A request to copy task `task_id` and its subtasks into project `project_id`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTaskCopyRequest {
    /// The task to copy.
    pub task_id: String,
    /// The project the copy goes into.
    pub project_id: String,
    /// The section the copy goes into, or the destination's first open section.
    #[serde(default)]
    pub section_id: Option<String>,
    /// The status the copy takes, or the destination's first live status of the same category.
    #[serde(default)]
    pub status_id: Option<String>,
}

/// What a task copy made and what it left behind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTaskCopy {
    /// The id of the copied task.
    pub task_id: String,
    /// The ids of the copied subtasks, in the original's section order.
    pub subtask_ids: Vec<String>,
    /// Person and agent ids assigned on the original who may not be assigned in the destination,
    /// sorted.
    pub dropped_assignees: Vec<String>,
    /// Person and agent ids reviewing the original who may not review in the destination, sorted.
    pub dropped_reviewers: Vec<String>,
}

/// Copies task `request.task_id` and its open subtasks into `request.project_id` in one
/// transaction, keeping only the assignees and reviewers `assignable` names.
///
/// The caller judges access: it confirms the person may add tasks to the destination and
/// passes the people and agents who may be named there.
///
/// # Errors
///
/// Returns a message when the task, the destination, or its section or status is missing,
/// when the destination has no section or status to take, or when a write fails.
pub async fn copy_task_to_project(
    pool: &SqlitePool,
    request: &ProjectTaskCopyRequest,
    assignable: &[String],
) -> Result<ProjectTaskCopy, String> {
    require_non_empty(&request.task_id, "task_id")?;
    require_non_empty(&request.project_id, "project_id")?;
    let project_id = request.project_id.trim();
    let mut tx = pool.begin().await.map_err(|e| format!("begin: {e}"))?;
    let source = load_task(&mut tx, request.task_id.trim()).await?;
    let section_id = match request.section_id.as_deref().map(str::trim) {
        Some(section_id) => section_id.to_string(),
        None => first_open_section(&mut tx, project_id).await?,
    };
    let status_id = match request.status_id.as_deref().map(str::trim) {
        Some(status_id) => status_id.to_string(),
        None => matching_status(&mut tx, project_id, &source.status_id).await?,
    };
    ensure_section_and_status_match_project(&mut tx, project_id, &section_id, &status_id).await?;
    ensure_status_is_live(&mut tx, &status_id).await?;
    let keep_reminders = !project_is_shared(&mut tx, project_id).await?;
    let mut copier = Copier {
        project_id,
        section_id: &section_id,
        keep_reminders,
        assignable,
        dropped_assignees: Vec::new(),
        dropped_reviewers: Vec::new(),
    };
    let task_id = copier.copy(&mut tx, &source, None, &status_id).await?;
    let mut subtask_ids = Vec::new();
    for subtask in open_subtasks(&mut tx, &source.id).await? {
        let status = matching_status(&mut tx, project_id, &subtask.status_id).await?;
        subtask_ids.push(
            copier
                .copy(&mut tx, &subtask, Some(&task_id), &status)
                .await?,
        );
    }
    tx.commit().await.map_err(|e| format!("commit: {e}"))?;
    Ok(ProjectTaskCopy {
        task_id,
        subtask_ids,
        dropped_assignees: sorted_unique(copier.dropped_assignees),
        dropped_reviewers: sorted_unique(copier.dropped_reviewers),
    })
}

/// `people` sorted, each person once.
fn sorted_unique(mut people: Vec<String>) -> Vec<String> {
    people.sort();
    people.dedup();
    people
}

/// The destination of one copy and what it keeps.
struct Copier<'a> {
    project_id: &'a str,
    section_id: &'a str,
    keep_reminders: bool,
    assignable: &'a [String],
    dropped_assignees: Vec<String>,
    dropped_reviewers: Vec<String>,
}

impl Copier<'_> {
    /// Copies `source` under `parent` with status `status_id`, then its checklist, tags, and
    /// assignees and reviewers, and returns the copy's id.
    async fn copy(
        &mut self,
        tx: &mut Transaction<'_, Sqlite>,
        source: &ProjectTaskRow,
        parent: Option<&str>,
        status_id: &str,
    ) -> Result<String, String> {
        let id = new_row_id()?;
        let section_order_key = task_section_order(self.project_id, self.section_id, parent)
            .place(tx, &id, &OrderPlacement::End)
            .await?;
        let status_order_key = task_status_order(self.project_id, status_id, parent)
            .place(tx, &id, &OrderPlacement::End)
            .await?;
        let priority = self.priority(tx, &source.priority).await?;
        let completed_at = if status_is_terminal(tx, status_id).await? {
            match &source.completed_at {
                Some(completed_at) => Some(completed_at.clone()),
                None => Some(current_timestamp(tx).await?),
            }
        } else {
            None
        };
        let keep_reminders = self.keep_reminders;
        let reminder = |minutes: Option<i64>| minutes.filter(|_| keep_reminders);
        sqlx::query(
            "INSERT INTO project_tasks (
                id, project_id, section_id, status_id, parent_task_id, title, description,
                priority, task_type, estimate_minutes, due_date, due_time, due_reminder_minutes,
                start_date, start_time, start_reminder_minutes, target_end_date, completed_at,
                blocker_reason, milestone, section_order_key, status_order_key
             )
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(self.project_id)
        .bind(self.section_id)
        .bind(status_id)
        .bind(parent)
        .bind(&source.title)
        .bind(&source.description)
        .bind(&priority)
        .bind(&source.task_type)
        .bind(source.estimate_minutes)
        .bind(&source.due_date)
        .bind(&source.due_time)
        .bind(reminder(source.due_reminder_minutes))
        .bind(&source.start_date)
        .bind(&source.start_time)
        .bind(reminder(source.start_reminder_minutes))
        .bind(&source.target_end_date)
        .bind(&completed_at)
        .bind(&source.blocker_reason)
        .bind(source.milestone)
        .bind(section_order_key.as_str())
        .bind(status_order_key.as_str())
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("copy project task: {e}"))?;
        insert_task_change_event(tx, &id, "created", None, None, None).await?;
        copy_checklist(tx, &source.id, &id).await?;
        self.copy_tags(tx, &source.id, &id).await?;
        for role in TaskPersonRole::ALL {
            self.copy_people(tx, role, &source.id, &id).await?;
        }
        Ok(id)
    }

    /// The original's priority when the destination holds it live, otherwise the default.
    async fn priority(
        &self,
        tx: &mut Transaction<'_, Sqlite>,
        priority: &str,
    ) -> Result<String, String> {
        let held = ensure_priority_matches_project(tx, self.project_id, priority)
            .await
            .is_ok()
            && ensure_priority_is_live(tx, self.project_id, priority)
                .await
                .is_ok();
        Ok(if held { priority } else { DEFAULT_PRIORITY }.to_string())
    }

    /// Links the copy to the destination's tags named like the original's.
    async fn copy_tags(
        &self,
        tx: &mut Transaction<'_, Sqlite>,
        source_id: &str,
        copy_id: &str,
    ) -> Result<(), String> {
        let tags: Vec<String> = sqlx::query_scalar(
            "SELECT destination.id
             FROM project_task_tag_links AS link
             JOIN project_tags AS source ON source.id = link.tag_id
             JOIN project_tags AS destination
               ON destination.project_id = ? AND destination.name = source.name
             WHERE link.task_id = ?
             ORDER BY destination.order_key, destination.id",
        )
        .bind(self.project_id)
        .bind(source_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| format!("load project task tags to copy: {e}"))?;
        for tag_id in tags {
            sqlx::query(
                "INSERT INTO project_task_tag_links (task_id, tag_id, sync_key)
                 VALUES (?, ?, ?)
                 ON CONFLICT DO NOTHING",
            )
            .bind(copy_id)
            .bind(&tag_id)
            .bind(task_tag_key(copy_id, &tag_id)?)
            .execute(&mut **tx)
            .await
            .map_err(|e| format!("copy project task tag: {e}"))?;
        }
        Ok(())
    }

    /// Gives the copy the original's people of `role` who may take a part in the destination,
    /// and records the others as dropped.
    async fn copy_people(
        &mut self,
        tx: &mut Transaction<'_, Sqlite>,
        role: TaskPersonRole,
        source_id: &str,
        copy_id: &str,
    ) -> Result<(), String> {
        let people: Vec<String> = sqlx::query_scalar(
            "SELECT participant_id FROM project_task_people WHERE task_id = ? AND role = ?
             ORDER BY created_at, participant_id",
        )
        .bind(source_id)
        .bind(role.as_str())
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| format!("load project task {} to copy: {e}", role.history_field()))?;
        for participant_id in people {
            if !self.assignable.contains(&participant_id) {
                self.dropped(role).push(participant_id);
                continue;
            }
            sqlx::query(
                "INSERT INTO project_task_people (task_id, role, participant_id, sync_key)
                 VALUES (?, ?, ?, ?)",
            )
            .bind(copy_id)
            .bind(role.as_str())
            .bind(&participant_id)
            .bind(role.row_key(copy_id, &participant_id)?)
            .execute(&mut **tx)
            .await
            .map_err(|e| format!("copy project task {}: {e}", role.history_field()))?;
        }
        Ok(())
    }

    /// The people of `role` this copy has left behind so far.
    fn dropped(&mut self, role: TaskPersonRole) -> &mut Vec<String> {
        match role {
            TaskPersonRole::Assignee => &mut self.dropped_assignees,
            TaskPersonRole::Reviewer => &mut self.dropped_reviewers,
        }
    }
}

/// Copies the checklist of `source_id` onto `copy_id` in its order, completion included.
async fn copy_checklist(
    tx: &mut Transaction<'_, Sqlite>,
    source_id: &str,
    copy_id: &str,
) -> Result<(), String> {
    let items: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT title, completed_at FROM project_checklist_items WHERE task_id = ?
         ORDER BY order_key, id",
    )
    .bind(source_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| format!("load project checklist to copy: {e}"))?;
    let order =
        OrderGroup::new("project_checklist_items", "order_key").filter("task_id", Some(copy_id));
    for (title, completed_at) in items {
        let id = new_row_id()?;
        let order_key = order.place(tx, &id, &OrderPlacement::End).await?;
        sqlx::query(
            "INSERT INTO project_checklist_items (id, task_id, title, completed_at, order_key)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(copy_id)
        .bind(&title)
        .bind(&completed_at)
        .bind(order_key.as_str())
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("copy project checklist item: {e}"))?;
    }
    Ok(())
}

async fn load_task(
    tx: &mut Transaction<'_, Sqlite>,
    task_id: &str,
) -> Result<ProjectTaskRow, String> {
    sqlx::query_as::<_, ProjectTaskRow>("SELECT * FROM project_tasks WHERE id = ?")
        .bind(task_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|e| format!("load project task to copy: {e}"))?
        .ok_or_else(|| "project task not found".to_string())
}

/// The subtasks of `task_id` that are not archived, in section order.
async fn open_subtasks(
    tx: &mut Transaction<'_, Sqlite>,
    task_id: &str,
) -> Result<Vec<ProjectTaskRow>, String> {
    sqlx::query_as::<_, ProjectTaskRow>(
        "SELECT * FROM project_tasks WHERE parent_task_id = ? AND archived_at IS NULL
         ORDER BY section_order_key, id",
    )
    .bind(task_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| format!("load project subtasks to copy: {e}"))
}

/// The first section of `project_id` that is neither hidden nor archived.
async fn first_open_section(
    tx: &mut Transaction<'_, Sqlite>,
    project_id: &str,
) -> Result<String, String> {
    sqlx::query_scalar(
        "SELECT id FROM project_sections
         WHERE project_id = ? AND hidden_at IS NULL AND archived_at IS NULL
         ORDER BY order_key, id LIMIT 1",
    )
    .bind(project_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| format!("load project section for copy: {e}"))?
    .ok_or_else(|| "project has no open section to copy into".to_string())
}

/// The first live status of `project_id` in the category of status `source_status_id`, or its
/// first live status when none shares the category.
async fn matching_status(
    tx: &mut Transaction<'_, Sqlite>,
    project_id: &str,
    source_status_id: &str,
) -> Result<String, String> {
    sqlx::query_scalar(
        "SELECT status.id FROM project_statuses AS status
         WHERE status.project_id = ? AND status.deleted_at IS NULL
         ORDER BY status.category IS NOT
                  (SELECT category FROM project_statuses WHERE id = ?),
                  status.order_key, status.id
         LIMIT 1",
    )
    .bind(project_id)
    .bind(source_status_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| format!("load project status for copy: {e}"))?
    .ok_or_else(|| "project has no live status to copy into".to_string())
}
