//! The people who take a part on a task, by person id: its assignees and its reviewers.
//!
//! Both roles share one shape and one set of rules; each keeps its own table, row keys, and
//! history field. Whether a person belongs to the space that holds the task is checked where
//! spaces are known; this module accepts any well-formed person id.

use sqlx::{AssertSqlSafe, SqlitePool};

use super::history::insert_task_change_event;
use super::keys::{task_assignee_key, task_reviewer_key};
use super::models::{ProjectMutationRemoval, ProjectTaskPersonRow, ProjectsMutationRows};
use super::mutations::latest_task_change_events;
use super::person::validate_person_id;
use super::validation::require_non_empty;

/// The part a person takes on a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskPersonRole {
    /// A person the task is assigned to.
    Assignee,
    /// A person who reviews the task.
    Reviewer,
}

impl TaskPersonRole {
    /// The table that holds the people of this role.
    pub fn table(self) -> &'static str {
        match self {
            Self::Assignee => "project_task_assignees",
            Self::Reviewer => "project_task_reviewers",
        }
    }

    /// The `field_name` of the history entries that record a change of this role.
    pub fn history_field(self) -> &'static str {
        match self {
            Self::Assignee => "assignees",
            Self::Reviewer => "reviewers",
        }
    }

    /// The derived row key of person `person_id` in this role on task `task_id`.
    pub fn row_key(self, task_id: &str, person_id: &str) -> Result<String, String> {
        match self {
            Self::Assignee => task_assignee_key(task_id, person_id),
            Self::Reviewer => task_reviewer_key(task_id, person_id),
        }
    }

    /// The name of one person of this role in error messages.
    fn noun(self) -> &'static str {
        match self {
            Self::Assignee => "assignee",
            Self::Reviewer => "reviewer",
        }
    }

    /// The removal a mutation reports when this person leaves this role on the task.
    fn removal(self, task_id: String, person_id: String) -> ProjectMutationRemoval {
        match self {
            Self::Assignee => ProjectMutationRemoval::TaskAssignee { task_id, person_id },
            Self::Reviewer => ProjectMutationRemoval::TaskReviewer { task_id, person_id },
        }
    }

    /// Mutation rows that carry `rows` as the people of this role.
    fn mutation_rows(self, rows: Vec<ProjectTaskPersonRow>) -> ProjectsMutationRows {
        match self {
            Self::Assignee => ProjectsMutationRows {
                task_assignees: rows,
                ..ProjectsMutationRows::default()
            },
            Self::Reviewer => ProjectsMutationRows {
                task_reviewers: rows,
                ..ProjectsMutationRows::default()
            },
        }
    }
}

/// The people of `role` on a task, oldest first.
pub async fn list_task_people(
    pool: &SqlitePool,
    role: TaskPersonRole,
    task_id: &str,
) -> Result<Vec<ProjectTaskPersonRow>, String> {
    let sql = format!(
        "SELECT task_id, person_id, created_at
         FROM {}
         WHERE task_id = ?
         ORDER BY created_at ASC, person_id ASC",
        role.table()
    );
    sqlx::query_as::<_, ProjectTaskPersonRow>(AssertSqlSafe(sql))
        .bind(task_id.trim())
        .fetch_all(pool)
        .await
        .map_err(|e| format!("load project task {}s: {e}", role.noun()))
}

/// Adds a person to a task in `role`. Adding a person who already holds the role succeeds
/// without a new history entry.
pub async fn add_task_person(
    pool: &SqlitePool,
    role: TaskPersonRole,
    task_id: String,
    person_id: String,
) -> Result<ProjectsMutationRows, String> {
    require_non_empty(&task_id, "task_id")?;
    let task_id = task_id.trim();
    let person_id = validate_person_id(&person_id, "person_id")?;
    let sync_key = role.row_key(task_id, person_id)?;
    let mut tx = pool.begin().await.map_err(|e| format!("begin: {e}"))?;
    let task_exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM project_tasks WHERE id = ?")
        .bind(task_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| format!("load project task: {e}"))?;
    if task_exists.is_none() {
        return Err("project task not found".to_string());
    }
    let insert = format!(
        "INSERT INTO {} (task_id, person_id, sync_key)
         VALUES (?, ?, ?)
         ON CONFLICT DO NOTHING",
        role.table()
    );
    let inserted = sqlx::query(AssertSqlSafe(insert))
        .bind(task_id)
        .bind(person_id)
        .bind(&sync_key)
        .execute(&mut *tx)
        .await
        .map_err(|e| format!("add project task {}: {e}", role.noun()))?
        .rows_affected();
    if inserted > 0 {
        insert_task_change_event(
            &mut tx,
            task_id,
            "updated",
            Some(role.history_field()),
            None,
            Some(person_id),
        )
        .await?;
    }
    tx.commit().await.map_err(|e| format!("commit: {e}"))?;
    let select = format!(
        "SELECT task_id, person_id, created_at
         FROM {}
         WHERE task_id = ? AND person_id = ?",
        role.table()
    );
    let rows = sqlx::query_as::<_, ProjectTaskPersonRow>(AssertSqlSafe(select))
        .bind(task_id)
        .bind(person_id)
        .fetch_all(pool)
        .await
        .map_err(|e| format!("load project task {} mutation result: {e}", role.noun()))?;
    Ok(ProjectsMutationRows {
        task_change_events: latest_task_change_events(pool, task_id).await?,
        ..role.mutation_rows(rows)
    })
}

/// Takes a person out of `role` on a task. Removing a person who does not hold the role
/// succeeds and still reports the removal.
pub async fn remove_task_person(
    pool: &SqlitePool,
    role: TaskPersonRole,
    task_id: String,
    person_id: String,
) -> Result<ProjectsMutationRows, String> {
    require_non_empty(&task_id, "task_id")?;
    let task_id = task_id.trim();
    let person_id = validate_person_id(&person_id, "person_id")?;
    let mut tx = pool.begin().await.map_err(|e| format!("begin: {e}"))?;
    let delete = format!(
        "DELETE FROM {} WHERE task_id = ? AND person_id = ?",
        role.table()
    );
    let deleted = sqlx::query(AssertSqlSafe(delete))
        .bind(task_id)
        .bind(person_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| format!("remove project task {}: {e}", role.noun()))?
        .rows_affected();
    if deleted > 0 {
        insert_task_change_event(
            &mut tx,
            task_id,
            "updated",
            Some(role.history_field()),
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
        removals: vec![role.removal(task_id.to_string(), person_id.to_string())],
        ..ProjectsMutationRows::default()
    })
}
