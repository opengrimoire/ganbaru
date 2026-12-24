//! Provider session startup and serialized durable event ingestion.

use super::checkpoints::ensure_post_turn_checkpoint;
use super::live_authorization::LiveAuthorizationCache;
use super::persistence::ThreadRuntimeData;
use super::support::{PROVIDER_START_TIMEOUT, now_timestamp, operation_context};
use super::validation::validate_modes;
use crate::chat::authority_epoch::current_authority_epoch;
use crate::chat::ingestion::{ChatEventIngestor, TauriChatChangeEmitter, run_idle_flush};
use crate::chat::internal_mcp::{InternalMcpEndpoint, InternalMcpRegistry};
use crate::chat::internal_mcp_tools::{conditional_tool_names, pre_approved_tool_names};
use crate::chat::send_commands::SendChatTurnCommand;
use crate::chat::workspace::AuthorizedWorkingFolder;
use ganbaru_chat::agent_runs::AgentRunBinding;
use ganbaru_chat::repository::events::AppendCanonicalEventRequest;
use ganbaru_chat::runtime::ThreadRuntimeOwner;
use ganbaru_chat_contracts::events::{CanonicalEvent, CanonicalRuntimeEvent, ChangedFileSummary};
use ganbaru_chat_contracts::models::{
    ChatAgentRunId, ChatAuthorizationRevisionId, ChatError, ChatErrorCode, ChatResult,
    ChatThreadId, ChatTurnId, ChatWorkAssignmentId, ContinuationGroupId, ProviderInstanceConfig,
    ProviderInternalMcpConfig, ProviderOrganizationalScope, ProviderSessionSnapshot,
    ProviderSessionState, ResumeSessionRequest, StartSessionRequest, VerifiedWorkspaceContext,
};
use ganbaru_chat_providers::{
    DriverFuture, ProviderDriver, ProviderDriverFactory, ProviderDriverRegistry, ProviderEventSink,
};
use sqlx::{Row, SqlitePool};
use std::sync::Arc;
use std::time::Instant;
use tauri::Manager;
use tokio::sync::Mutex;

const MAX_PROVIDER_CHANGED_FILES: usize = 512;
const MAX_PROVIDER_CHANGED_FILE_PATH_BYTES: usize = 4_096;

/// The server name providers list the internal host tools under.
pub(super) const INTERNAL_MCP_SERVER_NAME: &str = "ganbaru-chat";

/// A provider process this send starts reaches the thread's internal MCP endpoint.
#[derive(Clone, Copy, Debug)]
pub(super) struct InternalMcpLaunch {
    /// The authorized target scope when the endpoint serves an organizational run, or `None`
    /// for a direct thread.
    pub(super) organizational_scope: Option<ProviderOrganizationalScope>,
}

impl InternalMcpLaunch {
    /// The provider configuration for an endpoint token issued to the process about to start.
    pub(super) fn config(self, endpoint: InternalMcpEndpoint) -> ProviderInternalMcpConfig {
        ProviderInternalMcpConfig {
            name: INTERNAL_MCP_SERVER_NAME.to_string(),
            url: endpoint.url,
            bearer_token: endpoint.bearer_token,
            organizational_authority: self.organizational_scope.is_some(),
            pre_approved_tools: if self.organizational_scope.is_some() {
                pre_approved_tool_names(INTERNAL_MCP_SERVER_NAME)
            } else {
                Vec::new()
            },
            conditional_tools: if self.organizational_scope.is_some() {
                conditional_tool_names(INTERNAL_MCP_SERVER_NAME)
            } else {
                Vec::new()
            },
            organizational_scope: self.organizational_scope,
        }
    }

    /// Rotates the running endpoint's token for a process about to start, which ends access
    /// for any earlier process of the thread.
    pub(super) async fn rotated_config(
        self,
        app: &tauri::AppHandle,
        thread_id: &ChatThreadId,
    ) -> ChatResult<ProviderInternalMcpConfig> {
        let endpoint = app
            .state::<InternalMcpRegistry>()
            .rotate_thread_token(thread_id)
            .await?;
        Ok(self.config(endpoint))
    }
}

pub(super) struct EnsureSessionContext<'a> {
    pub(super) app: &'a tauri::AppHandle,
    pub(super) pool: &'a SqlitePool,
    pub(super) owner: &'a Arc<ThreadRuntimeOwner>,
    pub(super) new_driver: Option<Box<dyn ProviderDriver>>,
    /// Its `internal_mcp` is set only when this send was issued a token; a process that starts
    /// without one rotates the endpoint token through the `internal_mcp` launch.
    pub(super) configuration: ProviderInstanceConfig,
    /// Set when the provider reaches the thread's internal MCP endpoint.
    pub(super) internal_mcp: Option<InternalMcpLaunch>,
    pub(super) workspace: &'a AuthorizedWorkingFolder,
    pub(super) thread_id: &'a ChatThreadId,
    pub(super) existing: Option<&'a ThreadRuntimeData>,
    pub(super) continuation_group_id: &'a ContinuationGroupId,
    pub(super) request: &'a SendChatTurnCommand,
    pub(super) authorization: Option<&'a AgentRunBinding>,
    /// Instructions the provider places at system level when the session opens.
    pub(super) developer_instructions: Option<&'a str>,
    /// Whether a resumed native session already received `developer_instructions`.
    pub(super) developer_instructions_delivered: bool,
}

pub(super) async fn ensure_session_with_executable_recovery(
    context: EnsureSessionContext<'_>,
) -> ChatResult<ProviderSessionSnapshot> {
    let EnsureSessionContext {
        app,
        pool,
        owner,
        new_driver,
        configuration,
        internal_mcp,
        workspace,
        thread_id,
        existing,
        continuation_group_id,
        request,
        authorization,
        developer_instructions,
        developer_instructions_delivered,
    } = context;
    let initial = ensure_session(EnsureSessionContext {
        app,
        pool,
        owner,
        new_driver,
        configuration,
        internal_mcp,
        workspace,
        thread_id,
        existing,
        continuation_group_id,
        request,
        authorization,
        developer_instructions,
        developer_instructions_delivered,
    })
    .await;
    let error = match initial {
        Ok(session) => return Ok(session),
        Err(error) if error.code == ChatErrorCode::ExecutableMissing => error,
        Err(error) => return Err(error),
    };
    let repaired_probe = crate::chat::settings_commands::chat_probe_provider(
        app.clone(),
        request.provider_instance_id.clone(),
    )
    .await;
    if !repaired_probe.as_ref().is_ok_and(|probe| {
        probe.state != ganbaru_chat_contracts::models::ProbeState::ExecutableMissing
    }) {
        return Err(error);
    }
    let repaired_provider =
        crate::chat::settings_commands::read_provider(app, &request.provider_instance_id)?;
    let mut repaired_configuration =
        crate::chat::settings::approved_runtime(app, &repaired_provider.configuration)?;
    // The repaired launch takes a rotated token in `ensure_session`.
    repaired_configuration.internal_mcp = None;
    let retry = ensure_session(EnsureSessionContext {
        app,
        pool,
        owner,
        new_driver: None,
        configuration: repaired_configuration,
        internal_mcp,
        workspace,
        thread_id,
        existing,
        continuation_group_id,
        request,
        authorization,
        developer_instructions,
        developer_instructions_delivered,
    })
    .await;
    if retry
        .as_ref()
        .is_err_and(|retry_error| retry_error.code == ChatErrorCode::ExecutableMissing)
    {
        let _ = crate::chat::settings_commands::chat_probe_provider(
            app.clone(),
            request.provider_instance_id.clone(),
        )
        .await;
    }
    retry
}

pub(super) async fn ensure_session(
    context: EnsureSessionContext<'_>,
) -> ChatResult<ProviderSessionSnapshot> {
    let EnsureSessionContext {
        app,
        pool,
        owner,
        new_driver,
        configuration,
        internal_mcp,
        workspace,
        thread_id,
        existing,
        continuation_group_id,
        request,
        authorization,
        developer_instructions,
        developer_instructions_delivered,
    } = context;
    let snapshot = owner.snapshot()?;
    if reuse_existing_session(snapshot.session_id.is_some(), snapshot.session_state())? {
        let session_id = snapshot.session_id.clone().ok_or_else(|| {
            ChatError::new(
                ChatErrorCode::InvalidStateTransition,
                "Chat provider session identity is unavailable",
                true,
            )
        })?;
        validate_modes(&snapshot.capabilities, request.modes)?;
        return Ok(ProviderSessionSnapshot {
            session_id,
            state: snapshot.session_state(),
            provider_thread_id: existing.and_then(|value| value.provider_thread_id.clone()),
            continuation_group_id: continuation_group_id.clone(),
            resume_cursor: existing.and_then(|value| value.resume_cursor.clone()),
            effective_modes: request.modes,
            capabilities: snapshot.capabilities,
            started_at: now_timestamp()?,
        });
    }
    let driver = match new_driver {
        Some(driver) => driver,
        None => {
            let mut configuration = configuration;
            if let Some(launch) = internal_mcp
                && configuration.internal_mcp.is_none()
            {
                configuration.internal_mcp = Some(launch.rotated_config(app, thread_id).await?);
            }
            ProviderDriverRegistry.create_driver(configuration)?
        }
    };
    validate_modes(&driver.capabilities(), request.modes)?;
    let verified = VerifiedWorkspaceContext {
        working_folder_id: workspace.working_folder_id.clone(),
        canonical_path: workspace
            .canonical_path
            .to_str()
            .ok_or_else(|| ChatError::validation("workspace", "Workspace path is not supported"))?
            .to_string(),
        repository_kind: workspace.repository_kind,
        repository_identity: workspace.repository_identity.clone(),
        project_configuration: workspace.project_configuration,
    };
    let native_workspace_authorized =
        request.working_folder_id.is_some() || request.scratch_generation_id.is_some();
    let checkpoint_enabled = request.working_folder_id.is_some();
    crate::chat::diagnostics_commands::prune_expired_diagnostics(pool).await?;
    let sink: Arc<dyn ProviderEventSink> = Arc::new(DurableChatEventSink::new(
        app.clone(),
        pool.clone(),
        Arc::new(TauriChatChangeEmitter::new(app.clone())),
        workspace.clone(),
        authorization.cloned(),
        native_workspace_authorized,
        checkpoint_enabled,
    ));
    match session_open_request(SessionOpenRequestInput {
        thread_id,
        workspace: verified,
        request,
        existing,
        continuation_group_id,
        developer_instructions,
        developer_instructions_delivered,
    })? {
        SessionOpenRequest::Resume(resume) => {
            owner
                .resume_session(
                    driver,
                    resume,
                    sink,
                    operation_context("resume-session", PROVIDER_START_TIMEOUT),
                )
                .await
        }
        SessionOpenRequest::Start(start) => {
            owner
                .start_session(
                    driver,
                    start,
                    sink,
                    operation_context("start-session", PROVIDER_START_TIMEOUT),
                )
                .await
        }
    }
}

/// Inputs of the provider request that opens a session for a thread.
pub(super) struct SessionOpenRequestInput<'a> {
    pub(super) thread_id: &'a ChatThreadId,
    pub(super) workspace: VerifiedWorkspaceContext,
    pub(super) request: &'a SendChatTurnCommand,
    pub(super) existing: Option<&'a ThreadRuntimeData>,
    pub(super) continuation_group_id: &'a ContinuationGroupId,
    pub(super) developer_instructions: Option<&'a str>,
    /// Whether a resumed native session already received `developer_instructions`.
    pub(super) developer_instructions_delivered: bool,
}

/// The provider request that opens a session, a resume or a fresh start.
#[derive(Debug)]
pub(super) enum SessionOpenRequest {
    Start(StartSessionRequest),
    Resume(ResumeSessionRequest),
}

/// Builds the request that opens a session for a thread.
///
/// A thread with native continuation data resumes it; a thread without a provider thread
/// starts fresh. Both requests carry the run's instructions, so a resumed session gets the
/// same system-level instructions as a fresh one.
///
/// # Errors
///
/// Returns `ResumeNotFound` when the thread names a provider thread but its resume cursor is
/// missing.
pub(super) fn session_open_request(
    input: SessionOpenRequestInput<'_>,
) -> ChatResult<SessionOpenRequest> {
    let SessionOpenRequestInput {
        thread_id,
        workspace,
        request,
        existing,
        continuation_group_id,
        developer_instructions,
        developer_instructions_delivered,
    } = input;
    let developer_instructions = developer_instructions.map(str::to_string);
    if let Some(existing) = existing {
        if let (Some(provider_thread_id), Some(resume_cursor)) = (
            existing.provider_thread_id.clone(),
            existing.resume_cursor.clone(),
        ) {
            return Ok(SessionOpenRequest::Resume(ResumeSessionRequest {
                thread_id: thread_id.clone(),
                workspace,
                provider_instance_id: request.provider_instance_id.clone(),
                provider_thread_id,
                continuation_group_id: continuation_group_id.clone(),
                resume_cursor,
                modes: request.modes,
                developer_instructions,
                developer_instructions_delivered,
            }));
        }
        if existing.provider_thread_id.is_some() {
            return Err(ChatError::new(
                ChatErrorCode::ResumeNotFound,
                "Native continuation data is missing. Start a fresh thread instead",
                true,
            ));
        }
    }
    Ok(SessionOpenRequest::Start(StartSessionRequest {
        thread_id: thread_id.clone(),
        workspace,
        provider_instance_id: request.provider_instance_id.clone(),
        modes: request.modes,
        model_id: request.model_id.clone(),
        model_options: request.model_options.clone(),
        developer_instructions,
    }))
}

pub(super) fn reuse_existing_session(
    has_session_id: bool,
    session_state: ProviderSessionState,
) -> ChatResult<bool> {
    if session_state == ProviderSessionState::Ready {
        if has_session_id {
            return Ok(true);
        }
        return Err(ChatError::new(
            ChatErrorCode::InvalidStateTransition,
            "Chat provider session identity is unavailable",
            true,
        ));
    }
    if matches!(
        session_state,
        ProviderSessionState::Stopped | ProviderSessionState::Failed
    ) {
        return Ok(false);
    }
    Err(ChatError::new(
        ChatErrorCode::InvalidStateTransition,
        "Chat provider session is not ready",
        true,
    ))
}

struct DurableChatEventSink {
    app: tauri::AppHandle,
    pool: SqlitePool,
    workspace: AuthorizedWorkingFolder,
    organizational: bool,
    native_workspace_authorized: bool,
    checkpoint_enabled: bool,
    ingestor: Arc<Mutex<ChatEventIngestor>>,
    /// Flushes held text deltas on a short interval; stopped when the sink is dropped.
    idle_flush: tauri::async_runtime::JoinHandle<()>,
    /// The last passing live authorization check, which later text deltas may reuse.
    live_check: std::sync::Mutex<LiveAuthorizationCache>,
}

impl DurableChatEventSink {
    fn new(
        app: tauri::AppHandle,
        pool: SqlitePool,
        emitter: Arc<dyn crate::chat::ingestion::ChatChangeEmitter>,
        workspace: AuthorizedWorkingFolder,
        authorization: Option<AgentRunBinding>,
        native_workspace_authorized: bool,
        checkpoint_enabled: bool,
    ) -> Self {
        let secrets = app
            .state::<crate::chat::secrets::ChatSecretRegistry>()
            .inner()
            .clone();
        let ingestor = Arc::new(Mutex::new(
            ChatEventIngestor::new(pool.clone(), emitter).with_secret_redactor(Arc::new(secrets)),
        ));
        let idle_flush = tauri::async_runtime::spawn(run_idle_flush(Arc::downgrade(&ingestor)));
        Self {
            app,
            ingestor,
            idle_flush,
            live_check: std::sync::Mutex::new(LiveAuthorizationCache::default()),
            pool,
            workspace,
            organizational: authorization.is_some(),
            native_workspace_authorized,
            checkpoint_enabled,
        }
    }

    /// Checks the live authority of an organizational run for `event`, reusing a recent passing
    /// check for a text delta of the same turn while no authority change happened on this
    /// device. A failed check or a settled turn forgets the pass.
    async fn check_live_authorization(&self, event: &CanonicalRuntimeEvent) -> ChatResult<()> {
        let epoch = current_authority_epoch(&self.app);
        let started_at = Instant::now();
        let turn_id = event.turn_id.as_ref();
        if self
            .lock_live_check()
            .may_reuse(epoch, turn_id, &event.event, started_at)
        {
            return Ok(());
        }
        let checked = require_live_authorization(&self.pool, &event.thread_id, turn_id).await;
        let mut cache = self.lock_live_check();
        if checked.is_ok() && !settles_turn(&event.event) {
            cache.record_pass(epoch, turn_id, started_at);
        } else {
            cache.clear();
        }
        checked
    }

    fn lock_live_check(&self) -> std::sync::MutexGuard<'_, LiveAuthorizationCache> {
        // The cache holds no invariant a panic could break, so a poisoned lock is still usable.
        self.live_check
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn settles_turn(event: &CanonicalEvent) -> bool {
    matches!(
        event,
        CanonicalEvent::TurnCompleted(_)
            | CanonicalEvent::TurnAborted(_)
            | CanonicalEvent::SessionExited(_)
    )
}

impl Drop for DurableChatEventSink {
    fn drop(&mut self) {
        self.idle_flush.abort();
    }
}

impl ProviderEventSink for DurableChatEventSink {
    fn emit<'a>(&'a self, mut event: CanonicalRuntimeEvent) -> DriverFuture<'a, ()> {
        Box::pin(async move {
            if self.organizational {
                if let Err(error) = self.check_live_authorization(&event).await {
                    self.app
                        .state::<crate::chat::internal_mcp::InternalMcpRegistry>()
                        .revoke_run_scope(&event.thread_id)
                        .await;
                    if error.code == ChatErrorCode::Permission {
                        stop_run_without_live_authority(
                            &self.app,
                            &self.pool,
                            &event.thread_id,
                            event.turn_id.as_ref(),
                        )
                        .await;
                    }
                    return Err(error);
                }
                if !self.native_workspace_authorized && event_changes_files(&event.event) {
                    return Err(ChatError::new(
                        ChatErrorCode::Permission,
                        "Conversation assignments cannot change workspace files",
                        false,
                    ));
                }
            }
            normalize_changed_file_paths(&mut event.event, &self.workspace.canonical_path);
            if !self.organizational {
                let closed_turn = match &event.event {
                    CanonicalEvent::TurnCompleted(_) | CanonicalEvent::TurnAborted(_) => {
                        Some(event.turn_id.as_ref())
                    }
                    CanonicalEvent::SessionExited(_) => Some(None),
                    _ => None,
                };
                if let Some(turn_id) = closed_turn {
                    self.app
                        .state::<crate::chat::internal_mcp::InternalMcpRegistry>()
                        .end_direct_turn(&event.thread_id, turn_id)
                        .await;
                }
            }
            let settled_turn = matches!(
                &event.event,
                CanonicalEvent::TurnCompleted(_) | CanonicalEvent::TurnAborted(_)
            )
            .then(|| (event.thread_id.clone(), event.turn_id.clone()))
            .and_then(|(thread_id, turn_id)| turn_id.map(|turn_id| (thread_id, turn_id)));
            if let Some((thread_id, turn_id)) =
                settled_turn.as_ref().filter(|_| self.checkpoint_enabled)
            {
                let checkpoint_files = match now_timestamp() {
                    Ok(settled_at) => {
                        ensure_post_turn_checkpoint(
                            &self.pool,
                            &self.workspace,
                            thread_id,
                            turn_id,
                            &settled_at,
                        )
                        .await
                    }
                    Err(_) => None,
                };
                if let (CanonicalEvent::TurnCompleted(completed), Some(files)) =
                    (&mut event.event, checkpoint_files)
                {
                    merge_checkpoint_changed_files(&mut completed.changed_files, files);
                }
            }
            let stopped_thread = matches!(&event.event, CanonicalEvent::SessionExited(_))
                .then(|| event.thread_id.clone());
            let completed_organizational_turn = (self.organizational
                && matches!(&event.event, CanonicalEvent::TurnCompleted(_)))
            .then(|| event.turn_id.clone())
            .flatten();
            let opened_request = match &event.event {
                CanonicalEvent::RequestOpened(opened) if self.organizational => Some((
                    event.thread_id.clone(),
                    opened.request_id.as_str().to_string(),
                )),
                _ => None,
            };
            let provider_activity = crate::chat::settings::ProviderActivity::of(&event);
            let ingestion: ChatResult<()> = async {
                let diagnostic_expires_at =
                    crate::chat::diagnostics_commands::attach_opt_in_diagnostic(
                        &self.app, &mut event,
                    )?;
                self.ingestor
                    .lock()
                    .await
                    .ingest(AppendCanonicalEventRequest {
                        runtime: event,
                        ingested_at: now_timestamp()?,
                        diagnostic_expires_at,
                    })
                    .await
            }
            .await;
            if let Some(activity) = provider_activity.filter(|_| ingestion.is_ok()) {
                if let Ok(observed_at) = now_timestamp() {
                    crate::chat::settings::record_provider_activity(
                        &self.app,
                        activity,
                        observed_at,
                    );
                }
            }
            if let Some((thread_id, request_id)) = opened_request.filter(|_| ingestion.is_ok()) {
                // A request a live remembered approval matches is answered for the person once
                // it is persisted; anything else leaves it waiting for them.
                super::remembered_approvals::spawn_remembered_resolution(
                    &self.app, &self.pool, thread_id, request_id,
                );
            }
            let settled_thread = settled_turn
                .as_ref()
                .map(|(thread_id, _)| thread_id)
                .or(stopped_thread.as_ref());
            if let Some(thread_id) =
                settled_thread.filter(|_| self.organizational && ingestion.is_ok())
            {
                crate::chat::organization::deliver_delegation_outcomes_of_thread(
                    &self.app, &self.pool, thread_id,
                );
                crate::chat::organization::resume_answered_work_of_thread(
                    &self.app, &self.pool, thread_id,
                );
                crate::chat::secrets::spawn_sweep(&self.app, &self.pool);
            }
            if let Some((thread_id, turn_id)) = settled_turn {
                self.app
                    .state::<crate::chat::workspace::mutation::ChatWorkspaceMutationRegistry>()
                    .finish_provider_turn(&thread_id, &turn_id);
            }
            if let Some(thread_id) = stopped_thread {
                self.app
                    .state::<crate::chat::workspace::mutation::ChatWorkspaceMutationRegistry>()
                    .finish_thread(&thread_id);
            }
            if let Some(turn_id) = completed_organizational_turn.filter(|_| ingestion.is_ok()) {
                // The ingested completion settled the assignment, so replies queued behind the
                // turn can continue it now.
                crate::chat::organization::continue_queued_replies_after_turn(&self.app, &turn_id);
                // Push requests the turn asked push now when a standing approval or a full
                // access turn lets them, through the checks a person's confirmation runs.
                crate::chat::organization::push_standing_requests_after_turn(&self.app, &turn_id);
            }
            ingestion
        })
    }

    fn flush(&self) -> DriverFuture<'_, ()> {
        Box::pin(async move { self.ingestor.lock().await.flush().await })
    }
}

/// Revokes the authorization of a run that failed its live check and stops the provider.
///
/// The drain runs in the background because stopping the provider shuts down the router
/// that is delivering this event. A database failure leaves the run to the next event.
async fn stop_run_without_live_authority(
    app: &tauri::AppHandle,
    pool: &SqlitePool,
    thread_id: &ChatThreadId,
    turn_id: Option<&ChatTurnId>,
) {
    let selector = crate::chat::revocation::ActiveRunSelector::ProviderTurn { thread_id, turn_id };
    match crate::chat::revocation::revoke_active_run_authorizations(
        pool,
        selector,
        "Organizational run authority was lost",
    )
    .await
    {
        Ok(true) => {
            let app = app.clone();
            let pool = pool.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(error) =
                    crate::chat::revocation::drain_access_revocation_jobs(&app, &pool).await
                {
                    eprintln!(
                        "Chat revocation after a failed live check failed with code {:?}",
                        error.code
                    );
                }
            });
        }
        Ok(false) => {}
        Err(error) => eprintln!(
            "Chat run revocation after a failed live check failed with code {:?}",
            error.code
        ),
    }
}

fn event_changes_files(event: &CanonicalEvent) -> bool {
    match event {
        CanonicalEvent::DiffUpdated(event) => !event.files.is_empty(),
        CanonicalEvent::TurnCompleted(event) => !event.changed_files.is_empty(),
        _ => false,
    }
}

pub(super) async fn require_live_authorization(
    pool: &SqlitePool,
    thread_id: &ChatThreadId,
    turn_id: Option<&ChatTurnId>,
) -> ChatResult<()> {
    let active = sqlx::query(
        "SELECT run.id, run.assignment_id, run.project_id, run.working_folder_id,
                run.execution_environment_id, run.scratch_generation_id,
                run.authorization_revision_id, run.authorization_scope_digest, run.run_ordinal
         FROM chat_agent_runs run
         JOIN chat_assignment_authorization_revisions authorization
           ON authorization.id = run.authorization_revision_id
          AND authorization.assignment_id = run.assignment_id
          AND authorization.scope_digest = run.authorization_scope_digest
         JOIN chat_work_assignments assignment ON assignment.id = run.assignment_id
         JOIN projects project ON project.id = run.project_id AND project.status != 'archived'
         JOIN chat_conversation_memberships membership
           ON membership.conversation_id = authorization.destination_conversation_id
          AND membership.participant_id = assignment.agent_id
          AND membership.removed_at IS NULL
         JOIN chat_agent_channel_memberships channel_access
           ON channel_access.conversation_id = membership.conversation_id
          AND channel_access.agent_id = membership.participant_id
          AND channel_access.removed_at IS NULL
         WHERE run.provider_thread_id = ?
           AND (? IS NULL OR run.provider_turn_id = ?)
           AND run.state IN ('starting', 'working', 'waiting')
           AND authorization.decision_state = 'allowed'
           AND authorization.revoked_at IS NULL
         ORDER BY run.created_at DESC, run.id DESC
         LIMIT 1",
    )
    .bind(thread_id.as_str())
    .bind(turn_id.map(ChatTurnId::as_str))
    .bind(turn_id.map(ChatTurnId::as_str))
    .fetch_optional(pool)
    .await
    .map_err(|_| live_authorization_unavailable_error())?;
    let active = active.ok_or_else(live_authorization_error)?;
    let binding = AgentRunBinding {
        run_id: ChatAgentRunId::new(
            active
                .try_get::<String, _>("id")
                .map_err(|_| live_authorization_error())?,
        )
        .map_err(|_| live_authorization_error())?,
        assignment_id: ChatWorkAssignmentId::new(
            active
                .try_get::<String, _>("assignment_id")
                .map_err(|_| live_authorization_error())?,
        )
        .map_err(|_| live_authorization_error())?,
        project_id: active
            .try_get("project_id")
            .map_err(|_| live_authorization_error())?,
        authorization_revision_id: ChatAuthorizationRevisionId::new(
            active
                .try_get::<String, _>("authorization_revision_id")
                .map_err(|_| live_authorization_error())?,
        )
        .map_err(|_| live_authorization_error())?,
        authorization_scope_digest: active
            .try_get("authorization_scope_digest")
            .map_err(|_| live_authorization_error())?,
        working_folder_id: active
            .try_get("working_folder_id")
            .map_err(|_| live_authorization_error())?,
        scratch_generation_id: active
            .try_get("scratch_generation_id")
            .map_err(|_| live_authorization_error())?,
        execution_environment_id: active
            .try_get("execution_environment_id")
            .map_err(|_| live_authorization_error())?,
        run_ordinal: u64::try_from(
            active
                .try_get::<i64, _>("run_ordinal")
                .map_err(|_| live_authorization_error())?,
        )
        .map_err(|_| live_authorization_error())?,
    };
    let scope = super::coordinator::load_internal_mcp_scope(pool, thread_id, &binding).await?;
    crate::chat::internal_mcp_tools::verify_publication_scope(pool, thread_id, &scope).await
}

fn live_authorization_error() -> ChatError {
    ChatError::new(
        ChatErrorCode::Permission,
        "The organizational run authorization is no longer active",
        false,
    )
}

fn live_authorization_unavailable_error() -> ChatError {
    ChatError::new(
        ChatErrorCode::Persistence,
        "The organizational run authorization could not be checked",
        true,
    )
}

/// Adds the files a post-turn checkpoint observed to the provider's report.
///
/// The checkpoint diff comes first and wins for a path both name, so a provider can
/// neither hide a change by omitting it nor crowd it out with reported paths.
pub(super) fn merge_checkpoint_changed_files(
    reported: &mut Vec<ChangedFileSummary>,
    observed: Vec<ChangedFileSummary>,
) {
    let mut merged = observed;
    merged.truncate(MAX_PROVIDER_CHANGED_FILES);
    for file in std::mem::take(reported) {
        if merged.len() >= MAX_PROVIDER_CHANGED_FILES {
            break;
        }
        if !merged
            .iter()
            .any(|candidate| candidate.relative_path == file.relative_path)
        {
            merged.push(file);
        }
    }
    *reported = merged;
}

pub(super) fn normalize_changed_file_paths(
    event: &mut CanonicalEvent,
    workspace: &std::path::Path,
) {
    let files = match event {
        CanonicalEvent::DiffUpdated(event) => &mut event.files,
        CanonicalEvent::TurnCompleted(event) => &mut event.changed_files,
        _ => return,
    };
    let mut normalized: Vec<ChangedFileSummary> = Vec::with_capacity(files.len());
    for mut file in std::mem::take(files)
        .into_iter()
        .take(MAX_PROVIDER_CHANGED_FILES)
    {
        let Some(relative_path) = workspace_relative_provider_path(workspace, &file.relative_path)
        else {
            continue;
        };
        file.relative_path = relative_path;
        file.previous_relative_path = file
            .previous_relative_path
            .as_deref()
            .and_then(|path| workspace_relative_provider_path(workspace, path));
        if let Some(index) = normalized
            .iter()
            .position(|candidate| candidate.relative_path == file.relative_path)
        {
            normalized[index] = file;
        } else {
            normalized.push(file);
        }
    }
    *files = normalized;
}

fn workspace_relative_provider_path(
    workspace: &std::path::Path,
    provider_path: &str,
) -> Option<String> {
    if provider_path.is_empty()
        || provider_path.len() > MAX_PROVIDER_CHANGED_FILE_PATH_BYTES
        || provider_path.contains('\0')
        || (cfg!(not(windows)) && provider_path.contains('\\'))
        || is_windows_absolute_provider_path(provider_path)
        || provider_path.chars().any(char::is_control)
    {
        return None;
    }
    let path = std::path::Path::new(provider_path);
    let relative = if path.is_absolute() {
        path.strip_prefix(workspace).ok()?
    } else {
        path
    };
    let mut components = Vec::new();
    for component in relative.components() {
        let std::path::Component::Normal(component) = component else {
            return None;
        };
        components.push(component.to_str()?);
    }
    (!components.is_empty()).then(|| components.join("/"))
}

fn is_windows_absolute_provider_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes
        .first()
        .is_some_and(|value| value.is_ascii_alphabetic())
        && bytes.get(1) == Some(&b':')
        && bytes
            .get(2)
            .is_some_and(|separator| matches!(*separator, b'/' | b'\\'))
}
