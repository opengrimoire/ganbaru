//! Operations of the ACP provider driver.

use super::driver::*;
use super::executable::acp_continuation_group;
use super::families::cursor::{CURSOR_COMPATIBILITY, CursorVersion, cursor_agent_minimum_version};
use super::families::grok::GROK_COMPATIBILITY;
use super::interactions::{
    PendingAcpRequestKind, resolve_approval_result, resolve_question_result, terminal_approval_runs,
};
use super::protocol::*;
use super::session::*;
use crate::events::*;
use crate::models::*;
use crate::registry::{CoreVersion, admit_version, refused_version};
use crate::{
    DriverCancellation, DriverFuture, DriverOperationContext, ProviderAuthoritySupport,
    ProviderDriver, ProviderEventSink,
};
use base64::{Engine as _, engine::general_purpose};
use ganbaru_chat_contracts::model_recommendation::recommended_model_id;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_PROMPT_BYTES: usize = 4 * 1024 * 1024;
const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
const MAX_TEXT_ATTACHMENT_BYTES: usize = 2 * 1024 * 1024;
const PROMPT_TIMEOUT: Duration = Duration::from_secs(24 * 60 * 60);

impl ProviderDriver for AcpProviderDriver {
    fn metadata(&self) -> ProviderFamilyMetadataRead {
        match self.flavor {
            AcpProviderFlavor::Cursor => Self::metadata_read(),
            AcpProviderFlavor::Grok => Self::grok_metadata_read(),
            AcpProviderFlavor::Generic => Self::generic_metadata_read(),
        }
    }

    /// Covered paths each flavor loads, from the providers' documentation.
    ///
    /// Cursor (cursor.com/docs: `cli/reference/configuration`, `agent/hooks`,
    /// `reference/third-party-hooks`, `context/mcp`, `context/skills`, `context/rules`) loads
    /// `.cursor/cli.json`, `hooks.json`, `mcp.json`, rules, commands, and skills, legacy
    /// `.cursorrules`, Claude Code hooks from `.claude/settings.json` and
    /// `.claude/settings.local.json` through the third-party import that is on by default, and
    /// skills from `.claude/skills` and `.codex/skills`. That import also names plugins and other
    /// configuration without listing their files, so every Claude path and `.mcp.json` stay
    /// listed.
    ///
    /// Grok (docs.x.ai/build: `settings`, `features/hooks`, `features/mcp-servers`,
    /// `features/skills-plugins-marketplaces`) loads `.grok/config.toml`, `.grok/hooks`,
    /// `.grok/skills`, and `.grok/plugins`, project `.mcp.json`, Claude Code hooks from
    /// `.claude/settings.json`, Cursor hooks from `.cursor/hooks.json`, and Claude Code skills,
    /// agents, and other assets. Claude compatibility is documented without a file list, so
    /// every Claude path stays listed, and `.cursorrules` stays with the rest of Cursor's files.
    ///
    /// A generic agent may load any of them and documents none, so every known path is listed.
    fn project_configuration_paths(&self) -> &'static [ProviderConfigurationPath] {
        match self.flavor {
            AcpProviderFlavor::Cursor => &[
                ProviderConfigurationPath::ClaudeSettings,
                ProviderConfigurationPath::ClaudeLocalSettings,
                ProviderConfigurationPath::ProjectMcp,
                ProviderConfigurationPath::CursorRules,
                ProviderConfigurationPath::ClaudeSkills,
                ProviderConfigurationPath::ClaudeAgents,
                ProviderConfigurationPath::ClaudeCommands,
                ProviderConfigurationPath::Codex,
                ProviderConfigurationPath::Cursor,
            ],
            AcpProviderFlavor::Grok => &[
                ProviderConfigurationPath::ClaudeSettings,
                ProviderConfigurationPath::ClaudeLocalSettings,
                ProviderConfigurationPath::ProjectMcp,
                ProviderConfigurationPath::CursorRules,
                ProviderConfigurationPath::ClaudeSkills,
                ProviderConfigurationPath::ClaudeAgents,
                ProviderConfigurationPath::ClaudeCommands,
                ProviderConfigurationPath::Cursor,
                ProviderConfigurationPath::Grok,
            ],
            AcpProviderFlavor::Generic => ProviderConfigurationPath::ALL,
        }
    }

    fn instance_configuration(&self) -> &ProviderInstanceConfig {
        &self.configuration
    }

    fn cli_command(&self, arguments: &[&str]) -> ChatResult<crate::ProviderCliCommand> {
        if self.flavor == AcpProviderFlavor::Generic {
            return Err(ChatError::unsupported(
                "Generic ACP agents run no maintenance commands",
            ));
        }
        let environment = super::executable::process_environment_for(
            &self.configuration,
            self.flavor.display_name(),
        )?;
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
        potential_capabilities_for(self.flavor)
    }

    fn session_process_id(&self) -> Option<u32> {
        self.live.as_ref()?.connection.process_id()
    }

    /// Boundaries any ACP agent of this flavor can hold; a probe narrows `internal_host_tools` to
    /// the agent's HTTP MCP support.
    ///
    /// Generic agents hold no folder boundary, because they document nothing. Grok and Cursor
    /// hold folder boundaries exactly when the sandbox helper confines their process on this
    /// device; see [`super::families::grok::confinement::grok_authority_support`] and
    /// [`super::families::cursor::confinement::cursor_authority_support`].
    fn authority_support(&self) -> ProviderAuthoritySupport {
        let confined = crate::confinement::sandbox_helper().is_some();
        match self.flavor {
            AcpProviderFlavor::Grok => {
                return super::families::grok::confinement::grok_authority_support(confined);
            }
            AcpProviderFlavor::Cursor => {
                return super::families::cursor::confinement::cursor_authority_support(confined);
            }
            AcpProviderFlavor::Generic => {}
        }
        ProviderAuthoritySupport {
            isolated_conversation: true,
            internal_host_tools: true,
            deny_shell: false,
            read_only_root: false,
            writable_root: false,
            confined_commands: false,
            network_boundary: false,
            classified_publish: false,
            person_approved_commands: false,
        }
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
                    select_auth_method(
                        self.flavor.display_name(),
                        self.auth_preference(),
                        &initialize,
                    )?;
                    Ok((initialize, about))
                });
            match outcome {
                Ok((initialize, about)) => {
                    let version_admission = match self.flavor {
                        AcpProviderFlavor::Cursor => Some(admit_version::<CursorVersion>(
                            &CURSOR_COMPATIBILITY,
                            &about.version,
                        )?),
                        AcpProviderFlavor::Grok => Some(admit_version::<CoreVersion>(
                            &GROK_COMPATIBILITY,
                            &about.version,
                        )?),
                        // Generic agents have unrelated version schemes, so they have no range.
                        AcpProviderFlavor::Generic => None,
                    };
                    let agent_minimum_version = agent_minimum_version(self.flavor, &about.version);
                    let capabilities =
                        negotiated_capabilities_for(self.flavor, &initialize, None, self.observed);
                    // Publication is classified only by the push request host tool, which needs
                    // the internal MCP endpoint.
                    let accepts_http_mcp =
                        initialize.agent_capabilities.accepts_http_mcp(self.flavor);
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
                        agent_minimum_version,
                        usage_limits: None,
                    })
                }
                Err(error) if context.is_cancelled() => Err(error),
                Err(error) => {
                    let refusal = refused_version(&error);
                    let agent_minimum = refusal
                        .as_ref()
                        .and_then(|(_, version)| agent_minimum_version(self.flavor, version));
                    Ok(ProviderProbeResult {
                        instance_id: self.configuration.instance_id.clone(),
                        state: probe_state(error.code),
                        version: refusal.as_ref().map(|(_, version)| version.clone()),
                        negotiated_protocol_version: None,
                        account_label: None,
                        auth_source: self.auth_source(),
                        account_plan: None,
                        capabilities: potential_capabilities_for(self.flavor),
                        authority_support: self.authority_support(),
                        checked_at,
                        detail: Some(probe_detail(self.flavor, &error)),
                        version_admission: refusal.map(|(admission, _)| admission),
                        agent_minimum_version: agent_minimum,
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
                    self.flavor.native_company(),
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
                        self.flavor.display_name()
                    ),
                    false,
                ));
            }
            acp_continuation_group(
                &self.configuration,
                &self.settings,
                self.flavor,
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
            let flavor = self.flavor;
            let provider_name = flavor.display_name();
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
            } = build_prompt(&request, flavor, &workspace, delivered).await?;
            let live = self.live_mut(&request.session_id)?;
            if live
                .prompt_task
                .as_ref()
                .is_some_and(|task| !task.is_finished())
            {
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
            if let Some(task) = live.prompt_task.take() {
                let _ = task.await;
            }
            let mut setup = live.setup.lock().map_err(|_| driver_state_error())?.clone();
            let provider_thread_id = live
                .route
                .lock()
                .map_err(|_| driver_state_error())?
                .provider_thread_id
                .clone();
            apply_provider_configuration(
                flavor,
                &live.connection.client(),
                &provider_thread_id,
                &mut setup,
                AcpRequestedConfiguration {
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
                flavor.turn_prefix(),
                request.turn_id.as_str()
            ))
            .map_err(|_| protocol_error("turn ID"))?;
            let started_event = {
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
                live.normalizer.external_event(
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
                )?
            };
            live.sink.emit(started_event).await?;
            let client = live.connection.client();
            let route = Arc::clone(&live.route);
            let normalizer = Arc::clone(&live.normalizer);
            let sink = Arc::clone(&live.sink);
            let prompt_completions = Arc::clone(&live.prompt_completions);
            let delivered_instructions = Arc::clone(&live.delivered_instructions);
            let terminal_callbacks = live.terminal_callbacks.clone();
            let lifecycle = live.lifecycle.clone();
            let kill = live.connection.kill_handle();
            let prompt_context = DriverOperationContext {
                operation_id: context.operation_id.clone(),
                deadline: Instant::now() + PROMPT_TIMEOUT,
                cancellation: DriverCancellation::default(),
            };
            let prompt_provider_turn_id = provider_turn_id.clone();
            live.prompt_task = Some(tokio::spawn(async move {
                let prompt_id = prompt_provider_turn_id.as_str().to_string();
                let response = if flavor == AcpProviderFlavor::Grok {
                    let (sender, receiver) = tokio::sync::oneshot::channel();
                    let inserted = prompt_completions
                        .lock()
                        .map(|mut pending| {
                            if pending.len() >= 64 || pending.contains_key(&prompt_id) {
                                false
                            } else {
                                pending.insert(prompt_id.clone(), sender);
                                true
                            }
                        })
                        .unwrap_or(false);
                    if !inserted {
                        Err(super::transport::AcpRpcFailure::Unavailable)
                    } else {
                        let result = client
                            .request_with_fallback(
                                "session/prompt",
                                json!({
                                    "sessionId": provider_thread_id,
                                    "prompt": prompt,
                                    "_meta": { "promptId": prompt_id },
                                }),
                                receiver,
                                &prompt_context,
                            )
                            .await;
                        if let Ok(mut pending) = prompt_completions.lock() {
                            pending.remove(&prompt_id);
                        }
                        result
                    }
                } else {
                    client
                        .request(
                            "session/prompt",
                            json!({ "sessionId": provider_thread_id, "prompt": prompt }),
                            &prompt_context,
                        )
                        .await
                };
                let events = match response {
                    // A folder change trips the guard, whose signal ends the turn and the
                    // session in the router.
                    Ok(_) if terminal_callbacks.verify_direct_writes().is_err() => Ok(Vec::new()),
                    Ok(response) => {
                        // The agent answered the prompt, so its context holds the instructions
                        // whatever the stop reason.
                        if let (Some(digest), Ok(mut delivered)) =
                            (sent_instructions, delivered_instructions.lock())
                        {
                            *delivered = Some(digest);
                        }
                        let stop_reason = response
                            .get("stopReason")
                            .and_then(Value::as_str)
                            .unwrap_or("unknown");
                        route
                            .lock()
                            .map_err(|_| driver_state_error())
                            .and_then(|mut state| normalizer.finish_turn(&mut state, stop_reason))
                    }
                    // A lost transport fails the session, which the router owns: stopping the
                    // agent ends its output, so the router sees the close even when only the
                    // writer failed, and it interrupts the turn as part of the failure.
                    Err(super::transport::AcpRpcFailure::Closed) if lifecycle.is_running() => {
                        let _ = kill.kill(SESSION_FORCE_STOP).await;
                        Ok(Vec::new())
                    }
                    // Any other failed prompt ends only its turn. An agent whose prompt timed
                    // out may still run it, so it is asked to cancel before the next turn.
                    Err(error) => {
                        if error == super::transport::AcpRpcFailure::Timeout {
                            let _ = client
                                .notify(
                                    "session/cancel",
                                    json!({ "sessionId": provider_thread_id }),
                                )
                                .await;
                        }
                        let chat_error = error.to_chat_error("prompt");
                        route
                            .lock()
                            .map_err(|_| driver_state_error())
                            .and_then(|mut state| {
                                normalizer.interrupted(&mut state, &chat_error.message)
                            })
                    }
                };
                if let Ok(events) = events {
                    for event in events {
                        let _ = sink.emit(event).await;
                    }
                    let _ = sink.flush().await;
                }
            }));
            Ok(TurnDispatchReceipt {
                turn_id: request.turn_id,
                state: ChatTurnState::Active,
                provider_turn_id: Some(provider_turn_id),
                accepted_at: now_utc()?,
                sandbox_network_access: None,
            })
        })
    }

    fn steer_turn<'a>(
        &'a mut self,
        _request: SteerTurnRequest,
        _context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, DriverOperationReceipt> {
        let provider_name = self.flavor.display_name();
        Box::pin(async move {
            Err(ChatError::unsupported(format!(
                "{provider_name} steering is not declared"
            )))
        })
    }

    fn interrupt_turn<'a>(
        &'a mut self,
        request: InterruptTurnRequest,
        _context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, DriverOperationReceipt> {
        Box::pin(async move {
            let provider_name = self.flavor.display_name();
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
            let provider_name = self.flavor.display_name();
            let live = self.live_mut(&request.session_id)?;
            let pending = take_pending(&live.pending, &request.provider_request_id)?;
            if let PendingAcpRequestKind::Terminal { request: terminal } = &pending.kind {
                let runs = match terminal_approval_runs(&request.decision) {
                    Ok(runs) => runs,
                    Err(error) => {
                        restore_pending(
                            &live.pending,
                            request.provider_request_id.clone(),
                            pending,
                        );
                        return Err(error);
                    }
                };
                answer_held_terminal(live, pending.rpc_id.clone(), (**terminal).clone(), runs)
                    .await?;
                let event = {
                    let state = live.route.lock().map_err(|_| driver_state_error())?;
                    live.normalizer.external_event(
                        &state,
                        "terminal/create/resolved",
                        Some(request.provider_request_id.clone()),
                        CanonicalEvent::RequestResolved(RequestResolvedEvent {
                            request_id: request.provider_request_id.clone(),
                            state: RequestResolutionState::Resolved,
                            decision: Some(request.decision.clone()),
                        }),
                    )?
                };
                live.sink.emit(event).await?;
                return Ok(operation_receipt(
                    request.command.client_command_id.as_str(),
                    &format!("{provider_name} command approval accepted"),
                ));
            }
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
            let provider_name = self.flavor.display_name();
            let live = self.live_mut(&request.session_id)?;
            let pending = take_pending(&live.pending, &request.provider_request_id)?;
            if !matches!(
                &pending.kind,
                PendingAcpRequestKind::UserInput { .. }
                    | PendingAcpRequestKind::XaiUserInput { .. }
            ) {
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
                    "cursor/ask_question/resolved",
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
        let provider_name = self.flavor.display_name();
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
        let provider_name = self.flavor.display_name();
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
            let provider_name = self.flavor.display_name();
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
            if let Some(mut task) = live.prompt_task.take() {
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
/// Cursor and Grok read `@path` mentions in the text. A generic agent gets each mention as a
/// `resource_link` block under `workspace`, which every ACP agent must accept.
pub(super) async fn build_prompt(
    request: &SendTurnRequest,
    flavor: AcpProviderFlavor,
    workspace: &Path,
    delivered: Option<InstructionsDigest>,
) -> ChatResult<AcpPrompt> {
    let provider_name = flavor.display_name();
    if request.prompt.len() > MAX_PROMPT_BYTES || request.prompt.contains('\0') {
        return Err(ChatError::validation(
            "prompt",
            format!("{provider_name} prompt exceeds the supported limit"),
        ));
    }
    let mut text = request.prompt.clone();
    let resource_links = if flavor == AcpProviderFlavor::Generic {
        request
            .mentions
            .iter()
            .map(|mention| resource_link(workspace, &mention.relative_path, provider_name))
            .collect::<ChatResult<Vec<_>>>()?
    } else {
        Vec::new()
    };
    if !request.mentions.is_empty() && flavor != AcpProviderFlavor::Generic {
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
            "image" => content.push(image_content(attachment, flavor).await?),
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
    flavor: AcpProviderFlavor,
) -> ChatResult<Value> {
    let provider_name = flavor.display_name();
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

/// Answers a held `terminal/create`: starts the command on an allow and reports its terminal,
/// or refuses it when the person declined or the command could not start. A terminal whose
/// answer never reached the agent is stopped.
async fn answer_held_terminal(
    live: &AcpLiveSession,
    rpc_id: Value,
    terminal: agent_client_protocol::schema::v1::CreateTerminalRequest,
    runs: bool,
) -> ChatResult<()> {
    let client = live.connection.client();
    if !runs {
        return client
            .respond_error(
                rpc_id,
                -32602,
                "acp_command_declined: the person declined this command",
            )
            .await
            .map_err(|error| error.to_chat_error("terminal decline response"));
    }
    match live.terminal_callbacks.create_approved(terminal).await {
        Ok(response) => {
            if let Err(error) = client.respond(rpc_id, response.clone()).await {
                live.terminal_callbacks.discard(&response);
                return Err(error.to_chat_error("terminal create response"));
            }
            Ok(())
        }
        Err(error) => client
            .respond_error(rpc_id, -32602, &error.message)
            .await
            .map_err(|error| error.to_chat_error("terminal create rejection")),
    }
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

/// The oldest CLI version this device's agent runs of `flavor` accept, when `version` is
/// older.
fn agent_minimum_version(flavor: AcpProviderFlavor, version: &str) -> Option<String> {
    match flavor {
        AcpProviderFlavor::Cursor => {
            cursor_agent_minimum_version(version, crate::confinement::sandbox_helper().is_some())
        }
        AcpProviderFlavor::Grok | AcpProviderFlavor::Generic => None,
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

/// The probe detail of a failure; a generic agent's authentication refusal keeps the advertised
/// method names so the user can configure one.
fn probe_detail(flavor: AcpProviderFlavor, error: &ChatError) -> String {
    let provider_name = flavor.display_name();
    match error.code {
        ChatErrorCode::AuthenticationRequired if flavor == AcpProviderFlavor::Generic => {
            error.message.clone()
        }
        ChatErrorCode::ExecutableMissing => {
            format!("{provider_name} executable is unavailable")
        }
        ChatErrorCode::UnsupportedVersion => {
            format!("{provider_name} version or ACP capability is unsupported")
        }
        ChatErrorCode::AuthenticationRequired => {
            format!("{provider_name} authentication is required")
        }
        ChatErrorCode::ConfigurationInvalid | ChatErrorCode::Validation => {
            format!("{provider_name} provider configuration is invalid")
        }
        _ => format!("{provider_name} ACP transport is unavailable"),
    }
}
