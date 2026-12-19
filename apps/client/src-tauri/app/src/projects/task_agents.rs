//! The Chat agents a task's people fields may name: assignees, reviewers, and person custom
//! fields.
//!
//! A project offers the agents added to it in its settings, see [`super::agents`], that are still
//! usable: in a personal project this person's agents that are not archived, and in a shared one
//! the agents the space's active members published into it, within each person's publishing cap,
//! so every member names the same agents; a space this device is still binding offers what it
//! knows of them so far. A Notes page outside projects offers every usable agent of its home.
//! The listing also carries the agents the project's tasks already name that are no longer
//! offered, so they stay visible, marked as unavailable, until someone takes them off.

use std::collections::HashSet;

use ganbaru_collaboration::{MemberStatus, members_of_space};
use ganbaru_sync_contracts::SpaceId;
use ganbaru_sync_contracts::chat_agents::{
    is_agent_participant_key, published_agent_within_cap_sql,
};
use serde::Serialize;
use sqlx::{Row, SqlitePool};
use tauri::{AppHandle, Runtime};

use super::guard;
use crate::db::connect_sqlite;

/// Most agents one listing reads from one source, so a crafted vault cannot make it unbounded.
const MAX_LISTED_AGENTS: i64 = 1024;

/// An agent a task's people fields can show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTaskAgent {
    /// The agent's Chat participant id, as task people and person field entries store it.
    pub participant_id: String,
    /// The agent's name, or `None` when this device no longer knows the agent.
    pub name: Option<String>,
    /// The hue a published agent shows under, or `None` for an agent of this person.
    pub hue: Option<u16>,
    /// Whether a task of the project may name the agent now.
    pub assignable: bool,
}

/// Lists the agents a task of project `project_id` may name, then the agents its tasks already
/// name that it no longer offers, each group by name.
#[tauri::command]
pub async fn projects_task_agents<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    project_id: String,
) -> Result<Vec<ProjectTaskAgent>, String> {
    let pool = connect_sqlite(app, db_url).await?;
    task_agents(&pool, project_id.trim()).await
}

/// The agents of [`projects_task_agents`].
pub(crate) async fn task_agents(
    pool: &SqlitePool,
    project_id: &str,
) -> Result<Vec<ProjectTaskAgent>, String> {
    let home = guard::project_home(pool, project_id).await?;
    let mut agents = candidate_agents(pool, Some(project_id), home.as_ref()).await?;
    let offered = agents
        .iter()
        .map(|agent| agent.participant_id.clone())
        .collect::<HashSet<_>>();
    let mut former = Vec::new();
    for participant_id in named_agents(pool, project_id).await? {
        if offered.contains(&participant_id) {
            continue;
        }
        let name = known_agent_name(pool, &participant_id).await?;
        former.push(ProjectTaskAgent {
            participant_id,
            name: name.as_ref().map(|(name, _)| name.clone()),
            hue: name.and_then(|(_, hue)| hue),
            assignable: false,
        });
    }
    sort_by_name(&mut former);
    agents.extend(former);
    Ok(agents)
}

/// The agents a row living in `space`, or in the personal space when `space` is `None`, may
/// name, by name. Within project `project_id` only the agents on its roster count.
pub(crate) async fn candidate_agents(
    pool: &SqlitePool,
    project_id: Option<&str>,
    space: Option<&SpaceId>,
) -> Result<Vec<ProjectTaskAgent>, String> {
    let mut agents = match space {
        None => local_agents(pool).await?,
        Some(space) => space_agents(pool, space).await?,
    };
    if let Some(project_id) = project_id {
        let roster = roster_ids(pool, project_id).await?;
        agents.retain(|agent| roster.contains(&agent.participant_id));
    }
    sort_by_name(&mut agents);
    Ok(agents)
}

/// The agent ids on the roster of project `project_id`.
async fn roster_ids(pool: &SqlitePool, project_id: &str) -> Result<HashSet<String>, String> {
    let mut connection = pool
        .acquire()
        .await
        .map_err(|error| format!("open Projects agents: {error}"))?;
    Ok(
        ganbaru_projects::agents::list_project_agents(&mut connection, project_id)
            .await?
            .into_iter()
            .map(|row| row.agent_id)
            .collect(),
    )
}

/// This person's agents that are not archived.
async fn local_agents(pool: &SqlitePool) -> Result<Vec<ProjectTaskAgent>, String> {
    let rows = sqlx::query(
        "SELECT participant.id, participant.display_name FROM chat_participants participant
         JOIN chat_agents agent ON agent.participant_id = participant.id
         WHERE participant.participant_kind = 'ai_agent' AND participant.archived_at IS NULL
         LIMIT ?",
    )
    .bind(MAX_LISTED_AGENTS)
    .fetch_all(pool)
    .await
    .map_err(|error| format!("read Chat agents for Projects: {error}"))?;
    let mut agents = Vec::with_capacity(rows.len());
    for row in rows {
        let participant_id: String = row.try_get("id").map_err(read_error)?;
        if !is_agent_participant_key(&participant_id) {
            continue;
        }
        agents.push(ProjectTaskAgent {
            participant_id,
            name: Some(row.try_get("display_name").map_err(read_error)?),
            hue: None,
            assignable: true,
        });
    }
    Ok(agents)
}

/// The agents the active members of `space` published into it, within each person's cap.
async fn space_agents(pool: &SqlitePool, space: &SpaceId) -> Result<Vec<ProjectTaskAgent>, String> {
    let active = members_of_space(pool, space, crate::vault::now_utc().timestamp_millis())
        .await
        .map_err(|error| format!("read Projects space access: {error}"))?
        .iter()
        .filter(|member| member.status == MemberStatus::Active)
        .map(|member| member.person.contact_id())
        .collect::<HashSet<_>>();
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT person_id, agent_id, name, hue FROM collaboration_space_agents agent
         WHERE agent.space_id = ? AND {}
         LIMIT ?",
        published_agent_within_cap_sql("agent")
    )))
    .bind(space.to_hex())
    .bind(MAX_LISTED_AGENTS)
    .fetch_all(pool)
    .await
    .map_err(|error| format!("read the agents of a shared project: {error}"))?;
    let mut agents = Vec::with_capacity(rows.len());
    for row in rows {
        let person_id: String = row.try_get("person_id").map_err(read_error)?;
        if !active.contains(&person_id) {
            continue;
        }
        agents.push(ProjectTaskAgent {
            participant_id: row.try_get("agent_id").map_err(read_error)?,
            name: Some(row.try_get("name").map_err(read_error)?),
            hue: u16::try_from(row.try_get::<i64, _>("hue").map_err(read_error)?).ok(),
            assignable: true,
        });
    }
    Ok(agents)
}

/// The agent ids the tasks of project `project_id` name as people or in person fields.
async fn named_agents(pool: &SqlitePool, project_id: &str) -> Result<Vec<String>, String> {
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT people.participant_id FROM project_task_people people
         JOIN project_tasks task ON task.id = people.task_id
         WHERE task.project_id = ?1
         UNION
         SELECT entry.agent_id FROM project_custom_field_person_values entry
         JOIN project_custom_field_values value ON value.sync_key = entry.value_key
         JOIN project_tasks task ON task.id = value.task_id
         WHERE task.project_id = ?1 AND entry.agent_id IS NOT NULL
         LIMIT ?2",
    )
    .bind(project_id)
    .bind(MAX_LISTED_AGENTS)
    .fetch_all(pool)
    .await
    .map_err(|error| format!("read the agents a project's tasks name: {error}"))?;
    Ok(ids
        .into_iter()
        .filter(|id| is_agent_participant_key(id))
        .collect())
}

/// The name, and the hue of a published agent, this device knows `participant_id` by, from
/// Chat or from any space the agent was published into.
pub(crate) async fn known_agent_name(
    pool: &SqlitePool,
    participant_id: &str,
) -> Result<Option<(String, Option<u16>)>, String> {
    let local: Option<String> = sqlx::query_scalar(
        "SELECT display_name FROM chat_participants
         WHERE id = ? AND participant_kind = 'ai_agent'",
    )
    .bind(participant_id)
    .fetch_optional(pool)
    .await
    .map_err(read_error)?;
    if let Some(name) = local {
        return Ok(Some((name, None)));
    }
    let published = sqlx::query(
        "SELECT name, hue FROM collaboration_space_agents WHERE agent_id = ? ORDER BY space_id LIMIT 1",
    )
    .bind(participant_id)
    .fetch_optional(pool)
    .await
    .map_err(read_error)?;
    published
        .map(|row| {
            Ok((
                row.try_get("name").map_err(read_error)?,
                u16::try_from(row.try_get::<i64, _>("hue").map_err(read_error)?).ok(),
            ))
        })
        .transpose()
}

/// Orders agents by name, then by id so equal names keep one order on every device.
fn sort_by_name(agents: &mut [ProjectTaskAgent]) {
    agents.sort_by_cached_key(|agent| {
        (
            agent.name.as_deref().unwrap_or_default().to_lowercase(),
            agent.participant_id.clone(),
        )
    });
}

fn read_error(error: sqlx::Error) -> String {
    format!("read Projects agents: {error}")
}
