use super::*;
use crate::family::ProviderFamily;

/// The most pages of `session/list` read to find one session.
const MAX_SESSION_LIST_PAGES: usize = 200;

/// What a session is opened for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AcpSessionPurpose {
    /// Reads what the agent offers; no prompt follows.
    Probe,
    /// A thread a person drives.
    Direct,
    /// An organizational conversation, which a schedule or another agent can also start.
    Conversation,
}

#[derive(Clone, Copy)]
pub struct AcpRequestedConfiguration<'a> {
    pub purpose: AcpSessionPurpose,
    pub modes: TurnModeSnapshot,
    pub model_id: Option<&'a ModelId>,
    pub model_options: &'a [ModelOptionSelection],
}

pub struct AcpSessionInitialization<'a> {
    pub profile: &'static AcpProfile,
    pub auth: AcpAuthPreference<'a>,
    pub connection: &'a AcpRpcConnection,
    /// Inbound messages of `connection`, which drain the replay of a loaded session.
    pub inbound: &'a mut AcpInboundQueue,
    pub workspace: &'a str,
    pub resume_session_id: Option<&'a str>,
    pub requested: AcpRequestedConfiguration<'a>,
    pub internal_mcp: Option<&'a ProviderInternalMcpConfig>,
    /// The client callbacks this session offers.
    pub callbacks: AcpClientCallbacks,
    pub context: &'a DriverOperationContext,
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub async fn initialize_session(
    connection: &AcpRpcConnection,
    inbound: &mut AcpInboundQueue,
    workspace: &str,
    resume_session_id: Option<&str>,
    modes: TurnModeSnapshot,
    model_id: Option<&ModelId>,
    model_options: &[ModelOptionSelection],
    context: &DriverOperationContext,
) -> ChatResult<AcpStartedSession> {
    initialize_provider_session(AcpSessionInitialization {
        profile: &crate::acp::GROK_PROFILE,
        auth: AcpAuthPreference::Account("cached_token"),
        connection,
        inbound,
        workspace,
        resume_session_id,
        requested: AcpRequestedConfiguration {
            purpose: AcpSessionPurpose::Direct,
            modes,
            model_id,
            model_options,
        },
        internal_mcp: None,
        callbacks: crate::acp::GROK_PROFILE.session.callbacks,
        context,
    })
    .await
}

pub async fn initialize_provider_session(
    initialization: AcpSessionInitialization<'_>,
) -> ChatResult<AcpStartedSession> {
    let AcpSessionInitialization {
        profile,
        auth,
        connection,
        inbound,
        workspace,
        resume_session_id,
        requested,
        internal_mcp,
        callbacks,
        context,
    } = initialization;
    let client = connection.client();
    let provider_name = profile.family.display_name;
    let initialize =
        negotiate_initialize(profile, &client, callbacks, requested.purpose, context).await?;
    if let Some(method) = select_auth_method(profile, auth, &initialize)? {
        client
            .request("authenticate", json!({ "methodId": method }), context)
            .await
            .map_err(|error| authentication_error(profile, auth, error, "authentication"))?;
    }
    let accepts_http_mcp = initialize.agent_capabilities.accepts_http_mcp();
    let host_tools_omitted = internal_mcp.is_some() && !accepts_http_mcp;
    let mcp_servers = acp_mcp_servers(provider_name, accepts_http_mcp, internal_mcp)?;
    let (mut setup, session_id) = if let Some(session_id) = resume_session_id {
        require_session_loading(&initialize, provider_name)?;
        if profile.session.lists_before_load {
            require_listed_session(&client, session_id, workspace, context).await?;
        }
        let result = inbound
            .load_session(
                &client,
                session_id,
                json!({ "sessionId": session_id, "cwd": workspace, "mcpServers": mcp_servers }),
                context,
            )
            .await
            .map_err(|error| session_load_error(error, session_id))?;
        (parse_session_setup(result, false)?, session_id.to_string())
    } else {
        let result = client
            .request(
                "session/new",
                json!({ "cwd": workspace, "mcpServers": mcp_servers }),
                context,
            )
            .await
            .map_err(|error| authentication_error(profile, auth, error, "session creation"))?;
        let setup = parse_session_setup(result, true)?;
        let session_id = setup
            .session_id
            .clone()
            .ok_or_else(|| protocol_error("new session ID"))?;
        (setup, session_id)
    };
    if profile.session.models_in_options {
        setup.models = None;
    }
    apply_provider_configuration(
        profile,
        &client,
        &session_id,
        &mut setup,
        requested,
        context,
    )
    .await?;
    let offers_models = setup
        .models
        .as_ref()
        .is_some_and(|models| !models.available_models.is_empty())
        || offers_model_choice(&setup.config_options);
    let models = if profile.session.models_optional && !offers_models {
        Vec::new()
    } else {
        parse_acp_models(&setup)?
    };
    Ok(AcpStartedSession {
        initialize,
        setup,
        session_id,
        models,
        host_tools_omitted,
    })
}

/// Sends `initialize` with the offered `callbacks` and checks the negotiated ACP protocol
/// version.
///
/// This is the whole exchange an `initialize`-only probe makes: no authentication, session, or
/// extension request follows it.
pub async fn negotiate_initialize(
    profile: &AcpProfile,
    client: &AcpRpcClient,
    callbacks: AcpClientCallbacks,
    purpose: AcpSessionPurpose,
    context: &DriverOperationContext,
) -> ChatResult<AcpInitializeResponse> {
    let provider_name = profile.family.display_name;
    let metadata = profile
        .session
        .person_driven_metadata
        .filter(|_| purpose == AcpSessionPurpose::Direct)
        .and_then(|metadata| metadata().as_object().cloned());
    let initialize_request = InitializeRequest::new(ProtocolVersion::V1)
        .client_capabilities(callbacks.capabilities().meta(metadata))
        .client_info(Implementation::new("ganbaru", env!("CARGO_PKG_VERSION")));
    let initialize_request = serde_json::to_value(initialize_request)
        .map_err(|_| protocol_error("ACP initialization request"))?;
    let initialize_value = client
        .request("initialize", initialize_request, context)
        .await
        .map_err(|error| error.to_chat_error("initialization"))?;
    let negotiated: OfficialInitializeResponse =
        serde_json::from_value(initialize_value.clone())
            .map_err(|_| protocol_error("ACP initialization response"))?;
    if negotiated.protocol_version != ProtocolVersion::V1 {
        return Err(ChatError::new(
            ChatErrorCode::UnsupportedVersion,
            format!(
                "{provider_name} negotiated unsupported ACP protocol version {}",
                negotiated.protocol_version
            ),
            true,
        ));
    }
    parse_initialize(initialize_value)
}

/// How Ganbaru picks one of the agent's `authMethods`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AcpAuthPreference<'a> {
    /// The method that uses the account the person signed in to with the vendor's command.
    Account(&'static str),
    /// The account the agent uses by itself, so nothing is sent.
    SavedAccount,
    /// The method that uses a credential the launched environment carries.
    Credential {
        /// `None` for an agent that uses the credential by itself.
        method: Option<&'static str>,
        source: ProviderAuthSource,
    },
    /// The method the user configured for a generic agent, if any.
    Configured(Option<&'a str>),
}

/// The authentication preference of a family and its instance settings.
///
/// `source` is the result of `AcpProfile::auth_source`.
pub fn auth_preference<'a>(
    profile: &AcpProfile,
    source: Option<ProviderAuthSource>,
    configured: Option<&'a str>,
) -> AcpAuthPreference<'a> {
    let AcpSignIn::Vendor {
        account,
        credentials,
    } = profile.sign_in
    else {
        return AcpAuthPreference::Configured(configured);
    };
    let credential = credentials
        .iter()
        .find(|credential| Some(credential.source) == source);
    match (credential, account) {
        (Some(credential), _) => AcpAuthPreference::Credential {
            method: credential.method,
            source: credential.source,
        },
        (None, AcpAccountSignIn::Method(method)) => AcpAuthPreference::Account(method),
        (None, AcpAccountSignIn::Saved) => AcpAuthPreference::SavedAccount,
    }
}

/// The method to send in `authenticate`, or `None` when the agent advertises none or uses a
/// saved account by itself.
///
/// The preferred method must be among the advertised ones. A dedicated family that does not
/// advertise it is signed out or did not take the API key, and its other methods are never sent,
/// because they start a sign-in. A generic agent without a configured method fails with the
/// advertised names, because the driver never picks a method itself.
pub fn select_auth_method(
    profile: &AcpProfile,
    preference: AcpAuthPreference<'_>,
    initialize: &AcpInitializeResponse,
) -> ChatResult<Option<String>> {
    let preferred = match preference {
        AcpAuthPreference::SavedAccount | AcpAuthPreference::Credential { method: None, .. } => {
            return Ok(None);
        }
        // Without its method, an agent could use a saved account instead of the credential.
        AcpAuthPreference::Credential { method, .. } => method,
        _ if initialize.auth_methods.is_empty() => return Ok(None),
        AcpAuthPreference::Account(method) => Some(method),
        AcpAuthPreference::Configured(method) => method,
    };
    if let Some(method) = preferred.filter(|method| {
        initialize
            .auth_methods
            .iter()
            .any(|advertised| advertised.id == *method)
    }) {
        return Ok(Some(method.to_string()));
    }
    let message = sign_in_refusal(profile, preference).unwrap_or_else(|| {
        format!(
            "{} requires one of its authentication methods: {}",
            profile.family.display_name,
            initialize
                .auth_methods
                .iter()
                .map(|method| format!("{} ({})", method.name, method.id))
                .collect::<Vec<_>>()
                .join(", ")
        )
    });
    Err(ChatError::new(
        ChatErrorCode::AuthenticationRequired,
        message,
        true,
    ))
}

/// What to tell the person when the agent refuses how the configuration signs in; `None` for a
/// generic agent.
fn sign_in_refusal(profile: &AcpProfile, preference: AcpAuthPreference<'_>) -> Option<String> {
    let provider_name = profile.family.display_name;
    match preference {
        AcpAuthPreference::Account(_) | AcpAuthPreference::SavedAccount => {
            Some(signed_out_message(&profile.family))
        }
        AcpAuthPreference::Credential {
            source: ProviderAuthSource::CloudProject,
            ..
        } => Some(format!(
            "{provider_name} did not accept the configured cloud project"
        )),
        AcpAuthPreference::Credential { .. } => Some(format!(
            "{provider_name} did not accept the configured API key"
        )),
        AcpAuthPreference::Configured(_) => None,
    }
}

/// What a signed-out account needs: the vendor's own sign-in command, run by the person.
pub fn signed_out_message(family: &ProviderFamily) -> String {
    let provider_name = family.display_name;
    match &family.installer {
        Some(installer) => format!(
            "{provider_name} is signed out, so run `{}` in a terminal",
            installer.sign_in
        ),
        None => format!("{provider_name} is signed out"),
    }
}

/// Builds the `mcpServers` list for `session/new` or `session/load`.
///
/// The internal server goes only to an agent that takes HTTP MCP servers. Without that support
/// an organizational session fails closed, because its host tools carry the assignment's
/// authority, and a direct thread runs without host tools.
pub(super) fn acp_mcp_servers(
    provider_name: &str,
    accepts_http_mcp: bool,
    config: Option<&ProviderInternalMcpConfig>,
) -> ChatResult<Value> {
    let servers = match config {
        Some(server) if accepts_http_mcp => vec![McpServer::Http(
            McpServerHttp::new(server.name.clone(), server.url.clone()).headers(vec![
                HttpHeader::new("Authorization", format!("Bearer {}", server.bearer_token)),
            ]),
        )],
        Some(server) if server.organizational_authority => {
            return Err(ChatError::unsupported(format!(
                "{provider_name} did not advertise HTTP MCP servers, so it cannot use the assignment's host tools"
            )));
        }
        Some(_) | None => Vec::new(),
    };
    serde_json::to_value(servers)
        .map_err(|_| ChatError::validation("internalMcp", "ACP MCP server is invalid"))
}

pub async fn apply_provider_configuration(
    profile: &AcpProfile,
    client: &AcpRpcClient,
    session_id: &str,
    setup: &mut AcpSessionSetup,
    requested: AcpRequestedConfiguration<'_>,
    context: &DriverOperationContext,
) -> ChatResult<()> {
    let provider_name = profile.family.display_name;
    let mut applied = Vec::new();
    if let Some(update) = apply_session_model(
        client,
        provider_name,
        session_id,
        setup,
        requested.model_id,
        context,
    )
    .await?
    {
        applied.push(update);
    }
    let updates =
        match resolve_configuration_updates(&setup.config_options, requested.model_options) {
            Ok(updates) => updates,
            Err(error) => {
                rollback_configuration(client, session_id, &applied, context).await;
                return Err(error);
            }
        };
    let requested_mode = resolve_session_mode(profile, setup.modes.as_ref(), requested)?;
    for update in &updates {
        let result = client
            .request(
                "session/set_config_option",
                config_request(session_id, &update.config_id, &update.value),
                context,
            )
            .await;
        match result {
            Ok(result) => {
                let parsed = parse_config_update_response(result, &update.config_id, &update.value);
                let options = match parsed {
                    Ok(options) => options,
                    Err(error) => {
                        let mut rollback = applied.clone();
                        rollback.push(update.clone());
                        rollback_configuration(client, session_id, &rollback, context).await;
                        return Err(error);
                    }
                };
                setup.config_options = options;
                applied.push(update.clone());
            }
            Err(error) => {
                rollback_configuration(client, session_id, &applied, context).await;
                return Err(ChatError::validation(
                    "modelOptions",
                    format!("{provider_name} rejected a model setting: {error}"),
                ));
            }
        }
    }
    if let (Some(mode_id), Some(mode_state)) = (requested_mode, setup.modes.as_mut()) {
        if mode_state.current_mode_id != mode_id {
            if let Some(mode_update) =
                resolve_mode_configuration_update(&setup.config_options, &mode_id)?
            {
                let result = client
                    .request(
                        "session/set_config_option",
                        config_request(session_id, &mode_update.config_id, &mode_update.value),
                        context,
                    )
                    .await;
                let options = match result {
                    Ok(result) => parse_config_update_response(
                        result,
                        &mode_update.config_id,
                        &mode_update.value,
                    ),
                    Err(error) => Err(ChatError::validation(
                        "interactionMode",
                        format!("{provider_name} rejected the requested mode: {error}"),
                    )),
                };
                applied.push(mode_update);
                match options {
                    Ok(options) => setup.config_options = options,
                    Err(error) => {
                        rollback_configuration(client, session_id, &applied, context).await;
                        return Err(error);
                    }
                }
            } else if let Err(error) = client
                .request(
                    "session/set_mode",
                    json!({ "sessionId": session_id, "modeId": mode_id }),
                    context,
                )
                .await
            {
                rollback_configuration(client, session_id, &applied, context).await;
                return Err(ChatError::validation(
                    "interactionMode",
                    format!("{provider_name} rejected the requested mode: {error}"),
                ));
            }
            mode_state.current_mode_id = mode_id;
        }
    }
    // The approvals follow the mode, because a mode can turn them off.
    let approvals = match resolve_approval_update(profile, &setup.config_options, requested) {
        Ok(approvals) => approvals,
        Err(error) => {
            rollback_configuration(client, session_id, &applied, context).await;
            return Err(error);
        }
    };
    if let Some(update) = approvals {
        let result = client
            .request(
                "session/set_config_option",
                config_request(session_id, &update.config_id, &update.value),
                context,
            )
            .await;
        let options = match result {
            Ok(result) => parse_config_update_response(result, &update.config_id, &update.value),
            Err(error) => Err(ChatError::validation(
                "safetyMode",
                format!("{provider_name} rejected the requested permissions: {error}"),
            )),
        };
        match options {
            Ok(options) => setup.config_options = options,
            Err(error) => {
                rollback_configuration(client, session_id, &applied, context).await;
                return Err(error);
            }
        }
    }
    Ok(())
}

/// The agent mode the session has to be in, or `None` for an agent without modes.
///
/// A conversation runs in the family's conversation mode, whatever mode was asked for, because
/// that mode is what keeps the agent's own tools out.
fn resolve_session_mode(
    profile: &AcpProfile,
    modes: Option<&AcpModeState>,
    requested: AcpRequestedConfiguration<'_>,
) -> ChatResult<Option<String>> {
    let provider_name = profile.family.display_name;
    if let Some(conversation) = profile
        .session
        .conversation_mode
        .filter(|_| requested.purpose == AcpSessionPurpose::Conversation)
    {
        return modes
            .into_iter()
            .flat_map(|modes| &modes.available_modes)
            .find(|mode| mode.id == conversation)
            .map(|mode| Some(mode.id.clone()))
            .ok_or_else(|| {
                ChatError::new(
                    ChatErrorCode::Permission,
                    format!("{provider_name} did not load the limits of the conversation"),
                    true,
                )
            });
    }
    let interaction = requested.modes.interaction_mode;
    let modes = modes.filter(|_| {
        !profile
            .session
            .approvals
            .is_some_and(AcpApprovalOption::is_session_mode)
    });
    let mode = modes.and_then(|available| find_mode(available, interaction));
    if mode.is_none() {
        if interaction == InteractionMode::Plan {
            return Err(ChatError::unsupported(format!(
                "{provider_name} did not advertise a native Plan mode"
            )));
        }
        if modes.is_some() {
            return Err(ChatError::unsupported(format!(
                "{provider_name} did not advertise a compatible Build mode"
            )));
        }
    }
    Ok(mode.map(|mode| mode.id.clone()))
}

/// The change that makes the agent ask, or act alone in a direct thread with full access.
fn resolve_approval_update(
    profile: &AcpProfile,
    options: &[AcpConfigOption],
    requested: AcpRequestedConfiguration<'_>,
) -> ChatResult<Option<ResolvedConfigUpdate>> {
    let Some(approvals) = profile.session.approvals else {
        return Ok(None);
    };
    let direct = requested.purpose == AcpSessionPurpose::Direct;
    let safety_mode = requested.modes.safety_mode;
    if direct && safety_mode == SafetyMode::Custom && approvals.custom_keeps_settings {
        return Ok(None);
    }
    let acts_alone = direct && safety_mode == SafetyMode::FullAccess;
    let value = if acts_alone {
        approvals.allow_all
    } else if direct {
        approvals.ask
    } else {
        approvals.conversation
    };
    let offered = options
        .iter()
        .find(|option| option.id == approvals.id)
        .filter(|option| ensure_select_value(option, value).is_ok());
    let Some(option) = offered else {
        // Ganbaru answers the requests of an agent that still asks in full access.
        if acts_alone || approvals.missing_asks && !options.iter().any(|o| o.id == approvals.id) {
            return Ok(None);
        }
        return Err(ChatError::unsupported(format!(
            "{} did not offer to ask before it acts",
            profile.family.display_name
        )));
    };
    Ok(
        (option.current_value.as_str() != Some(value)).then(|| ResolvedConfigUpdate {
            config_id: option.id.clone(),
            value: Value::String(value.to_string()),
            previous_value: option.current_value.clone(),
        }),
    )
}

/// Switches the session to `model_id` when it differs from the current model: through
/// `session/set_model` when the agent advertised a model catalog, otherwise through its `model`
/// config option. Returns the config option change, which a later failure rolls back.
pub(super) async fn apply_session_model(
    client: &AcpRpcClient,
    provider_name: &str,
    session_id: &str,
    setup: &mut AcpSessionSetup,
    model_id: Option<&ModelId>,
    context: &DriverOperationContext,
) -> ChatResult<Option<ResolvedConfigUpdate>> {
    let Some(requested) = model_id.map(ModelId::as_str) else {
        return Ok(None);
    };
    let unlisted = || {
        ChatError::validation(
            "modelId",
            format!("{provider_name} model is not in the advertised catalog"),
        )
    };
    let rejected = |error: AcpRpcFailure| {
        ChatError::validation(
            "modelId",
            format!("{provider_name} rejected the requested model: {error}"),
        )
    };
    let Some(model_state) = setup
        .models
        .as_mut()
        .filter(|models| !models.available_models.is_empty())
    else {
        if !offers_model_choice(&setup.config_options) {
            return Err(ChatError::unsupported(format!(
                "{provider_name} did not advertise dynamic models"
            )));
        }
        let Some(update) =
            resolve_model_update(&setup.config_options, requested).ok_or_else(unlisted)?
        else {
            return Ok(None);
        };
        let result = client
            .request(
                "session/set_config_option",
                config_request(session_id, &update.config_id, &update.value),
                context,
            )
            .await
            .map_err(rejected)?;
        match parse_config_update_response(result, &update.config_id, &update.value) {
            Ok(options) => setup.config_options = options,
            Err(error) => {
                rollback_configuration(client, session_id, &[update], context).await;
                return Err(error);
            }
        }
        return Ok(Some(update));
    };
    if !model_state.admits(requested) {
        return Err(unlisted());
    }
    if model_state.current_model_id != requested {
        client
            .request(
                "session/set_model",
                json!({ "sessionId": session_id, "modelId": requested }),
                context,
            )
            .await
            .map_err(rejected)?;
        model_state.current_model_id = requested.to_string();
    }
    Ok(None)
}

async fn rollback_configuration(
    client: &AcpRpcClient,
    session_id: &str,
    applied: &[ResolvedConfigUpdate],
    context: &DriverOperationContext,
) {
    for update in applied.iter().rev() {
        let _ = client
            .request(
                "session/set_config_option",
                config_request(session_id, &update.config_id, &update.previous_value),
                context,
            )
            .await;
    }
}

fn config_request(session_id: &str, config_id: &str, value: &Value) -> Value {
    match value {
        Value::Bool(value) => json!({
            "sessionId": session_id,
            "configId": config_id,
            "type": "boolean",
            "value": value,
        }),
        Value::String(value) => json!({
            "sessionId": session_id,
            "configId": config_id,
            "value": value,
        }),
        _ => json!({
            "sessionId": session_id,
            "configId": config_id,
            "value": value,
        }),
    }
}

/// Refuses to resume with an agent that cannot load an earlier session. The earlier session is
/// unreachable, so the error reports it as not found and callers start a new session.
pub fn require_session_loading(
    initialize: &AcpInitializeResponse,
    provider_name: &str,
) -> ChatResult<()> {
    if initialize.agent_capabilities.load_session {
        return Ok(());
    }
    Err(ChatError::new(
        ChatErrorCode::ResumeNotFound,
        format!("{provider_name} did not advertise ACP session loading"),
        true,
    ))
}

/// Refuses to load a session the agent does not list for `workspace`.
async fn require_listed_session(
    client: &AcpRpcClient,
    session_id: &str,
    workspace: &str,
    context: &DriverOperationContext,
) -> ChatResult<()> {
    let mut cursor: Option<String> = None;
    for _ in 0..MAX_SESSION_LIST_PAGES {
        let mut params = json!({ "cwd": workspace });
        if let Some(cursor) = &cursor {
            params["cursor"] = json!(cursor);
        }
        let page = client
            .request("session/list", params, context)
            .await
            .map_err(|error| error.to_chat_error("session list"))?;
        let sessions = page
            .get("sessions")
            .and_then(Value::as_array)
            .ok_or_else(|| protocol_error("session list"))?;
        if sessions
            .iter()
            .any(|session| session.get("sessionId").and_then(Value::as_str) == Some(session_id))
        {
            return Ok(());
        }
        let next = page.get("nextCursor").and_then(Value::as_str);
        if next.is_none() || next == cursor.as_deref() {
            return Err(session_not_found(session_id));
        }
        cursor = next.map(str::to_string);
    }
    Err(protocol_error("session list length"))
}

fn session_not_found(session_id: &str) -> ChatError {
    ChatError::new(
        ChatErrorCode::ResumeNotFound,
        format!("ACP provider session {session_id} was not found"),
        true,
    )
}

fn session_load_error(error: AcpRpcFailure, session_id: &str) -> ChatError {
    if let AcpRpcFailure::Remote { code, message } = &error {
        if confirmed_session_not_found(*code, message) {
            return session_not_found(session_id);
        }
    }
    error.to_chat_error("session load")
}

fn authentication_error(
    profile: &AcpProfile,
    preference: AcpAuthPreference<'_>,
    error: AcpRpcFailure,
    operation: &str,
) -> ChatError {
    if let AcpRpcFailure::Remote { code, message } = &error {
        let lower = message.to_ascii_lowercase();
        if *code == -32000
            && ["auth", "login", "log in", "sign in", "credential"]
                .iter()
                .any(|word| lower.contains(word))
        {
            return ChatError::new(
                ChatErrorCode::AuthenticationRequired,
                sign_in_refusal(profile, preference)
                    .unwrap_or_else(|| "ACP provider authentication is required".to_string()),
                true,
            );
        }
    }
    error.to_chat_error(operation)
}
