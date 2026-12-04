//! The people who take a part on a task: its assignees and its reviewers, each a person by person
//! id or a Chat agent by participant id. Naming an agent records who the task names and starts
//! nothing.
//!
//! Every role shares one table, `project_task_people`, keyed by task, role, and participant;
//! each role keeps its own history field. Whether a participant belongs to the space that holds
//! the task is checked where spaces are known; this module accepts any well-formed person or
//! agent id.

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use super::agents::AgentCarry;
use super::history::insert_task_change_event;
use super::keys::task_person_key;
use super::models::{ProjectMutationRemoval, ProjectTaskPersonRow, ProjectsMutationRows};
use super::mutations::latest_task_change_events;
use super::person::{ParticipantKind, validate_agent_id, validate_participant_id};
use super::validation::require_non_empty;

/// The part a person takes on a task. The serialized name is the stored `role` value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskPersonRole {
    /// A person the task is assigned to.
    Assignee,
    /// A person who reviews the task.
    Reviewer,
}

impl TaskPersonRole {
    /// Every role, in display order.
    pub const ALL: [Self; 2] = [Self::Assignee, Self::Reviewer];

    /// The stored `role` value of this role.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Assignee => "assignee",
            Self::Reviewer => "reviewer",
        }
    }

    /// The `field_name` of the history entries that record a change of this role.
    pub fn history_field(self) -> &'static str {
        match self {
            Self::Assignee => "assignees",
            Self::Reviewer => "reviewers",
        }
    }

    /// The derived row key of participant `participant_id` in this role on task `task_id`.
    pub fn row_key(self, task_id: &str, participant_id: &str) -> Result<String, String> {
        task_person_key(task_id, self.as_str(), participant_id)
    }
}

/// The participants of `role` on a task, oldest first.
pub async fn list_task_people(
    pool: &SqlitePool,
    role: TaskPersonRole,
    task_id: &str,
) -> Result<Vec<ProjectTaskPersonRow>, String> {
    sqlx::query_as::<_, ProjectTaskPersonRow>(
        "SELECT task_id, role, participant_id, created_at
         FROM project_task_people
         WHERE task_id = ? AND role = ?
         ORDER BY created_at ASC, participant_id ASC",
    )
    .bind(task_id.trim())
    .bind(role.as_str())
    .fetch_all(pool)
    .await
    .map_err(|e| format!("load project task {}s: {e}", role.as_str()))
}

/// Adds a person or an agent to a task in `role`. Adding a participant who already holds the role
/// succeeds without a new history entry.
pub async fn add_task_person(
    pool: &SqlitePool,
    role: TaskPersonRole,
    task_id: String,
    participant_id: String,
) -> Result<ProjectsMutationRows, String> {
    require_non_empty(&task_id, "task_id")?;
    let task_id = task_id.trim();
    let participant_id = validate_participant_id(&participant_id, "participant_id")?;
    let sync_key = role.row_key(task_id, participant_id)?;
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
        "INSERT INTO project_task_people (task_id, role, participant_id, sync_key)
         VALUES (?, ?, ?, ?)
         ON CONFLICT DO NOTHING",
    )
    .bind(task_id)
    .bind(role.as_str())
    .bind(participant_id)
    .bind(&sync_key)
    .execute(&mut *tx)
    .await
    .map_err(|e| format!("add project task {}: {e}", role.as_str()))?
    .rows_affected();
    if inserted > 0 {
        insert_task_change_event(
            &mut tx,
            task_id,
            "updated",
            Some(role.history_field()),
            None,
            Some(participant_id),
        )
        .await?;
    }
    tx.commit().await.map_err(|e| format!("commit: {e}"))?;
    let task_people = sqlx::query_as::<_, ProjectTaskPersonRow>(
        "SELECT task_id, role, participant_id, created_at
         FROM project_task_people
         WHERE task_id = ? AND role = ? AND participant_id = ?",
    )
    .bind(task_id)
    .bind(role.as_str())
    .bind(participant_id)
    .fetch_all(pool)
    .await
    .map_err(|e| format!("load project task {} mutation result: {e}", role.as_str()))?;
    Ok(ProjectsMutationRows {
        task_people,
        task_change_events: latest_task_change_events(pool, task_id).await?,
        ..ProjectsMutationRows::default()
    })
}

/// Takes a person or an agent out of `role` on a task. Removing a participant who does not hold
/// the role succeeds and still reports the removal.
pub async fn remove_task_person(
    pool: &SqlitePool,
    role: TaskPersonRole,
    task_id: String,
    participant_id: String,
) -> Result<ProjectsMutationRows, String> {
    require_non_empty(&task_id, "task_id")?;
    let task_id = task_id.trim();
    let participant_id = validate_participant_id(&participant_id, "participant_id")?;
    let mut tx = pool.begin().await.map_err(|e| format!("begin: {e}"))?;
    let deleted = sqlx::query(
        "DELETE FROM project_task_people WHERE task_id = ? AND role = ? AND participant_id = ?",
    )
    .bind(task_id)
    .bind(role.as_str())
    .bind(participant_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| format!("remove project task {}: {e}", role.as_str()))?
    .rows_affected();
    if deleted > 0 {
        insert_task_change_event(
            &mut tx,
            task_id,
            "updated",
            Some(role.history_field()),
            Some(participant_id),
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
        removals: vec![ProjectMutationRemoval::TaskPerson {
            task_id: task_id.to_string(),
            role,
            participant_id: participant_id.to_string(),
        }],
        ..ProjectsMutationRows::default()
    })
}

/// Carries the agents on the tasks of project `project_id` into a space, in every role: each
/// agent `carry` publishes is renamed to its published id, keeping when it was named and
/// recording nothing, since the task still names the same agent, and each it drops is taken off
/// and the removal recorded in the task's history. People and the agents `carry` keeps stay.
/// Returns the number of rows taken off.
pub(crate) async fn carry_task_agents(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    project_id: &str,
    carry: impl Fn(&str) -> AgentCarry,
) -> Result<u64, String> {
    let rows: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT person.task_id, person.role, person.participant_id, person.created_at
         FROM project_task_people AS person
         JOIN project_tasks AS task ON task.id = person.task_id
         WHERE task.project_id = ?
         ORDER BY person.task_id, person.role, person.created_at, person.participant_id",
    )
    .bind(project_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| format!("load project task people: {e}"))?;
    let mut removed = 0;
    for (task_id, role, participant_id, created_at) in rows {
        if ParticipantKind::of(&participant_id) != Some(ParticipantKind::Agent) {
            continue;
        }
        let published = match carry(&participant_id) {
            AgentCarry::Keep => continue,
            AgentCarry::Publish(published) => Some(published),
            AgentCarry::Drop => None,
        };
        let role = match role.as_str() {
            "assignee" => TaskPersonRole::Assignee,
            "reviewer" => TaskPersonRole::Reviewer,
            other => return Err(format!("unknown project task person role {other}")),
        };
        sqlx::query(
            "DELETE FROM project_task_people WHERE task_id = ? AND role = ? AND participant_id = ?",
        )
        .bind(&task_id)
        .bind(role.as_str())
        .bind(&participant_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("remove project task {}: {e}", role.as_str()))?;
        if let Some(published) = published {
            let published = validate_agent_id(&published, "published task agent")?;
            sqlx::query(
                "INSERT INTO project_task_people (task_id, role, participant_id, created_at, sync_key)
                 VALUES (?, ?, ?, ?, ?)
                 ON CONFLICT DO NOTHING",
            )
            .bind(&task_id)
            .bind(role.as_str())
            .bind(published)
            .bind(&created_at)
            .bind(role.row_key(&task_id, published)?)
            .execute(&mut **tx)
            .await
            .map_err(|e| format!("publish project task {}: {e}", role.as_str()))?;
            continue;
        }
        insert_task_change_event(
            tx,
            &task_id,
            "updated",
            Some(role.history_field()),
            Some(&participant_id),
            None,
        )
        .await?;
        removed += 1;
    }
    Ok(removed)
}
