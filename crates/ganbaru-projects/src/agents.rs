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

/// Removes the agents of project `project_id` that `keep` refuses, returning their ids. A
/// project shared into a space keeps only published agents, which every member can name.
pub async fn drop_project_agents(
    connection: &mut SqliteConnection,
    project_id: &str,
    keep: impl Fn(&str) -> bool,
) -> Result<Vec<String>, String> {
    let agents: Vec<String> =
        sqlx::query_scalar("SELECT agent_id FROM project_agents WHERE project_id = ?")
            .bind(project_id)
            .fetch_all(&mut *connection)
            .await
            .map_err(|e| format!("load project agents to drop: {e}"))?;
    let mut dropped = Vec::new();
    for agent_id in agents {
        if keep(&agent_id) {
            continue;
        }
        remove_project_agent(connection, project_id, &agent_id).await?;
        dropped.push(agent_id);
    }
    Ok(dropped)
}
