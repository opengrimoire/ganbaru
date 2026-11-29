//! Revocation of work in shared spaces that the owner's publication or grant no longer covers.
//!
//! The SQL sweep of `ganbaru_chat::sync_effects` judges a shared destination only by its level
//! ceiling, because an agent takes part in a shared space by publication, not by a conversation
//! membership under its local id. This pass judges the rest: the agent must still be published
//! where the work's conversation lives, and work another person asked for must still be covered
//! by a live grant to them, their active membership, and the narrowest of the grant's ceiling,
//! the channel's access, and this person's app access. Anything it cannot prove is revoked.

use super::remote_requests::{GrantedRequest, published_agent_in_space, require_granted_request};
use super::{local_participant_id, persistence_error};
use crate::chat::space_guard::{ConversationHome, conversation_home_on};
use ganbaru_chat::coordination::agent_settings::read_channel_agent_settings;
use ganbaru_chat::coordination::revocation::revoke_authorization;
use ganbaru_chat::local_participant::is_identity_missing;
use ganbaru_chat::published_author::conversation_in_recorded_scope_sql;
use ganbaru_chat::sync_effects::{ACCESS_REDUCTION_REASON, authorization_exceeds_level};
use ganbaru_chat_contracts::models::{ChatErrorCode, ChatResult};
use sqlx::SqliteConnection;
use std::collections::BTreeSet;

/// One active authorization whose destination a recorded scope root places in a shared space.
#[derive(sqlx::FromRow)]
struct SharedAuthorization {
    id: String,
    destination_conversation_id: String,
    agent_id: String,
    requester_participant_id: String,
}

/// Revokes the active authorizations of shared conversations that the owner's publication or
/// grant no longer covers, and returns the agents whose work lost one. `now` is the revocation
/// timestamp and `now_ms` the instant memberships are read at.
///
/// # Errors
///
/// Returns a persistence error when a read or a revocation fails.
pub(crate) async fn revoke_uncovered_shared_work(
    connection: &mut SqliteConnection,
    now: &str,
    now_ms: i64,
) -> ChatResult<BTreeSet<String>> {
    let candidates = shared_authorizations(connection).await?;
    if candidates.is_empty() {
        return Ok(BTreeSet::new());
    }
    let own = match local_participant_id(&mut *connection).await {
        Ok(own) => Some(own),
        Err(error) if is_identity_missing(&error) => None,
        Err(error) => return Err(error),
    };
    let mut revoked_agents = BTreeSet::new();
    for authorization in candidates {
        let covered = match own.as_deref() {
            Some(own) => is_covered(connection, &authorization, own, now_ms).await?,
            None => false,
        };
        if !covered
            && revoke_authorization(connection, &authorization.id, now, ACCESS_REDUCTION_REASON)
                .await?
                > 0
        {
            revoked_agents.insert(authorization.agent_id);
        }
    }
    Ok(revoked_agents)
}

async fn shared_authorizations(
    connection: &mut SqliteConnection,
) -> ChatResult<Vec<SharedAuthorization>> {
    let shared = conversation_in_recorded_scope_sql("authorization.destination_conversation_id");
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT authorization.id, authorization.destination_conversation_id,
                assignment.agent_id, authorization.requester_participant_id
         FROM chat_assignment_authorization_revisions authorization
         JOIN chat_work_assignments assignment ON assignment.id = authorization.assignment_id
         WHERE authorization.decision_state = 'allowed'
           AND authorization.revoked_at IS NULL
           AND {shared}
         ORDER BY authorization.id"
    )))
    .fetch_all(&mut *connection)
    .await
    .map_err(persistence_error)
}

/// Whether the owner's publication, and for another person's request their grant, still covers
/// `authorization`. A home that cannot be resolved, a space still being bound, and a refused
/// grant are not covered; a failed read is an error.
async fn is_covered(
    connection: &mut SqliteConnection,
    authorization: &SharedAuthorization,
    own: &str,
    now_ms: i64,
) -> ChatResult<bool> {
    let space =
        match conversation_home_on(&mut *connection, &authorization.destination_conversation_id)
            .await
        {
            Ok(ConversationHome::Shared(space)) => space,
            Ok(ConversationHome::Personal) => return Ok(true),
            Err(error) if error.code == ChatErrorCode::Persistence => return Err(error),
            Err(_) => return Ok(false),
        };
    if published_agent_in_space(&mut *connection, space, own, &authorization.agent_id)
        .await?
        .is_none()
    {
        return Ok(false);
    }
    if authorization.requester_participant_id == own {
        return Ok(true);
    }
    let channel =
        read_channel_agent_settings(&mut *connection, &authorization.destination_conversation_id)
            .await?
            .effective
            .access;
    let granted = require_granted_request(
        &mut *connection,
        GrantedRequest {
            space,
            own_person_id: own,
            agent_id: &authorization.agent_id,
            requester: &authorization.requester_participant_id,
            channel,
            now_ms,
        },
    )
    .await;
    let level = match granted {
        Ok(level) => level,
        Err(error) if error.code == ChatErrorCode::Persistence => return Err(error),
        Err(_) => return Ok(false),
    };
    Ok(!authorization_exceeds_level(connection, &authorization.id, level).await?)
}

#[cfg(test)]
mod tests;
