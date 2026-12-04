//! The agents added to a project. A project offers an agent to its task people, person fields,
//! the People cells of its pages, and its Chat channels only once the agent is on this roster.
//!
//! A row names the project and the agent by participant id: an agent of this person in a
//! personal project, or an agent its owner published in a shared one. Which agents a person may
//! add, and who may remove them, is decided where people and spaces are known; this module
//! accepts any well-formed agent id.

use serde::Serialize;
use sqlx::{SqliteConnection, SqlitePool};

use super::keys::project_agent_key;
use super::person::{validate_agent_id, validate_person_id};
use super::validation::require_non_empty;

/// Most agents one project's roster lists, so a crafted vault cannot make a read unbounded.
pub const MAX_LISTED_PROJECT_AGENTS: i64 = 1024;

/// An agent on a project's roster.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ProjectAgentRow {
    /// The agent's Chat participant id.
    pub agent_id: String,
    /// The person who added the agent, or `None` when no person identity was known then.
    pub added_by_person_id: Option<String>,
    /// When the agent was added.
    pub added_at: String,
}

/// The agents on the roster of project `project_id`, oldest first.
pub async fn list_project_agents(
    connection: &mut SqliteConnection,
    project_id: &str,
) -> Result<Vec<ProjectAgentRow>, String> {
    require_non_empty(project_id, "project id")?;
    let project_id = project_id.trim();
    sqlx::query_as::<_, ProjectAgentRow>(
        "SELECT agent_id, added_by_person_id, added_at FROM project_agents
         WHERE project_id = ? ORDER BY added_at, agent_id LIMIT ?",
    )
    .bind(project_id)
    .bind(MAX_LISTED_PROJECT_AGENTS)
    .fetch_all(&mut *connection)
    .await
    .map_err(|e| format!("load project agents: {e}"))
}

/// Whether agent `agent_id` is on the roster of project `project_id`.
pub async fn project_has_agent(
    connection: &mut SqliteConnection,
    project_id: &str,
    agent_id: &str,
) -> Result<bool, String> {
    let found: Option<i64> =
        sqlx::query_scalar("SELECT 1 FROM project_agents WHERE project_id = ? AND agent_id = ?")
            .bind(project_id.trim())
            .bind(agent_id.trim())
            .fetch_optional(&mut *connection)
            .await
            .map_err(|e| format!("check a project agent: {e}"))?;
    Ok(found.is_some())
}

/// Adds agent `agent_id` to project `project_id`, recorded as added by `added_by`. Returns
/// whether the roster changed; an agent already on it keeps its row.
pub async fn add_project_agent(
    pool: &SqlitePool,
    project_id: &str,
    agent_id: &str,
    added_by: Option<&str>,
) -> Result<bool, String> {
    require_non_empty(project_id, "project id")?;
    let project_id = project_id.trim();
    let agent_id = validate_agent_id(agent_id, "project agent")?;
    let added_by = added_by
        .map(|person| validate_person_id(person, "project agent added by"))
        .transpose()?;
    let sync_key = project_agent_key(project_id, agent_id)?;
    let result = sqlx::query(
        "INSERT INTO project_agents (project_id, agent_id, added_by_person_id, sync_key)
         SELECT id, ?, ?, ? FROM projects WHERE id = ?
         ON CONFLICT DO NOTHING",
    )
    .bind(agent_id)
    .bind(added_by)
    .bind(&sync_key)
    .bind(project_id)
    .execute(pool)
    .await
    .map_err(|e| format!("add a project agent: {e}"))?;
    if result.rows_affected() > 0 {
        return Ok(true);
    }
    let mut connection = pool
        .acquire()
        .await
        .map_err(|e| format!("open a connection to add a project agent: {e}"))?;
    if project_has_agent(&mut connection, project_id, agent_id).await? {
        Ok(false)
    } else {
        Err("project not found".to_string())
    }
}

/// Removes agent `agent_id` from the roster of project `project_id`. Returns whether it was on
/// the roster.
pub async fn remove_project_agent(
    connection: &mut SqliteConnection,
    project_id: &str,
    agent_id: &str,
) -> Result<bool, String> {
    let result = sqlx::query("DELETE FROM project_agents WHERE project_id = ? AND agent_id = ?")
        .bind(project_id.trim())
        .bind(agent_id.trim())
        .execute(&mut *connection)
        .await
        .map_err(|e| format!("remove a project agent: {e}"))?;
    Ok(result.rows_affected() > 0)
}

/// What sharing a project does with one agent the project names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentCarry {
    /// The agent stays as it is: it is already published, so every member can name it.
    Keep,
    /// The agent is renamed to the published id it carries, which its owner publishes into the
    /// space.
    Publish(String),
    /// The agent is taken off, since no member of the space could name it.
    Drop,
}

/// Carries the roster of project `project_id` into a space: each agent `carry` keeps stays, each
/// it publishes is renamed to its published id, keeping when it was added, and each it drops is
/// removed. Every row left without a person who added it records `sharer`, the person sharing the
/// project. Returns the ids of the dropped agents.
///
/// Rows are immutable apart from who added them, so a rename deletes the row and inserts the
/// published one under its own key.
///
/// # Errors
///
/// Returns a message when `sharer` is not a person id or a read or write fails.
pub async fn carry_project_agents(
    connection: &mut SqliteConnection,
    project_id: &str,
    sharer: &str,
    carry: impl Fn(&str) -> AgentCarry,
) -> Result<Vec<String>, String> {
    let sharer = validate_person_id(sharer, "project sharer")?;
    let agents = sqlx::query_as::<_, ProjectAgentRow>(
        "SELECT agent_id, added_by_person_id, added_at FROM project_agents
         WHERE project_id = ? ORDER BY added_at, agent_id",
    )
    .bind(project_id)
    .fetch_all(&mut *connection)
    .await
    .map_err(|e| format!("load project agents to carry: {e}"))?;
    let mut dropped = Vec::new();
    for agent in agents {
        match carry(&agent.agent_id) {
            AgentCarry::Keep => {
                if agent.added_by_person_id.is_none() {
                    sqlx::query(
                        "UPDATE project_agents SET added_by_person_id = ?
                         WHERE project_id = ? AND agent_id = ?",
                    )
                    .bind(sharer)
                    .bind(project_id)
                    .bind(&agent.agent_id)
                    .execute(&mut *connection)
                    .await
                    .map_err(|e| format!("record who added a project agent: {e}"))?;
                }
            }
            AgentCarry::Publish(published) => {
                let published = validate_agent_id(&published, "published project agent")?;
                remove_project_agent(connection, project_id, &agent.agent_id).await?;
                sqlx::query(
                    "INSERT INTO project_agents
                         (project_id, agent_id, added_by_person_id, added_at, sync_key)
                     VALUES (?, ?, ?, ?, ?)
                     ON CONFLICT DO NOTHING",
                )
                .bind(project_id)
                .bind(published)
                .bind(agent.added_by_person_id.as_deref().unwrap_or(sharer))
                .bind(&agent.added_at)
                .bind(project_agent_key(project_id, published)?)
                .execute(&mut *connection)
                .await
                .map_err(|e| format!("publish a project agent: {e}"))?;
            }
            AgentCarry::Drop => {
                remove_project_agent(connection, project_id, &agent.agent_id).await?;
                dropped.push(agent.agent_id);
            }
        }
    }
    Ok(dropped)
}
