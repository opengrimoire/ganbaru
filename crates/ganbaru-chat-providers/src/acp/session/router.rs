use super::callbacks::*;
use super::*;
use crate::acp::driver::SESSION_FORCE_STOP;

pub fn spawn_acp_router(resources: AcpRouterResources) -> JoinHandle<()> {
    tokio::spawn(async move {
        route_inbound(resources).await;
    })
}

async fn route_inbound(mut resources: AcpRouterResources) {
    while let Some(message) = resources.inbound.recv().await {
        let result = match message {
            AcpInboundMessage::Notification { method, params } => {
                handle_notification(&resources, &method, params).await
            }
            AcpInboundMessage::Request { id, method, params } => {
                handle_request(&resources, id, &method, params).await
            }
            AcpInboundMessage::Malformed { reason, .. } => {
                Err(protocol_error(&format!("JSON-RPC message: {reason}")))
            }
            AcpInboundMessage::Closed => break,
        };
        if let Err(error) = result {
            resources.terminal_callbacks.shutdown();
            let reason = error.message.clone();
            fail_session(&resources, error, "transport/route", &reason, Vec::new()).await;
            return;
        }
    }
    resources.terminal_callbacks.shutdown();
    if resources.lifecycle.is_stopping() {
        return;
    }
    let mut leading = Vec::new();
    if reached_memory_limit(resources.memory_limit.as_ref()).await {
        let warning = resources
            .route
            .lock()
            .map_err(|_| driver_state_error())
            .and_then(|state| {
                resources.normalizer.external_event(
                    &state,
                    "transport/memory_limit",
                    None,
                    CanonicalEvent::RuntimeWarning(memory_limit_warning()),
                )
            });
        leading.extend(warning);
    }
    let provider_name = resources.profile.family.display_name;
    fail_session(
        &resources,
        ChatError::new(
            ChatErrorCode::TransportUnavailable,
            format!("{provider_name} ACP transport closed unexpectedly"),
            true,
        ),
        "transport/closed",
        &format!("{provider_name} ACP transport closed"),
        leading,
    )
    .await;
}

/// Fails the session once: emits `leading`, interrupts the running turn with `reason`, reports
/// the session failed, and stops the provider process. A session that is stopping, or that
/// another task already failed, is left alone.
async fn fail_session(
    resources: &AcpRouterResources,
    error: ChatError,
    source: &str,
    reason: &str,
    leading: Vec<CanonicalRuntimeEvent>,
) {
    if !resources.lifecycle.fail(error) {
        return;
    }
    let failed = resources
        .route
        .lock()
        .map_err(|_| driver_state_error())
        .and_then(|mut state| resources.normalizer.failed(&mut state, source, reason));
    match failed {
        Ok(failed) => {
            if let Err(error) =
                emit_events(&resources.sink, leading.into_iter().chain(failed)).await
            {
                resources.lifecycle.replace_failure(error);
            }
        }
        Err(error) => resources.lifecycle.replace_failure(error),
    }
    let _ = resources.kill.kill(SESSION_FORCE_STOP).await;
}

/// Emits every event and flushes, returning the first failure.
async fn emit_events(
    sink: &Arc<dyn ProviderEventSink>,
    events: impl IntoIterator<Item = CanonicalRuntimeEvent>,
) -> ChatResult<()> {
    for event in events {
        sink.emit(event).await?;
    }
    sink.flush().await
}

/// Prefixes of notifications a client may ignore: vendor extensions, and messages about the
/// transport. An agent that cancels its own permission request sends one of the second kind, and
/// the end of the turn settles that request.
const OPTIONAL_METHOD_PREFIXES: [&str; 2] = ["_", "$/"];

async fn handle_notification(
    resources: &AcpRouterResources,
    method: &str,
    params: Value,
) -> ChatResult<()> {
    if OPTIONAL_METHOD_PREFIXES
        .iter()
        .any(|prefix| method.starts_with(prefix))
    {
        return Ok(());
    }
    if let Some(guard) = resources.conversation_guard.as_ref()
        && method == "session/update"
    {
        guard.check_update(&params)?;
    }
    let events = {
        let mut state = resources.route.lock().map_err(|_| driver_state_error())?;
        match method {
            "session/update" => resources
                .normalizer
                .normalize_session_update(&mut state, params)?,
            _ => vec![resources.normalizer.external_event(
                &state,
                method,
                None,
                CanonicalEvent::Unknown(UnknownEvent {
                    source_type: format!("acp/notification/{method}"),
                    summary: format!(
                        "{} emitted an unsupported ACP notification",
                        resources.profile.family.display_name
                    ),
                    safe_payload: Some(safe_shape(&params)),
                }),
            )?],
        }
    };
    for event in events {
        resources.sink.emit(event).await?;
    }
    Ok(())
}

async fn handle_request(
    resources: &AcpRouterResources,
    rpc_id: Value,
    method: &str,
    params: Value,
) -> ChatResult<()> {
    if !resources.callbacks.allows(method) {
        return reject_request(resources, rpc_id, method, params).await;
    }
    match method {
        "session/request_permission" => handle_permission(resources, rpc_id, params).await,
        "fs/read_text_file" => handle_read_text_file(resources, rpc_id, params).await,
        "fs/write_text_file" => handle_write_text_file(resources, rpc_id, params).await,
        "terminal/create" => handle_terminal_create(resources, rpc_id, params).await,
        "terminal/output" => handle_terminal_output(resources, rpc_id, params).await,
        "terminal/wait_for_exit" => handle_terminal_wait(resources, rpc_id, params).await,
        "terminal/kill" => handle_terminal_kill(resources, rpc_id, params).await,
        "terminal/release" => handle_terminal_release(resources, rpc_id, params).await,
        _ => match resources.profile.request(method) {
            Some(AcpRequestExtension::QuestionForm) => {
                handle_xai_question(resources, rpc_id, params).await
            }
            Some(AcpRequestExtension::Plan) => handle_plan(resources, rpc_id, params).await,
            Some(AcpRequestExtension::Declined) => decline_request(resources, rpc_id).await,
            None => reject_request(resources, rpc_id, method, params).await,
        },
    }
}

async fn handle_plan(
    resources: &AcpRouterResources,
    rpc_id: Value,
    params: Value,
) -> ChatResult<()> {
    let event = {
        let state = resources.route.lock().map_err(|_| driver_state_error())?;
        resources
            .normalizer
            .normalize_create_plan(&state, &params)?
    };
    resources.sink.emit(event).await?;
    resources
        .client
        .respond(rpc_id, json!({ "outcome": { "outcome": "accepted" } }))
        .await
        .map_err(|error| error.to_chat_error("plan response"))
}

/// Answers a request of an extension the profile does not name or a callback it does not offer.
async fn reject_request(
    resources: &AcpRouterResources,
    rpc_id: Value,
    method: &str,
    params: Value,
) -> ChatResult<()> {
    let event = {
        let state = resources.route.lock().map_err(|_| driver_state_error())?;
        resources.normalizer.external_event(
            &state,
            method,
            None,
            CanonicalEvent::Unknown(UnknownEvent {
                source_type: format!("acp/request/{method}"),
                summary: format!(
                    "{} requested an unsupported ACP extension",
                    resources.profile.family.display_name
                ),
                safe_payload: Some(safe_shape(&params)),
            }),
        )?
    };
    resources.sink.emit(event).await?;
    decline_request(resources, rpc_id).await
}

/// Tells the agent that Ganbaru does not answer the method.
async fn decline_request(resources: &AcpRouterResources, rpc_id: Value) -> ChatResult<()> {
    resources
        .client
        .respond_error(rpc_id, -32601, "Method not supported by Ganbaru")
        .await
        .map_err(|error| error.to_chat_error("extension rejection"))
}

async fn handle_xai_question(
    resources: &AcpRouterResources,
    rpc_id: Value,
    params: Value,
) -> ChatResult<()> {
    let params_object = params
        .as_object()
        .ok_or_else(|| protocol_error("xAI question parameters"))?;
    let question_object = params_object
        .get("params")
        .and_then(Value::as_object)
        .unwrap_or(params_object);
    let question_session_id = question_object
        .get("sessionId")
        .and_then(Value::as_str)
        .ok_or_else(|| protocol_error("xAI question session ID"))?;
    let expected_session_id = resources
        .route
        .lock()
        .map_err(|_| driver_state_error())?
        .provider_thread_id
        .clone();
    if question_session_id != expected_session_id {
        return Err(protocol_error("xAI question session ID"));
    }
    let (parsed, questions) = parse_xai_question(&params)?;
    let event = {
        let state = resources.route.lock().map_err(|_| driver_state_error())?;
        resources.normalizer.external_event(
            &state,
            "x.ai/ask_user_question",
            Some(parsed.provider_request_id.clone()),
            CanonicalEvent::UserInputRequested(parsed.request),
        )?
    };
    // The request is pending before anyone can see it, so a fast answer always finds it.
    insert_pending(
        &resources.pending,
        parsed.provider_request_id.clone(),
        PendingAcpRequest {
            rpc_id,
            kind: PendingAcpRequestKind::UserInput { questions },
        },
    )?;
    emit_or_forget(resources, event, &parsed.provider_request_id).await
}

/// Emits the event that opens the pending request `request_id`, and forgets the request when the
/// event cannot be delivered.
async fn emit_or_forget(
    resources: &AcpRouterResources,
    event: CanonicalRuntimeEvent,
    request_id: &ProviderRequestId,
) -> ChatResult<()> {
    let emitted = resources.sink.emit(event).await;
    if emitted.is_err() {
        let _ = take_pending(&resources.pending, request_id);
    }
    emitted
}

async fn handle_permission(
    resources: &AcpRouterResources,
    rpc_id: Value,
    mut params: Value,
) -> ChatResult<()> {
    let host_tool = match resources.conversation_guard.as_ref() {
        Some(guard) => guard.host_tool(&params).map(Some),
        None => Ok(None),
    };
    let (parsed, safety_mode) = {
        let state = resources.route.lock().map_err(|_| driver_state_error())?;
        state.complete_permission(&mut params);
        (
            parse_permission(&params, &state.workspace)?,
            state.modes.safety_mode,
        )
    };
    match host_tool {
        Err(violation) => {
            let _ = resources
                .client
                .respond(rpc_id, json!({ "outcome": { "outcome": "cancelled" } }))
                .await;
            return Err(violation);
        }
        // The grant of the assignment already answered for these, so nobody is asked.
        Ok(Some(HostTool::PreApproved)) => {
            if let Some(option) = parsed
                .options
                .iter()
                .find(|option| option.kind == "allow_once")
            {
                return resources
                    .client
                    .respond(
                        rpc_id,
                        json!({
                            "outcome": { "outcome": "selected", "optionId": option.option_id }
                        }),
                    )
                    .await
                    .map_err(|error| error.to_chat_error("host tool permission response"));
            }
        }
        Ok(Some(HostTool::NeedsApproval) | None) => {}
    }
    let opened = {
        let state = resources.route.lock().map_err(|_| driver_state_error())?;
        resources.normalizer.external_event(
            &state,
            "session/request_permission",
            Some(parsed.provider_request_id.clone()),
            CanonicalEvent::RequestOpened(parsed.request.clone()),
        )?
    };
    let Some(option) = auto_permission_option(&parsed, safety_mode).cloned() else {
        // The request is pending before anyone can see it, so a fast answer always finds it.
        insert_pending(
            &resources.pending,
            parsed.provider_request_id.clone(),
            PendingAcpRequest {
                rpc_id,
                kind: PendingAcpRequestKind::Approval {
                    options: parsed.options,
                },
            },
        )?;
        return emit_or_forget(resources, opened, &parsed.provider_request_id).await;
    };
    resources.sink.emit(opened).await?;
    {
        let decision = ApprovalDecision {
            kind: if option.kind == "allow_always" {
                ApprovalDecisionKind::AllowSession
            } else {
                ApprovalDecisionKind::AllowOnce
            },
            provider_option_id: Some(option.option_id.clone()),
            updated_tool_input: None,
        };
        resources
            .client
            .respond(
                rpc_id,
                json!({
                    "outcome": { "outcome": "selected", "optionId": option.option_id }
                }),
            )
            .await
            .map_err(|error| error.to_chat_error("automatic permission response"))?;
        let resolved = {
            let state = resources.route.lock().map_err(|_| driver_state_error())?;
            resources.normalizer.external_event(
                &state,
                "session/request_permission/resolved",
                Some(parsed.provider_request_id.clone()),
                CanonicalEvent::RequestResolved(RequestResolvedEvent {
                    request_id: parsed.provider_request_id,
                    state: RequestResolutionState::Resolved,
                    decision: Some(decision),
                }),
            )?
        };
        resources.sink.emit(resolved).await?;
    }
    Ok(())
}

pub fn take_pending(
    pending: &PendingAcpRequests,
    request_id: &ProviderRequestId,
) -> ChatResult<PendingAcpRequest> {
    pending
        .lock()
        .map_err(|_| driver_state_error())?
        .remove(request_id)
        .ok_or_else(|| {
            ChatError::new(
                ChatErrorCode::Conflict,
                "ACP provider request is no longer pending",
                false,
            )
        })
}

pub fn restore_pending(
    pending: &PendingAcpRequests,
    request_id: ProviderRequestId,
    request: PendingAcpRequest,
) {
    if let Ok(mut pending) = pending.lock() {
        pending.insert(request_id, request);
    }
}

fn insert_pending(
    pending: &PendingAcpRequests,
    request_id: ProviderRequestId,
    request: PendingAcpRequest,
) -> ChatResult<()> {
    let mut pending = pending.lock().map_err(|_| driver_state_error())?;
    if pending.len() >= 64 || pending.contains_key(&request_id) {
        return Err(ChatError::new(
            ChatErrorCode::Conflict,
            "ACP provider emitted a duplicate or excessive pending request",
            false,
        ));
    }
    pending.insert(request_id, request);
    Ok(())
}
