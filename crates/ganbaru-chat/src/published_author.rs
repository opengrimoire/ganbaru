//! The author an agent's message is written under.
//!
//! A device-local agent id never enters a shared space, so in a conversation of a shared space
//! where this person published the agent, the agent writes under its published id, which embeds
//! the owner's key digest and which the space's write rules accept from the owner's devices. The
//! published id is backed by a hidden `human` participant row in the personal space, which
//! satisfies the author's foreign key without making the alias a local agent: nothing that trusts
//! a local agent or lists agents treats it as one. Everywhere else the agent writes under its
//! local id.
//!
//! The space is read from the recorded scope roots of the conversation, its channel, and its
//! project. A conversation this reading misses keeps the local id, which the seal refuses in a
//! shared space, so a miss loses the reply to recovery and never writes under another identity.

use crate::local_participant::{is_identity_missing, local_participant_id};
use crate::models::{ChatError, ChatErrorCode, ChatResult};
use ganbaru_sync_contracts::ScopeKind;
use ganbaru_sync_contracts::chat_agents::{published_agent_key, published_agent_within_cap_sql};
use sqlx::SqliteConnection;

/// The participant id agent `agent_id` writes a message of `conversation_id` under: its published
/// id when the conversation lives in a shared space where this person published the agent, and
/// `agent_id` otherwise. The published id's participant row is created when it is missing.
///
/// # Errors
///
/// Returns a persistence error when a read or write fails.
pub async fn agent_message_author(
    connection: &mut SqliteConnection,
    conversation_id: &str,
    agent_id: &str,
    now: &str,
) -> ChatResult<String> {
    let own = match local_participant_id(&mut *connection).await {
        Ok(own) => own,
        Err(error) if is_identity_missing(&error) => return Ok(agent_id.to_string()),
        Err(error) => return Err(error),
    };
    let Some(published) = published_agent_key(&own, agent_id) else {
        return Ok(agent_id.to_string());
    };
    if !published_where_conversation_lives(connection, conversation_id, &own, &published).await? {
        return Ok(agent_id.to_string());
    }
    ensure_alias_participant(connection, &published, agent_id, now).await?;
    Ok(published)
}

/// Whether a recorded scope root of `conversation_id`, its channel, or its project belongs to a
/// space where `own` published `published`.
async fn published_where_conversation_lives(
    connection: &mut SqliteConnection,
    conversation_id: &str,
    own: &str,
    published: &str,
) -> ChatResult<bool> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT EXISTS(
           SELECT 1 FROM chat_conversations conversation
           LEFT JOIN chat_channels channel ON channel.conversation_id = conversation.id
           JOIN sync_scopes scope
             ON (scope.scope_kind = ?1 AND scope.root_key = conversation.id)
             OR (scope.scope_kind = ?2 AND scope.root_key = channel.id)
             OR (scope.scope_kind = ?3 AND scope.root_key = conversation.project_id)
           JOIN collaboration_space_agents agent
             ON agent.space_id = lower(hex(scope.space_id))
            AND agent.person_id = ?4 AND agent.agent_id = ?5 AND {within_cap}
           WHERE conversation.id = ?6
         )",
        within_cap = published_agent_within_cap_sql("agent"),
    )))
    .bind(ScopeKind::ChatConversation.as_str())
    .bind(ScopeKind::ChatChannel.as_str())
    .bind(ScopeKind::Project.as_str())
    .bind(own)
    .bind(published)
    .bind(conversation_id)
    .fetch_one(&mut *connection)
    .await
    .map_err(persistence_error)
}

/// SQL condition that holds when a scope root is recorded for the conversation named by the SQL
/// expression `conversation`, its channel, or its project, which places the conversation in a
/// shared space or one this device is still binding.
pub fn conversation_in_recorded_scope_sql(conversation: &str) -> String {
    format!(
        "EXISTS (
             SELECT 1 FROM chat_conversations scoped_conversation
             LEFT JOIN chat_channels scoped_channel
               ON scoped_channel.conversation_id = scoped_conversation.id
             JOIN sync_scopes recorded_scope
               ON (recorded_scope.scope_kind = '{conversation_kind}'
                   AND recorded_scope.root_key = scoped_conversation.id)
               OR (recorded_scope.scope_kind = '{channel_kind}'
                   AND recorded_scope.root_key = scoped_channel.id)
               OR (recorded_scope.scope_kind = '{project_kind}'
                   AND recorded_scope.root_key = scoped_conversation.project_id)
             WHERE scoped_conversation.id = {conversation}
         )",
        conversation_kind = ScopeKind::ChatConversation.as_str(),
        channel_kind = ScopeKind::ChatChannel.as_str(),
        project_kind = ScopeKind::Project.as_str(),
    )
}

/// Keeps the hidden participant row that backs published id `published`, named after local
/// agent `agent_id`. The row is archived and hidden, so no participant list shows it.
///
/// # Errors
///
/// Returns a persistence error when the write fails.
pub async fn ensure_alias_participant(
    connection: &mut SqliteConnection,
    published: &str,
    agent_id: &str,
    now: &str,
) -> ChatResult<()> {
    sqlx::query(
        "INSERT INTO chat_participants
            (id, participant_kind, display_name, archived_at, hidden_at, created_at, updated_at)
         SELECT ?1, 'human', display_name, ?3, ?3, ?3, ?3
         FROM chat_participants WHERE id = ?2
         ON CONFLICT(id) DO NOTHING",
    )
    .bind(published)
    .bind(agent_id)
    .bind(now)
    .execute(&mut *connection)
    .await
    .map_err(persistence_error)?;
    Ok(())
}

fn persistence_error<T>(_error: T) -> ChatError {
    ChatError::new(
        ChatErrorCode::Persistence,
        "Could not read the agent's author",
        true,
    )
}

#[cfg(test)]
mod tests;
