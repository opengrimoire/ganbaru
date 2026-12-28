//! Work another person of a shared space asks of this person's agent.
//!
//! A mention of a published agent that another person writes is only a message. This person's
//! device decides from the owner's grant whether it starts work: the requester must be an active
//! member of the message's space, the agent must be published there by this person, and a live
//! grant must name the requester or everyone. The work then runs at the narrowest of the grant's
//! ceiling, the channel's access, and this person's app access. Who wrote a message is read from
//! the signed log, never from a column another writer chose, and anything that cannot be proven
//! is refused.

use super::{identifier_error, persistence_error};
use ganbaru_chat::coordination::access::granted_request_access;
use ganbaru_chat_contracts::models::*;
use ganbaru_collaboration::{MemberStatus, members_of_space_on};
#[cfg(desktop)]
use ganbaru_sync::Engine;
#[cfg(desktop)]
use ganbaru_sync::manifest::vault::chat::MESSAGES_TABLE;
#[cfg(desktop)]
use ganbaru_sync::scope::{Home, Resolver, Unresolved};
use ganbaru_sync_contracts::SpaceId;
#[cfg(desktop)]
use ganbaru_sync_contracts::chat_agents::is_person_participant_key;
use ganbaru_sync_contracts::chat_agents::{
    published_agent_key, published_agent_owner, published_agent_within_cap_sql,
};
use sqlx::SqliteConnection;

/// Who asked for the work a message starts.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg(desktop)]
pub(super) enum Requester {
    /// This person wrote the message.
    Own,
    /// Another person of the shared space wrote it.
    Remote {
        /// The person's participant id.
        person_id: String,
    },
}

/// Who wrote message `item_id` of a conversation in shared space `space`, as the signed log binds
/// it. A message this device has not sealed yet is this person's only when its author column
/// names them. A message another person's agent wrote, one whose writer is not known, or one
/// that lives anywhere but `space`, the personal space included, is refused.
#[cfg(desktop)]
pub(super) async fn message_requester(
    conn: &mut SqliteConnection,
    space: SpaceId,
    item_id: &str,
    own_person_id: &str,
) -> ChatResult<Requester> {
    let engine = Engine::vault();
    let home = Resolver::new()
        .resolve(&engine, conn, MESSAGES_TABLE, item_id)
        .await
        .map_err(sync_read_error)?;
    match home {
        Home::Space(found) if found == space => {
            let author = engine
                .verified_author(conn, space, MESSAGES_TABLE, item_id)
                .await
                .map_err(sync_read_error)?;
            match author {
                Some(author) => classify_verified_author(Some(&author), own_person_id),
                // Every applied message carries the signed author, so a message without one
                // is this device's own post that has not been sealed yet.
                None => unsealed_own_message(conn, item_id, own_person_id).await,
            }
        }
        Home::Unresolved(Unresolved::Missing) => {
            unsealed_own_message(conn, item_id, own_person_id).await
        }
        _ => Err(not_allowed()),
    }
}

/// This person's request when the author column of message `item_id`, which this device wrote
/// and has not sealed, names them, and a refusal otherwise.
#[cfg(desktop)]
async fn unsealed_own_message(
    conn: &mut SqliteConnection,
    item_id: &str,
    own_person_id: &str,
) -> ChatResult<Requester> {
    let author: Option<String> = sqlx::query_scalar(
        "SELECT author_participant_id FROM chat_communication_messages WHERE item_id = ?",
    )
    .bind(item_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(persistence_error)?
    .flatten();
    if author.as_deref() == Some(own_person_id) {
        Ok(Requester::Own)
    } else {
        Err(not_allowed())
    }
}

/// Classifies the author the signed log binds to a message: this person, another person, or a
/// refusal for an agent or an unknown writer.
#[cfg(desktop)]
pub(super) fn classify_verified_author(
    author: Option<&str>,
    own_person_id: &str,
) -> ChatResult<Requester> {
    match author {
        Some(author) if author == own_person_id => Ok(Requester::Own),
        Some(author) if is_person_participant_key(author) => Ok(Requester::Remote {
            person_id: author.to_string(),
        }),
        _ => Err(not_allowed()),
    }
}

/// The id under which this person publishes local agent `agent_id` in `space`, or `None` when
/// they have not published it there.
pub(super) async fn published_agent_in_space(
    conn: &mut SqliteConnection,
    space: SpaceId,
    own_person_id: &str,
    agent_id: &str,
) -> ChatResult<Option<String>> {
    let Some(published) = published_agent_key(own_person_id, agent_id) else {
        return Ok(None);
    };
    let present: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT EXISTS(
           SELECT 1 FROM collaboration_space_agents agent
           WHERE agent.space_id = ? AND agent.person_id = ? AND agent.agent_id = ? AND {}
         )",
        published_agent_within_cap_sql("agent")
    )))
    .bind(space.to_hex())
    .bind(own_person_id)
    .bind(&published)
    .fetch_one(&mut *conn)
    .await
    .map_err(persistence_error)?;
    Ok(present.then_some(published))
}

/// The local agent that published id `published` names, when this person owns it. Another
/// person's published agent names no local agent.
pub(super) async fn local_agent_of_published(
    conn: &mut SqliteConnection,
    own_person_id: &str,
    published: &str,
) -> ChatResult<Option<ChatParticipantId>> {
    if published_agent_owner(published).as_deref() != Some(own_person_id) {
        return Ok(None);
    }
    let agents: Vec<String> = sqlx::query_scalar("SELECT participant_id FROM chat_agents")
        .fetch_all(&mut *conn)
        .await
        .map_err(persistence_error)?;
    agents
        .into_iter()
        .find(|agent| published_agent_key(own_person_id, agent).as_deref() == Some(published))
        .map(|agent| ChatParticipantId::new(agent).map_err(identifier_error))
        .transpose()
}

/// The ceiling of the live grant that lets `requester` ask for published agent `published` in
/// `space`. A grant to the requester by name decides over a grant to everyone, so revoking a
/// person's grant also withholds the everyone grant from them. A revoked grant, a ceiling the
/// device does not know, and own are no grant.
pub(super) async fn live_grant_ceiling(
    conn: &mut SqliteConnection,
    space: SpaceId,
    published: &str,
    requester: &str,
) -> ChatResult<Option<ChatAgentAccess>> {
    let Some(owner) = published_agent_owner(published) else {
        return Ok(None);
    };
    let row: Option<(String, i64)> = sqlx::query_as(
        "SELECT ceiling, revoked FROM collaboration_agent_grants
         WHERE space_id = ? AND person_id = ? AND agent_id = ? AND grantee IN (?, 'everyone')
         ORDER BY grantee = 'everyone' LIMIT 1",
    )
    .bind(space.to_hex())
    .bind(&owner)
    .bind(published)
    .bind(requester)
    .fetch_optional(&mut *conn)
    .await
    .map_err(persistence_error)?;
    Ok(row.and_then(|(ceiling, revoked)| {
        (revoked == 0)
            .then(|| ChatAgentAccess::parse(&ceiling))
            .flatten()
            .filter(|level| *level != ChatAgentAccess::Own)
    }))
}

/// A reading time past every expiry, so a membership read at it counts only grants without a
/// time limit. Grant checks read no clock: the decision depends only on the signed log this
/// device has applied, so a requester whose access is timed is never served.
const UNTIMED_ACCESS_ONLY: i64 = i64::MAX;

/// Whether person `person_id` is an active member of `space` in the log this device has applied,
/// through a grant without a time limit. The owner always is.
pub(super) async fn is_active_member(
    conn: &mut SqliteConnection,
    space: SpaceId,
    person_id: &str,
) -> ChatResult<bool> {
    let members = members_of_space_on(conn, &space, UNTIMED_ACCESS_ONLY)
        .await
        .map_err(sync_read_error)?;
    Ok(members.iter().any(|member| {
        member.status == MemberStatus::Active && member.person.contact_id() == person_id
    }))
}

/// The access another person's request for local agent `agent_id` runs under in `space`, or a
/// permission error when the requester is not an active member, the agent is not published
/// there, or no live grant lets the requester ask for it.
pub(super) async fn require_granted_request(
    conn: &mut SqliteConnection,
    request: GrantedRequest<'_>,
) -> ChatResult<ChatAgentAccess> {
    if !is_active_member(conn, request.space, request.requester).await? {
        return Err(not_allowed());
    }
    let published =
        published_agent_in_space(conn, request.space, request.own_person_id, request.agent_id)
            .await?
            .ok_or_else(not_allowed)?;
    let ceiling = live_grant_ceiling(conn, request.space, &published, request.requester)
        .await?
        .ok_or_else(not_allowed)?;
    let owner_app = ganbaru_chat::coordination::agent_settings::read_app_agent_settings(conn)
        .await?
        .access;
    Ok(granted_request_access(ceiling, request.channel, owner_app))
}

/// What [`require_granted_request`] judges.
pub(super) struct GrantedRequest<'a> {
    pub(super) space: SpaceId,
    pub(super) own_person_id: &'a str,
    pub(super) agent_id: &'a str,
    pub(super) requester: &'a str,
    /// The channel's access for the agent.
    pub(super) channel: ChatAgentAccess,
}

/// Keeps a participant row for remote requester `person_id`, so the authorization of their work
/// and the approvals it asks name them. The row is a `human` one: it never joins a
/// conversation here, and its name is the one the person published in `space`.
#[cfg(desktop)]
pub(super) async fn ensure_requester_participant(
    conn: &mut SqliteConnection,
    space: SpaceId,
    person_id: &str,
    now: &str,
) -> ChatResult<()> {
    let name: Option<String> = sqlx::query_scalar(
        "SELECT name FROM collaboration_space_members WHERE space_id = ? AND person_id = ?",
    )
    .bind(space.to_hex())
    .bind(person_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(persistence_error)?;
    sqlx::query(
        "INSERT INTO chat_participants (id, participant_kind, display_name, created_at, updated_at)
         VALUES (?, 'human', ?, ?, ?)
         ON CONFLICT(id) DO NOTHING",
    )
    .bind(person_id)
    .bind(name.unwrap_or_else(|| person_id.to_string()))
    .bind(now)
    .bind(now)
    .execute(&mut *conn)
    .await
    .map_err(persistence_error)?;
    Ok(())
}

fn not_allowed() -> ChatError {
    ChatError::new(
        ChatErrorCode::Permission,
        "The agent cannot take this request",
        true,
    )
}

fn sync_read_error<E: std::fmt::Display>(error: E) -> ChatError {
    ChatError::new(
        ChatErrorCode::Persistence,
        format!("Read the channel's sharing state: {error}"),
        true,
    )
}

#[cfg(test)]
mod tests;
