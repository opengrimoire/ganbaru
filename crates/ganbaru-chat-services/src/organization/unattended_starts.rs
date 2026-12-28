//! Admission of work that no person prompts at that moment: a scheduled message and a
//! delegation. A provider family refuses it when its vendor's terms do not clearly allow it.

use super::persistence_error;
use ganbaru_chat_contracts::models::*;

/// Tells whether work of the provider family with this id may start unattended.
pub(super) type UnattendedStartRule = fn(&str) -> bool;

/// Error detail reason of a refused unattended start. The stored failure of a scheduled message
/// is this code, which the client shows as a localized explanation.
pub(super) const UNATTENDED_START_REFUSED: &str = "unattended_start_refused";

/// Whether `rule` lets work of `agent_id` start unattended.
pub(super) async fn agent_may_start_unattended(
    connection: &mut sqlx::SqliteConnection,
    agent_id: &ChatParticipantId,
    rule: UnattendedStartRule,
) -> ChatResult<bool> {
    let family_id: Option<String> =
        sqlx::query_scalar("SELECT provider_family_id FROM chat_agents WHERE participant_id = ?")
            .bind(agent_id.as_str())
            .fetch_optional(connection)
            .await
            .map_err(persistence_error)?;
    Ok(family_id.is_some_and(|family_id| rule(&family_id)))
}

/// Refuses an unattended start of `agent_id` that `rule` does not allow.
pub(super) async fn require_unattended_start(
    connection: &mut sqlx::SqliteConnection,
    agent_id: &ChatParticipantId,
    rule: UnattendedStartRule,
) -> ChatResult<()> {
    if agent_may_start_unattended(connection, agent_id, rule).await? {
        return Ok(());
    }
    let mut error = ChatError::new(ChatErrorCode::Conflict, UNATTENDED_START_REFUSED, true);
    error.details = Some(Box::new(
        serde_json::json!({ "reason": UNATTENDED_START_REFUSED }),
    ));
    Err(error)
}

/// Whether `error` is the refusal of [`require_unattended_start`].
pub(super) fn is_unattended_start_refusal(error: &ChatError) -> bool {
    error.code == ChatErrorCode::Conflict && error.message == UNATTENDED_START_REFUSED
}
