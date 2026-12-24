//! The provider driver of Pi.

use super::PI_FAMILY;
use super::cli::{
    PiLaunch, PiLaunchSession, continuation_group, process_environment, read_version,
    resolve_executable, spawn, uses_api_key,
};
use super::normalizer::PiNormalizer;
use super::operations::PiLiveSession;
use super::permissions::PiToolPolicy;
use super::protocol::{PiCommand, parse_resume_cursor, resume_cursor};
use super::route::PiRouteState;
use super::session::{PiOpenSession, PiRouter, ensure_resumed, open};
use super::support::{
    SESSION_FORCE_STOP, SESSION_GRACEFUL_STOP, cancelled_error, canonical_workspace, capabilities,
    conflict, driver_state_error, new_session_id, operation_receipt, probe_detail, probe_state,
};
use super::transport::PiRpcConnection;
use crate::account_use::{model_provider, owner_only_error, require_turn_serves_others};
use crate::event_values::now_utc;
use crate::events::*;
use crate::host_conversation::CONVERSATION_AUTHORITY;
use crate::live_session::LiveSessionLifecycle;
use crate::models::*;
use crate::probe_directory::ProbeDirectory;
use crate::registry::refused_version;
use crate::turn_prompt::InstructionsDigest;
use crate::{
    DriverFuture, DriverOperationContext, ProviderAuthoritySupport, ProviderCliCommand,
    ProviderDriver, ProviderEventSink,
};
use ganbaru_chat_contracts::model_recommendation::recommended_model_id;
use std::path::Path;
use std::sync::{Arc, Mutex};

#[cfg(test)]
pub(super) type PiConnectionFactory =
    Arc<dyn Fn(&Path) -> ChatResult<(PiRpcConnection, String)> + Send + Sync>;

/// Runs Pi in its RPC mode.
pub struct PiProviderDriver {
    configuration: ProviderInstanceConfig,
    live: Option<PiLiveSession>,
    cached_models: Option<ProviderModelCatalog>,
    cached_commands: Vec<PiCommand>,
    #[cfg(test)]
    connection_factory: Option<PiConnectionFactory>,
}

/// What a session starts from.
enum PiSessionInput {
    Fresh(StartSessionRequest),
    Resume(ResumeSessionRequest),
}

impl PiSessionInput {
    fn instance_id(&self) -> &ProviderInstanceId {
        match self {
            Self::Fresh(request) => &request.provider_instance_id,
            Self::Resume(request) => &request.provider_instance_id,
        }
    }

    fn thread_id(&self) -> &ChatThreadId {
        match self {
            Self::Fresh(request) => &request.thread_id,
            Self::Resume(request) => &request.thread_id,
        }
    }

    fn workspace(&self) -> &VerifiedWorkspaceContext {
        match self {
            Self::Fresh(request) => &request.workspace,
            Self::Resume(request) => &request.workspace,
        }
    }

    fn modes(&self) -> TurnModeSnapshot {
        match self {
            Self::Fresh(request) => request.modes,
            Self::Resume(request) => request.modes,
        }
    }

    /// The session to resume, which the cursor and the thread have to agree on.
    fn resumed_session(&self) -> ChatResult<Option<String>> {
        let Self::Resume(request) = self else {
            return Ok(None);
        };
        let session_id = parse_resume_cursor(&request.resume_cursor)?;
        if session_id != request.provider_thread_id.as_str() {
            return Err(ChatError::validation(
                "resumeCursor",
                "Pi resume cursor does not match the provider session",
            ));
        }
        Ok(Some(session_id))
    }

    fn delivered_instructions(&self) -> Option<InstructionsDigest> {
        match self {
            Self::Resume(request) if request.developer_instructions_delivered => request
                .developer_instructions
                .as_deref()
                .and_then(InstructionsDigest::of_instructions),
            _ => None,
        }
    }
}

impl PiProviderDriver {
    pub fn new(configuration: ProviderInstanceConfig) -> ChatResult<Self> {
        if configuration.family_id.as_str() != PI_FAMILY.id {
            return Err(ChatError::validation(
                "familyId",
                "Pi driver requires the Pi provider family",
            ));
        }
        if configuration.provider_config.schema_version != 1 {
            return Err(ChatError::validation(
                "providerConfig.schemaVersion",
                "Pi provider configuration version is unsupported",
            ));
        }
        if !configuration.provider_config.value.is_object() {
            return Err(ChatError::validation(
                "providerConfig",
                "Pi provider configuration is invalid",
            ));
        }
        Ok(Self {
            configuration,
            live: None,
            cached_models: None,
            cached_commands: Vec::new(),
            #[cfg(test)]
            connection_factory: None,
        })
    }

    #[cfg(test)]
    pub(super) fn set_connection_factory(&mut self, factory: PiConnectionFactory) {
        self.connection_factory = Some(factory);
    }

    /// Starts a process and returns the value its extension has to repeat.
    async fn connect(
        &self,
        workspace: &Path,
        project_configuration: ProjectConfigurationAccess,
        session: PiLaunchSession<'_>,
        nonce: &str,
    ) -> ChatResult<(PiRpcConnection, String)> {
        #[cfg(test)]
        if let Some(factory) = &self.connection_factory {
            return factory(workspace);
        }
        read_version(&self.configuration).await?;
        let process = spawn(
            &self.configuration,
            PiLaunch {
                workspace,
                project_configuration,
                session,
                ready_nonce: nonce,
            },
        )
        .await?;
        Ok((PiRpcConnection::from_process(process)?, nonce.to_string()))
    }

    async fn open_session(
        &mut self,
        input: PiSessionInput,
        sink: Arc<dyn ProviderEventSink>,
        context: &DriverOperationContext,
    ) -> ChatResult<ProviderSessionSnapshot> {
        if context.is_cancelled() {
            return Err(cancelled_error());
        }
        if self.live.is_some() {
            return Err(ChatError::new(
                ChatErrorCode::Conflict,
                "Pi session is already running",
                true,
            ));
        }
        if input.instance_id() != &self.configuration.instance_id {
            return Err(conflict(
                "Pi provider instance does not match the session request",
            ));
        }
        let workspace = canonical_workspace(input.workspace())?;
        let resumed = input.resumed_session()?;
        let continuation_group_id = continuation_group(&self.configuration)?;
        if let PiSessionInput::Resume(request) = &input
            && request.continuation_group_id != continuation_group_id
        {
            return Err(ChatError::new(
                ChatErrorCode::Conflict,
                "Pi account context change requires a thread fork",
                true,
            ));
        }
        let policy =
            PiToolPolicy::new(workspace.clone(), self.configuration.internal_mcp.as_ref())?;
        let session_id = new_session_id(&self.configuration.instance_id)?;
        let (mut connection, nonce) = self
            .connect(
                &workspace,
                input.workspace().project_configuration,
                resumed
                    .as_deref()
                    .map_or(PiLaunchSession::New, PiLaunchSession::Resume),
                session_id.as_str(),
            )
            .await?;
        let opened = match open(&mut connection, &nonce, context).await {
            Ok(opened) => opened,
            Err(error) => {
                stop_connection(&mut connection).await;
                return Err(error);
            }
        };
        if let Some(requested) = &resumed
            && let Err(error) = ensure_resumed(&opened.state, requested)
        {
            stop_connection(&mut connection).await;
            return Err(error);
        }
        self.run_session(
            input,
            PiStartedProcess {
                connection,
                opened,
                policy,
                session_id,
                continuation_group_id,
            },
            sink,
            context,
        )
        .await
    }

    async fn run_session(
        &mut self,
        input: PiSessionInput,
        process: PiStartedProcess,
        sink: Arc<dyn ProviderEventSink>,
        context: &DriverOperationContext,
    ) -> ChatResult<ProviderSessionSnapshot> {
        let PiStartedProcess {
            connection,
            opened,
            policy,
            session_id,
            continuation_group_id,
        } = process;
        let PiOpenSession {
            inbox,
            state,
            models,
            commands,
        } = opened;
        let provider_thread_id = ProviderThreadId::new(state.session_id.clone())
            .map_err(|_| super::protocol::protocol_error("session ID"))?;
        let cursor = resume_cursor(&state.session_id);
        let modes = input.modes();
        let route = Arc::new(Mutex::new(PiRouteState {
            modes,
            model: state.model,
            thinking_level: state.thinking_level,
            policy,
            turn: None,
            delivered_instructions: input.delivered_instructions(),
        }));
        let normalizer = Arc::new(PiNormalizer::new(
            self.configuration.instance_id.clone(),
            input.thread_id().clone(),
            session_id.clone(),
        ));
        let lifecycle = LiveSessionLifecycle::default();
        let router = PiRouter {
            client: connection.client(),
            kill: connection.kill_handle(),
            inbox,
            normalizer: Arc::clone(&normalizer),
            route: Arc::clone(&route),
            sink: Arc::clone(&sink),
            lifecycle: lifecycle.clone(),
            session_id: session_id.clone(),
            memory_limit: connection.memory_limit_watch(),
        };
        let mut live = PiLiveSession {
            connection,
            router_task: tokio::spawn(router.run()),
            route,
            normalizer,
            sink,
            lifecycle,
            session_id: session_id.clone(),
        };
        let resumed = matches!(input, PiSessionInput::Resume(_));
        let announced = async {
            if let PiSessionInput::Fresh(request) = &input {
                live.configure(request.model_id.as_ref(), &request.model_options, context)
                    .await?;
            }
            announce(&live, resumed, modes, &provider_thread_id, &cursor).await
        }
        .await;
        if let Err(error) = announced {
            live.lifecycle.begin_stop();
            stop_connection(&mut live.connection).await;
            return Err(error);
        }
        self.cached_models = Some(self.catalog(models)?);
        self.cached_commands = commands;
        self.live = Some(live);
        Ok(ProviderSessionSnapshot {
            session_id,
            state: ProviderSessionState::Ready,
            provider_thread_id: Some(provider_thread_id),
            continuation_group_id,
            resume_cursor: Some(cursor),
            effective_modes: modes,
            capabilities: capabilities(),
            started_at: now_utc()?,
        })
    }

    fn catalog(&self, models: Vec<ProviderModel>) -> ChatResult<ProviderModelCatalog> {
        Ok(ProviderModelCatalog {
            instance_id: self.configuration.instance_id.clone(),
            recommended_model_id: recommended_model_id(PI_FAMILY.native_company, &models),
            models,
            source: ModelCatalogSource::Provider,
            discovered_at: now_utc()?,
            stale: false,
        })
    }

    /// Reads the models and the commands with a process that keeps no session.
    async fn discover(
        &mut self,
        context: &DriverOperationContext,
    ) -> ChatResult<ProviderModelCatalog> {
        let directory = ProbeDirectory::create()?;
        let nonce = new_session_id(&self.configuration.instance_id)?;
        let (mut connection, nonce) = self
            .connect(
                &directory,
                ProjectConfigurationAccess::Restricted,
                PiLaunchSession::Discarded,
                nonce.as_str(),
            )
            .await?;
        let opened = open(&mut connection, &nonce, context).await;
        stop_connection(&mut connection).await;
        let opened = opened?;
        let catalog = self.catalog(opened.models)?;
        self.cached_models = Some(catalog.clone());
        self.cached_commands = opened.commands;
        Ok(catalog)
    }

    async fn probe_result(
        &mut self,
        context: &DriverOperationContext,
    ) -> ChatResult<ProviderProbeResult> {
        let checked_at = now_utc()?;
        let (state, version, admission) = match read_version(&self.configuration).await {
            Ok((version, admission)) => {
                let state = match self.discover(context).await {
                    Ok(_) => ProbeState::Healthy,
                    Err(error) if context.is_cancelled() => return Err(error),
                    Err(error) => probe_state(error.code),
                };
                (state, Some(version), Some(admission))
            }
            Err(error) if context.is_cancelled() => return Err(error),
            Err(error) => {
                let (admission, version) = refused_version(&error).unzip();
                (probe_state(error.code), version, admission)
            }
        };
        Ok(ProviderProbeResult {
            instance_id: self.configuration.instance_id.clone(),
            state,
            version,
            negotiated_protocol_version: None,
            account_label: None,
            auth_source: None,
            account_plan: None,
            capabilities: capabilities(),
            authority_support: CONVERSATION_AUTHORITY,
            checked_at,
            detail: Some(probe_detail(state).to_string()),
            version_admission: admission,
            agent_minimum_version: None,
            update_command: None,
            usage_limits: None,
        })
    }

    async fn fork(
        &self,
        request: ProviderForkThreadRequest,
        context: &DriverOperationContext,
    ) -> ChatResult<ProviderThreadId> {
        if request.last_provider_turn_id.is_some() {
            return Err(ChatError::unsupported(
                "Pi forks a thread from its latest turn only",
            ));
        }
        let workspace = canonical_workspace(&request.workspace)?;
        let nonce = new_session_id(&self.configuration.instance_id)?;
        let (mut connection, nonce) = self
            .connect(
                &workspace,
                request.workspace.project_configuration,
                PiLaunchSession::Fork(request.provider_thread_id.as_str()),
                nonce.as_str(),
            )
            .await?;
        let opened = open(&mut connection, &nonce, context).await;
        stop_connection(&mut connection).await;
        let session_id = opened?.state.session_id;
        if session_id == request.provider_thread_id.as_str() {
            return Err(super::protocol::protocol_error("forked session ID"));
        }
        ProviderThreadId::new(session_id)
            .map_err(|_| super::protocol::protocol_error("forked session ID"))
    }

    fn live(&self) -> ChatResult<&PiLiveSession> {
        self.live
            .as_ref()
            .ok_or_else(|| ChatError::invalid_transition("Pi session is not running"))
    }
}

/// A process that answered, with what its session needs.
struct PiStartedProcess {
    connection: PiRpcConnection,
    opened: PiOpenSession,
    policy: PiToolPolicy,
    session_id: ProviderSessionId,
    continuation_group_id: ContinuationGroupId,
}

async fn stop_connection(connection: &mut PiRpcConnection) {
    let _ = connection
        .stop(SESSION_GRACEFUL_STOP, SESSION_FORCE_STOP)
        .await;
}

async fn announce(
    live: &PiLiveSession,
    resumed: bool,
    modes: TurnModeSnapshot,
    provider_thread_id: &ProviderThreadId,
    cursor: &VersionedJson,
) -> ChatResult<()> {
    let (model_id, thinking_level) = {
        let state = live.state()?;
        (
            ModelId::new(state.model.id.clone()).map_err(|_| driver_state_error())?,
            state.thinking_level.clone(),
        )
    };
    live.sink
        .emit(live.normalizer.event(
            None,
            if resumed {
                "session/resumed"
            } else {
                "session/started"
            },
            CanonicalEvent::SessionStarted(SessionStartedEvent {
                session_id: live.session_id.clone(),
                state: ProviderSessionState::Ready,
                provider_thread_id: Some(provider_thread_id.clone()),
                resume_cursor: Some(cursor.clone()),
                effective_modes: modes,
                capability_overrides: capabilities(),
            }),
        )?)
        .await?;
    live.sink
        .emit(
            live.normalizer.event(
                None,
                "session/configured",
                CanonicalEvent::SessionConfigured(SessionConfiguredEvent {
                    session_id: live.session_id.clone(),
                    effective_modes: modes,
                    effective_model_id: Some(model_id),
                    effective_model_options: thinking_level
                        .map(|level| ModelOptionSelection {
                            key: super::protocol::EFFORT_OPTION.to_string(),
                            value: ModelOptionValue::Choice(level),
                        })
                        .into_iter()
                        .collect(),
                }),
            )?,
        )
        .await
}

impl ProviderDriver for PiProviderDriver {
    fn metadata(&self) -> ProviderFamilyMetadataRead {
        PI_FAMILY.metadata()
    }

    fn instance_configuration(&self) -> &ProviderInstanceConfig {
        &self.configuration
    }

    fn cli_command(&self, arguments: &[&str]) -> ChatResult<ProviderCliCommand> {
        let environment = process_environment(&self.configuration)?;
        let executable = resolve_executable(&self.configuration, &environment)?;
        Ok(ProviderCliCommand::new(
            executable.executable,
            &executable.prefix_arguments,
            arguments,
            environment,
        ))
    }

    fn capabilities(&self) -> ProviderCapabilities {
        capabilities()
    }

    fn session_process_id(&self) -> Option<u32> {
        self.live.as_ref()?.connection.process_id()
    }

    fn authority_support(&self) -> ProviderAuthoritySupport {
        CONVERSATION_AUTHORITY
    }

    fn project_configuration_restriction(&self) -> ProjectConfigurationRestriction {
        ProjectConfigurationRestriction::Enforced
    }

    fn project_configuration_paths(&self) -> &'static [ProviderConfigurationPath] {
        &[
            ProviderConfigurationPath::Pi,
            ProviderConfigurationPath::Agents,
        ]
    }

    fn cached_model_catalog(&self) -> Option<ProviderModelCatalog> {
        self.cached_models.clone()
    }

    fn prompt_catalog(&self) -> ChatResult<Vec<ChatPromptCatalogEntry>> {
        Ok(self
            .cached_commands
            .iter()
            .map(|command| ChatPromptCatalogEntry {
                value: format!("/{}", command.name),
                label: command.name.clone(),
                description: command.description.clone(),
                argument_hint: None,
                kind: "command".to_string(),
                source: "provider".to_string(),
                stale: false,
            })
            .collect())
    }

    fn compact_context<'a>(
        &'a mut self,
        request: CompactContextRequest,
        context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, DriverOperationReceipt> {
        Box::pin(async move { self.live()?.compact(request, context).await })
    }

    fn probe<'a>(
        &'a mut self,
        context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, ProviderProbeResult> {
        Box::pin(self.probe_result(context))
    }

    fn discover_models<'a>(
        &'a mut self,
        context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, ProviderModelCatalog> {
        Box::pin(self.discover(context))
    }

    fn derive_continuation_group<'a>(
        &'a mut self,
        request: ContinuationGroupRequest,
        _context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, ContinuationGroupId> {
        Box::pin(async move {
            if request.provider_instance_id != self.configuration.instance_id {
                return Err(conflict(
                    "Pi provider instance does not match continuation request",
                ));
            }
            continuation_group(&self.configuration)
        })
    }

    fn start_session<'a>(
        &'a mut self,
        request: StartSessionRequest,
        event_sink: Arc<dyn ProviderEventSink>,
        context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, ProviderSessionSnapshot> {
        Box::pin(self.open_session(PiSessionInput::Fresh(request), event_sink, context))
    }

    fn resume_session<'a>(
        &'a mut self,
        request: ResumeSessionRequest,
        event_sink: Arc<dyn ProviderEventSink>,
        context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, ProviderSessionSnapshot> {
        Box::pin(self.open_session(PiSessionInput::Resume(request), event_sink, context))
    }

    fn fork_thread<'a>(
        &'a mut self,
        request: ProviderForkThreadRequest,
        context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, ProviderThreadId> {
        Box::pin(self.fork(request, context))
    }

    fn send_turn<'a>(
        &'a mut self,
        request: SendTurnRequest,
        context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, TurnDispatchReceipt> {
        Box::pin(async move {
            let live = self.live()?;
            if request.for_another_person {
                let model = match &request.model_id {
                    Some(model) => model.as_str().to_string(),
                    None => live.state()?.model.id.clone(),
                };
                require_turn_serves_others(&self.configuration, None, Some(&model))?;
                let provider = model_provider(&model).ok_or_else(owner_only_error)?;
                if !uses_api_key(&self.configuration, provider).await? {
                    return Err(owner_only_error());
                }
            }
            live.send_turn(request, context).await
        })
    }

    fn steer_turn<'a>(
        &'a mut self,
        request: SteerTurnRequest,
        context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, DriverOperationReceipt> {
        Box::pin(async move { self.live()?.steer(request, context).await })
    }

    fn interrupt_turn<'a>(
        &'a mut self,
        request: InterruptTurnRequest,
        context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, DriverOperationReceipt> {
        Box::pin(async move { self.live()?.interrupt(request, context).await })
    }

    fn resolve_approval<'a>(
        &'a mut self,
        request: ResolveApprovalRequest,
        _context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, DriverOperationReceipt> {
        Box::pin(async move { self.live()?.resolve_approval(request).await })
    }

    fn resolve_user_input<'a>(
        &'a mut self,
        request: ResolveUserInputRequest,
        _context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, DriverOperationReceipt> {
        Box::pin(async move { self.live()?.resolve_user_input(request).await })
    }

    fn rollback<'a>(
        &'a mut self,
        _request: RollbackRequest,
        _context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, DriverOperationReceipt> {
        Box::pin(async {
            Err(ChatError::unsupported(
                "Pi does not expose a rollback of its conversation",
            ))
        })
    }

    fn read_history<'a>(
        &'a mut self,
        request: ReadHistoryRequest,
        context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, ProviderHistoryPage> {
        Box::pin(async move { self.live()?.read_history(request, context).await })
    }

    fn stop_session<'a>(
        &'a mut self,
        request: StopSessionRequest,
        context: &'a DriverOperationContext,
    ) -> DriverFuture<'a, DriverOperationReceipt> {
        Box::pin(async move {
            let Some(mut live) = self.live.take() else {
                return Ok(operation_receipt(
                    &context.operation_id,
                    "Pi session was already stopped",
                ));
            };
            if live.session_id != request.session_id {
                self.live = Some(live);
                return Err(conflict(
                    "Pi stop request does not match the active session",
                ));
            }
            live.stop().await?;
            Ok(operation_receipt(
                &context.operation_id,
                "Pi session stopped",
            ))
        })
    }
}
