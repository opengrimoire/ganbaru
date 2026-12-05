//! Projection of provider runtime events into organizational conversations.

use super::super::agent_runs::SETTLED_RUN_STATES;
use super::super::events::{
    ApprovalSubject, CanonicalEvent, CanonicalRuntimeEvent, ChangedFileSummary, TurnCompletedEvent,
};
use super::super::models::{
    ChatError, ChatErrorCode, ChatParticipantId, ChatReplyThreadId, ChatResult, ChatTurnId,
    ChatWorkAssignmentId, ChatWorkAssignmentState,
};
use super::reports::{
    AgentUpdate, insert_agent_update, run_asked_host_question, run_result_report,
};
use crate::ids::{
    ORGANIZATIONAL_ITEM_ID_PREFIX, ORGANIZATIONAL_REVISION_ID_PREFIX, derived_creator_id,
};
use crate::models::ChatTurnState;
use crate::repository::state_writes::{
    GuardedRow, StateWriteColumns, StateWriteValue, persist_assignment_transition,
    persist_guarded_transition,
};
use crate::state::ChatAgentRunState;
use crate::usage_counters::record_run_usage;
use serde_json::{Value, json};
use sqlx::{Row, Sqlite, SqliteConnection, Transaction};

/// State reason of an assignment whose run ended because the provider's usage limit was reached.
pub const PROVIDER_USAGE_LIMIT_REASON: &str = "provider_usage_limit";

fn persistence_error(_error: sqlx::Error) -> ChatError {
    ChatError::new(
        ChatErrorCode::Persistence,
        "Chat data could not be saved or read",
        true,
    )
}

fn identifier_error(_error: String) -> ChatError {
    ChatError::new(
        ChatErrorCode::Persistence,
        "Stored Chat identifier is invalid",
        false,
    )
}

/// Projects a provider event into the organizational state of the agent run it belongs to.
///
/// Events are matched by provider turn, or by provider thread while a run is active. A run that
/// has settled (completed, failed, or cancelled by revocation) ignores later events, so a late or
/// replayed provider event can neither reopen it nor overwrite how it ended.
pub async fn project_provider_event_in_transaction(
    transaction: &mut Transaction<'_, Sqlite>,
    runtime: &CanonicalRuntimeEvent,
) -> ChatResult<bool> {
    let run = sqlx::query(
        "SELECT run.id AS run_id, run.state AS run_state, run.assignment_id,
                assignment.reply_thread_id, assignment.agent_id
         FROM chat_agent_runs run
         JOIN chat_work_assignments assignment ON assignment.id = run.assignment_id
         WHERE (
             (? IS NOT NULL AND run.provider_turn_id = ?)
             OR (? IS NULL AND run.provider_thread_id = ? AND run.state IN ('starting', 'working', 'waiting'))
         )
         ORDER BY run.run_ordinal DESC LIMIT 1",
    )
    .bind(runtime.turn_id.as_ref().map(ChatTurnId::as_str))
    .bind(runtime.turn_id.as_ref().map(ChatTurnId::as_str))
    .bind(runtime.turn_id.as_ref().map(ChatTurnId::as_str))
    .bind(runtime.thread_id.as_str())
    .fetch_optional(&mut **transaction)
    .await
    .map_err(persistence_error)?;
    let Some(run) = run else {
        return Ok(false);
    };
    let run_state: String = run.try_get("run_state").map_err(persistence_error)?;
    if SETTLED_RUN_STATES.contains(&run_state.as_str()) {
        return Ok(false);
    }
    let run_id: String = run.try_get("run_id").map_err(persistence_error)?;
    let assignment_id = ChatWorkAssignmentId::new(
        run.try_get::<String, _>("assignment_id")
            .map_err(persistence_error)?,
    )
    .map_err(identifier_error)?;
    let reply_thread_id = ChatReplyThreadId::new(
        run.try_get::<String, _>("reply_thread_id")
            .map_err(persistence_error)?,
    )
    .map_err(identifier_error)?;
    let agent_id = ChatParticipantId::new(
        run.try_get::<String, _>("agent_id")
            .map_err(persistence_error)?,
    )
    .map_err(identifier_error)?;
    let target = ProjectionTarget {
        run_id: &run_id,
        assignment_id: &assignment_id,
        reply_thread_id: &reply_thread_id,
        agent_id: &agent_id,
    };
    // Usage folds before any exit of the event arms, so a turn that settles only its run, or
    // that finds its assignment already settled, still counts what it spent.
    let usage = match &runtime.event {
        CanonicalEvent::ThreadUsageUpdated(usage) => Some(usage),
        CanonicalEvent::TurnCompleted(completed) => completed.usage.as_ref(),
        _ => None,
    };
    if let Some(usage) = usage {
        record_run_usage(
            transaction,
            &run_id,
            runtime.thread_id.as_str(),
            usage,
            runtime.created_at.as_str(),
        )
        .await?;
    }
    project_event_arms(transaction, runtime, &target).await
}

/// Applies the organizational effect of the event in `runtime` on the run in `target`,
/// reporting whether it changed organizational rows.
async fn project_event_arms(
    transaction: &mut Transaction<'_, Sqlite>,
    runtime: &CanonicalRuntimeEvent,
    target: &ProjectionTarget<'_>,
) -> ChatResult<bool> {
    let assignment_id = target.assignment_id;
    let run_id = target.run_id;
    // A turn that fails or aborts right after its provider reported its own usage limit fails
    // for that reason, carrying when the limit resets.
    let provider_limit = match &runtime.event {
        CanonicalEvent::TurnCompleted(event) if event.state == ChatTurnState::Failed => {
            provider_limit_resets_at(transaction, runtime).await?
        }
        CanonicalEvent::TurnAborted(_) => provider_limit_resets_at(transaction, runtime).await?,
        _ => None,
    };
    let projected = match &runtime.event {
        CanonicalEvent::PlanUpdated(event) => {
            insert_projected_agent_message(
                transaction,
                runtime,
                target,
                "plan",
                &event.markdown,
                json!({ "steps": event.steps }),
            )
            .await?
        }
        CanonicalEvent::ProposedPlanCompleted(event) => {
            insert_projected_agent_message(
                transaction,
                runtime,
                target,
                "plan",
                &event.markdown,
                json!({ "planId": event.plan_id }),
            )
            .await?
        }
        CanonicalEvent::RequestOpened(event) => {
            let markdown = match event.detail.as_deref() {
                Some(detail) if !detail.trim().is_empty() => {
                    format!("{}\n\n{}", event.title, detail)
                }
                _ => event.title.clone(),
            };
            if !update_assignment_and_run_state(
                transaction,
                assignment_id,
                run_id,
                ChatWorkAssignmentState::WaitingForApproval,
                ChatAgentRunState::Waiting,
                None,
                runtime.created_at.as_str(),
            )
            .await?
            {
                return Ok(false);
            }
            insert_projected_agent_message(
                transaction,
                runtime,
                target,
                "approval",
                &markdown,
                json!({
                    "requestId": event.request_id,
                    "kind": event.kind,
                    "allowedDecisions": event.allowed_decisions,
                    "safePayload": event.safe_payload,
                    "subject": event.subject.as_ref().map(replicated_approval_subject),
                }),
            )
            .await?
        }
        CanonicalEvent::UserInputRequested(event) => {
            let markdown = event
                .questions
                .iter()
                .map(|question| question.question.as_str())
                .collect::<Vec<_>>()
                .join("\n\n");
            if !update_assignment_and_run_state(
                transaction,
                assignment_id,
                run_id,
                ChatWorkAssignmentState::WaitingForAnswer,
                ChatAgentRunState::Waiting,
                None,
                runtime.created_at.as_str(),
            )
            .await?
            {
                return Ok(false);
            }
            insert_projected_agent_message(
                transaction,
                runtime,
                target,
                "question",
                &markdown,
                json!({
                    "requestId": event.request_id,
                    "questions": event.questions,
                }),
            )
            .await?
        }
        CanonicalEvent::RequestResolved(_) | CanonicalEvent::UserInputResolved(_) => {
            update_assignment_and_run_state(
                transaction,
                assignment_id,
                run_id,
                ChatWorkAssignmentState::Working,
                ChatAgentRunState::Working,
                None,
                runtime.created_at.as_str(),
            )
            .await?
        }
        CanonicalEvent::TurnCompleted(event) if provider_limit.is_some() => {
            if !update_assignment_and_run_state(
                transaction,
                assignment_id,
                run_id,
                ChatWorkAssignmentState::Failed,
                ChatAgentRunState::Failed,
                Some(PROVIDER_USAGE_LIMIT_REASON),
                runtime.created_at.as_str(),
            )
            .await?
            {
                return Ok(true);
            }
            let markdown = turn_assistant_markdown(transaction, runtime).await?;
            let failure = event
                .stop_reason
                .as_deref()
                .or(markdown.as_deref())
                .filter(|value| !value.trim().is_empty())
                .unwrap_or("The provider reached its usage limit.");
            insert_projected_agent_message(
                transaction,
                runtime,
                target,
                "failure",
                failure,
                provider_limit_payload(provider_limit.clone().flatten()),
            )
            .await?
        }
        CanonicalEvent::TurnCompleted(event) => {
            let markdown = turn_assistant_markdown(transaction, runtime).await?;
            if awaits_host_answer(transaction, assignment_id, run_id).await? {
                settle_run(transaction, run_id, runtime.created_at.as_str()).await?;
                return Ok(false);
            }
            let changed_files = turn_changed_files(transaction, runtime).await?;
            let reported_result = run_result_report(transaction, run_id).await?;
            if let Some(body) = reported_result {
                if !update_assignment_and_run_state(
                    transaction,
                    assignment_id,
                    run_id,
                    ChatWorkAssignmentState::ReadyForReview,
                    ChatAgentRunState::Completed,
                    None,
                    runtime.created_at.as_str(),
                )
                .await?
                {
                    return Ok(true);
                }
                if changed_files.is_empty() {
                    false
                } else {
                    insert_projected_agent_message(
                        transaction,
                        runtime,
                        target,
                        "review",
                        &body,
                        turn_completion_payload(event, runtime, &changed_files),
                    )
                    .await?
                }
            } else {
                let state = if changed_files.is_empty() {
                    ChatWorkAssignmentState::Completed
                } else {
                    ChatWorkAssignmentState::ReadyForReview
                };
                if !update_assignment_and_run_state(
                    transaction,
                    assignment_id,
                    run_id,
                    state,
                    ChatAgentRunState::Completed,
                    None,
                    runtime.created_at.as_str(),
                )
                .await?
                {
                    return Ok(true);
                }
                insert_projected_agent_message(
                    transaction,
                    runtime,
                    target,
                    if changed_files.is_empty() {
                        "result"
                    } else {
                        "review"
                    },
                    markdown
                        .as_deref()
                        .filter(|value| !value.trim().is_empty())
                        .unwrap_or("Work completed."),
                    turn_completion_payload(event, runtime, &changed_files),
                )
                .await?
            }
        }
        CanonicalEvent::TurnAborted(event) => {
            let (reason, payload) = match provider_limit.clone() {
                Some(resets_at) => (
                    PROVIDER_USAGE_LIMIT_REASON,
                    provider_limit_payload(resets_at),
                ),
                None => (
                    event.reason.as_str(),
                    json!({ "recoverable": event.recoverable }),
                ),
            };
            if !update_assignment_and_run_state(
                transaction,
                assignment_id,
                run_id,
                ChatWorkAssignmentState::Failed,
                ChatAgentRunState::Failed,
                Some(reason),
                runtime.created_at.as_str(),
            )
            .await?
            {
                return Ok(true);
            }
            insert_projected_agent_message(
                transaction,
                runtime,
                target,
                "failure",
                &event.reason,
                payload,
            )
            .await?
        }
        CanonicalEvent::RuntimeError(event) if !event.recoverable => {
            if !update_assignment_and_run_state(
                transaction,
                assignment_id,
                run_id,
                ChatWorkAssignmentState::Failed,
                ChatAgentRunState::Failed,
                Some(&event.message),
                runtime.created_at.as_str(),
            )
            .await?
            {
                return Ok(true);
            }
            insert_projected_agent_message(
                transaction,
                runtime,
                target,
                "failure",
                &event.message,
                json!({ "code": event.code, "safeDetails": event.safe_details }),
            )
            .await?
        }
        _ => false,
    };
    if settles_assignment(&runtime.event) {
        // Reached only when the event settled the assignment, after its result or failure
        // message, so a delegated child reports that body to its parent.
        super::delegation::post_delegation_outcome(
            transaction,
            assignment_id.as_str(),
            runtime.created_at.as_str(),
        )
        .await?;
    }
    Ok(projected)
}

/// When the provider of the thread in `runtime` reported its own usage limit for the ending
/// turn, returns when that limit resets, if the provider said.
///
/// The latest rate limit status of the thread counts only when it is limited and no other
/// turn ended after it, so a stale limit from an earlier turn never relabels a later failure.
async fn provider_limit_resets_at(
    transaction: &mut Transaction<'_, Sqlite>,
    runtime: &CanonicalRuntimeEvent,
) -> ChatResult<Option<Option<String>>> {
    let row = sqlx::query(
        "SELECT json_extract(status.payload_data, '$.payload.limited') AS limited,
                json_extract(status.payload_data, '$.payload.resetsAt') AS resets_at,
                NOT EXISTS (
                    SELECT 1 FROM chat_events ended
                    WHERE ended.thread_id = status.thread_id
                      AND ended.sequence > status.sequence
                      AND ended.event_type IN ('turn_completed', 'turn_aborted')
                      AND ended.turn_id IS NOT ?
                ) AS current
         FROM chat_events status
         WHERE status.thread_id = ? AND status.event_type = 'rate_limit_status'
         ORDER BY status.sequence DESC LIMIT 1",
    )
    .bind(runtime.turn_id.as_ref().map(ChatTurnId::as_str))
    .bind(runtime.thread_id.as_str())
    .fetch_optional(&mut **transaction)
    .await
    .map_err(persistence_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    let limited: Option<bool> = row.try_get("limited").map_err(persistence_error)?;
    let current: bool = row.try_get("current").map_err(persistence_error)?;
    if limited != Some(true) || !current {
        return Ok(None);
    }
    let resets_at: Option<String> = row.try_get("resets_at").map_err(persistence_error)?;
    Ok(Some(resets_at))
}

/// The latest assistant message of the turn in `runtime`.
async fn turn_assistant_markdown(
    transaction: &mut Transaction<'_, Sqlite>,
    runtime: &CanonicalRuntimeEvent,
) -> ChatResult<Option<String>> {
    sqlx::query_scalar(
        "SELECT normalized_markdown
         FROM chat_messages
         WHERE thread_id = ? AND turn_id = ? AND role = 'assistant'
         ORDER BY sequence_anchor DESC, created_at DESC LIMIT 1",
    )
    .bind(runtime.thread_id.as_str())
    .bind(runtime.turn_id.as_ref().map(ChatTurnId::as_str))
    .fetch_optional(&mut **transaction)
    .await
    .map_err(persistence_error)
}

/// The payload of the failure update of a run whose provider reached its own usage limit.
fn provider_limit_payload(resets_at: Option<String>) -> Value {
    json!({ "code": PROVIDER_USAGE_LIMIT_REASON, "resetsAt": resets_at })
}

/// The subject an approval reply replicates: the target an enrolled device shows beside Allow, without the folder it
/// runs in, because absolute folder paths stay on the device that holds them.
fn replicated_approval_subject(subject: &ApprovalSubject) -> ApprovalSubject {
    ApprovalSubject {
        location: None,
        ..subject.clone()
    }
}

/// Whether `event` settles the assignment its run belongs to when it applies.
fn settles_assignment(event: &CanonicalEvent) -> bool {
    match event {
        CanonicalEvent::TurnCompleted(_) | CanonicalEvent::TurnAborted(_) => true,
        CanonicalEvent::RuntimeError(event) => !event.recoverable,
        _ => false,
    }
}

/// The payload of the result or review a completed turn posts.
fn turn_completion_payload(
    event: &TurnCompletedEvent,
    runtime: &CanonicalRuntimeEvent,
    changed_files: &[ChangedFileSummary],
) -> Value {
    json!({
        "stopReason": event.stop_reason,
        "usage": event.usage,
        "changedFiles": changed_files,
        "providerExecutionThreadId": runtime.thread_id,
        "providerExecutionTurnId": runtime.turn_id,
    })
}

/// Whether the assignment still waits for the answer to the host question its run `run_id`
/// asked, so the ending turn settles only the run and the answer starts the next one.
async fn awaits_host_answer(
    transaction: &mut Transaction<'_, Sqlite>,
    assignment_id: &ChatWorkAssignmentId,
    run_id: &str,
) -> ChatResult<bool> {
    let waiting: bool = sqlx::query_scalar(
        "SELECT EXISTS(
           SELECT 1 FROM chat_work_assignments
           WHERE id = ? AND state = 'waiting_for_answer'
         )",
    )
    .bind(assignment_id.as_str())
    .fetch_one(&mut **transaction)
    .await
    .map_err(persistence_error)?;
    if !waiting {
        return Ok(false);
    }
    run_asked_host_question(transaction, run_id).await
}

/// Settles the run `run_id` as completed when it has not settled, leaving its assignment as it is.
async fn settle_run(
    transaction: &mut Transaction<'_, Sqlite>,
    run_id: &str,
    occurred_at: &str,
) -> ChatResult<()> {
    let at = StateWriteValue::Text(occurred_at);
    persist_guarded_transition(
        transaction,
        GuardedRow {
            table: "chat_agent_runs",
            key: "id = ?",
            key_values: &[StateWriteValue::Text(run_id)],
        },
        ChatAgentRunState::Completed,
        StateWriteColumns {
            assignments: "settled_at = ?, updated_at = ?",
            values: &[at, at],
        },
    )
    .await?;
    Ok(())
}

struct ProjectionTarget<'a> {
    run_id: &'a str,
    assignment_id: &'a ChatWorkAssignmentId,
    reply_thread_id: &'a ChatReplyThreadId,
    agent_id: &'a ChatParticipantId,
}

async fn insert_projected_agent_message(
    transaction: &mut Transaction<'_, Sqlite>,
    runtime: &CanonicalRuntimeEvent,
    target: &ProjectionTarget<'_>,
    update_kind: &str,
    markdown: &str,
    payload: Value,
) -> ChatResult<bool> {
    // The executing device's person posts the update, so the ids commit to that person.
    let person_id = crate::local_participant::local_participant_id(&mut **transaction).await?;
    let parts = [runtime.event_id.as_str()];
    let item_id = derived_creator_id(ORGANIZATIONAL_ITEM_ID_PREFIX, &person_id, &parts)?;
    let revision_id = derived_creator_id(ORGANIZATIONAL_REVISION_ID_PREFIX, &person_id, &parts)?;
    insert_agent_update(
        transaction,
        &AgentUpdate {
            item_id: &item_id,
            revision_id: &revision_id,
            reply_thread_id: target.reply_thread_id.as_str(),
            agent_id: target.agent_id.as_str(),
            assignment_id: target.assignment_id.as_str(),
            run_id: Some(target.run_id),
            update_kind,
            markdown,
            payload,
            created_at: runtime.created_at.as_str(),
        },
    )
    .await
}

/// Moves the assignment `assignment_id` to `assignment_state` and its run `run_id` to
/// `run_state`, reporting whether the assignment changed. An assignment that already settled
/// keeps its state; its run then records only a settled state, since the provider turn really
/// ended, and never waits or works again. Callers project no message for an assignment that
/// did not change, so a settled assignment shows no late approval, question, or review.
/// A run that already settled keeps its state and settle time.
pub(crate) async fn update_assignment_and_run_state(
    connection: &mut SqliteConnection,
    assignment_id: &ChatWorkAssignmentId,
    run_id: &str,
    assignment_state: ChatWorkAssignmentState,
    run_state: ChatAgentRunState,
    reason: Option<&str>,
    occurred_at: &str,
) -> ChatResult<bool> {
    // The assignment table never moves settled work back to progress, so provider events that
    // arrive after a cancel applied from another device cannot reopen it.
    let at = StateWriteValue::Text(occurred_at);
    let reason = StateWriteValue::OptionalText(reason);
    let settled_values = [reason, at, at];
    let open_values = [reason, at];
    let settled_run_values = [at, at];
    let open_run_values = [at];
    let applied = persist_assignment_transition(
        connection,
        assignment_id.as_str(),
        assignment_state,
        StateWriteColumns {
            assignments: if assignment_state.is_settled() {
                "state_reason = ?, settled_at = ?, revision = revision + 1, updated_at = ?"
            } else {
                "state_reason = ?, settled_at = NULL, revision = revision + 1, updated_at = ?"
            },
            values: if assignment_state.is_settled() {
                &settled_values
            } else {
                &open_values
            },
        },
    )
    .await?
    .is_applied();
    if !applied && !run_state.is_settled() {
        return Ok(false);
    }
    persist_guarded_transition(
        connection,
        GuardedRow {
            table: "chat_agent_runs",
            key: "id = ?",
            key_values: &[StateWriteValue::Text(run_id)],
        },
        run_state,
        StateWriteColumns {
            assignments: if run_state.is_settled() {
                "settled_at = ?, updated_at = ?"
            } else {
                "settled_at = NULL, updated_at = ?"
            },
            values: if run_state.is_settled() {
                &settled_run_values
            } else {
                &open_run_values
            },
        },
    )
    .await?;
    Ok(applied)
}

/// Reads the files recorded for the completed turn: every diff update, the completion
/// report, and the post-turn checkpoint diff merged by the ingestion path.
async fn turn_changed_files(
    transaction: &mut Transaction<'_, Sqlite>,
    runtime: &CanonicalRuntimeEvent,
) -> ChatResult<Vec<ChangedFileSummary>> {
    let data: Option<String> = sqlx::query_scalar(
        "SELECT changed_file_summary_data FROM chat_turns WHERE id = ? AND thread_id = ?",
    )
    .bind(runtime.turn_id.as_ref().map(ChatTurnId::as_str))
    .bind(runtime.thread_id.as_str())
    .fetch_optional(&mut **transaction)
    .await
    .map_err(persistence_error)?
    .flatten();
    data.as_deref()
        .map(serde_json::from_str::<Vec<ChangedFileSummary>>)
        .transpose()
        .map_err(serialization_error)
        .map(Option::unwrap_or_default)
}

fn serialization_error<T>(_error: T) -> ChatError {
    ChatError::new(
        ChatErrorCode::Persistence,
        "Chat organizational projection data is invalid",
        false,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::ApprovalSubjectKind;

    #[test]
    fn a_replicated_approval_subject_keeps_its_target_but_not_its_folder() {
        let subject = ApprovalSubject {
            kind: ApprovalSubjectKind::Command,
            text: "pnpm test".to_string(),
            location: Some("/home/person/project".to_string()),
            truncated: true,
        };
        assert_eq!(
            replicated_approval_subject(&subject),
            ApprovalSubject {
                location: None,
                ..subject
            }
        );
    }
}
