//! Revocation of work in shared spaces that the owner's publication or grant no longer covers.
//!
//! The SQL sweep of `ganbaru_chat::sync_effects` judges a shared destination only by its level
//! ceiling, because an agent takes part in a shared space by publication, not by a conversation
//! membership under its local id. This pass judges the rest: the agent must still be published
//! where the work's conversation lives, and work another person asked for must still be covered
//! by a live grant to them, their active membership, and the narrowest of the grant's ceiling,
//! the channel's access, and this person's app access. Anything it cannot prove is revoked.

#[cfg(desktop)]
use super::provider_agents::{DeviceProviders, agent_refuses_other_people};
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
/// timestamp, recorded only; coverage reads the applied log and no clock.
///
/// # Errors
///
/// Returns a persistence error when a read or a revocation fails.
pub(crate) async fn revoke_uncovered_shared_work(
    connection: &mut SqliteConnection,
    now: &str,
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
            Some(own) => is_covered(connection, &authorization, own).await?,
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

/// Whether a provider turn of an assignment may start on this device.
#[cfg(desktop)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TurnGate {
    /// This device executes the work and its authorization is still covered.
    Proceed,
    /// The merged assignment names another executing device. This device stops without writing
    /// replicated state, since the executing device owns the work's outcome.
    AnotherExecutor,
    /// The publication, grant, membership, or level no longer covers the work, so its
    /// authorization was revoked here and the revocation stops the run.
    Revoked,
    /// Another person asked for the work and the provider's account here may not serve them. The
    /// authorization stays, so the work can run once the account changes.
    AccountRefused,
}

/// Judges, before a provider turn of `assignment_id` starts on device `device_id`, whether it
/// may: the merged assignment must name this device as its executor (or none), and an active
/// authorization in a shared space must still be covered as [`revoke_uncovered_shared_work`]
/// judges it, reading the applied log and no clock. Uncovered work is revoked in the same
/// transaction, so a revoke this device has observed yields no further turn. Covered work that
/// another person asked for also needs an account in `providers` that may serve them.
///
/// # Errors
///
/// Returns a persistence error when a read or the revocation fails.
#[cfg(desktop)]
pub(super) async fn shared_turn_gate(
    pool: &sqlx::SqlitePool,
    assignment_id: &str,
    device_id: &str,
    providers: &DeviceProviders,
    now: &str,
) -> ChatResult<TurnGate> {
    let mut transaction = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(persistence_error)?;
    let executor: Option<Option<String>> =
        sqlx::query_scalar("SELECT executing_device_id FROM chat_work_assignments WHERE id = ?")
            .bind(assignment_id)
            .fetch_optional(&mut *transaction)
            .await
            .map_err(persistence_error)?;
    if executor
        .flatten()
        .is_some_and(|executor| executor != device_id)
    {
        return Ok(TurnGate::AnotherExecutor);
    }
    let shared = conversation_in_recorded_scope_sql("authorization.destination_conversation_id");
    let active: Vec<SharedAuthorization> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT authorization.id, authorization.destination_conversation_id,
                assignment.agent_id, authorization.requester_participant_id
         FROM chat_assignment_authorization_revisions authorization
         JOIN chat_work_assignments assignment ON assignment.id = authorization.assignment_id
         WHERE authorization.assignment_id = ?
           AND authorization.decision_state = 'allowed'
           AND authorization.revoked_at IS NULL
           AND {shared}
         ORDER BY authorization.id"
    )))
    .bind(assignment_id)
    .fetch_all(&mut *transaction)
    .await
    .map_err(persistence_error)?;
    if active.is_empty() {
        return Ok(TurnGate::Proceed);
    }
    let own = match local_participant_id(&mut *transaction).await {
        Ok(own) => Some(own),
        Err(error) if is_identity_missing(&error) => None,
        Err(error) => return Err(error),
    };
    let mut revoked = false;
    let mut account_refused = false;
    for authorization in active {
        let covered = match own.as_deref() {
            Some(own) => is_covered(&mut transaction, &authorization, own).await?,
            None => false,
        };
        if !covered {
            revoke_authorization(
                &mut transaction,
                &authorization.id,
                now,
                ACCESS_REDUCTION_REASON,
            )
            .await?;
            revoked = true;
        } else if own.as_deref() != Some(authorization.requester_participant_id.as_str())
            && agent_refuses_other_people(&mut transaction, &authorization.agent_id, providers)
                .await?
        {
            account_refused = true;
        }
    }
    transaction.commit().await.map_err(persistence_error)?;
    Ok(if revoked {
        TurnGate::Revoked
    } else if account_refused {
        TurnGate::AccountRefused
    } else {
        TurnGate::Proceed
    })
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
