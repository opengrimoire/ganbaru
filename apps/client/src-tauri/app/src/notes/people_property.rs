//! People property values of Notes databases: who a People cell may name, the names its views
//! sort, filter, group, and export by, and the check every People edit passes.
//!
//! Each database picks people from one home. A database on a page inside a project picks from
//! that project: its active members, or this person for a personal project, and the agents the
//! project can use. A database outside projects picks from the space it lives in: the active
//! members and the agents published into it, or, on a personal page, this person and their
//! agents that are not archived. A project offers only the agents added to it in its settings.
//! Every surface reads agents through [`candidate_agents`].
//!
//! An edit may keep any entry the value already names, so a former member or an agent no longer
//! offered stays until someone takes it off.

use std::collections::{HashMap, HashSet};

use ganbaru_collaboration::{MemberStatus, members_of_space, scope_of_space};
use ganbaru_notes::data_sources::people::{PeopleNames, referenced_ids};
use ganbaru_sync_contracts::SpaceId;
use ganbaru_sync_contracts::chat_agents::{is_agent_participant_key, is_person_participant_key};
use serde::Serialize;
use serde_json::Value;
use sqlx::SqlitePool;
use tauri::{AppHandle, Runtime};

use super::connect_notes;
use super::guard::{self, Item};
use ganbaru_projects::task_agents::{self, ProjectTaskAgent};

/// Refusal of a People edit that adds someone the database cannot name.
pub(crate) const NOT_NAMEABLE: &str = "Notes refused (not_nameable): only a person with access to this page or an agent it can use can be named";

/// Most distinct ids one read collects from a database's People values, so a crafted vault
/// cannot make it unbounded.
const MAX_REFERENCED_IDS: i64 = 4096;

/// Where a database's People cells pick people from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PeopleHome {
    /// The shared space people are picked from, or `None` for a personal page or project.
    pub(crate) space: Option<SpaceId>,
    /// The project the database's page belongs to, when it belongs to one.
    pub(crate) project_id: Option<String>,
}

/// The home of the People cells of data source `data_source_id`.
pub(crate) async fn people_home(
    pool: &SqlitePool,
    data_source_id: &str,
) -> Result<PeopleHome, String> {
    let project_id = ganbaru_notes::reads::data_source_project_id(pool, data_source_id).await?;
    let space = match &project_id {
        Some(project_id) => ganbaru_projects::guard::project_home(pool, project_id).await?,
        None => guard::home_space(pool, &Item::data_source(data_source_id)).await?,
    };
    Ok(PeopleHome { space, project_id })
}

/// The agents a People cell living in `home` may name, by name. This is the one place Notes
/// decides which agents it offers.
pub(crate) async fn candidate_agents(
    pool: &SqlitePool,
    home: &PeopleHome,
) -> Result<Vec<ProjectTaskAgent>, String> {
    task_agents::candidate_agents(pool, home.project_id.as_deref(), home.space.as_ref()).await
}

/// The contact ids of the people a People cell living in `home` may name: this person, and the
/// active members of a shared space.
async fn candidate_people(pool: &SqlitePool, home: &PeopleHome) -> Result<HashSet<String>, String> {
    let mut people = guard::own_person(pool)
        .await?
        .map(|own| own.contact_id())
        .into_iter()
        .collect::<HashSet<_>>();
    if let Some(space) = &home.space {
        people.extend(
            members_of_space(pool, space, crate::vault::now_utc().timestamp_millis())
                .await
                .map_err(|error| format!("read Notes space access: {error}"))?
                .iter()
                .filter(|member| member.status == MemberStatus::Active)
                .map(|member| member.person.contact_id()),
        );
    }
    Ok(people)
}

/// The person and agent ids the People values of data source `data_source_id` name.
async fn referenced_in_data_source(
    pool: &SqlitePool,
    data_source_id: &str,
) -> Result<Vec<String>, String> {
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT json_extract(entry.value, '$.id')
         FROM notes_pages AS page
         JOIN notes_page_property_values AS stored
           ON stored.page_id = page.id AND stored.value_type = 'people'
         JOIN json_each(CASE WHEN json_valid(stored.value) AND json_type(stored.value) = 'array'
                             THEN stored.value ELSE '[]' END) AS entry
         WHERE page.parent_type = 'data_source_id' AND page.parent_data_source_id = ?
           AND json_type(entry.value, '$.id') = 'text'
         LIMIT ?",
    )
    .bind(data_source_id.trim())
    .bind(MAX_REFERENCED_IDS)
    .fetch_all(pool)
    .await
    .map_err(|error| format!("read the people a Notes database names: {error}"))?;
    Ok(ids
        .into_iter()
        .filter(|id| is_person_participant_key(id) || is_agent_participant_key(id))
        .collect())
}

/// A person or agent a database's People values name, with the label this device knows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotesPeopleLabel {
    /// The contact id of a person or the participant id of an agent.
    pub id: String,
    /// The name to show, or `None` when this device does not know the person or agent.
    pub name: Option<String>,
    /// The hue to show, or `None` when there is none to show.
    pub hue: Option<u16>,
    /// Whether the entry is the viewer.
    pub own: bool,
}

/// The labels of the people and agents data source `data_source_id` names.
async fn referenced_labels<R: Runtime>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
    data_source_id: &str,
    home: &PeopleHome,
) -> Result<Vec<NotesPeopleLabel>, String> {
    let ids = referenced_in_data_source(pool, data_source_id).await?;
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let index = super::people::for_space(app, pool, home.space).await?;
    let mut labels = Vec::with_capacity(ids.len());
    for id in ids {
        if is_person_participant_key(&id) {
            let label = index.label(&id);
            labels.push(NotesPeopleLabel {
                id,
                name: label.name,
                hue: label.hue,
                own: label.own,
            });
        } else {
            let known = task_agents::known_agent_name(pool, &id).await?;
            labels.push(NotesPeopleLabel {
                id,
                name: known.as_ref().map(|(name, _)| name.clone()),
                hue: known.and_then(|(_, hue)| hue),
                own: false,
            });
        }
    }
    Ok(labels)
}

/// The names the views of data source `data_source_id` read for the people and agents its People
/// values name. A database that names no one reads no directory.
pub(crate) async fn people_names<R: Runtime>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
    data_source_id: &str,
) -> Result<PeopleNames, String> {
    if referenced_in_data_source(pool, data_source_id)
        .await?
        .is_empty()
    {
        return Ok(PeopleNames::default());
    }
    let home = people_home(pool, data_source_id).await?;
    let names = referenced_labels(app, pool, data_source_id, &home)
        .await?
        .into_iter()
        .filter_map(|label| label.name.map(|name| (label.id, name)))
        .collect::<HashMap<_, _>>();
    Ok(PeopleNames::new(names))
}

/// The shared scope People cells pick members from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotesPeopleScope {
    /// The scope kind, as the collaboration commands name it.
    pub kind: String,
    /// The key of the scope's root row.
    pub root_key: String,
}

/// What the People cells of a database may name and the labels of who they already name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotesPeopleCandidates {
    /// The shared scope whose active members may be named, or `None` when only this person may.
    pub scope: Option<NotesPeopleScope>,
    /// The project the database's page belongs to, when it belongs to one.
    pub project_id: Option<String>,
    /// The agents the cells may name, then the agents they name that are no longer offered.
    pub agents: Vec<ProjectTaskAgent>,
    /// The labels of every person and agent the cells name.
    pub labels: Vec<NotesPeopleLabel>,
}

/// Lists who the People cells of data source `data_source_id` may name.
#[tauri::command]
pub async fn notes_people_candidates<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    data_source_id: String,
) -> Result<NotesPeopleCandidates, String> {
    let pool = connect_notes(app.clone(), db_url).await?;
    people_candidates(&app, &pool, data_source_id.trim()).await
}

async fn people_candidates<R: Runtime>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
    data_source_id: &str,
) -> Result<NotesPeopleCandidates, String> {
    let home = people_home(pool, data_source_id).await?;
    let scope = match &home.space {
        Some(space) => scope_of_space(pool, space)
            .await
            .map_err(|error| format!("read Notes People scope: {error}"))?
            .map(|(kind, root_key)| NotesPeopleScope {
                kind: kind.as_str().to_string(),
                root_key,
            }),
        None => None,
    };
    let labels = referenced_labels(app, pool, data_source_id, &home).await?;
    let mut agents = candidate_agents(pool, &home).await?;
    let offered = agents
        .iter()
        .map(|agent| agent.participant_id.clone())
        .collect::<HashSet<_>>();
    let mut former = labels
        .iter()
        .filter(|label| is_agent_participant_key(&label.id) && !offered.contains(&label.id))
        .map(|label| ProjectTaskAgent {
            participant_id: label.id.clone(),
            name: label.name.clone(),
            hue: label.hue,
            assignable: false,
        })
        .collect::<Vec<_>>();
    former.sort_by_cached_key(|agent| {
        (
            agent.name.as_deref().unwrap_or_default().to_lowercase(),
            agent.participant_id.clone(),
        )
    });
    agents.extend(former);
    Ok(NotesPeopleCandidates {
        scope,
        project_id: home.project_id,
        agents,
        labels,
    })
}

/// Refuses a People edit of row `page_id` that adds a person or agent the database cannot name,
/// see the module documentation. Edits of other property types pass.
pub(crate) async fn require_nameable(
    pool: &SqlitePool,
    data_source_id: &str,
    page_id: &str,
    property_id: &str,
    value: &Value,
) -> Result<(), String> {
    if property_type(pool, data_source_id, property_id)
        .await?
        .as_deref()
        != Some("people")
    {
        return Ok(());
    }
    let previous = stored_people(pool, page_id, property_id).await?;
    let added = referenced_ids(value)
        .into_iter()
        .filter(|id| !previous.contains(id))
        .collect::<Vec<_>>();
    require_all_nameable(pool, data_source_id, &added).await
}

/// Refuses a new row of data source `data_source_id` whose People values, in `properties` keyed
/// by property name as row creation takes them, name a person or agent the database cannot name.
pub(crate) async fn require_nameable_new_row(
    pool: &SqlitePool,
    data_source_id: &str,
    properties: Option<&Value>,
) -> Result<(), String> {
    let Some(properties) = properties.and_then(Value::as_object) else {
        return Ok(());
    };
    let people_names: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM notes_data_source_properties WHERE data_source_id = ? AND type = 'people'",
    )
    .bind(data_source_id.trim())
    .fetch_all(pool)
    .await
    .map_err(|error| format!("read Notes People properties: {error}"))?;
    let added = people_names
        .iter()
        .filter_map(|name| properties.get(name))
        .flat_map(referenced_ids)
        .collect::<Vec<_>>();
    require_all_nameable(pool, data_source_id, &added).await
}

/// Refuses when any of `added` is neither a person nor an agent the People cells of data source
/// `data_source_id` may name.
async fn require_all_nameable(
    pool: &SqlitePool,
    data_source_id: &str,
    added: &[String],
) -> Result<(), String> {
    if added.is_empty() {
        return Ok(());
    }
    let home = people_home(pool, data_source_id).await?;
    let people = candidate_people(pool, &home).await?;
    let agents = candidate_agents(pool, &home)
        .await?
        .into_iter()
        .map(|agent| agent.participant_id)
        .collect::<HashSet<_>>();
    if added
        .iter()
        .all(|id| people.contains(id) || agents.contains(id))
    {
        Ok(())
    } else {
        Err(NOT_NAMEABLE.to_string())
    }
}

/// The type of property `property_id` of data source `data_source_id`, or `None` when the data
/// source has no such property.
async fn property_type(
    pool: &SqlitePool,
    data_source_id: &str,
    property_id: &str,
) -> Result<Option<String>, String> {
    sqlx::query_scalar(
        "SELECT type FROM notes_data_source_properties WHERE data_source_id = ? AND property_id = ?",
    )
    .bind(data_source_id.trim())
    .bind(property_id.trim())
    .fetch_optional(pool)
    .await
    .map(Option::flatten)
    .map_err(|error| format!("read a Notes property type: {error}"))
}

/// The person and agent ids the stored People value of row `page_id` names.
async fn stored_people(
    pool: &SqlitePool,
    page_id: &str,
    property_id: &str,
) -> Result<HashSet<String>, String> {
    let stored: Option<String> = sqlx::query_scalar(
        "SELECT value FROM notes_page_property_values
         WHERE page_id = ? AND property_id = ? AND value_type = 'people'",
    )
    .bind(page_id.trim())
    .bind(property_id.trim())
    .fetch_optional(pool)
    .await
    .map_err(|error| format!("read a Notes People value: {error}"))?;
    Ok(stored
        .and_then(|stored| serde_json::from_str::<Value>(&stored).ok())
        .map(|value| referenced_ids(&value).into_iter().collect())
        .unwrap_or_default())
}

/// The window request `window` of a view of data source `data_source_id`, carrying the names its
/// People values sort, filter, and group by.
pub(crate) async fn named_window<R: Runtime>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
    data_source_id: &str,
    window: Option<ganbaru_notes::models::NoteDataSourceViewWindowRequest>,
) -> Result<ganbaru_notes::models::NoteDataSourceViewWindowRequest, String> {
    let mut window = window.unwrap_or_default();
    window.people_names = people_names(app, pool, data_source_id).await?;
    Ok(window)
}

#[cfg(test)]
mod tests;
