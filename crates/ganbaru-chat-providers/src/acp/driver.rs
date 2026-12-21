//! ACP provider driver and live-session ownership.

use super::conversation::{ConversationGuard, session_callbacks};
use super::executable::*;
use super::interactions::PendingAcpRequests;
use super::normalizer::{AcpEventNormalizer, AcpRouteState};
use super::profile::*;
use super::protocol::*;
use super::session::*;
use super::transport::AcpRpcConnection;
use crate::events::*;
use crate::host_conversation::organizational_conversation;
use crate::live_session::LiveSessionLifecycle;
use crate::models::*;
use crate::turn_prompt::InstructionsDigest;
use crate::{DriverOperationContext, ProviderEventSink};
use ganbaru_chat_contracts::model_recommendation::recommended_model_id;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::Duration;
use tokio::task::JoinHandle;

pub const SESSION_GRACEFUL_STOP: Duration = Duration::from_millis(500);
pub const SESSION_FORCE_STOP: Duration = Duration::from_secs(2);
static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);

pub struct AcpProviderDriver {
    pub(super) configuration: ProviderInstanceConfig,
    pub(super) settings: AcpProviderSettings,
    pub(super) profile: &'static AcpProfile,
    pub(super) live: Option<AcpLiveSession>,
    pub(super) cached_models: Option<ProviderModelCatalog>,
    /// Capabilities earlier sessions of this driver showed, reported when the next one starts.
    pub(super) observed: ObservedAcpCapabilities,
    #[cfg(test)]
    connection_factory: Option<TestConnectionFactory>,
}

#[cfg(test)]
type TestConnectionFactory =
    Arc<dyn Fn(&Path) -> ChatResult<(AcpRpcConnection, AcpProviderAbout)> + Send + Sync>;

pub(super) struct AcpLiveSession {
    pub connection: AcpRpcConnection,
    pub router_task: JoinHandle<()>,
    /// The tasks that wait for the prompts of the running turn.
    pub prompt_tasks: Vec<JoinHandle<()>>,
    pub route: Arc<Mutex<AcpRouteState>>,
    pub setup: Arc<Mutex<AcpSessionSetup>>,
    pub pending: PendingAcpRequests,
    pub normalizer: Arc<AcpEventNormalizer>,
    pub capabilities: ProviderCapabilities,
    pub sink: Arc<dyn ProviderEventSink>,
    pub lifecycle: LiveSessionLifecycle,
    pub session_id: ProviderSessionId,
    /// Instructions this native session holds: accepted in a prompt of this live session, or
    /// reported as delivered when it was loaded for resume. A later turn with the same
    /// instructions omits them.
    pub delivered_instructions: Arc<Mutex<Option<InstructionsDigest>>>,
}

impl Drop for AcpLiveSession {
    fn drop(&mut self) {
        self.lifecycle.begin_stop();
        self.router_task.abort();
        for task in &self.prompt_tasks {
            task.abort();
        }
    }
}

pub(super) enum AcpSessionInput {
    Fresh(StartSessionRequest),
    Resume(ResumeSessionRequest),
}

impl AcpSessionInput {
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

    fn provider_instance_id(&self) -> &ProviderInstanceId {
        match self {
            Self::Fresh(request) => &request.provider_instance_id,
            Self::Resume(request) => &request.provider_instance_id,
        }
    }

    fn modes(&self) -> TurnModeSnapshot {
        match self {
            Self::Fresh(request) => request.modes,
            Self::Resume(request) => request.modes,
        }
    }

    fn model_id(&self) -> Option<&ModelId> {
        match self {
            Self::Fresh(request) => request.model_id.as_ref(),
            Self::Resume(_) => None,
        }
    }

    fn model_options(&self) -> &[ModelOptionSelection] {
        match self {
            Self::Fresh(request) => &request.model_options,
            Self::Resume(_) => &[],
        }
    }

    fn resume_cursor(&self) -> ChatResult<Option<AcpResumeCursor>> {
        match self {
            Self::Fresh(_) => Ok(None),
            Self::Resume(request) => parse_resume_cursor(&request.resume_cursor).map(Some),
        }
    }

    fn expected_continuation(&self) -> Option<&ContinuationGroupId> {
        match self {
            Self::Fresh(_) => None,
            Self::Resume(request) => Some(&request.continuation_group_id),
        }
    }

    fn is_resume(&self) -> bool {
        matches!(self, Self::Resume(_))
    }

    /// Instructions the native session holds when it opens: those of a resume whose caller
    /// reports them already delivered, and none for a new session.
    fn held_instructions(&self) -> Option<InstructionsDigest> {
        match self {
            Self::Fresh(_) => None,
            Self::Resume(request) if request.developer_instructions_delivered => request
                .developer_instructions
                .as_deref()
                .and_then(InstructionsDigest::of_instructions),
            Self::Resume(_) => None,
        }
    }
}

impl AcpProviderDriver {
    /// A driver for the agent `profile` describes, launched as `configuration` says.
    pub fn new(
        profile: &'static AcpProfile,
        configuration: ProviderInstanceConfig,
    ) -> ChatResult<Self> {
        if configuration.family_id.as_str() != profile.family.id {
            return Err(ChatError::validation(
                "familyId",
                format!(
                    "{} driver requires the {} provider family",
                    profile.family.display_name, profile.family.display_name
                ),
            ));
        }
        let settings = AcpProviderSettings::parse_for(&configuration, profile)?;
        Ok(Self {
            configuration,
            settings,
            profile,
            live: None,
            cached_models: None,
            observed: ObservedAcpCapabilities::default(),
            #[cfg(test)]
            connection_factory: None,
        })
    }

    #[cfg(test)]
    pub(super) fn set_connection_factory(&mut self, factory: TestConnectionFactory) {
        self.connection_factory = Some(factory);
    }

    pub(super) async fn open_connection(
        &self,
        folder: AcpLaunchFolder<'_>,
    ) -> ChatResult<(AcpRpcConnection, AcpProviderAbout)> {
        #[cfg(test)]
        if let Some(factory) = self.connection_factory.as_ref() {
            return factory(folder.path);
        }
        let environment = process_environment_for(&self.configuration, self.profile)?;
        let executable = resolve_executable(&self.configuration.executable, &environment)?;
        // An organizational launch never runs its agent unconfined in its folder, so the
        // version probe runs in a neutral directory.
        let about = if let Some(probe) = self.profile.program.probe {
            let neutral = self
                .configuration
                .internal_mcp
                .is_some()
                .then(crate::probe_directory::ProbeDirectory::create)
                .transpose()?;
            let probe_directory = neutral.as_deref().unwrap_or(folder.path);
            probe(&executable, probe_directory, environment).await?
        } else {
            AcpProviderAbout {
                version: String::new(),
                account_label: None,
                authenticated: None,
            }
        };
        if about.authenticated == Some(false) {
            return Err(ChatError::new(
                ChatErrorCode::AuthenticationRequired,
                signed_out_message(&self.profile.family),
                true,
            ));
        }
        let process = (self.profile.program.spawn)(&self.configuration, folder)?;
        Ok((AcpRpcConnection::from_process(process)?, about))
    }

    pub(super) async fn probe_snapshot(
        &self,
        context: &DriverOperationContext,
    ) -> ChatResult<(AcpStartedSession, AcpProviderAbout)> {
        let workspace = crate::probe_directory::ProbeDirectory::create()?;
        let (mut connection, about) = self.open_connection(probe_folder(&workspace)).await?;
        let mut inbound = match connection.take_inbound() {
            Ok(receiver) => AcpInboundQueue::new(receiver),
            Err(error) => {
                let _ = connection
                    .stop(SESSION_GRACEFUL_STOP, SESSION_FORCE_STOP)
                    .await;
                return Err(error);
            }
        };
        let result = initialize_provider_session(AcpSessionInitialization {
            profile: self.profile,
            auth: self.auth_preference(),
            connection: &connection,
            inbound: &mut inbound,
            workspace: workspace.to_string_lossy().as_ref(),
            resume_session_id: None,
            requested: AcpRequestedConfiguration {
                purpose: AcpSessionPurpose::Probe,
                modes: TurnModeSnapshot {
                    safety_mode: SafetyMode::AskForApproval,
                    interaction_mode: InteractionMode::Build,
                },
                model_id: None,
                model_options: &[],
            },
            internal_mcp: None,
            callbacks: self.profile.session.callbacks,
            context,
        })
        .await;
        let stop = connection
            .stop(SESSION_GRACEFUL_STOP, SESSION_FORCE_STOP)
            .await;
        match result {
            Ok(started) => {
                stop?;
                Ok((started, about))
            }
            Err(error) => Err(error),
        }
    }

    /// Spawns the agent in a probe directory, sends only `initialize`, and stops it.
    ///
    /// No `authenticate`, session, or extension request reaches the agent, so a probe never
    /// creates provider state.
    pub(super) async fn probe_initialize(
        &self,
        context: &DriverOperationContext,
    ) -> ChatResult<(AcpInitializeResponse, AcpProviderAbout)> {
        let workspace = crate::probe_directory::ProbeDirectory::create()?;
        let (mut connection, mut about) = self.open_connection(probe_folder(&workspace)).await?;
        // The receiver stays alive until the stop so agent notifications never fail a write.
        let (inbound, result) = match connection.take_inbound() {
            Ok(receiver) => (
                Some(receiver),
                negotiate_initialize(
                    self.profile,
                    &connection.client(),
                    self.profile.session.callbacks,
                    AcpSessionPurpose::Probe,
                    context,
                )
                .await,
            ),
            Err(error) => (None, Err(error)),
        };
        let stop = connection
            .stop(SESSION_GRACEFUL_STOP, SESSION_FORCE_STOP)
            .await;
        drop(inbound);
        let initialize = result?;
        stop?;
        if self.profile.program.probe.is_none() {
            about.version = initialize
                .agent_info
                .as_ref()
                .map(|agent| agent.version.clone())
                .unwrap_or_default();
        }
        Ok((initialize, about))
    }

    pub(super) async fn open_session(
        &mut self,
        input: AcpSessionInput,
        sink: Arc<dyn ProviderEventSink>,
        context: &DriverOperationContext,
    ) -> ChatResult<ProviderSessionSnapshot> {
        if self.live.is_some() {
            return Err(ChatError::new(
                ChatErrorCode::Conflict,
                format!(
                    "{} session is already running",
                    self.profile.family.display_name
                ),
                true,
            ));
        }
        if input.provider_instance_id() != &self.configuration.instance_id {
            return Err(ChatError::new(
                ChatErrorCode::Conflict,
                format!(
                    "{} provider instance does not match the session request",
                    self.profile.family.display_name
                ),
                false,
            ));
        }
        let workspace = canonical_verified_workspace(input.workspace())?;
        let cursor = input.resume_cursor()?;
        let callbacks = session_callbacks(self.profile, self.configuration.internal_mcp.as_ref())?;
        let (mut connection, about) = self
            .open_connection(AcpLaunchFolder {
                path: &workspace,
                project_configuration: input.workspace().project_configuration,
            })
            .await?;
        let group = (self.profile.program.continuation_group)(
            &self.configuration,
            &self.settings,
            about.account_label.as_deref(),
        )?;
        if input
            .expected_continuation()
            .is_some_and(|expected| expected != &group)
        {
            let _ = connection
                .stop(SESSION_GRACEFUL_STOP, SESSION_FORCE_STOP)
                .await;
            return Err(ChatError::new(
                ChatErrorCode::Conflict,
                format!(
                    "{} account context change requires a thread fork",
                    self.profile.family.display_name
                ),
                true,
            ));
        }
        let mut inbound = match connection.take_inbound() {
            Ok(receiver) => AcpInboundQueue::new(receiver),
            Err(error) => {
                let _ = connection
                    .stop(SESSION_GRACEFUL_STOP, SESSION_FORCE_STOP)
                    .await;
                return Err(error);
            }
        };
        let started = match initialize_provider_session(AcpSessionInitialization {
            profile: self.profile,
            auth: self.auth_preference(),
            connection: &connection,
            inbound: &mut inbound,
            workspace: workspace.to_string_lossy().as_ref(),
            resume_session_id: cursor.as_ref().map(|cursor| cursor.session_id.as_str()),
            requested: AcpRequestedConfiguration {
                purpose: self.session_purpose()?,
                modes: input.modes(),
                model_id: input.model_id(),
                model_options: input.model_options(),
            },
            internal_mcp: self.configuration.internal_mcp.as_ref(),
            callbacks,
            context,
        })
        .await
        {
            Ok(started) => started,
            Err(error) => {
                let _ = connection
                    .stop(SESSION_GRACEFUL_STOP, SESSION_FORCE_STOP)
                    .await;
                return Err(error);
            }
        };
        let local_session_id = new_session_id_for(self.profile, &self.configuration.instance_id)?;
        let provider_thread_id = ProviderThreadId::new(started.session_id.clone())
            .map_err(|_| protocol_error("session ID"))?;
        let capabilities = negotiated_capabilities_for(
            self.profile,
            &started.initialize,
            Some(&started.setup),
            self.observed,
        );
        let effective_model_id = input.model_id().cloned().or_else(|| {
            let setup = &started.setup;
            setup
                .models
                .as_ref()
                .map(|models| models.current_model_id.as_str())
                .or_else(|| current_model_choice(&setup.config_options))
                .and_then(|model| ModelId::new(model.to_string()).ok())
        });
        let route = Arc::new(Mutex::new(AcpRouteState::new(
            started.session_id.clone(),
            input.modes(),
            effective_model_id.clone(),
            started.setup.config_options.clone(),
            workspace.clone(),
        )));
        let setup = Arc::new(Mutex::new(started.setup));
        let pending = Arc::new(Mutex::new(HashMap::new()));
        let normalizer = Arc::new(AcpEventNormalizer::new_for_provider(
            self.configuration.instance_id.clone(),
            input.thread_id().clone(),
            local_session_id.clone(),
            self.profile.family.id,
            self.profile.family.display_name,
        ));
        let lifecycle = LiveSessionLifecycle::default();
        let terminal_callbacks =
            AcpTerminalCallbacks::new(workspace.clone(), started.session_id.clone());
        let router_task = spawn_acp_router(AcpRouterResources {
            terminal_callbacks,
            client: connection.client(),
            inbound,
            normalizer: Arc::clone(&normalizer),
            route: Arc::clone(&route),
            pending: Arc::clone(&pending),
            sink: Arc::clone(&sink),
            lifecycle: lifecycle.clone(),
            kill: connection.kill_handle(),
            profile: self.profile,
            callbacks,
            conversation_guard: ConversationGuard::new(
                self.profile,
                self.configuration.internal_mcp.as_ref(),
            )?,
            memory_limit: connection.memory_limit_watch(),
        });
        let state = route.lock().map_err(|_| driver_state_error())?.clone();
        let cursor = resume_cursor(&started.session_id);
        sink.emit(normalizer.external_event(
            &state,
            if input.is_resume() {
                "session/resumed"
            } else {
                "session/started"
            },
            None,
            CanonicalEvent::SessionStarted(SessionStartedEvent {
                session_id: local_session_id.clone(),
                state: ProviderSessionState::Ready,
                provider_thread_id: Some(provider_thread_id.clone()),
                resume_cursor: Some(cursor.clone()),
                effective_modes: input.modes(),
                capability_overrides: capabilities.clone(),
            }),
        )?)
        .await?;
        sink.emit(normalizer.external_event(
            &state,
            "session/configured",
            None,
            CanonicalEvent::SessionConfigured(SessionConfiguredEvent {
                session_id: local_session_id.clone(),
                effective_modes: input.modes(),
                effective_model_id,
                effective_model_options: input.model_options().to_vec(),
            }),
        )?)
        .await?;
        if started.host_tools_omitted {
            sink.emit(normalizer.external_event(
                &state,
                "session/mcp",
                None,
                CanonicalEvent::RuntimeWarning(NotificationEvent {
                    code: "acp_host_tools_unavailable".to_string(),
                    title: format!(
                        "{} runs without Ganbaru host tools",
                        self.profile.family.display_name
                    ),
                    detail: Some("The agent did not advertise HTTP MCP servers".to_string()),
                }),
            )?)
            .await?;
        }
        self.cached_models = Some(ProviderModelCatalog {
            instance_id: self.configuration.instance_id.clone(),
            recommended_model_id: recommended_model_id(
                self.profile.family.native_company,
                &started.models,
            ),
            models: started.models,
            source: ModelCatalogSource::Provider,
            discovered_at: now_utc()?,
            stale: false,
        });
        let started_at = now_utc()?;
        self.live = Some(AcpLiveSession {
            connection,
            router_task,
            prompt_tasks: Vec::new(),
            route,
            setup,
            pending,
            normalizer,
            capabilities: capabilities.clone(),
            sink,
            lifecycle,
            session_id: local_session_id.clone(),
            delivered_instructions: Arc::new(Mutex::new(input.held_instructions())),
        });
        Ok(ProviderSessionSnapshot {
            session_id: local_session_id,
            state: ProviderSessionState::Ready,
            provider_thread_id: Some(provider_thread_id),
            continuation_group_id: group,
            resume_cursor: Some(cursor),
            effective_modes: input.modes(),
            capabilities,
            started_at,
        })
    }

    /// What the sessions of this instance are for, except the ones that only read.
    pub(super) fn session_purpose(&self) -> ChatResult<AcpSessionPurpose> {
        Ok(
            match organizational_conversation(
                self.profile.family.display_name,
                self.configuration.internal_mcp.as_ref(),
            )? {
                Some(_) => AcpSessionPurpose::Conversation,
                None => AcpSessionPurpose::Direct,
            },
        )
    }

    /// How this instance picks an advertised authentication method.
    pub(super) fn auth_preference(&self) -> AcpAuthPreference<'_> {
        auth_preference(
            self.profile,
            self.auth_source(),
            self.settings.auth_method.as_deref(),
        )
    }

    /// Whether this instance authenticates with the API key its configured environment
    /// supplies, which a credential reference or an inherited entry resolves into before the
    /// driver starts.
    pub(super) fn uses_api_key(&self) -> bool {
        self.auth_source() == Some(ProviderAuthSource::ApiKey)
    }

    /// How this instance's sessions authenticate, for the families whose source is known.
    pub(super) fn auth_source(&self) -> Option<ProviderAuthSource> {
        self.profile.auth_source(&self.configuration)
    }

    /// The account's plan, known only when sessions bill an API key; the CLIs do not name a
    /// login's plan.
    pub(super) fn account_plan(&self) -> Option<ProviderAccountPlan> {
        self.uses_api_key().then_some(ProviderAccountPlan::ApiKey)
    }

    pub(super) fn live_mut(
        &mut self,
        session_id: &ProviderSessionId,
    ) -> ChatResult<&mut AcpLiveSession> {
        let provider_name = self.profile.family.display_name;
        let live = self.live.as_mut().ok_or_else(|| {
            ChatError::driver_unavailable(format!("{provider_name} session is not running"))
        })?;
        if &live.session_id != session_id {
            return Err(ChatError::new(
                ChatErrorCode::Conflict,
                format!("{provider_name} session identity does not match the active session"),
                false,
            ));
        }
        if let Some(error) = live.lifecycle.failure() {
            return Err(error);
        }
        Ok(live)
    }
}

/// The launch folder of a probe, whose configuration nobody reviewed.
fn probe_folder(path: &Path) -> AcpLaunchFolder<'_> {
    AcpLaunchFolder {
        path,
        project_configuration: ProjectConfigurationAccess::Restricted,
    }
}

fn canonical_verified_workspace(input: &VerifiedWorkspaceContext) -> ChatResult<PathBuf> {
    let path = PathBuf::from(&input.canonical_path);
    if !path.is_absolute() || !path.is_dir() {
        return Err(ChatError::validation(
            "workspace.canonicalPath",
            "ACP provider workspace is unavailable",
        ));
    }
    std::fs::canonicalize(path).map_err(|_| {
        ChatError::validation(
            "workspace.canonicalPath",
            "ACP provider workspace is unavailable",
        )
    })
}

pub(super) fn potential_capabilities_for(profile: &AcpProfile) -> ProviderCapabilities {
    ProviderCapabilities {
        entries: acp_capability_kinds(profile)
            .into_iter()
            .map(|capability| ProviderCapabilitySupport {
                capability,
                supported: true,
                explanation: None,
            })
            .collect(),
    }
}

pub(super) fn new_session_id_for(
    profile: &AcpProfile,
    instance: &ProviderInstanceId,
) -> ChatResult<ProviderSessionId> {
    let created = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| driver_state_error())?
        .as_nanos();
    ProviderSessionId::new(format!(
        "{}-{}-{}-{created}-{}",
        profile.family.id,
        instance.as_str(),
        std::process::id(),
        NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed)
    ))
    .map_err(|_| protocol_error("local session ID"))
}

pub(super) fn now_utc() -> ChatResult<UtcTimestamp> {
    let now: chrono::DateTime<chrono::Utc> = std::time::SystemTime::now().into();
    UtcTimestamp::new(now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        .map_err(|_| protocol_error("timestamp"))
}
