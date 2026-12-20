//! Operations of the ACP provider driver.

use super::driver::*;
use super::interactions::{
    PendingAcpRequestKind, resolve_approval_result, resolve_question_result,
};
use super::profile::*;
use super::prompts::{PromptRun, spawn_prompt};
use super::protocol::*;
use super::session::*;
use super::transport::AcpRpcClient;
use crate::events::*;
use crate::models::*;
use crate::registry::refused_version;
use crate::{
    DriverFuture, DriverOperationContext, ProviderAuthoritySupport, ProviderDriver,
    ProviderEventSink,
};
use base64::{Engine as _, engine::general_purpose};
use ganbaru_chat_contracts::model_recommendation::recommended_model_id;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

const MAX_PROMPT_BYTES: usize = 4 * 1024 * 1024;
const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
const MAX_TEXT_ATTACHMENT_BYTES: usize = 2 * 1024 * 1024;
/// How long a steering prompt waits for the agent to take or refuse it. An agent that says
/// neither has queued the prompt.
const STEER_ANSWER_TIMEOUT: Duration = Duration::from_secs(5);

/// Sends a message for the running turn through the vendor request `method`.
///
/// The agent answers `injected` when the turn takes the message. Any other outcome means that
/// no turn runs, and the request never starts one.
async fn steer_by_request(
    provider_name: &str,
    client: &AcpRpcClient,
    method: &str,
    params: Value,
    command_id: &str,
    context: &DriverOperationContext,
) -> ChatResult<DriverOperationReceipt> {
    let result = client
        .request(method, params, context)
        .await
        .map_err(|error| error.to_chat_error("steering"))?;
    match result.get("outcome").and_then(Value::as_str) {
        Some("injected") => Ok(operation_receipt(
            command_id,
            &format!("{provider_name} steering message accepted"),
        )),
        Some(_) => Err(ChatError::invalid_transition(format!(
            "{provider_name} has no active turn to steer"
        ))),
        None => Err(protocol_error("steering response")),
    }
}

impl ProviderDriver for AcpProviderDriver {
    fn metadata(&self) -> ProviderFamilyMetadataRead {
        self.profile.family.metadata()
    }

    fn project_configuration_paths(&self) -> &'static [ProviderConfigurationPath] {
        self.profile.project_paths
    }

    fn project_configuration_restriction(&self) -> ProjectConfigurationRestriction {
        self.profile.project_restriction
    }

    fn instance_configuration(&self) -> &ProviderInstanceConfig {
        &self.configuration
    }

    fn cli_command(&self, arguments: &[&str]) -> ChatResult<crate::ProviderCliCommand> {
        if self.profile.family.updates.is_none() {
            return Err(ChatError::unsupported(
                "Generic ACP agents run no maintenance commands",
            ));
        }
        let environment =
            super::executable::process_environment_for(&self.configuration, self.profile)?;
        let executable =
            super::executable::resolve_executable(&self.configuration.executable, &environment)?;
        Ok(crate::ProviderCliCommand::new(
            executable,
            &[],
            arguments,
            environment,
        ))
    }

    fn capabilities(&self) -> ProviderCapabilities {
        potential_capabilities_for(self.profile)
    }

    fn session_process_id(&self) -> Option<u32> {
        self.live.as_ref()?.connection.process_id()
    }

    /// Boundaries any ACP agent can hold; a probe narrows `internal_host_tools` to the agent's
    /// HTTP MCP support.
    fn authority_support(&self) -> ProviderAuthoritySupport {
        super::conversation::CONVERSATION_AUTHORITY
    }

    fn cached_model_catalog(&self) -> Option<ProviderModelCatalog> {
        self.cached_models.clone()
    }

    fn prompt_catalog(&self) -> ChatResult<Vec<ChatPromptCatalogEntry>> {
        let Some(live) = self.live.as_ref() else {
            return Ok(Vec::new());
        };
        let state = live.route.lock().map_err(|_| driver_state_error())?;
        Ok(state
            .available_commands
            .iter()
            .map(|command| ChatPromptCatalogEntry {
                value: format!("/{}", command.name),
                label: command.name.clone(),
                description: Some(command.description.clone()).filter(|value| !value.is_empty()),
                argument_hint: command.argument_hint.clone(),
                kind: "command".to_string(),
                source: "provider".to_string(),
                stale: false,
            })
            .collect())
    }

    fn probe<'a>(
        &'a mut self,
        context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, ProviderProbeResult> {
        Box::pin(async move {
            let checked_at = now_utc()?;
            let outcome = self
                .probe_initialize(context)
                .await
                .and_then(|(initialize, about)| {
                    select_auth_method(self.profile, self.auth_preference(), &initialize)?;
                    Ok((initialize, about))
                });
            match outcome {
                Ok((initialize, about)) => {
                    let version_admission = self.profile.admit_version(&about.version)?;
                    let capabilities =
                        negotiated_capabilities_for(self.profile, &initialize, None, self.observed);
                    // Publication is classified only by the push request host tool, which needs
                    // the internal MCP endpoint.
                    let accepts_http_mcp = initialize.agent_capabilities.accepts_http_mcp();
                    let base = self.authority_support();
                    let authority_support = ProviderAuthoritySupport {
                        internal_host_tools: accepts_http_mcp,
                        classified_publish: base.classified_publish && accepts_http_mcp,
                        ..base
                    };
                    Ok(ProviderProbeResult {
                        instance_id: self.configuration.instance_id.clone(),
                        state: ProbeState::Healthy,
                        version: Some(about.version).filter(|version| !version.is_empty()),
                        negotiated_protocol_version: Some(initialize.protocol_version.to_string()),
                        account_label: about.account_label,
                        auth_source: self.auth_source(),
                        account_plan: self.account_plan(),
                        capabilities,
                        authority_support,
                        checked_at,
                        detail: None,
                        version_admission,
                        agent_minimum_version: None,
                        update_command: None,
                        usage_limits: None,
                    })
                }
                Err(error) if context.is_cancelled() => Err(error),
                Err(error) => {
                    let refusal = refused_version(&error);
                    let update_command = refusal.as_ref().and_then(|(_, version)| {
                        let older_line = self.profile.family.updates?.older_line?;
                        older_line(version).map(str::to_string)
                    });
                    Ok(ProviderProbeResult {
                        instance_id: self.configuration.instance_id.clone(),
                        state: probe_state(error.code),
                        version: refusal.as_ref().map(|(_, version)| version.clone()),
                        negotiated_protocol_version: None,
                        account_label: None,
                        auth_source: self.auth_source(),
                        account_plan: None,
                        capabilities: potential_capabilities_for(self.profile),
                        authority_support: self.authority_support(),
                        checked_at,
                        detail: Some(probe_detail(self.profile, &error)),
                        version_admission: refusal.map(|(admission, _)| admission),
                        agent_minimum_version: None,
                        update_command,
                        usage_limits: None,
                    })
                }
            }
        })
    }

    fn discover_models<'a>(
        &'a mut self,
        context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, ProviderModelCatalog> {
        Box::pin(async move {
            let (started, _) = self.probe_snapshot(context).await?;
            let catalog = ProviderModelCatalog {
                instance_id: self.configuration.instance_id.clone(),
                recommended_model_id: recommended_model_id(
                    self.profile.family.native_company,
                    &started.models,
                ),
                models: started.models,
                source: ModelCatalogSource::Provider,
                discovered_at: now_utc()?,
                stale: false,
            };
            self.cached_models = Some(catalog.clone());
            Ok(catalog)
        })
    }

    fn derive_continuation_group<'a>(
        &'a mut self,
        request: ContinuationGroupRequest,
        _context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, ContinuationGroupId> {
        Box::pin(async move {
            if request.provider_instance_id != self.configuration.instance_id {
                return Err(ChatError::new(
                    ChatErrorCode::Conflict,
                    format!(
                        "{} provider instance does not match continuation request",
                        self.profile.family.display_name
                    ),
                    false,
                ));
            }
            (self.profile.program.continuation_group)(
                &self.configuration,
                &self.settings,
                request.account_identity.as_deref(),
            )
        })
    }

    fn start_session<'a>(
        &'a mut self,
        request: StartSessionRequest,
        sink: Arc<dyn ProviderEventSink>,
        context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, ProviderSessionSnapshot> {
        Box::pin(async move {
            self.open_session(AcpSessionInput::Fresh(request), sink, context)
                .await
        })
    }

    fn resume_session<'a>(
        &'a mut self,
        request: ResumeSessionRequest,
        sink: Arc<dyn ProviderEventSink>,
        context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, ProviderSessionSnapshot> {
        Box::pin(async move {
            self.open_session(AcpSessionInput::Resume(request), sink, context)
                .await
        })
    }

    fn send_turn<'a>(
        &'a mut self,
        request: SendTurnRequest,
        context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, TurnDispatchReceipt> {
        Box::pin(async move {
            let profile = self.profile;
            let provider_name = profile.family.display_name;
            let (delivered, workspace) = {
                let live = self.live_mut(&request.session_id)?;
                let delivered = *live
                    .delivered_instructions
                    .lock()
                    .map_err(|_| driver_state_error())?;
                let workspace = live
                    .route
                    .lock()
                    .map_err(|_| driver_state_error())?
                    .workspace
                    .clone();
                (delivered, workspace)
            };
            let AcpPrompt {
                content: prompt,
                instructions: sent_instructions,
            } = build_prompt(&request, profile, &workspace, delivered).await?;
            let purpose = self.session_purpose()?;
            let live = self.live_mut(&request.session_id)?;
            live.prompt_tasks.retain(|task| !task.is_finished());
            if !live.prompt_tasks.is_empty() {
                return Err(ChatError::new(
                    ChatErrorCode::Busy,
                    format!("{provider_name} already has an active prompt"),
                    true,
                ));
            }
            if request
                .attachments
                .iter()
                .any(|attachment| attachment.kind == "image")
                && !live.capabilities.supports(ProviderCapability::Images)
            {
                return Err(ChatError::unsupported(format!(
                    "{provider_name} did not advertise ACP image prompts"
                )));
            }
            let mut setup = live.setup.lock().map_err(|_| driver_state_error())?.clone();
            let provider_thread_id = {
                let state = live.route.lock().map_err(|_| driver_state_error())?;
                // The agent can change its own mode and options during a turn, for example
                // through one of its commands.
                setup.config_options = state.config_options.clone();
                if let (Some(modes), Some(mode)) = (&mut setup.modes, &state.current_mode_id) {
                    modes.current_mode_id.clone_from(mode);
                }
                state.provider_thread_id.clone()
            };
            apply_provider_configuration(
                profile,
                &live.connection.client(),
                &provider_thread_id,
                &mut setup,
                AcpRequestedConfiguration {
                    purpose,
                    modes: request.modes,
                    model_id: request.model_id.as_ref(),
                    model_options: &request.model_options,
                },
                context,
            )
            .await?;
            *live.setup.lock().map_err(|_| driver_state_error())? = setup.clone();
            let provider_turn_id = ProviderTurnId::new(format!(
                "{}-{}",
                profile.family.id,
                request.turn_id.as_str()
            ))
            .map_err(|_| protocol_error("turn ID"))?;
            let (started_event, number) = {
                let mut state = live.route.lock().map_err(|_| driver_state_error())?;
                if state.active_turn_id.is_some() {
                    return Err(ChatError::new(
                        ChatErrorCode::Busy,
                        format!("{provider_name} already has an active turn"),
                        true,
                    ));
                }
                state.active_turn_id = Some(request.turn_id.clone());
                state.modes = request.modes;
                state.model_id = request.model_id.clone();
                state.config_options = setup.config_options;
                state.current_mode_id = setup.modes.map(|modes| modes.current_mode_id);
                let number = state.prompts.open();
                let event = live.normalizer.external_event(
                    &state,
                    "session/prompt/started",
                    None,
                    CanonicalEvent::TurnStarted(TurnStartedEvent {
                        provider_turn_id: Some(provider_turn_id.clone()),
                        state: ChatTurnState::Active,
                        modes: request.modes,
                        model_id: request.model_id.clone(),
                        model_options: request.model_options.clone(),
                    }),
                )?;
                (event, number)
            };
            live.sink.emit(started_event).await?;
            let task = spawn_prompt(
                live,
                profile,
                context,
                PromptRun {
                    number,
                    content: prompt,
                    instructions: sent_instructions,
                    refused: None,
                },
            )?;
            live.prompt_tasks.push(task);
            Ok(TurnDispatchReceipt {
                turn_id: request.turn_id,
                state: ChatTurnState::Active,
                provider_turn_id: Some(provider_turn_id),
                accepted_at: now_utc()?,
                sandbox_network_access: None,
            })
        })
    }

    /// Adds a message to the running turn, through the family's own request or as another
    /// prompt. The agent answers the earlier prompt when it takes the new one, which then owns
    /// the turn.
    fn steer_turn<'a>(
        &'a mut self,
        request: SteerTurnRequest,
        context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, DriverOperationReceipt> {
        Box::pin(async move {
            let profile = self.profile;
            let provider_name = profile.family.display_name;
            let steering = profile.session.steering;
            if !steering.is_supported() {
                return Err(ChatError::unsupported(format!(
                    "{provider_name} steering is not declared"
                )));
            }
            if request.prompt.trim().is_empty()
                || request.prompt.len() > MAX_PROMPT_BYTES
                || request.prompt.contains('\0')
            {
                return Err(ChatError::validation(
                    "prompt",
                    format!("{provider_name} steering text is invalid"),
                ));
            }
            let live = self.live_mut(&request.session_id)?;
            // The agent takes no prompt while it waits for an answer.
            if !live
                .pending
                .lock()
                .map_err(|_| driver_state_error())?
                .is_empty()
            {
                return Err(ChatError::new(
                    ChatErrorCode::Busy,
                    format!("{provider_name} waits for an answer before it takes a message"),
                    true,
                ));
            }
            let steered = {
                let mut state = live.route.lock().map_err(|_| driver_state_error())?;
                if state.active_turn_id.as_ref() != Some(&request.turn_id) {
                    return Err(ChatError::invalid_transition(format!(
                        "{provider_name} has no active turn to steer"
                    )));
                }
                match steering {
                    AcpSteering::Request(method) => Err((
                        method,
                        json!({
                            "sessionId": state.provider_thread_id,
                            "prompt": [{ "type": "text", "text": request.prompt }],
                        }),
                    )),
                    AcpSteering::NextPrompt | AcpSteering::None => Ok(state.prompts.open()),
                }
            };
            let number = match steered {
                Ok(number) => number,
                Err((method, params)) => {
                    let client = live.connection.client();
                    return steer_by_request(
                        provider_name,
                        &client,
                        method,
                        params,
                        request.command.client_command_id.as_str(),
                        context,
                    )
                    .await;
                }
            };
            let (refused, mut refusal) = tokio::sync::oneshot::channel();
            let task = spawn_prompt(
                live,
                profile,
                context,
                PromptRun {
                    number,
                    content: vec![json!({ "type": "text", "text": request.prompt })],
                    instructions: None,
                    refused: Some(refused),
                },
            )?;
            live.prompt_tasks.retain(|task| !task.is_finished());
            live.prompt_tasks.push(task);
            let earlier = live.prompt_tasks.len() - 1;
            let taken = async {
                for task in &mut live.prompt_tasks[..earlier] {
                    let _ = task.await;
                }
            };
            let refusal = tokio::select! {
                biased;
                refusal = &mut refusal => refusal.ok(),
                () = taken => None,
                () = tokio::time::sleep(STEER_ANSWER_TIMEOUT) => None,
            };
            live.prompt_tasks.retain(|task| !task.is_finished());
            match refusal {
                Some(error) => Err(error),
                None => Ok(operation_receipt(
                    request.command.client_command_id.as_str(),
                    &format!("{provider_name} steering message accepted"),
                )),
            }
        })
    }

    fn interrupt_turn<'a>(
        &'a mut self,
        request: InterruptTurnRequest,
        _context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, DriverOperationReceipt> {
        Box::pin(async move {
            let provider_name = self.profile.family.display_name;
            let live = self.live_mut(&request.session_id)?;
            let provider_thread_id = {
                let state = live.route.lock().map_err(|_| driver_state_error())?;
                match state.active_turn_id.as_ref() {
                    Some(active) if active == &request.turn_id => {}
                    Some(_) => {
                        return Err(ChatError::new(
                            ChatErrorCode::Conflict,
                            format!("{provider_name} cancellation does not match the active turn"),
                            false,
                        ));
                    }
                    None => {
                        return Ok(operation_receipt(
                            request.command.client_command_id.as_str(),
                            &format!("{provider_name} turn was already settled"),
                        ));
                    }
                }
                state.provider_thread_id.clone()
            };
            live.connection
                .client()
                .notify("session/cancel", json!({ "sessionId": provider_thread_id }))
                .await
                .map_err(|error| error.to_chat_error("turn cancellation"))?;
            Ok(operation_receipt(
                request.command.client_command_id.as_str(),
                &format!("{provider_name} turn cancellation requested"),
            ))
        })
    }

    fn resolve_approval<'a>(
        &'a mut self,
        request: ResolveApprovalRequest,
        _context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, DriverOperationReceipt> {
        Box::pin(async move {
            let provider_name = self.profile.family.display_name;
            let live = self.live_mut(&request.session_id)?;
            let pending = take_pending(&live.pending, &request.provider_request_id)?;
            if !matches!(&pending.kind, PendingAcpRequestKind::Approval { .. }) {
                restore_pending(&live.pending, request.provider_request_id.clone(), pending);
                return Err(ChatError::new(
                    ChatErrorCode::Conflict,
                    format!("{provider_name} request is not an approval"),
                    false,
                ));
            }
            let result = match resolve_approval_result(&pending, &request.decision) {
                Ok(result) => result,
                Err(error) => {
                    restore_pending(&live.pending, request.provider_request_id.clone(), pending);
                    return Err(error);
                }
            };
            if let Err(error) = live
                .connection
                .client()
                .respond(pending.rpc_id.clone(), result)
                .await
            {
                restore_pending(&live.pending, request.provider_request_id.clone(), pending);
                return Err(error.to_chat_error("permission response"));
            }
            if request.decision.kind == ApprovalDecisionKind::Cancel {
                let provider_thread_id = live
                    .route
                    .lock()
                    .map_err(|_| driver_state_error())?
                    .provider_thread_id
                    .clone();
                let _ = live
                    .connection
                    .client()
                    .notify("session/cancel", json!({ "sessionId": provider_thread_id }))
                    .await;
            }
            let event = {
                let state = live.route.lock().map_err(|_| driver_state_error())?;
                live.normalizer.external_event(
                    &state,
                    "session/request_permission/resolved",
                    Some(request.provider_request_id.clone()),
                    CanonicalEvent::RequestResolved(RequestResolvedEvent {
                        request_id: request.provider_request_id.clone(),
                        state: RequestResolutionState::Resolved,
                        decision: Some(request.decision.clone()),
                    }),
                )?
            };
            live.sink.emit(event).await?;
            Ok(operation_receipt(
                request.command.client_command_id.as_str(),
                &format!("{provider_name} approval response accepted"),
            ))
        })
    }

    fn resolve_user_input<'a>(
        &'a mut self,
        request: ResolveUserInputRequest,
        _context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, DriverOperationReceipt> {
        Box::pin(async move {
            let provider_name = self.profile.family.display_name;
            let live = self.live_mut(&request.session_id)?;
            let pending = take_pending(&live.pending, &request.provider_request_id)?;
            if !matches!(&pending.kind, PendingAcpRequestKind::UserInput { .. }) {
                restore_pending(&live.pending, request.provider_request_id.clone(), pending);
                return Err(ChatError::new(
                    ChatErrorCode::Conflict,
                    format!("{provider_name} request is not structured input"),
                    false,
                ));
            }
            let result = match resolve_question_result(&pending, &request.answers) {
                Ok(result) => result,
                Err(error) => {
                    restore_pending(&live.pending, request.provider_request_id.clone(), pending);
                    return Err(error);
                }
            };
            if let Err(error) = live
                .connection
                .client()
                .respond(pending.rpc_id.clone(), result)
                .await
            {
                restore_pending(&live.pending, request.provider_request_id.clone(), pending);
                return Err(error.to_chat_error("structured question response"));
            }
            let event = {
                let state = live.route.lock().map_err(|_| driver_state_error())?;
                live.normalizer.external_event(
                    &state,
                    "acp/question/resolved",
                    Some(request.provider_request_id.clone()),
                    CanonicalEvent::UserInputResolved(UserInputResolvedEvent {
                        request_id: request.provider_request_id.clone(),
                        state: RequestResolutionState::Resolved,
                        answers: request.answers.clone(),
                    }),
                )?
            };
            live.sink.emit(event).await?;
            Ok(operation_receipt(
                request.command.client_command_id.as_str(),
                &format!("{provider_name} structured answer accepted"),
            ))
        })
    }

    fn rollback<'a>(
        &'a mut self,
        _request: RollbackRequest,
        _context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, DriverOperationReceipt> {
        let provider_name = self.profile.family.display_name;
        Box::pin(async move {
            Err(ChatError::unsupported(format!(
                "{provider_name} rollback is not supported"
            )))
        })
    }

    fn read_history<'a>(
        &'a mut self,
        _request: ReadHistoryRequest,
        _context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, ProviderHistoryPage> {
        let provider_name = self.profile.family.display_name;
        Box::pin(async move {
            Err(ChatError::unsupported(format!(
                "{provider_name} ACP replays history only during session loading"
            )))
        })
    }

    fn stop_session<'a>(
        &'a mut self,
        request: StopSessionRequest,
        context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, DriverOperationReceipt> {
        Box::pin(async move {
            let provider_name = self.profile.family.display_name;
            let Some(mut live) = self.live.take() else {
                return Ok(operation_receipt(
                    &context.operation_id,
                    &format!("{provider_name} session was already stopped"),
                ));
            };
            if live.session_id != request.session_id {
                self.live = Some(live);
                return Err(ChatError::new(
                    ChatErrorCode::Conflict,
                    format!("{provider_name} session identity does not match the active session"),
                    false,
                ));
            }
            live.lifecycle.begin_stop();
            let provider_thread_id = live
                .route
                .lock()
                .map_err(|_| driver_state_error())?
                .provider_thread_id
                .clone();
            if let Ok(state) = live.route.lock() {
                self.observed.merge(state.observed);
            }
            let _ = live
                .connection
                .client()
                .notify("session/cancel", json!({ "sessionId": provider_thread_id }))
                .await;
            cancel_pending(&live).await;
            live.sink.flush().await?;
            live.connection
                .stop(
                    if request.force {
                        Duration::ZERO
                    } else {
                        SESSION_GRACEFUL_STOP
                    },
                    SESSION_FORCE_STOP,
                )
                .await?;
            live.prompt_tasks.retain(|task| !task.is_finished());
            for mut task in std::mem::take(&mut live.prompt_tasks) {
                let _ = tokio::time::timeout(SESSION_GRACEFUL_STOP, &mut task).await;
                if !task.is_finished() {
                    task.abort();
                }
            }
            let _ = tokio::time::timeout(SESSION_GRACEFUL_STOP, &mut live.router_task).await;
            if !live.router_task.is_finished() {
                live.router_task.abort();
            }
            let state = live.route.lock().map_err(|_| driver_state_error())?.clone();
            live.sink
                .emit(live.normalizer.external_event(
                    &state,
                    "session/exited",
                    None,
                    CanonicalEvent::SessionExited(SessionExitedEvent {
                        session_id: live.session_id.clone(),
                        expected: true,
                        exit_code: None,
                        reason: Some(format!("{provider_name} session stopped")),
                    }),
                )?)
                .await?;
            live.sink.flush().await?;
            Ok(operation_receipt(
                &context.operation_id,
                &format!("{provider_name} session stopped"),
            ))
        })
    }
}

/// SHA-256 of normalized developer instructions, naming what a live session already received.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct InstructionsDigest([u8; 32]);

impl InstructionsDigest {
    fn of(normalized: &str) -> Self {
        Self(Sha256::digest(normalized.as_bytes()).into())
    }

    /// Digest of `instructions` as `build_prompt` would send them, or `None` when they
    /// normalize to nothing.
    pub(super) fn of_instructions(instructions: &str) -> Option<Self> {
        normalized_instructions(instructions).map(|normalized| Self::of(&normalized))
    }
}

/// Developer instructions with line endings unified and outer whitespace removed, or `None`
/// when nothing is left.
fn normalized_instructions(instructions: &str) -> Option<String> {
    let normalized = instructions.replace("\r\n", "\n");
    let trimmed = normalized.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// One `session/prompt` content list and the instructions it delivers.
pub(super) struct AcpPrompt {
    pub content: Vec<Value>,
    /// Digest of the instructions this prompt carries, recorded once the agent answers it.
    pub instructions: Option<InstructionsDigest>,
}

/// Builds the prompt content for one turn.
///
/// ACP has no session instruction field the current agents advertise, so developer instructions
/// ride in the prompt text, once per native session: they are omitted when `delivered` already
/// names the same normalized text, and sent again when they change or the session is new. A
/// session loaded for resume starts with `delivered` set when the caller reports that the
/// native session already received the same instructions.
///
/// Mentions reach the agent as its profile says: `@path` lines in the text, or a `resource_link`
/// block under `workspace` for each.
pub(super) async fn build_prompt(
    request: &SendTurnRequest,
    profile: &AcpProfile,
    workspace: &Path,
    delivered: Option<InstructionsDigest>,
) -> ChatResult<AcpPrompt> {
    let provider_name = profile.family.display_name;
    if request.prompt.len() > MAX_PROMPT_BYTES || request.prompt.contains('\0') {
        return Err(ChatError::validation(
            "prompt",
            format!("{provider_name} prompt exceeds the supported limit"),
        ));
    }
    let mut text = request.prompt.clone();
    let resource_links = if profile.session.mentions == AcpMentions::ResourceLinks {
        request
            .mentions
            .iter()
            .map(|mention| resource_link(workspace, &mention.relative_path, provider_name))
            .collect::<ChatResult<Vec<_>>>()?
    } else {
        Vec::new()
    };
    if !request.mentions.is_empty() && profile.session.mentions == AcpMentions::PathsInText {
        text.push_str("\n\nReferenced workspace paths:\n");
        text.push_str(
            &request
                .mentions
                .iter()
                .map(|mention| format!("@{}", mention.relative_path))
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    let mut sent_instructions = None;
    if let Some(instructions) = request.developer_instructions.as_deref() {
        if instructions.len() > MAX_TEXT_ATTACHMENT_BYTES || instructions.contains('\0') {
            return Err(ChatError::validation(
                "developerInstructions",
                format!("{provider_name} developer instructions exceed the supported limit"),
            ));
        }
        if let Some(normalized) = normalized_instructions(instructions) {
            let digest = InstructionsDigest::of(&normalized);
            if delivered != Some(digest) {
                text.push_str("\n\nAdditional Ganbaru instructions:\n");
                text.push_str(&normalized);
                sent_instructions = Some(digest);
            }
        }
    }
    let mut content = Vec::new();
    if !text.trim().is_empty() {
        content.push(json!({ "type": "text", "text": text }));
    }
    content.extend(resource_links);
    for attachment in &request.attachments {
        match attachment.kind.as_str() {
            "image" => content.push(image_content(attachment, profile).await?),
            "text_snippet" => {
                let text = attachment.text_content.as_deref().ok_or_else(|| {
                    ChatError::validation(
                        "attachments",
                        format!("{provider_name} text context is unavailable"),
                    )
                })?;
                if text.len() > MAX_TEXT_ATTACHMENT_BYTES || text.contains('\0') {
                    return Err(ChatError::validation(
                        "attachments",
                        format!("{provider_name} text context exceeds the supported limit"),
                    ));
                }
                content.push(json!({ "type": "text", "text": text }));
            }
            _ => {
                return Err(ChatError::unsupported(format!(
                    "{provider_name} prompt attachment kind is unsupported"
                )));
            }
        }
    }
    if content.is_empty() {
        return Err(ChatError::validation(
            "prompt",
            format!("{provider_name} turn requires text or an image"),
        ));
    }
    Ok(AcpPrompt {
        content,
        instructions: sent_instructions,
    })
}

/// A `resource_link` prompt block for a workspace-relative mention.
pub(super) fn resource_link(
    workspace: &Path,
    relative_path: &str,
    provider_name: &str,
) -> ChatResult<Value> {
    let invalid = || {
        ChatError::validation(
            "mentions",
            format!("{provider_name} file reference is outside the workspace"),
        )
    };
    let relative = Path::new(relative_path);
    if relative_path.contains('\0')
        || relative
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        return Err(invalid());
    }
    let uri = reqwest::Url::from_file_path(workspace.join(relative)).map_err(|()| invalid())?;
    let name = relative
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(invalid)?;
    Ok(json!({
        "type": "resource_link",
        "uri": uri.as_str(),
        "name": name,
        "title": relative_path,
    }))
}

async fn image_content(
    attachment: &PromptAttachmentReference,
    profile: &AcpProfile,
) -> ChatResult<Value> {
    let provider_name = profile.family.display_name;
    let path = attachment.local_path.as_deref().ok_or_else(|| {
        ChatError::validation(
            "attachments",
            format!("{provider_name} image attachment is unavailable"),
        )
    })?;
    let path = Path::new(path);
    let metadata = tokio::fs::metadata(path).await.map_err(|_| {
        ChatError::validation(
            "attachments",
            format!("{provider_name} image attachment is unavailable"),
        )
    })?;
    if !path.is_absolute() || !metadata.is_file() || metadata.len() > MAX_IMAGE_BYTES {
        return Err(ChatError::validation(
            "attachments",
            format!("{provider_name} image attachment is invalid or oversized"),
        ));
    }
    let mime = attachment
        .mime_type
        .as_deref()
        .filter(|value| {
            matches!(
                *value,
                "image/png" | "image/jpeg" | "image/gif" | "image/webp"
            )
        })
        .ok_or_else(|| {
            ChatError::validation(
                "attachments",
                format!("{provider_name} image type is unsupported"),
            )
        })?;
    let bytes = tokio::fs::read(path).await.map_err(|_| {
        ChatError::validation(
            "attachments",
            format!("{provider_name} image attachment could not be read"),
        )
    })?;
    Ok(json!({
        "type": "image",
        "data": general_purpose::STANDARD.encode(bytes),
        "mimeType": mime,
    }))
}

async fn cancel_pending(live: &AcpLiveSession) {
    let pending = live
        .pending
        .lock()
        .map(|mut pending| {
            pending
                .drain()
                .map(|(_, request)| request)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    for request in pending {
        let _ = live
            .connection
            .client()
            .respond_error(request.rpc_id, -32800, "Request cancelled")
            .await;
    }
}

fn operation_receipt(operation_id: &str, detail: &str) -> DriverOperationReceipt {
    DriverOperationReceipt {
        operation_id: operation_id.to_string(),
        accepted: true,
        detail: Some(detail.to_string()),
    }
}

fn probe_state(code: ChatErrorCode) -> ProbeState {
    match code {
        ChatErrorCode::ExecutableMissing => ProbeState::ExecutableMissing,
        ChatErrorCode::UnsupportedVersion => ProbeState::UnsupportedVersion,
        ChatErrorCode::AuthenticationRequired => ProbeState::AuthenticationRequired,
        ChatErrorCode::ConfigurationInvalid | ChatErrorCode::Validation => {
            ProbeState::ConfigurationInvalid
        }
        _ => ProbeState::TransportUnavailable,
    }
}

/// The probe detail of a failure. An authentication refusal keeps its own message, which says
/// what the person has to do.
fn probe_detail(profile: &AcpProfile, error: &ChatError) -> String {
    let provider_name = profile.family.display_name;
    match error.code {
        ChatErrorCode::AuthenticationRequired => error.message.clone(),
        ChatErrorCode::ExecutableMissing => {
            format!("{provider_name} executable is unavailable")
        }
        ChatErrorCode::UnsupportedVersion => {
            format!("{provider_name} version or ACP capability is unsupported")
        }
        ChatErrorCode::ConfigurationInvalid | ChatErrorCode::Validation => {
            format!("{provider_name} provider configuration is invalid")
        }
        _ => format!("{provider_name} ACP transport is unavailable"),
    }
}
