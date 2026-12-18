//! The agents added to a project in its settings, which the project then offers to its task
//! people, person fields, the People cells of its pages, and its Chat channels.
//!
//! In a personal project the person adds their own agents that are not archived. In a shared
//! project a member who can edit tasks adds their own agents once they are published into the
//! space, so every member names the same agents; work asked of an agent stays under its owner's
//! grants. The person who added an agent, or the agent's owner, removes it with the same access;
//! removing someone else's needs manage access. Removing an agent also takes it out of the
//! project's Chat channels; tasks and People cells that name it keep naming it, shown as
//! unavailable, until someone takes it off.

use std::collections::HashMap;

use ganbaru_projects::agents::{
    add_project_agent, list_project_agents, project_has_agent, remove_project_agent,
};
use ganbaru_sync::manifest::vault::projects::AGENTS_TABLE;
use ganbaru_sync_contracts::chat_agents::{published_agent_key, published_agent_owner};
use ganbaru_sync_contracts::{Capabilities, SpaceId};
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqliteConnection, SqlitePool};
use tauri::{AppHandle, Runtime};

use super::guard;
use super::task_agents::known_agent_name;
use crate::db::connect_sqlite;

/// Refusal of an agent that is not this person's to add to the project.
pub(crate) const NOT_OWN_AGENT: &str = "Projects refused (not_own_agent): only your own agents that are not archived, published into a shared project, can be added";

/// An agent on a project's roster, as Project settings lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRosterAgent {
    /// The agent's Chat participant id, as tasks, person fields, and People cells name it.
    pub participant_id: String,
    /// The agent's name, or `None` when this device no longer knows the agent.
    pub name: Option<String>,
    /// The hue a published agent shows under, or `None` for an agent of this person.
    pub hue: Option<u16>,
    /// The person the agent belongs to, or `None` when no person identity is known.
    pub owner_person_id: Option<String>,
    /// This person's own participant id of the agent, for one of their agents.
    pub local_agent_id: Option<String>,
    /// Whether the project offers the agent now: an owner archived or unpublished it otherwise.
    pub available: bool,
    /// Whether this person may remove the agent from the project.
    pub removable: bool,
    /// When the agent was added.
    pub added_at: String,
}

/// Adds or removes one agent of a project.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectAgentRequest {
    project_id: String,
    /// The participant id the roster stores: this person's agent in a personal project, or the
    /// id it is published under in a shared one.
    agent_id: String,
}

/// What removing an agent from a project changes besides its roster row.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectAgentRemoval {
    /// How many of the project's Chat channels the agent belongs to and leaves.
    pub channel_count: u64,
}

/// Lists the agents on the roster of project `project_id`, by name.
#[tauri::command]
pub async fn projects_agents<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    project_id: String,
) -> Result<Vec<ProjectRosterAgent>, String> {
    let pool = connect_sqlite(app, db_url).await?;
    roster(&pool, project_id.trim()).await
}

/// Adds one of this person's agents to a project.
#[tauri::command]
pub async fn projects_add_agent<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: ProjectAgentRequest,
) -> Result<Vec<ProjectRosterAgent>, String> {
    let pool = connect_sqlite(app, db_url).await?;
    let project_id = request.project_id.trim();
    add(&pool, project_id, request.agent_id.trim()).await?;
    roster(&pool, project_id).await
}

/// Counts the Chat channels of a project that removing an agent takes it out of.
#[tauri::command]
pub async fn projects_agent_removal_preview<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: ProjectAgentRequest,
) -> Result<ProjectAgentRemoval, String> {
    let pool = connect_sqlite(app, db_url).await?;
    let mut connection = pool.acquire().await.map_err(connection_error)?;
    Ok(ProjectAgentRemoval {
        channel_count: channels_with_agent(
            &mut connection,
            request.project_id.trim(),
            request.agent_id.trim(),
        )
        .await?,
    })
}

/// Removes an agent from a project and from the project's Chat channels.
#[tauri::command]
pub async fn projects_remove_agent(
    app: tauri::AppHandle,
    db_url: String,
    request: ProjectAgentRequest,
) -> Result<Vec<ProjectRosterAgent>, String> {
    let pool = connect_sqlite(app.clone(), db_url).await?;
    let project_id = request.project_id.trim();
    let left = remove(&pool, project_id, request.agent_id.trim()).await?;
    #[cfg(desktop)]
    if left > 0 {
        crate::chat::organization::access::revoke_after_membership_removal(&app, &pool)
            .await
            .map_err(|error| format!("stop the removed agent's Chat work: {}", error.message))?;
    }
    #[cfg(not(desktop))]
    let _ = (left, &app);
    roster(&pool, project_id).await
}

/// The roster of [`projects_agents`].
pub(crate) async fn roster(
    pool: &SqlitePool,
    project_id: &str,
) -> Result<Vec<ProjectRosterAgent>, String> {
    let space = guard::project_home(pool, project_id).await?;
    let own = guard::own_person_id(pool).await?;
    let manages = match &space {
        None => true,
        Some(space) => guard::holds(pool, space, Capabilities::MANAGE_SPACE).await?,
    };
    let offered = super::task_agents::candidate_agents(pool, Some(project_id), space.as_ref())
        .await?
        .into_iter()
        .map(|agent| agent.participant_id)
        .collect::<std::collections::HashSet<_>>();
    let local = own_local_agents(pool, own.as_deref()).await?;
    let mut connection = pool.acquire().await.map_err(connection_error)?;
    let rows = list_project_agents(&mut connection, project_id).await?;
    drop(connection);
    let mut agents = Vec::with_capacity(rows.len());
    for row in rows {
        let local_agent_id = local.get(&row.agent_id).cloned();
        let owner_person_id = published_agent_owner(&row.agent_id).or_else(|| own.clone());
        let is_own = local_agent_id.is_some()
            || (own.is_some() && owner_person_id == own)
            || (own.is_some() && row.added_by_person_id == own);
        let known = known_agent_name(pool, &row.agent_id).await?;
        agents.push(ProjectRosterAgent {
            available: offered.contains(&row.agent_id),
            removable: manages || is_own,
            name: known.as_ref().map(|(name, _)| name.clone()),
            hue: known.and_then(|(_, hue)| hue),
            owner_person_id,
            local_agent_id,
            participant_id: row.agent_id,
            added_at: row.added_at,
        });
    }
    agents.sort_by_cached_key(|agent| {
        (
            agent.name.as_deref().unwrap_or_default().to_lowercase(),
            agent.participant_id.clone(),
        )
    });
    Ok(agents)
}

/// Adds this person's agent `agent_id` to project `project_id`, refused unless they may edit the
/// project's tasks and the agent is theirs and not archived. In a shared project the roster names
/// the id the agent is published under, so the agent must be published into the project's space
/// first; `agent_id` may be either id. Returns the id the roster names.
pub(crate) async fn add(
    pool: &SqlitePool,
    project_id: &str,
    agent_id: &str,
) -> Result<String, String> {
    guard::require_in_project(pool, AGENTS_TABLE, project_id).await?;
    let space = guard::project_home(pool, project_id).await?;
    let own = guard::own_person_id(pool).await?;
    let stored = match &space {
        None => is_active_local_agent(pool, agent_id)
            .await?
            .then(|| agent_id.to_string()),
        Some(space) => {
            let own = own
                .as_deref()
                .ok_or_else(|| guard::NO_IDENTITY.to_string())?;
            let published = if is_active_local_agent(pool, agent_id).await? {
                published_agent_key(own, agent_id)
            } else {
                Some(agent_id.to_string())
            };
            match published {
                Some(published) if published_by(pool, space, own, &published).await? => {
                    Some(published)
                }
                _ => None,
            }
        }
    };
    let stored = stored.ok_or_else(|| NOT_OWN_AGENT.to_string())?;
    add_project_agent(pool, project_id, &stored, own.as_deref()).await?;
    Ok(stored)
}

/// Removes `agent_id` from project `project_id` and from the project's Chat channels, returning
/// how many channels it left. The person who added the agent or its owner removes it with edit
/// access; removing someone else's needs manage access.
pub(crate) async fn remove(
    pool: &SqlitePool,
    project_id: &str,
    agent_id: &str,
) -> Result<u64, String> {
    guard::require_in_project(pool, AGENTS_TABLE, project_id).await?;
    let space = guard::project_home(pool, project_id).await?;
    if let Some(space) = &space {
        let own = guard::own_person_id(pool).await?;
        let added_by: Option<Option<String>> = sqlx::query_scalar(
            "SELECT added_by_person_id FROM project_agents WHERE project_id = ? AND agent_id = ?",
        )
        .bind(project_id)
        .bind(agent_id)
        .fetch_optional(pool)
        .await
        .map_err(|error| format!("read a project agent: {error}"))?;
        let own_entry =
            own.is_some() && (added_by.flatten() == own || published_agent_owner(agent_id) == own);
        if !own_entry && !guard::holds(pool, space, Capabilities::MANAGE_SPACE).await? {
            return Err(guard::NOT_PERMITTED.to_string());
        }
    }
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| format!("begin removing a project agent: {error}"))?;
    if !project_has_agent(&mut transaction, project_id, agent_id).await? {
        return Err("Projects refused (not_found): the agent is not in this project".to_string());
    }
    let left = leave_project_channels(&mut transaction, project_id, agent_id).await?;
    remove_project_agent(&mut transaction, project_id, agent_id).await?;
    transaction
        .commit()
        .await
        .map_err(|error| format!("commit removing a project agent: {error}"))?;
    Ok(left)
}

/// Whether `agent_id` is an agent of this person that is not archived.
async fn is_active_local_agent(pool: &SqlitePool, agent_id: &str) -> Result<bool, String> {
    sqlx::query_scalar(
        "SELECT EXISTS(
           SELECT 1 FROM chat_participants participant
           JOIN chat_agents agent ON agent.participant_id = participant.id
           WHERE participant.id = ? AND participant.participant_kind = 'ai_agent'
             AND participant.archived_at IS NULL
         )",
    )
    .bind(agent_id)
    .fetch_one(pool)
    .await
    .map_err(|error| format!("read a Chat agent: {error}"))
}

/// Whether person `own` published `agent_id` into `space`.
async fn published_by(
    pool: &SqlitePool,
    space: &SpaceId,
    own: &str,
    agent_id: &str,
) -> Result<bool, String> {
    sqlx::query_scalar(
        "SELECT EXISTS(
           SELECT 1 FROM collaboration_space_agents
           WHERE space_id = ? AND person_id = ? AND agent_id = ?
         )",
    )
    .bind(space.to_hex())
    .bind(own)
    .bind(agent_id)
    .fetch_one(pool)
    .await
    .map_err(|error| format!("read a published agent: {error}"))
}

/// This person's agents, each under its own id and the id it is published under, mapped to its
/// own participant id.
async fn own_local_agents(
    pool: &SqlitePool,
    own: Option<&str>,
) -> Result<HashMap<String, String>, String> {
    let rows = sqlx::query(
        "SELECT participant.id FROM chat_participants participant
         JOIN chat_agents agent ON agent.participant_id = participant.id
         WHERE participant.participant_kind = 'ai_agent'",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| format!("read Chat agents for Projects: {error}"))?;
    let mut agents = HashMap::with_capacity(rows.len() * 2);
    for row in rows {
        let id: String = row
            .try_get("id")
            .map_err(|error| format!("read Chat agents for Projects: {error}"))?;
        if let Some(published) = own.and_then(|own| published_agent_key(own, &id)) {
            agents.insert(published, id.clone());
        }
        agents.insert(id.clone(), id);
    }
    Ok(agents)
}

/// How many Chat channels of project `project_id` hold `agent_id` as a present member.
pub(crate) async fn channels_with_agent(
    connection: &mut SqliteConnection,
    project_id: &str,
    agent_id: &str,
) -> Result<u64, String> {
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM chat_channels channel
         JOIN chat_conversation_memberships membership
           ON membership.conversation_id = channel.conversation_id
         WHERE channel.project_id = ? AND membership.participant_id = ?
           AND membership.removed_at IS NULL",
    )
    .bind(project_id)
    .bind(agent_id)
    .fetch_one(&mut *connection)
    .await
    .map_err(|error| format!("count a project agent's channels: {error}"))?;
    Ok(u64::try_from(count).unwrap_or_default())
}

/// Marks `agent_id`'s memberships of the Chat channels of project `project_id` removed, the way
/// Chat removes an agent from a channel, and returns how many channels it left.
async fn leave_project_channels(
    connection: &mut SqliteConnection,
    project_id: &str,
    agent_id: &str,
) -> Result<u64, String> {
    let left = channels_with_agent(connection, project_id, agent_id).await?;
    if left == 0 {
        return Ok(0);
    }
    let now = crate::vault::now_utc().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    sqlx::query(
        "UPDATE chat_agent_channel_memberships SET removed_at = ?1, updated_at = ?1
         WHERE agent_id = ?3 AND removed_at IS NULL AND conversation_id IN (
           SELECT conversation_id FROM chat_channels WHERE project_id = ?2
         )",
    )
    .bind(&now)
    .bind(project_id)
    .bind(agent_id)
    .execute(&mut *connection)
    .await
    .map_err(|error| format!("remove a project agent from its channels: {error}"))?;
    sqlx::query(
        "UPDATE chat_conversation_memberships
         SET removed_at = ?1, revision = revision + 1, updated_at = ?1
         WHERE participant_id = ?3 AND removed_at IS NULL AND conversation_id IN (
           SELECT conversation_id FROM chat_channels WHERE project_id = ?2
         )",
    )
    .bind(&now)
    .bind(project_id)
    .bind(agent_id)
    .execute(&mut *connection)
    .await
    .map_err(|error| format!("remove a project agent from its channels: {error}"))?;
    Ok(left)
}

fn connection_error(error: sqlx::Error) -> String {
    format!("open Projects agents: {error}")
}

#[cfg(test)]
mod tests;
