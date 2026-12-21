//! Durable bridge between organizational assignments and provider turns.

use super::models::{
    ChatAgentRunId, ChatAuthorizationRevisionId, ChatConversationItemId, ChatError, ChatErrorCode,
    ChatParticipantId, ChatReplyThreadId, ChatResult, ChatThreadId, ChatTurnId,
    ChatWorkAssignmentId, ChatWorkAssignmentState, UtcTimestamp,
};
use crate::ids::{
    ORGANIZATIONAL_ITEM_ID_PREFIX, ORGANIZATIONAL_REVISION_ID_PREFIX, derived_creator_id,
};
use crate::repository::state_writes::{
    GuardedRow, StateWriteColumns, StateWriteValue, persist_assignment_transition,
    persist_guarded_transition,
};
use crate::state::{ChatAgentRunState, ChatDispatchJobState};
use serde_json::json;
use sqlx::{Row, Sqlite, SqliteConnection, Transaction};

/// Run states that end a run. A settled run never changes state again, so every run write
/// excludes them.
pub const SETTLED_RUN_STATES: [&str; 3] = ["completed", "failed", "cancelled"];

/// SQL condition that holds while the run state in `column` is not settled, built from
/// `SETTLED_RUN_STATES` so run writes and the projection check share one list.
pub fn unsettled_run_state_sql(column: &str) -> String {
    let settled = SETTLED_RUN_STATES
        .iter()
        .map(|state| format!("'{state}'"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("{column} NOT IN ({settled})")
}

#[derive(Clone, Debug)]
pub struct AgentRunBinding {
    pub run_id: ChatAgentRunId,
    pub assignment_id: ChatWorkAssignmentId,
    pub project_id: String,
    pub authorization_revision_id: ChatAuthorizationRevisionId,
    pub authorization_scope_digest: String,
    pub working_folder_id: Option<String>,
    pub scratch_generation_id: Option<String>,
    pub execution_environment_id: Option<String>,
    pub run_ordinal: u64,
}

/// Why the native session of a handoff run was not continued.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HandoffReason {
    /// The continuation key of the earlier run is missing or differs.
    KeyChanged,
    /// The authorization of the earlier run is no longer allowed.
    AuthorityRevoked,
    /// The provider could not resume the earlier native session.
    NativeSessionLost,
}

impl HandoffReason {
    /// The stored value of this reason.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::KeyChanged => "key_changed",
            Self::AuthorityRevoked => "authority_revoked",
            Self::NativeSessionLost => "native_session_lost",
        }
    }
}

/// Why a run started, in the precedence order the dispatcher decides it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AttemptReason {
    /// A new native session for an assignment with no earlier session to continue.
    Fresh,
    /// The native session of an earlier run in the same reply thread continues.
    Continuation,
    /// A new native session replaces one that could have continued.
    Handoff(HandoffReason),
    /// A new native session for an assignment whose earlier run did not finish.
    Retry,
}

impl AttemptReason {
    /// The stored value of this reason.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fresh => "fresh",
            Self::Continuation => "continuation",
            Self::Handoff(_) => "handoff",
            Self::Retry => "retry",
        }
    }

    /// The stored handoff reason, present only for a handoff.
    pub fn handoff_reason(self) -> Option<HandoffReason> {
        match self {
            Self::Handoff(reason) => Some(reason),
            Self::Fresh | Self::Continuation | Self::Retry => None,
        }
    }
}

/// Whether a run sent the whole context package or only the sources its session lacks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContextDelivery {
    Full,
    Delta,
}

impl ContextDelivery {
    /// The stored value of this delivery.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Delta => "delta",
        }
    }
}

/// How a context source reached a native session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeliveryKind {
    /// A record of the context package that started the run.
    Package,
    /// A shortened record that stands for a long earlier reply.
    Pointer,
    /// A follow-up steered into the running turn.
    Steer,
    /// A follow-up queued while no turn was running, sent as the next turn.
    QueuedContinuation,
    /// A record announcing that a source was deleted.
    Removal,
}

impl DeliveryKind {
    /// The stored value of this kind.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Package => "package",
            Self::Pointer => "pointer",
            Self::Steer => "steer",
            Self::QueuedContinuation => "queued_continuation",
            Self::Removal => "removal",
        }
    }
}

/// A context source a run sends, identified by its source id and the hash of the text sent.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeliveredSource {
    pub source_id: String,
    pub content_sha256: String,
    pub kind: DeliveryKind,
}

/// Why a run started and what context it sends, fixed once the run leaves `starting`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RunAttempt {
    pub reason: AttemptReason,
    /// Hash of the system-level instructions the run sends, part of its continuation key.
    pub instructions_sha256: Option<String>,
    /// Hash of the model selection the run sends, part of its continuation key.
    pub model_selection_sha256: Option<String>,
    pub context_delivery: ContextDelivery,
    /// Bytes of context the run sends in its first turn.
    pub delivered_context_bytes: u64,
    /// Sources the run sends, recorded only once its launch reaches the provider.
    pub delivered_sources: Vec<DeliveredSource>,
}

/// The whole context package of a run and the sources it delivers, sent in place of a delta
/// when the native session a continuation expected turns out to be new.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FullPackage {
    pub prompt: String,
    pub delivered_sources: Vec<DeliveredSource>,
}

/// Launch data of an assignment run that is not part of its stored authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RunLaunch {
    /// Claim token of the dispatch job that launches the run. A launch whose claim was lost
    /// writes no assignment or dispatch state.
    pub claim_token: String,
    pub attempt: RunAttempt,
    /// The full package a continuation sends instead of its delta when the provider opens a
    /// fresh native session without reporting that the earlier one was lost.
    pub full_prompt_on_fresh_session: Option<FullPackage>,
    /// Display name of the model the dispatch resolved, written onto the assignment when the
    /// run starts.
    pub model_label: Option<String>,
}

impl RunLaunch {
    /// The prompt and launch of this run once the native session it meant to continue turned
    /// out to be new: a handoff for a lost session that sends the full package. `None` when
    /// the run is not a continuation or has no full package to send.
    pub fn handed_off_to_fresh_session(&self) -> Option<(String, RunLaunch)> {
        if self.attempt.reason != AttemptReason::Continuation {
            return None;
        }
        let full = self.full_prompt_on_fresh_session.as_ref()?;
        let launch = RunLaunch {
            claim_token: self.claim_token.clone(),
            attempt: RunAttempt {
                reason: AttemptReason::Handoff(HandoffReason::NativeSessionLost),
                instructions_sha256: self.attempt.instructions_sha256.clone(),
                model_selection_sha256: self.attempt.model_selection_sha256.clone(),
                context_delivery: ContextDelivery::Full,
                delivered_context_bytes: u64::try_from(full.prompt.len()).ok()?,
                delivered_sources: full.delivered_sources.clone(),
            },
            full_prompt_on_fresh_session: None,
            model_label: self.model_label.clone(),
        };
        Some((full.prompt.clone(), launch))
    }
}

/// Whether the native session a provider opened is not the one a continuation asked for.
///
/// Some providers start a new native session when the one they were asked to resume is gone
/// and report no error, so the provider thread they open differs from the stored one. A
/// continuation that asked for no provider thread opens a new session by definition.
pub fn opened_fresh_native_session<T: PartialEq>(
    requested: Option<&T>,
    opened: Option<&T>,
) -> bool {
    match (requested, opened) {
        (Some(requested), Some(opened)) => requested != opened,
        _ => true,
    }
}

#[derive(Clone, Debug, Default)]
pub enum TurnOrigin {
    #[default]
    Direct,
    Assignment {
        developer_instructions: String,
        run: Box<AgentRunBinding>,
        launch: Box<RunLaunch>,
        /// Whether someone other than this person asked for the work.
        for_another_person: bool,
    },
}

impl TurnOrigin {
    /// Whether the turn works for someone other than this person, which the provider's account
    /// must allow.
    pub fn for_another_person(&self) -> bool {
        matches!(
            self,
            Self::Assignment {
                for_another_person: true,
                ..
            }
        )
    }

    /// The launch data of an assignment run.
    pub fn launch(&self) -> Option<&RunLaunch> {
        match self {
            Self::Direct => None,
            Self::Assignment { launch, .. } => Some(launch.as_ref()),
        }
    }

    pub fn developer_instructions(&self) -> Option<&str> {
        match self {
            Self::Direct => None,
            Self::Assignment {
                developer_instructions,
                ..
            } => Some(developer_instructions),
        }
    }

    pub fn run(&self) -> Option<&AgentRunBinding> {
        match self {
            Self::Direct => None,
            Self::Assignment { run, .. } => Some(run.as_ref()),
        }
    }

    /// Whether the native session this turn resumes already received its developer
    /// instructions. A continuation reuses a session only under an unchanged continuation key,
    /// whose instructions digest covers the same text, so its session got them on an earlier
    /// turn. Every other run opens a new native session.
    pub fn instructions_delivered_to_native_session(&self) -> bool {
        self.launch()
            .is_some_and(|launch| launch.attempt.reason == AttemptReason::Continuation)
    }

    /// The run binding and launch data of an assignment run.
    pub fn assignment_run(&self) -> Option<(&AgentRunBinding, &RunLaunch)> {
        match self {
            Self::Direct => None,
            Self::Assignment { run, launch, .. } => Some((run.as_ref(), launch.as_ref())),
        }
    }
}

pub struct StartingAgentRun<'a> {
    pub binding: &'a AgentRunBinding,
    pub launch: &'a RunLaunch,
    pub provider_turn_id: &'a ChatTurnId,
    pub provider_thread_id: &'a ChatThreadId,
    pub now: &'a UtcTimestamp,
}

/// How a launch ended for the assignment that started it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LaunchSettlement {
    /// The launch result was recorded on the assignment.
    Recorded,
    /// The assignment settled while the provider turn launched, so the run was cancelled and
    /// the caller must stop the provider session it started.
    Superseded,
    /// The run had already settled, for example through a revocation, so nothing was written
    /// and the caller must stop the provider session it started.
    RunSettled,
    /// The dispatch job no longer holds the claim that launched the run, so the run was
    /// cancelled, the assignment and job were left to the new owner, and the caller must stop
    /// the provider session it started.
    ClaimLost,
    /// The provider could not resume the native session a continuation expected, so the run
    /// failed while the assignment stays queued and its dispatch job stays claimed, and the
    /// caller must launch a new run with the full package in a new session.
    HandoffRequired,
}

impl LaunchSettlement {
    /// Whether the caller must stop the provider session the launch started.
    pub fn stops_session(self) -> bool {
        matches!(
            self,
            Self::Superseded | Self::RunSettled | Self::ClaimLost | Self::HandoffRequired
        )
    }
}

/// Whether the dispatch job of `assignment_id` is still claimed under `claim_token`.
async fn holds_dispatch_claim(
    connection: &mut SqliteConnection,
    assignment_id: &ChatWorkAssignmentId,
    claim_token: &str,
) -> ChatResult<bool> {
    let held: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM chat_assignment_dispatch_jobs
         WHERE assignment_id = ? AND state = 'claimed' AND claim_token = ?",
    )
    .bind(assignment_id.as_str())
    .bind(claim_token)
    .fetch_optional(&mut *connection)
    .await
    .map_err(persistence_error)?;
    Ok(held.is_some())
}

/// Records the starting run of `run`, refusing when its assignment already settled or its
/// dispatch claim was lost so the launch aborts before the provider starts. A settle from any
/// device wins, so launch writes leave a completed, failed, or cancelled assignment untouched.
pub async fn insert_starting_run(
    transaction: &mut Transaction<'_, Sqlite>,
    run: StartingAgentRun<'_>,
) -> ChatResult<()> {
    let settled: Option<bool> = sqlx::query_scalar(
        "SELECT state IN ('completed', 'failed', 'cancelled')
         FROM chat_work_assignments WHERE id = ?",
    )
    .bind(run.binding.assignment_id.as_str())
    .fetch_optional(&mut **transaction)
    .await
    .map_err(persistence_error)?;
    if settled != Some(false) {
        return Err(ChatError::invalid_transition(
            "The work assignment settled before its run started",
        ));
    }
    if !holds_dispatch_claim(
        transaction,
        &run.binding.assignment_id,
        &run.launch.claim_token,
    )
    .await?
    {
        return Err(ChatError::new(
            ChatErrorCode::Conflict,
            "The assignment dispatch claim was lost before its run started",
            true,
        ));
    }
    let attempt = &run.launch.attempt;
    sqlx::query(
        "INSERT INTO chat_agent_runs
            (id, assignment_id, project_id, working_folder_id,
             execution_environment_id, scratch_generation_id,
             authorization_revision_id,
             authorization_scope_digest,
             provider_turn_id, provider_thread_id, state, run_ordinal,
             attempt_reason, handoff_reason, instructions_sha256, model_selection_sha256,
             context_delivery, delivered_context_bytes, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'starting', ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(run.binding.run_id.as_str())
    .bind(run.binding.assignment_id.as_str())
    .bind(&run.binding.project_id)
    .bind(&run.binding.working_folder_id)
    .bind(&run.binding.execution_environment_id)
    .bind(&run.binding.scratch_generation_id)
    .bind(run.binding.authorization_revision_id.as_str())
    .bind(&run.binding.authorization_scope_digest)
    .bind(run.provider_turn_id.as_str())
    .bind(run.provider_thread_id.as_str())
    .bind(i64_value(run.binding.run_ordinal)?)
    .bind(attempt.reason.as_str())
    .bind(attempt.reason.handoff_reason().map(HandoffReason::as_str))
    .bind(&attempt.instructions_sha256)
    .bind(&attempt.model_selection_sha256)
    .bind(attempt.context_delivery.as_str())
    .bind(i64_value(attempt.delivered_context_bytes)?)
    .bind(run.now.as_str())
    .bind(run.now.as_str())
    .execute(&mut **transaction)
    .await
    .map_err(persistence_error)?;
    record_model_label(
        transaction,
        &run.binding.assignment_id,
        run.launch.model_label.as_deref(),
    )
    .await
}

/// Longest stored model label, in characters.
pub const MODEL_LABEL_MAX_CHARS: usize = 256;

/// Writes the display name of the model a dispatch resolved onto its assignment. A blank label
/// writes nothing, and a label longer than [`MODEL_LABEL_MAX_CHARS`] is cut at a character
/// boundary. An unchanged label leaves the row untouched so a relaunch publishes no change.
async fn record_model_label(
    transaction: &mut Transaction<'_, Sqlite>,
    assignment_id: &ChatWorkAssignmentId,
    model_label: Option<&str>,
) -> ChatResult<()> {
    let Some(label) = model_label.map(str::trim).filter(|label| !label.is_empty()) else {
        return Ok(());
    };
    let label = label
        .chars()
        .take(MODEL_LABEL_MAX_CHARS)
        .collect::<String>();
    sqlx::query(
        "UPDATE chat_work_assignments SET model_label = ?1
         WHERE id = ?2 AND model_label IS NOT ?1",
    )
    .bind(&label)
    .bind(assignment_id.as_str())
    .execute(&mut **transaction)
    .await
    .map_err(persistence_error)?;
    Ok(())
}

/// Records the launch result of `binding` on its run, assignment, and dispatch job, and the
/// context sources a launch that reached the provider delivered.
///
/// A launch whose dispatch claim was lost, for example because a stale claim was requeued and
/// claimed again, writes only its run: the run is cancelled, the assignment, dispatch job, and
/// messages stay with the new claim, and the result reports the claim as lost so the caller
/// stops the provider session.
///
/// An assignment that settled meanwhile, for example through a cancel applied from another
/// device, keeps its settled state: the run is cancelled, the dispatch job ends, and the result
/// reports the launch as superseded so the caller stops the provider session.
///
/// A run that already settled, for example through a revocation, or that was deleted with its
/// assignment, thread, or turn, is never rewritten: the transaction rolls back, leaving the
/// assignment, dispatch job, and messages as they were, and the result reports the run as
/// settled so the caller stops the provider session.
///
/// A continuation whose provider reports that the native session cannot be resumed fails only
/// its run: the assignment stays queued, the dispatch job stays claimed, no failure message is
/// posted, approvals still open on the lost session are interrupted, and the result asks the
/// caller to hand off to a new session.
pub async fn settle_launch(
    pool: &sqlx::SqlitePool,
    binding: &AgentRunBinding,
    launch: &RunLaunch,
    launch_error: Option<&ChatError>,
    now: &UtcTimestamp,
) -> ChatResult<LaunchSettlement> {
    let mut transaction = pool.begin().await.map_err(persistence_error)?;
    if !holds_dispatch_claim(
        &mut transaction,
        &binding.assignment_id,
        &launch.claim_token,
    )
    .await?
    {
        if !settle_run_state(&mut transaction, binding, ChatAgentRunState::Cancelled, now).await? {
            transaction.rollback().await.map_err(persistence_error)?;
            return Ok(LaunchSettlement::RunSettled);
        }
        transaction.commit().await.map_err(persistence_error)?;
        return Ok(LaunchSettlement::ClaimLost);
    }
    if requires_handoff(launch, launch_error)
        && assignment_unsettled(&mut transaction, binding).await?
    {
        if !settle_run_state(&mut transaction, binding, ChatAgentRunState::Failed, now).await? {
            transaction.rollback().await.map_err(persistence_error)?;
            return Ok(LaunchSettlement::RunSettled);
        }
        interrupt_open_requests_of_run_thread(&mut transaction, &binding.run_id, now).await?;
        transaction.commit().await.map_err(persistence_error)?;
        return Ok(LaunchSettlement::HandoffRequired);
    }
    let assignment_updated = match launch_error {
        Some(error) => {
            persist_assignment_transition(
                &mut transaction,
                binding.assignment_id.as_str(),
                ChatWorkAssignmentState::Failed,
                StateWriteColumns {
                    assignments: "state_reason = ?, settled_at = ?, revision = revision + 1, \
                                  updated_at = ?",
                    values: &[
                        StateWriteValue::Text(&error.message),
                        StateWriteValue::Text(now.as_str()),
                        StateWriteValue::Text(now.as_str()),
                    ],
                },
            )
            .await?
        }
        None => {
            persist_assignment_transition(
                &mut transaction,
                binding.assignment_id.as_str(),
                ChatWorkAssignmentState::Working,
                StateWriteColumns {
                    assignments: "state_reason = NULL, revision = revision + 1, updated_at = ?",
                    values: &[StateWriteValue::Text(now.as_str())],
                },
            )
            .await?
        }
    }
    .is_applied();
    let (run_state, job_state, settlement) = match (assignment_updated, launch_error) {
        (false, _) => (
            ChatAgentRunState::Cancelled,
            ChatDispatchJobState::Cancelled,
            LaunchSettlement::Superseded,
        ),
        (true, Some(_)) => (
            ChatAgentRunState::Failed,
            ChatDispatchJobState::Failed,
            LaunchSettlement::Recorded,
        ),
        (true, None) => (
            ChatAgentRunState::Working,
            ChatDispatchJobState::Completed,
            LaunchSettlement::Recorded,
        ),
    };
    if !settle_run_state(&mut transaction, binding, run_state, now).await? {
        transaction.rollback().await.map_err(persistence_error)?;
        return Ok(LaunchSettlement::RunSettled);
    }
    sqlx::query(
        "UPDATE chat_assignment_dispatch_jobs
         SET state = ?, last_error = ?, updated_at = ?
         WHERE assignment_id = ? AND state = 'claimed' AND claim_token = ?",
    )
    .bind(job_state.as_str())
    .bind(launch_error.map(|error| error.message.as_str()))
    .bind(now.as_str())
    .bind(binding.assignment_id.as_str())
    .bind(&launch.claim_token)
    .execute(&mut *transaction)
    .await
    .map_err(persistence_error)?;
    if run_state == ChatAgentRunState::Working {
        insert_delivered_sources(
            &mut transaction,
            &binding.run_id,
            &launch.attempt.delivered_sources,
            now,
        )
        .await?;
    }
    if let (true, Some(error)) = (assignment_updated, launch_error) {
        insert_assignment_failure_message(
            &mut transaction,
            &binding.assignment_id,
            LaunchAttempt::Run(&binding.run_id),
            error,
            now,
        )
        .await?;
        crate::coordination::delegation::post_delegation_outcome(
            &mut transaction,
            binding.assignment_id.as_str(),
            now.as_str(),
        )
        .await?;
    }
    transaction.commit().await.map_err(persistence_error)?;
    Ok(settlement)
}

/// Whether a launch that ended with `launch_error` lost the native session it continued.
fn requires_handoff(launch: &RunLaunch, launch_error: Option<&ChatError>) -> bool {
    launch.attempt.reason == AttemptReason::Continuation
        && launch_error.is_some_and(|error| error.code == ChatErrorCode::ResumeNotFound)
}

async fn assignment_unsettled(
    connection: &mut SqliteConnection,
    binding: &AgentRunBinding,
) -> ChatResult<bool> {
    let settled: Option<bool> = sqlx::query_scalar(
        "SELECT state IN ('completed', 'failed', 'cancelled')
         FROM chat_work_assignments WHERE id = ?",
    )
    .bind(binding.assignment_id.as_str())
    .fetch_optional(&mut *connection)
    .await
    .map_err(persistence_error)?;
    Ok(settled == Some(false))
}

/// Closes the requests still open on the provider thread of `run_id` as interrupted, since the
/// native session that raised them is gone and can no longer receive an answer.
async fn interrupt_open_requests_of_run_thread(
    connection: &mut SqliteConnection,
    run_id: &ChatAgentRunId,
    now: &UtcTimestamp,
) -> ChatResult<()> {
    sqlx::query(
        "UPDATE chat_pending_requests
         SET resolution_state = 'interrupted', resolved_at = ?
         WHERE resolution_state = 'open'
           AND thread_id = (SELECT provider_thread_id FROM chat_agent_runs WHERE id = ?)",
    )
    .bind(now.as_str())
    .bind(run_id.as_str())
    .execute(&mut *connection)
    .await
    .map_err(persistence_error)?;
    Ok(())
}

/// Records that the starting run of `binding` found a fresh native session in place of the one
/// it meant to continue, storing `attempt` as its attempt and interrupting the requests still
/// open from the lost session. Fails when the run is no longer starting, since its attempt is
/// then fixed.
pub async fn record_fresh_session_handoff(
    connection: &mut SqliteConnection,
    binding: &AgentRunBinding,
    attempt: &RunAttempt,
    now: &UtcTimestamp,
) -> ChatResult<()> {
    let updated = sqlx::query(
        "UPDATE chat_agent_runs
         SET attempt_reason = ?, handoff_reason = ?, context_delivery = ?,
             delivered_context_bytes = ?, updated_at = ?
         WHERE id = ? AND state = 'starting'",
    )
    .bind(attempt.reason.as_str())
    .bind(attempt.reason.handoff_reason().map(HandoffReason::as_str))
    .bind(attempt.context_delivery.as_str())
    .bind(i64_value(attempt.delivered_context_bytes)?)
    .bind(now.as_str())
    .bind(binding.run_id.as_str())
    .execute(&mut *connection)
    .await
    .map_err(persistence_error)?
    .rows_affected();
    if updated != 1 {
        return Err(ChatError::new(
            ChatErrorCode::Conflict,
            "The agent run settled before its launch could hand off to a new session",
            true,
        ));
    }
    interrupt_open_requests_of_run_thread(connection, &binding.run_id, now).await
}

/// Moves the unsettled run of `binding` to `state`, stamping its start time when it works and
/// its settle time otherwise. Returns false when the run already settled or no longer exists.
async fn settle_run_state(
    connection: &mut SqliteConnection,
    binding: &AgentRunBinding,
    state: ChatAgentRunState,
    now: &UtcTimestamp,
) -> ChatResult<bool> {
    let stamp = StateWriteValue::Text(now.as_str());
    let columns = StateWriteColumns {
        assignments: if state == ChatAgentRunState::Working {
            "started_at = ?, updated_at = ?"
        } else {
            "settled_at = ?, updated_at = ?"
        },
        values: &[stamp, stamp],
    };
    Ok(persist_guarded_transition(
        connection,
        GuardedRow {
            table: "chat_agent_runs",
            key: "id = ?",
            key_values: &[StateWriteValue::Text(binding.run_id.as_str())],
        },
        state,
        columns,
    )
    .await?
    .is_applied())
}

/// Records that `run_id` delivered `sources` to its native session. A source delivered twice
/// under the same content keeps its first record, so a replayed delivery never fails after the
/// provider already received it.
pub async fn insert_delivered_sources(
    connection: &mut SqliteConnection,
    run_id: &ChatAgentRunId,
    sources: &[DeliveredSource],
    now: &UtcTimestamp,
) -> ChatResult<()> {
    for source in sources {
        sqlx::query(
            "INSERT INTO chat_agent_run_delivered_sources
                (run_id, source_id, content_sha256, delivery_kind, delivered_at)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT (run_id, source_id, content_sha256) DO NOTHING",
        )
        .bind(run_id.as_str())
        .bind(&source.source_id)
        .bind(&source.content_sha256)
        .bind(source.kind.as_str())
        .bind(now.as_str())
        .execute(&mut *connection)
        .await
        .map_err(persistence_error)?;
    }
    Ok(())
}

/// The launch attempt a failure message reports, which keys the message so each attempt posts
/// at most one.
#[derive(Clone, Copy, Debug)]
pub enum LaunchAttempt<'a> {
    /// A dispatch that failed before it recorded a run, identified by its claim token.
    Claim(&'a str),
    /// A recorded run whose launch failed.
    Run(&'a ChatAgentRunId),
}

impl LaunchAttempt<'_> {
    fn key(self) -> String {
        match self {
            Self::Claim(token) => format!("claim:{token}"),
            Self::Run(run_id) => format!("run:{}", run_id.as_str()),
        }
    }
}

/// Posts the failure message of `attempt` in the reply thread of `assignment_id`.
///
/// The message id derives from the assignment and the attempt, so a repeated settlement of the
/// same attempt writes nothing and leaves the thread and conversation revisions as they were.
/// Returns whether a message was written.
pub async fn insert_assignment_failure_message(
    connection: &mut SqliteConnection,
    assignment_id: &ChatWorkAssignmentId,
    attempt: LaunchAttempt<'_>,
    error: &ChatError,
    now: &UtcTimestamp,
) -> ChatResult<bool> {
    let row = sqlx::query(
        "SELECT assignment.reply_thread_id, assignment.agent_id, thread.conversation_id,
                participant.display_name AS author_label_snapshot
         FROM chat_work_assignments assignment
         JOIN chat_reply_threads thread ON thread.id = assignment.reply_thread_id
         JOIN chat_participants participant ON participant.id = assignment.agent_id
         WHERE assignment.id = ?",
    )
    .bind(assignment_id.as_str())
    .fetch_one(&mut *connection)
    .await
    .map_err(persistence_error)?;
    let reply_thread_id: String = row.try_get("reply_thread_id").map_err(persistence_error)?;
    let agent_id: String = row.try_get("agent_id").map_err(persistence_error)?;
    let conversation_id: String = row.try_get("conversation_id").map_err(persistence_error)?;
    let author_label_snapshot: String = row
        .try_get("author_label_snapshot")
        .map_err(persistence_error)?;
    // The executing device's person posts the message, so the ids commit to that person.
    let person_id = crate::local_participant::local_participant_id(&mut *connection).await?;
    let attempt_key = attempt.key();
    let parts = [assignment_id.as_str(), attempt_key.as_str()];
    let item_id = derived_creator_id(ORGANIZATIONAL_ITEM_ID_PREFIX, &person_id, &parts)?;
    let revision_id = derived_creator_id(ORGANIZATIONAL_REVISION_ID_PREFIX, &person_id, &parts)?;
    let rich_content = json!({
        "type": "agent_update",
        "updateKind": "failure",
        "assignmentId": assignment_id,
        "agentRunId": null,
        "payload": failure_payload(error),
    });
    let inserted = insert_agent_reply(
        connection,
        AgentReply {
            item_id: &item_id,
            revision_id: &revision_id,
            conversation_id: &conversation_id,
            reply_thread_id: &reply_thread_id,
            agent_id: &agent_id,
            author_label: &author_label_snapshot,
            markdown: &error.message,
            rich_content: rich_content.clone(),
        },
        now,
    )
    .await?;
    if !inserted {
        return Ok(false);
    }
    sqlx::query(
        "INSERT INTO chat_work_semantic_updates
            (item_id, assignment_id, update_kind, payload_data, created_at)
         VALUES (?, ?, 'failure', ?, ?)",
    )
    .bind(&item_id)
    .bind(assignment_id.as_str())
    .bind(serde_json::to_string(&rich_content).map_err(serialization_error)?)
    .bind(now.as_str())
    .execute(&mut *connection)
    .await
    .map_err(persistence_error)?;
    Ok(true)
}

/// What a launch failure message says about `error`: that the launch failed and, when the error
/// names one, the reason the client explains.
fn failure_payload(error: &ChatError) -> serde_json::Value {
    let mut payload = json!({ "launchFailure": true });
    if let Some(reason) = error
        .details
        .as_ref()
        .and_then(|details| details.get("reason"))
        .filter(|reason| reason.is_string())
    {
        payload["reason"] = reason.clone();
    }
    payload
}

/// The ids of the reply in which agent `agent_id` tells that only its owner can prompt it, for
/// the request in `message_item_id`. They derive from the request, so one request has one reply.
async fn owner_only_reply_ids(
    connection: &mut SqliteConnection,
    message_item_id: &ChatConversationItemId,
    agent_id: &ChatParticipantId,
) -> ChatResult<(String, String)> {
    let person_id = crate::local_participant::local_participant_id(&mut *connection).await?;
    let parts = ["owner-only", message_item_id.as_str(), agent_id.as_str()];
    Ok((
        derived_creator_id(ORGANIZATIONAL_ITEM_ID_PREFIX, &person_id, &parts)?,
        derived_creator_id(ORGANIZATIONAL_REVISION_ID_PREFIX, &person_id, &parts)?,
    ))
}

/// Whether agent `agent_id` already refused the request in `message_item_id` because only its
/// owner can prompt it.
///
/// # Errors
///
/// Returns a persistence error when a read fails.
pub async fn owner_only_reply_exists(
    connection: &mut SqliteConnection,
    message_item_id: &ChatConversationItemId,
    agent_id: &ChatParticipantId,
) -> ChatResult<bool> {
    let (item_id, _) = owner_only_reply_ids(connection, message_item_id, agent_id).await?;
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM chat_conversation_items WHERE id = ?)")
        .bind(item_id)
        .fetch_one(connection)
        .await
        .map_err(persistence_error)
}

/// Posts `reason` in `reply_thread_id` as agent `agent_id`, which refuses the request another
/// person made in `message_item_id`. A request that has the reply keeps it. Returns whether a
/// message was written.
///
/// # Errors
///
/// Returns a persistence error when a read or write fails.
pub async fn insert_owner_only_reply(
    connection: &mut SqliteConnection,
    reply_thread_id: &ChatReplyThreadId,
    message_item_id: &ChatConversationItemId,
    agent_id: &ChatParticipantId,
    reason: &str,
    now: &UtcTimestamp,
) -> ChatResult<bool> {
    let (conversation_id, author_label): (String, String) = sqlx::query_as(
        "SELECT thread.conversation_id, participant.display_name
         FROM chat_reply_threads thread
         JOIN chat_participants participant ON participant.id = ?
         WHERE thread.id = ?",
    )
    .bind(agent_id.as_str())
    .bind(reply_thread_id.as_str())
    .fetch_one(&mut *connection)
    .await
    .map_err(persistence_error)?;
    let (item_id, revision_id) =
        owner_only_reply_ids(connection, message_item_id, agent_id).await?;
    insert_agent_reply(
        connection,
        AgentReply {
            item_id: &item_id,
            revision_id: &revision_id,
            conversation_id: &conversation_id,
            reply_thread_id: reply_thread_id.as_str(),
            agent_id: agent_id.as_str(),
            author_label: &author_label,
            markdown: reason,
            rich_content: json!({
                "type": "agent_update",
                "updateKind": "owner_only",
                "payload": {},
            }),
        },
        now,
    )
    .await
}

/// A message an agent posts in a reply thread under an id the caller derived.
struct AgentReply<'a> {
    item_id: &'a str,
    revision_id: &'a str,
    conversation_id: &'a str,
    reply_thread_id: &'a str,
    agent_id: &'a str,
    author_label: &'a str,
    markdown: &'a str,
    rich_content: serde_json::Value,
}

/// Writes `reply` and moves its thread and conversation forward, or writes nothing and returns
/// `false` when its id exists.
async fn insert_agent_reply(
    connection: &mut SqliteConnection,
    reply: AgentReply<'_>,
    now: &UtcTimestamp,
) -> ChatResult<bool> {
    let AgentReply {
        item_id,
        revision_id,
        conversation_id,
        reply_thread_id,
        agent_id,
        author_label,
        markdown,
        rich_content,
    } = reply;
    let order_key =
        crate::timeline::next_order_key(connection, conversation_id, Some(reply_thread_id)).await?;
    let inserted = sqlx::query(
        "INSERT INTO chat_conversation_items
            (id, conversation_id, reply_thread_id, item_kind, order_key, created_at)
         VALUES (?, ?, ?, 'message', ?, ?)
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(item_id)
    .bind(conversation_id)
    .bind(reply_thread_id)
    .bind(&order_key)
    .bind(now.as_str())
    .execute(&mut *connection)
    .await
    .map_err(persistence_error)?
    .rows_affected()
        > 0;
    if !inserted {
        return Ok(false);
    }
    let author = crate::published_author::agent_message_author(
        connection,
        conversation_id,
        agent_id,
        now.as_str(),
    )
    .await?;
    sqlx::query(
        "INSERT INTO chat_communication_messages
            (item_id, author_participant_id, author_label_snapshot, created_at)
         VALUES (?, ?, ?, ?)",
    )
    .bind(item_id)
    .bind(&author)
    .bind(author_label)
    .bind(now.as_str())
    .execute(&mut *connection)
    .await
    .map_err(persistence_error)?;
    let bounded = crate::timeline::bounded_projected_revision(markdown, rich_content)?;
    sqlx::query(
        "INSERT INTO chat_communication_message_revisions
            (id, message_item_id, normalized_markdown,
             rich_content_schema_version, rich_content_data, created_at)
         VALUES (?, ?, ?, 1, ?, ?)",
    )
    .bind(revision_id)
    .bind(item_id)
    .bind(&bounded.normalized_markdown)
    .bind(&bounded.rich_content_data)
    .bind(now.as_str())
    .execute(&mut *connection)
    .await
    .map_err(persistence_error)?;
    sqlx::query("UPDATE chat_communication_messages SET current_revision_id = ? WHERE item_id = ?")
        .bind(revision_id)
        .bind(item_id)
        .execute(&mut *connection)
        .await
        .map_err(persistence_error)?;
    sqlx::query(
        "UPDATE chat_reply_threads SET last_activity_at = ?, revision = revision + 1, updated_at = ? WHERE id = ?",
    )
    .bind(now.as_str())
    .bind(now.as_str())
    .bind(reply_thread_id)
    .execute(&mut *connection)
    .await
    .map_err(persistence_error)?;
    sqlx::query(
        "UPDATE chat_conversations SET last_activity_at = ?, revision = revision + 1,
             updated_at = ? WHERE id = ?",
    )
    .bind(now.as_str())
    .bind(now.as_str())
    .bind(conversation_id)
    .execute(&mut *connection)
    .await
    .map_err(persistence_error)?;
    Ok(true)
}

fn i64_value(value: u64) -> ChatResult<i64> {
    i64::try_from(value).map_err(|_| ChatError::validation("number", "Value is too large"))
}

fn persistence_error<T>(_error: T) -> ChatError {
    ChatError::new(
        ChatErrorCode::Persistence,
        "Chat agent-run persistence failed",
        true,
    )
}

fn serialization_error<T>(_error: T) -> ChatError {
    ChatError::new(
        ChatErrorCode::Persistence,
        "Chat agent-run content could not be encoded",
        false,
    )
}

#[cfg(test)]
mod tests {
    use super::{
        AttemptReason, ChatError, ChatErrorCode, ContextDelivery, DeliveredSource, DeliveryKind,
        FullPackage, HandoffReason, LaunchSettlement, RunAttempt, RunLaunch, SETTLED_RUN_STATES,
        opened_fresh_native_session, requires_handoff, unsettled_run_state_sql,
    };

    #[tokio::test]
    async fn the_unsettled_condition_admits_only_active_run_states() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        let condition = format!("SELECT {}", unsettled_run_state_sql("?"));
        for state in crate::state::ChatAgentRunState::ALL {
            let unsettled: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(condition.as_str()))
                .bind(state.as_str())
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(unsettled, !state.is_settled(), "{state:?}");
            assert_eq!(
                SETTLED_RUN_STATES.contains(&state.as_str()),
                state.is_settled()
            );
        }
    }

    #[test]
    fn launches_that_lost_their_run_stop_the_provider_session() {
        assert!(!LaunchSettlement::Recorded.stops_session());
        assert!(LaunchSettlement::Superseded.stops_session());
        assert!(LaunchSettlement::RunSettled.stops_session());
        assert!(LaunchSettlement::ClaimLost.stops_session());
        assert!(LaunchSettlement::HandoffRequired.stops_session());
    }

    #[test]
    fn a_provider_thread_other_than_the_requested_one_is_a_fresh_session() {
        let stored = "thread:stored".to_string();
        let other = "thread:other".to_string();
        assert!(!opened_fresh_native_session(Some(&stored), Some(&stored)));
        assert!(opened_fresh_native_session(Some(&stored), Some(&other)));
        assert!(opened_fresh_native_session(Some(&stored), None));
        assert!(opened_fresh_native_session(None, Some(&other)));
        assert!(opened_fresh_native_session::<String>(None, None));
    }

    fn continuation_launch(full: Option<FullPackage>) -> RunLaunch {
        RunLaunch {
            claim_token: "claim:continued".to_string(),
            attempt: RunAttempt {
                reason: AttemptReason::Continuation,
                instructions_sha256: Some("a".repeat(64)),
                model_selection_sha256: Some("b".repeat(64)),
                context_delivery: ContextDelivery::Delta,
                delivered_context_bytes: 12,
                delivered_sources: vec![DeliveredSource {
                    source_id: "item:trigger".to_string(),
                    content_sha256: "c".repeat(64),
                    kind: DeliveryKind::Package,
                }],
            },
            full_prompt_on_fresh_session: full,
            model_label: None,
        }
    }

    #[test]
    fn a_continuation_that_finds_a_fresh_session_hands_off_with_the_full_package() {
        let full = FullPackage {
            prompt: "{\"kind\":\"root\"}\n{\"kind\":\"trigger\"}\n".to_string(),
            delivered_sources: vec![
                DeliveredSource {
                    source_id: "item:root".to_string(),
                    content_sha256: "d".repeat(64),
                    kind: DeliveryKind::Package,
                },
                DeliveredSource {
                    source_id: "item:trigger".to_string(),
                    content_sha256: "c".repeat(64),
                    kind: DeliveryKind::Package,
                },
            ],
        };
        let launch = continuation_launch(Some(full.clone()));

        let (prompt, handed_off) = launch.handed_off_to_fresh_session().unwrap();

        assert_eq!(prompt, full.prompt);
        assert_eq!(handed_off.claim_token, launch.claim_token);
        assert_eq!(
            handed_off.attempt,
            RunAttempt {
                reason: AttemptReason::Handoff(HandoffReason::NativeSessionLost),
                instructions_sha256: launch.attempt.instructions_sha256.clone(),
                model_selection_sha256: launch.attempt.model_selection_sha256.clone(),
                context_delivery: ContextDelivery::Full,
                delivered_context_bytes: full.prompt.len() as u64,
                delivered_sources: full.delivered_sources,
            }
        );
        assert_eq!(
            handed_off.handed_off_to_fresh_session(),
            None,
            "a handoff never hands off again"
        );
        assert_eq!(
            continuation_launch(None).handed_off_to_fresh_session(),
            None
        );
        let fresh = RunLaunch {
            attempt: RunAttempt {
                reason: AttemptReason::Fresh,
                ..launch.attempt.clone()
            },
            ..launch
        };
        assert_eq!(fresh.handed_off_to_fresh_session(), None);
    }

    #[test]
    fn only_a_continuation_that_lost_its_session_requires_a_handoff() {
        let lost = ChatError::new(ChatErrorCode::ResumeNotFound, "Session not found", true);
        let other = ChatError::new(ChatErrorCode::DriverUnavailable, "Provider exited", true);
        let continuation = continuation_launch(None);
        assert!(requires_handoff(&continuation, Some(&lost)));
        assert!(!requires_handoff(&continuation, Some(&other)));
        assert!(!requires_handoff(&continuation, None));
        let retry = RunLaunch {
            attempt: RunAttempt {
                reason: AttemptReason::Retry,
                ..continuation.attempt.clone()
            },
            ..continuation
        };
        assert!(!requires_handoff(&retry, Some(&lost)));
    }

    #[test]
    fn only_handoffs_carry_a_handoff_reason() {
        for reason in [
            AttemptReason::Fresh,
            AttemptReason::Continuation,
            AttemptReason::Retry,
        ] {
            assert_eq!(reason.handoff_reason(), None, "{reason:?}");
        }
        for handoff in [
            HandoffReason::KeyChanged,
            HandoffReason::AuthorityRevoked,
            HandoffReason::NativeSessionLost,
        ] {
            let reason = AttemptReason::Handoff(handoff);
            assert_eq!(reason.as_str(), "handoff");
            assert_eq!(reason.handoff_reason(), Some(handoff));
        }
    }

    /// Asserts that `table` has `column` and that its stored definition names `value`.
    async fn assert_column_accepts(
        pool: &sqlx::SqlitePool,
        table: &str,
        column: &str,
        value: &str,
    ) {
        let check =
            format!("SELECT count(*) FROM pragma_table_info('{table}') WHERE name = '{column}'");
        let exists: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(check.as_str()))
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(exists, 1, "{table}.{column}");
        let sql: String =
            sqlx::query_scalar("SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = ?")
                .bind(table)
                .fetch_one(pool)
                .await
                .unwrap();
        assert!(
            sql.contains(&format!("'{value}'")),
            "{table}.{column} accepts {value}"
        );
    }

    #[tokio::test]
    async fn stored_attempt_values_match_the_schema_vocabulary() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        ganbaru_db::test_support::apply_migrated_template(&pool)
            .await
            .unwrap();
        for reason in [
            AttemptReason::Fresh,
            AttemptReason::Continuation,
            AttemptReason::Handoff(HandoffReason::KeyChanged),
            AttemptReason::Retry,
        ] {
            assert_column_accepts(&pool, "chat_agent_runs", "attempt_reason", reason.as_str())
                .await;
        }
        for handoff in [
            HandoffReason::KeyChanged,
            HandoffReason::AuthorityRevoked,
            HandoffReason::NativeSessionLost,
        ] {
            assert_column_accepts(&pool, "chat_agent_runs", "handoff_reason", handoff.as_str())
                .await;
        }
        for delivery in [ContextDelivery::Full, ContextDelivery::Delta] {
            assert_column_accepts(
                &pool,
                "chat_agent_runs",
                "context_delivery",
                delivery.as_str(),
            )
            .await;
        }
        for kind in [
            DeliveryKind::Package,
            DeliveryKind::Pointer,
            DeliveryKind::Steer,
            DeliveryKind::QueuedContinuation,
            DeliveryKind::Removal,
        ] {
            assert_column_accepts(
                &pool,
                "chat_agent_run_delivered_sources",
                "delivery_kind",
                kind.as_str(),
            )
            .await;
        }
    }
}
