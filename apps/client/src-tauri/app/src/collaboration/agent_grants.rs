//! Publishing this person's agents into shared spaces and granting other members work from them.
//!
//! A published agent is a directory row under an id that names its owner, so the other members
//! can mention it. A grant says who may ask it for work there, one member or everyone, and the
//! most access that work gets: talk, read, or ask, never own. Only the owner writes either row,
//! the sync write rules refuse anyone else's, and the owner's device checks the grant again when
//! a mention arrives, so a grant this device never wrote can start nothing. Revoking keeps the row
//! with `revoked` set, which outranks a concurrent grant when the rows merge.

use super::CollaborationError;
use super::scoped::{ScopeRequest, ScopeTarget, parse_person_key};
use crate::chat::sync::RevocationWake;
use ganbaru_chat_contracts::models::ChatErrorCode;
use ganbaru_chat_contracts::provider_names::provider_family_display_name;
use ganbaru_collaboration::{
    MemberStatus, PeopleSources, ScopeState, members_of_space, space_of_scope,
};
use ganbaru_contacts::{PersonPublicKey, is_contact_id, validate_display_text};
use ganbaru_sync::domains::collaboration::{
    GRANT_CEILINGS, GRANTEE_EVERYONE, MAX_MEMBER_NAME_CHARS, MAX_PROVIDER_LABEL_CHARS,
};
use ganbaru_sync::manifest::vault::collaboration::{AGENT_KEY_PREFIX, GRANT_KEY_PREFIX};
use ganbaru_sync_contracts::chat_agents::{
    published_agent_key, published_agent_owner, published_agent_within_cap_sql,
};
use ganbaru_sync_contracts::{SpaceId, derived_key};
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqliteConnection, SqlitePool};
use std::collections::HashSet;
use tauri::{AppHandle, Runtime};

pub use ganbaru_sync_contracts::chat_agents::MAX_PUBLISHED_AGENTS_PER_PERSON;

/// Most grants one published agent holds, one per member of the largest space and everyone.
const MAX_GRANTS_PER_AGENT: i64 = 257;

/// Most bytes of a published name or provider label, four per character at most.
const MAX_LABEL_BYTES: usize = 4 * MAX_PROVIDER_LABEL_CHARS;

/// One of this person's agents to publish into a shared space.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishAgentRequest {
    space_id: String,
    /// The local agent's participant id.
    agent_id: String,
    name: String,
    hue: i64,
    provider_label: String,
}

/// Grants a published agent's work to one member or everyone in a space.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetAgentGrantRequest {
    space_id: String,
    agent_id: String,
    /// A member's person key, or `everyone`.
    grantee: String,
    ceiling: String,
}

/// Revokes a grant.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevokeAgentGrantRequest {
    space_id: String,
    agent_id: String,
    /// A member's person key, the person id a listed grant names, or `everyone`. A person id lets
    /// a grant to someone the space no longer lists still be revoked.
    grantee: String,
}

/// The space whose published agents to list.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentGrantsRequest {
    space_id: String,
}

/// One of this person's agents published into a space, with its live grants.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PublishedAgentView {
    /// The local agent's participant id.
    agent_id: String,
    /// The id the other members see.
    published_id: String,
    name: String,
    hue: i64,
    provider_label: String,
    grants: Vec<AgentGrantView>,
}

/// A live grant: a member's participant id or `everyone`, and its ceiling.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AgentGrantView {
    grantee: String,
    ceiling: String,
}

/// Who a grant names, as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Grantee {
    Everyone,
    Person(PersonPublicKey),
}

impl Grantee {
    fn parse(text: &str) -> Result<Self, CollaborationError> {
        if text == GRANTEE_EVERYONE {
            Ok(Self::Everyone)
        } else {
            parse_person_key(text).map(Self::Person)
        }
    }

    fn stored(&self) -> String {
        match self {
            Self::Everyone => GRANTEE_EVERYONE.to_string(),
            Self::Person(person) => person.contact_id(),
        }
    }
}

/// Publishes one of this person's agents into a shared space.
#[tauri::command]
pub async fn collaboration_publish_agent<R: Runtime>(
    app: AppHandle<R>,
    request: PublishAgentRequest,
) -> Result<PublishedAgentView, CollaborationError> {
    let pool = crate::contacts::contacts_pool(&app).await?;
    let (own, _) = super::scoped::own_person(&app, &pool).await?;
    let published = publish_agent(&pool, &own, &request, super::scoped::now_ms()).await;
    super::emit_changed(&app);
    published
}

/// Lets Chat stop work a changed grant no longer allows.
fn wake_revocation_drain<R: Runtime>(app: &AppHandle<R>) {
    if let Some(store) = crate::chat::handles::try_store(app) {
        store.wake_revocation_drain();
    }
}

/// Grants work from one of this person's published agents.
#[tauri::command]
pub async fn collaboration_set_agent_grant<R: Runtime>(
    app: AppHandle<R>,
    request: SetAgentGrantRequest,
) -> Result<(), CollaborationError> {
    let pool = crate::contacts::contacts_pool(&app).await?;
    let (own, _) = super::scoped::own_person(&app, &pool).await?;
    let set = set_agent_grant(&pool, &own, &request, super::scoped::now_ms()).await;
    super::emit_changed(&app);
    wake_revocation_drain(&app);
    set
}

/// Revokes a grant of one of this person's published agents.
#[tauri::command]
pub async fn collaboration_revoke_agent_grant<R: Runtime>(
    app: AppHandle<R>,
    request: RevokeAgentGrantRequest,
) -> Result<(), CollaborationError> {
    let pool = crate::contacts::contacts_pool(&app).await?;
    let (own, _) = super::scoped::own_person(&app, &pool).await?;
    let revoked = revoke_agent_grant(&pool, &own, &request, super::scoped::now_ms()).await;
    super::emit_changed(&app);
    wake_revocation_drain(&app);
    revoked
}

/// Lists this person's agents published into a space with their live grants.
#[tauri::command]
pub async fn collaboration_agent_grants<R: Runtime>(
    app: AppHandle<R>,
    request: AgentGrantsRequest,
) -> Result<Vec<PublishedAgentView>, CollaborationError> {
    let pool = crate::contacts::contacts_pool(&app).await?;
    let (own, _) = super::scoped::own_person(&app, &pool).await?;
    agent_grants(&pool, &own, &request.space_id).await
}

/// Writes the directory row of `request.agent_id` in the space, refused unless this person is an
/// active member, the agent is theirs, and they publish fewer than
/// [`MAX_PUBLISHED_AGENTS_PER_PERSON`] other agents there.
pub(super) async fn publish_agent(
    pool: &SqlitePool,
    own: &PersonPublicKey,
    request: &PublishAgentRequest,
    now_ms: i64,
) -> Result<PublishedAgentView, CollaborationError> {
    let space = parse_space(&request.space_id)?;
    let name = published_label(&request.name, MAX_MEMBER_NAME_CHARS, "name")?;
    let provider_label = published_label(
        &request.provider_label,
        MAX_PROVIDER_LABEL_CHARS,
        "provider label",
    )?;
    if !(0..=359).contains(&request.hue) {
        return Err(invalid("the hue lies outside 0 to 359"));
    }
    require_active_member(pool, &space, own, now_ms).await?;
    let person_id = own.contact_id();
    let mut transaction = pool.begin().await.map_err(write_error)?;
    let local: bool = sqlx::query_scalar(
        "SELECT EXISTS(
           SELECT 1 FROM chat_participants participant
           JOIN chat_agents agent ON agent.participant_id = participant.id
           WHERE participant.id = ? AND participant.participant_kind = 'ai_agent'
             AND participant.archived_at IS NULL
         )",
    )
    .bind(&request.agent_id)
    .fetch_one(&mut *transaction)
    .await
    .map_err(write_error)?;
    let published_id = published_agent_key(&person_id, &request.agent_id)
        .filter(|_| local)
        .ok_or_else(|| refused("the agent is not one of this person's agents"))?;
    let space_hex = space.to_hex();
    let others: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM collaboration_space_agents
         WHERE space_id = ? AND person_id = ? AND agent_id <> ?",
    )
    .bind(&space_hex)
    .bind(&person_id)
    .bind(&published_id)
    .fetch_one(&mut *transaction)
    .await
    .map_err(write_error)?;
    if others >= MAX_PUBLISHED_AGENTS_PER_PERSON {
        return Err(refused(
            "this person publishes the most agents a space holds",
        ));
    }
    write_published_row(
        &mut transaction,
        &PublishedRow {
            space_hex: &space_hex,
            person_id: &person_id,
            published_id: &published_id,
            name: &name,
            hue: request.hue,
            provider_label: &provider_label,
        },
    )
    .await?;
    let grants = live_grants(&mut transaction, &space_hex, &published_id).await?;
    transaction.commit().await.map_err(write_error)?;
    Ok(PublishedAgentView {
        agent_id: request.agent_id.clone(),
        published_id,
        name,
        hue: request.hue,
        provider_label,
        grants,
    })
}

/// One published directory row of an agent.
struct PublishedRow<'a> {
    space_hex: &'a str,
    person_id: &'a str,
    published_id: &'a str,
    name: &'a str,
    hue: i64,
    provider_label: &'a str,
}

/// Writes the directory row `row`, or updates its name, hue, and provider label when they
/// changed.
async fn write_published_row(
    conn: &mut SqliteConnection,
    row: &PublishedRow<'_>,
) -> Result<(), CollaborationError> {
    let key = derived_key(
        AGENT_KEY_PREFIX,
        &[row.space_hex, row.person_id, row.published_id],
    )
    .map_err(|error| CollaborationError::Failed(format!("derive the agent row key: {error}")))?;
    sqlx::query(
        "INSERT INTO collaboration_space_agents
           (space_id, person_id, agent_id, name, hue, provider_label, sync_key)
         VALUES (?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (space_id, person_id, agent_id) DO UPDATE SET
           name = excluded.name, hue = excluded.hue, provider_label = excluded.provider_label
         WHERE name IS NOT excluded.name OR hue IS NOT excluded.hue
            OR provider_label IS NOT excluded.provider_label",
    )
    .bind(row.space_hex)
    .bind(row.person_id)
    .bind(row.published_id)
    .bind(row.name)
    .bind(row.hue)
    .bind(row.provider_label)
    .bind(key.as_str())
    .execute(conn)
    .await
    .map_err(write_error)?;
    Ok(())
}

/// One of this person's agents that are not archived, as its owner publishes it.
#[derive(sqlx::FromRow)]
struct LocalAgent {
    id: String,
    display_name: String,
    provider_family_id: String,
}

/// This person's agents that are not archived, by local participant id.
async fn local_agents(conn: &mut SqliteConnection) -> Result<Vec<LocalAgent>, CollaborationError> {
    sqlx::query_as(
        "SELECT participant.id, participant.display_name, agent.provider_family_id
         FROM chat_participants participant
         JOIN chat_agents agent ON agent.participant_id = participant.id
         WHERE participant.participant_kind = 'ai_agent' AND participant.archived_at IS NULL
         ORDER BY participant.id",
    )
    .fetch_all(conn)
    .await
    .map_err(read_error)
}

/// The local agents of person `own` that sharing project `project_id` publishes into its space,
/// oldest on the roster first: the person's agents on the roster that are not archived, as many
/// as [`MAX_PUBLISHED_AGENTS_PER_PERSON`] allows besides the agents of theirs the roster already
/// names by a published id. Every other local agent on the roster is taken off by the share.
#[cfg(any(desktop, test))]
pub(crate) async fn roster_agents_to_publish(
    pool: &SqlitePool,
    own: &PersonPublicKey,
    project_id: &str,
) -> Result<Vec<String>, CollaborationError> {
    let person_id = own.contact_id();
    let mut conn = pool.acquire().await.map_err(read_error)?;
    let roster = ganbaru_projects::agents::list_project_agents(&mut conn, project_id)
        .await
        .map_err(CollaborationError::Failed)?;
    let local: HashSet<String> = local_agents(&mut conn)
        .await?
        .into_iter()
        .map(|agent| agent.id)
        .collect();
    let published = roster
        .iter()
        .filter(|row| published_agent_owner(&row.agent_id).as_deref() == Some(person_id.as_str()))
        .count();
    let room = usize::try_from(MAX_PUBLISHED_AGENTS_PER_PERSON)
        .unwrap_or(0)
        .saturating_sub(published);
    Ok(roster
        .into_iter()
        .map(|row| row.agent_id)
        .filter(|agent_id| local.contains(agent_id))
        .take(room)
        .collect())
}

/// Publishes into the shared space `space`, which person `founder` just founded at project
/// `project_id`, the founder's agents its roster names by a published id, with no grants, so
/// the space's baseline restates their directory rows with the tasks and values that name them.
/// The founder needs no membership check, since the space has just been founded and the founder
/// is its only member. A rostered agent that is no longer a local agent of the founder, and any
/// beyond [`MAX_PUBLISHED_AGENTS_PER_PERSON`], stays unpublished and reads as unavailable.
/// Idempotent: a row already written is kept. Returns how many agents the space now lists for
/// the founder from the roster.
pub(crate) async fn publish_founded_project_agents(
    pool: &SqlitePool,
    space: &SpaceId,
    founder: &PersonPublicKey,
    project_id: &str,
) -> Result<usize, CollaborationError> {
    let person_id = founder.contact_id();
    let space_hex = space.to_hex();
    let mut transaction = pool.begin().await.map_err(write_error)?;
    let roster: HashSet<String> =
        ganbaru_projects::agents::list_project_agents(&mut transaction, project_id)
            .await
            .map_err(CollaborationError::Failed)?
            .into_iter()
            .map(|row| row.agent_id)
            .filter(|agent_id| {
                published_agent_owner(agent_id).as_deref() == Some(person_id.as_str())
            })
            .collect();
    let mut listed: HashSet<String> = sqlx::query_scalar(
        "SELECT agent_id FROM collaboration_space_agents WHERE space_id = ? AND person_id = ?",
    )
    .bind(&space_hex)
    .bind(&person_id)
    .fetch_all(&mut *transaction)
    .await
    .map_err(read_error)?
    .into_iter()
    .collect();
    let mut published = 0;
    for agent in local_agents(&mut transaction).await? {
        let Some(published_id) = published_agent_key(&person_id, &agent.id) else {
            continue;
        };
        if !roster.contains(&published_id) {
            continue;
        }
        if !listed.contains(&published_id)
            && listed.len() >= usize::try_from(MAX_PUBLISHED_AGENTS_PER_PERSON).unwrap_or(0)
        {
            continue;
        }
        let name: String = agent
            .display_name
            .trim()
            .chars()
            .take(MAX_MEMBER_NAME_CHARS)
            .collect();
        let provider_label = provider_family_display_name(agent.provider_family_id.as_str())
            .map_or_else(|| agent.provider_family_id.clone(), str::to_string);
        let provider_label: String = provider_label
            .trim()
            .chars()
            .take(MAX_PROVIDER_LABEL_CHARS)
            .collect();
        let (Ok(name), Ok(provider_label)) = (
            published_label(&name, MAX_MEMBER_NAME_CHARS, "name"),
            published_label(&provider_label, MAX_PROVIDER_LABEL_CHARS, "provider label"),
        ) else {
            continue;
        };
        write_published_row(
            &mut transaction,
            &PublishedRow {
                space_hex: &space_hex,
                person_id: &person_id,
                published_id: &published_id,
                name: &name,
                hue: key_hue(&agent.id),
                provider_label: &provider_label,
            },
        )
        .await?;
        listed.insert(published_id);
        published += 1;
    }
    transaction.commit().await.map_err(write_error)?;
    Ok(published)
}

/// The steady hue the app draws an agent known by `key` with, the same the interface computes
/// from the key's UTF-16 code units, so an agent published while sharing looks as one published
/// by hand.
fn key_hue(key: &str) -> i64 {
    let hash = key.encode_utf16().fold(0_u32, |hash, unit| {
        hash.wrapping_mul(31).wrapping_add(u32::from(unit))
    });
    i64::from(hash % 360)
}

/// Writes or widens the grant of `request.grantee`, refused unless the agent is published by this
/// person in the space, the grantee is everyone or another active member, and the ceiling is
/// talk, read, or ask.
pub(super) async fn set_agent_grant(
    pool: &SqlitePool,
    own: &PersonPublicKey,
    request: &SetAgentGrantRequest,
    now_ms: i64,
) -> Result<(), CollaborationError> {
    let space = parse_space(&request.space_id)?;
    let grantee = Grantee::parse(&request.grantee)?;
    if !GRANT_CEILINGS.contains(&request.ceiling.as_str()) {
        return Err(invalid("the ceiling must be talk, read, or ask"));
    }
    match &grantee {
        Grantee::Person(person) if person == own => {
            return Err(invalid("a grant never names the agent's owner"));
        }
        Grantee::Person(person) => require_active_member(pool, &space, person, now_ms).await?,
        Grantee::Everyone => {}
    }
    require_active_member(pool, &space, own, now_ms).await?;
    let person_id = own.contact_id();
    let space_hex = space.to_hex();
    let mut transaction = pool.begin().await.map_err(write_error)?;
    let published_id =
        own_published_agent(&mut transaction, &space_hex, &person_id, &request.agent_id).await?;
    let stored = grantee.stored();
    let grants: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM collaboration_agent_grants
         WHERE space_id = ? AND person_id = ? AND agent_id = ? AND grantee <> ?",
    )
    .bind(&space_hex)
    .bind(&person_id)
    .bind(&published_id)
    .bind(&stored)
    .fetch_one(&mut *transaction)
    .await
    .map_err(write_error)?;
    if grants >= MAX_GRANTS_PER_AGENT {
        return Err(refused("the agent holds the most grants it can"));
    }
    let key = derived_key(
        GRANT_KEY_PREFIX,
        &[&space_hex, &person_id, &published_id, &stored],
    )
    .map_err(|error| CollaborationError::Failed(format!("derive the grant row key: {error}")))?;
    sqlx::query(
        "INSERT INTO collaboration_agent_grants
           (space_id, person_id, agent_id, grantee, ceiling, revoked, sync_key)
         VALUES (?, ?, ?, ?, ?, 0, ?)
         ON CONFLICT (space_id, person_id, agent_id, grantee) DO UPDATE SET
           ceiling = excluded.ceiling, revoked = 0
         WHERE ceiling IS NOT excluded.ceiling OR revoked <> 0",
    )
    .bind(&space_hex)
    .bind(&person_id)
    .bind(&published_id)
    .bind(&stored)
    .bind(&request.ceiling)
    .bind(key.as_str())
    .execute(&mut *transaction)
    .await
    .map_err(write_error)?;
    revoke_uncovered_work(&mut transaction, now_ms).await?;
    transaction.commit().await.map_err(write_error)
}

/// Revokes, in the grant write's transaction, the work in shared spaces that the written grants
/// no longer cover, so a narrowed or revoked grant stops the work it covered.
async fn revoke_uncovered_work(
    transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    now_ms: i64,
) -> Result<(), CollaborationError> {
    let now = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(now_ms)
        .ok_or_else(|| invalid("the time is out of range"))?
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    crate::chat::organization::revoke_uncovered_shared_work(&mut *transaction, &now)
        .await
        .map_err(|error| {
            CollaborationError::Failed(format!(
                "revoke the work the grant no longer covers: {}",
                error.message
            ))
        })?;
    Ok(())
}

/// Marks the grant of `request.grantee` revoked and revokes the work it covered. Revoking a
/// grant that does not exist changes nothing.
pub(super) async fn revoke_agent_grant(
    pool: &SqlitePool,
    own: &PersonPublicKey,
    request: &RevokeAgentGrantRequest,
    now_ms: i64,
) -> Result<(), CollaborationError> {
    let space = parse_space(&request.space_id)?;
    // Revoking only narrows this person's own rows, so the stored form of a grantee is enough.
    let stored = if is_contact_id(&request.grantee) {
        request.grantee.clone()
    } else {
        Grantee::parse(&request.grantee)?.stored()
    };
    let person_id = own.contact_id();
    let space_hex = space.to_hex();
    let mut transaction = pool.begin().await.map_err(write_error)?;
    let published_id =
        own_published_agent(&mut transaction, &space_hex, &person_id, &request.agent_id).await?;
    sqlx::query(
        "UPDATE collaboration_agent_grants SET revoked = 1
         WHERE space_id = ? AND person_id = ? AND agent_id = ? AND grantee = ? AND revoked = 0",
    )
    .bind(&space_hex)
    .bind(&person_id)
    .bind(&published_id)
    .bind(&stored)
    .execute(&mut *transaction)
    .await
    .map_err(write_error)?;
    revoke_uncovered_work(&mut transaction, now_ms).await?;
    transaction.commit().await.map_err(write_error)
}

/// This person's agents published into the space, by name, with their live grants.
pub(super) async fn agent_grants(
    pool: &SqlitePool,
    own: &PersonPublicKey,
    space_id: &str,
) -> Result<Vec<PublishedAgentView>, CollaborationError> {
    let space = parse_space(space_id)?;
    let person_id = own.contact_id();
    let space_hex = space.to_hex();
    let mut conn = pool.acquire().await.map_err(read_error)?;
    let published = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT agent_id, name, hue, provider_label FROM collaboration_space_agents agent
         WHERE agent.space_id = ? AND agent.person_id = ? AND {}
         ORDER BY name, agent_id
         LIMIT ?",
        published_agent_within_cap_sql("agent")
    )))
    .bind(&space_hex)
    .bind(&person_id)
    .bind(MAX_PUBLISHED_AGENTS_PER_PERSON)
    .fetch_all(&mut *conn)
    .await
    .map_err(read_error)?;
    let locals: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM chat_participants WHERE participant_kind = 'ai_agent' LIMIT 1024",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(read_error)?;
    let mut views = Vec::with_capacity(published.len());
    for row in published {
        let published_id: String = row.try_get("agent_id").map_err(read_error)?;
        // An agent published from a local agent this device no longer has is left out; the
        // owner's other devices list it.
        let Some(agent_id) = locals.iter().find(|local| {
            published_agent_key(&person_id, local).as_deref() == Some(published_id.as_str())
        }) else {
            continue;
        };
        let grants = live_grants(&mut conn, &space_hex, &published_id).await?;
        views.push(PublishedAgentView {
            agent_id: agent_id.clone(),
            published_id,
            name: row.try_get("name").map_err(read_error)?,
            hue: row.try_get("hue").map_err(read_error)?,
            provider_label: row.try_get("provider_label").map_err(read_error)?,
            grants,
        });
    }
    Ok(views)
}

/// Where to read agent access: a Chat channel, which lives where its conversation lives, or a
/// shared scope root. Exactly one is named.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AgentAccessRequest {
    channel_id: Option<String>,
    scope: Option<ScopeRequest>,
}

/// Where a channel or scope lives, as agent access sees it.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AgentAccessHome {
    /// The personal space: only this person's agents work there and nothing is granted.
    Personal,
    /// The space is still being bound on this device.
    Pending,
    /// A shared space.
    Shared,
}

/// One person a shared space lists, as a grant editor shows them.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AgentAccessMember {
    /// The person key a grant request names.
    person_key: String,
    /// The person id a listed grant names.
    person_id: String,
    name: Option<String>,
    hue: u16,
    /// `active`, `expired`, `removed`, or `pending`.
    status: &'static str,
    is_self: bool,
}

/// What a grant editor needs for one channel or scope: where it lives, this person's agents
/// published there with their grants, and the people a grant may name.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AgentAccessView {
    home: AgentAccessHome,
    /// The shared space, for a shared home.
    space_id: Option<String>,
    /// The name of the item the space shares, `None` when this vault holds none.
    space_title: Option<String>,
    /// Whether this person holds active access there, which publishing and granting need.
    can_manage: bool,
    published: Vec<PublishedAgentView>,
    members: Vec<AgentAccessMember>,
}

/// Reads agent access for a channel or a scope.
#[tauri::command]
pub async fn collaboration_agent_access<R: Runtime>(
    app: AppHandle<R>,
    request: AgentAccessRequest,
) -> Result<AgentAccessView, CollaborationError> {
    let pool = crate::contacts::contacts_pool(&app).await?;
    let (own, own_name) = super::scoped::own_person(&app, &pool).await?;
    let found = access_home(&pool, &request).await?;
    let now_ms = super::scoped::now_ms();
    let Some(space) = found else {
        return Ok(AgentAccessView {
            home: AgentAccessHome::Personal,
            space_id: None,
            space_title: None,
            can_manage: false,
            published: Vec::new(),
            members: Vec::new(),
        });
    };
    let Some(space) = space else {
        return Ok(AgentAccessView {
            home: AgentAccessHome::Pending,
            space_id: None,
            space_title: None,
            can_manage: false,
            published: Vec::new(),
            members: Vec::new(),
        });
    };
    let sources = crate::people::sources::people_sources(
        &pool,
        own_name.map(|name| (own, name)),
        Some(space),
        now_ms,
    )
    .await
    .map_err(CollaborationError::Failed)?;
    agent_access(&pool, &own, space, &sources, now_ms).await
}

/// The space `request` names: `None` for the personal space, `Some(None)` for one still being
/// bound, and `Some(Some(space))` for a shared space.
async fn access_home(
    pool: &SqlitePool,
    request: &AgentAccessRequest,
) -> Result<Option<Option<SpaceId>>, CollaborationError> {
    match (&request.channel_id, &request.scope) {
        (Some(channel_id), None) => {
            let conversation_id: Option<String> =
                sqlx::query_scalar("SELECT conversation_id FROM chat_channels WHERE id = ?")
                    .bind(channel_id)
                    .fetch_optional(pool)
                    .await
                    .map_err(read_error)?;
            let conversation_id =
                conversation_id.ok_or_else(|| invalid("the channel does not exist"))?;
            let mut conn = pool.acquire().await.map_err(read_error)?;
            match crate::chat::space_guard::conversation_home_on(&mut conn, &conversation_id).await
            {
                Ok(crate::chat::space_guard::ConversationHome::Personal) => Ok(None),
                Ok(crate::chat::space_guard::ConversationHome::Shared(space)) => {
                    Ok(Some(Some(space)))
                }
                Err(error) if error.code == ChatErrorCode::Conflict => Ok(Some(None)),
                Err(error) => Err(CollaborationError::Failed(error.message)),
            }
        }
        (None, Some(scope)) => {
            let target = ScopeTarget::parse(scope)?;
            let found = space_of_scope(pool, target.kind, &target.root_key)
                .await
                .map_err(|error| CollaborationError::Failed(error.to_string()))?;
            Ok(match found {
                None => None,
                Some(found) if found.state == ScopeState::Active => Some(Some(found.space)),
                Some(_) => Some(None),
            })
        }
        _ => Err(invalid("name exactly one of a channel or a scope")),
    }
}

/// Agent access in `space`: this person's published agents with their grants, and every person
/// the space lists, removed and expired ones included so their grants can still be revoked.
pub(super) async fn agent_access(
    pool: &SqlitePool,
    own: &PersonPublicKey,
    space: SpaceId,
    sources: &PeopleSources,
    now_ms: i64,
) -> Result<AgentAccessView, CollaborationError> {
    let listed = members_of_space(pool, &space, now_ms)
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?;
    let can_manage = listed
        .iter()
        .any(|member| member.person == *own && member.status == MemberStatus::Active);
    let members = listed
        .iter()
        .map(|member| {
            let view = sources.resolve_in(Some(space), &member.person);
            AgentAccessMember {
                person_key: member.person.to_text(),
                person_id: member.person.contact_id(),
                name: view.name,
                hue: view.hue,
                status: member_status_name(member.status),
                is_self: member.person == *own,
            }
        })
        .collect();
    let published = agent_grants(pool, own, &space.to_hex()).await?;
    let space_title = ganbaru_collaboration::space_title(pool, &space)
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?;
    Ok(AgentAccessView {
        home: AgentAccessHome::Shared,
        space_id: Some(space.to_hex()),
        space_title,
        can_manage,
        published,
        members,
    })
}

fn member_status_name(status: MemberStatus) -> &'static str {
    match status {
        MemberStatus::Active => "active",
        MemberStatus::Expired => "expired",
        MemberStatus::Removed => "removed",
        MemberStatus::Pending => "pending",
    }
}

/// The published id of local agent `agent_id`, refused unless this person published it into the
/// space.
async fn own_published_agent(
    conn: &mut sqlx::SqliteConnection,
    space_hex: &str,
    person_id: &str,
    agent_id: &str,
) -> Result<String, CollaborationError> {
    let published_id = published_agent_key(person_id, agent_id)
        .ok_or_else(|| invalid("the agent id is malformed"))?;
    let published: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT EXISTS(
           SELECT 1 FROM collaboration_space_agents agent
           WHERE agent.space_id = ? AND agent.person_id = ? AND agent.agent_id = ? AND {}
         )",
        published_agent_within_cap_sql("agent")
    )))
    .bind(space_hex)
    .bind(person_id)
    .bind(&published_id)
    .fetch_one(conn)
    .await
    .map_err(read_error)?;
    if published {
        Ok(published_id)
    } else {
        Err(refused("the agent is not published in this space"))
    }
}

/// The grants of a published agent that are not revoked, everyone first, then by grantee.
async fn live_grants(
    conn: &mut sqlx::SqliteConnection,
    space_hex: &str,
    published_id: &str,
) -> Result<Vec<AgentGrantView>, CollaborationError> {
    let rows = sqlx::query(
        "SELECT grantee, ceiling FROM collaboration_agent_grants
         WHERE space_id = ? AND agent_id = ? AND revoked = 0
         ORDER BY grantee <> 'everyone', grantee
         LIMIT ?",
    )
    .bind(space_hex)
    .bind(published_id)
    .bind(MAX_GRANTS_PER_AGENT)
    .fetch_all(conn)
    .await
    .map_err(read_error)?;
    rows.into_iter()
        .map(|row| {
            Ok(AgentGrantView {
                grantee: row.try_get("grantee").map_err(read_error)?,
                ceiling: row.try_get("ceiling").map_err(read_error)?,
            })
        })
        .collect()
}

/// Refuses `person` unless they are an active member of `space`.
async fn require_active_member(
    pool: &SqlitePool,
    space: &SpaceId,
    person: &PersonPublicKey,
    now_ms: i64,
) -> Result<(), CollaborationError> {
    let members = members_of_space(pool, space, now_ms)
        .await
        .map_err(|error| CollaborationError::Failed(error.to_string()))?;
    if members
        .iter()
        .any(|member| member.person == *person && member.status == MemberStatus::Active)
    {
        Ok(())
    } else {
        Err(refused("the person is not an active member of the space"))
    }
}

/// A published name or label: trimmed, displayable, and at most `max_chars` characters.
fn published_label(text: &str, max_chars: usize, what: &str) -> Result<String, CollaborationError> {
    let trimmed = text.trim();
    if trimmed.chars().count() > max_chars
        || validate_display_text(trimmed, MAX_LABEL_BYTES).is_err()
    {
        return Err(invalid(&format!("the {what} is not displayable")));
    }
    Ok(trimmed.to_string())
}

fn parse_space(text: &str) -> Result<SpaceId, CollaborationError> {
    SpaceId::from_hex(text).ok_or_else(|| invalid("the space id is malformed"))
}

fn invalid(message: &str) -> CollaborationError {
    CollaborationError::InvalidRequest(message.to_string())
}

fn refused(message: &str) -> CollaborationError {
    CollaborationError::Refused(message.to_string())
}

fn read_error(error: sqlx::Error) -> CollaborationError {
    CollaborationError::Failed(format!("read the published agents: {error}"))
}

fn write_error(error: sqlx::Error) -> CollaborationError {
    CollaborationError::Failed(format!("write the published agents: {error}"))
}

#[cfg(test)]
mod tests;
