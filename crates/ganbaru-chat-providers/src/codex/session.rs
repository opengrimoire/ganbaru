//! Live Codex session routing, approvals, and structured input.

use super::capacity_retry::{CodexRetryResources, begin_capacity_retry};
use super::normalizer::{CodexEventNormalizer, CodexRouteState};
use super::permission_subject::permission_subject;
use super::transport::{
    CodexInboundMessage, CodexRpcClient, CodexRpcFailure, OVERSIZED_MESSAGE_ERROR,
};
use crate::events::*;
use crate::live_session::{ConnectionKill, LiveSessionLifecycle};
use crate::models::*;
use crate::process::systemd_scope::{memory_limit_warning, reached_memory_limit};
use crate::{DriverOperationContext, ProviderEventSink};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

/// How long a failed session waits for the app-server to exit after it is force stopped.
const SESSION_FAILURE_FORCE_STOP: Duration = Duration::from_secs(2);
const MAX_REQUEST_TEXT_BYTES: usize = 64 * 1024;
const MAX_QUESTIONS: usize = 16;
const MAX_OPTIONS_PER_QUESTION: usize = 32;
/// Largest write root an approval shows as a session grant. Allow for session is withheld for
/// longer roots, because the grant could not be shown in full.
const MAX_GRANT_ROOT_BYTES: usize = 4 * 1024;
/// The Codex server request that relays an MCP elicitation.
pub(super) const ELICITATION_REQUEST_METHOD: &str = "mcpServer/elicitation/request";
/// Byte limit of the MCP server name a declined elicitation warning shows.
const MAX_ELICITATION_SERVER_BYTES: usize = 256;

#[derive(Clone, Debug)]
pub enum PendingCodexRequestKind {
    Approval {
        allowed_provider_decisions: Vec<String>,
        response: CodexApprovalResponse,
    },
    UserInput {
        option_labels: HashMap<String, HashMap<String, String>>,
        secret_question_ids: BTreeSet<String>,
    },
}

#[derive(Clone, Debug)]
pub enum CodexApprovalResponse {
    Decision,
    Permissions { requested: Value },
}

#[derive(Clone, Debug)]
pub struct PendingCodexRequest {
    pub rpc_id: Value,
    pub provider_request_id: ProviderRequestId,
    pub chat_turn_id: Option<ChatTurnId>,
    pub provider_turn_id: Option<ProviderTurnId>,
    pub provider_item_id: Option<ProviderItemId>,
    pub kind: PendingCodexRequestKind,
}

#[derive(Clone, Debug)]
struct CodexRequestProvenance {
    chat_turn_id: Option<ChatTurnId>,
    provider_turn_id: Option<ProviderTurnId>,
    provider_item_id: Option<ProviderItemId>,
}

pub type PendingCodexRequests = Arc<Mutex<HashMap<ProviderRequestId, PendingCodexRequest>>>;

pub struct CodexRouterResources {
    pub client: CodexRpcClient,
    pub inbound: mpsc::Receiver<CodexInboundMessage>,
    pub normalizer: Arc<CodexEventNormalizer>,
    pub route: Arc<Mutex<CodexRouteState>>,
    pub pending_requests: PendingCodexRequests,
    pub sink: Arc<dyn ProviderEventSink>,
    pub provider_thread_sender: watch::Sender<Option<String>>,
    pub lifecycle: LiveSessionLifecycle,
    /// Stops the provider process when the session fails.
    pub kill: ConnectionKill,
    pub organizational: bool,
    /// Tells whether the resource scope's memory ceiling stopped the provider; `None` when unscoped.
    pub memory_limit: Option<crate::process::systemd_scope::MemoryLimitWatch>,
}

impl CodexRouterResources {
    fn retry_resources(&self) -> CodexRetryResources {
        CodexRetryResources {
            client: self.client.clone(),
            route: Arc::clone(&self.route),
            normalizer: Arc::clone(&self.normalizer),
            sink: Arc::clone(&self.sink),
            lifecycle: self.lifecycle.clone(),
        }
    }
}

/// Cancels the armed capacity retry when the session ends, so no retry starts on a closed
/// connection.
fn cancel_capacity_retry(resources: &CodexRouterResources) {
    if let Ok(mut state) = resources.route.lock() {
        state.cancel_capacity_retry();
    }
}

pub fn spawn_codex_router(resources: CodexRouterResources) -> JoinHandle<()> {
    tokio::spawn(run_codex_router(resources))
}

async fn run_codex_router(mut resources: CodexRouterResources) {
    while let Some(message) = resources.inbound.recv().await {
        let result = match message {
            CodexInboundMessage::Notification { method, params } => {
                route_notification(&resources, &method, params).await
            }
            CodexInboundMessage::Request { id, method, params } => {
                route_server_request(&resources, id, &method, params).await
            }
            CodexInboundMessage::Malformed {
                reason,
                byte_length,
            } => {
                let event = resources
                    .route
                    .lock()
                    .map_err(|_| router_state_error())
                    .and_then(|state| {
                        resources
                            .normalizer
                            .malformed_event(&state, &reason, byte_length)
                    });
                emit_events(&resources.sink, event.map(|event| vec![event])).await
            }
            CodexInboundMessage::Oversized { byte_length } => {
                route_oversized(&resources, byte_length).await;
                return;
            }
            CodexInboundMessage::Closed => {
                route_closed(&resources).await;
                return;
            }
        };
        if let Err(error) = result {
            route_failed(&resources, error).await;
            return;
        }
    }
    route_closed(&resources).await;
}

async fn route_notification(
    resources: &CodexRouterResources,
    method: &str,
    params: Value,
) -> ChatResult<()> {
    if method == "serverRequest/resolved" {
        resolve_provider_cleared_request(resources, &params).await?;
    }
    if method == "turn/completed"
        && begin_capacity_retry(&resources.retry_resources(), &params).await?
    {
        return Ok(());
    }
    let (events, provider_thread) = {
        let mut state = resources.route.lock().map_err(|_| router_state_error())?;
        let events = resources
            .normalizer
            .normalize_notification(&mut state, method, params)?;
        (events, state.provider_thread_id.clone())
    };
    if provider_thread.is_some() {
        let _ = resources.provider_thread_sender.send(provider_thread);
    }
    emit_events(&resources.sink, Ok(events)).await
}

async fn route_server_request(
    resources: &CodexRouterResources,
    rpc_id: Value,
    method: &str,
    params: Value,
) -> ChatResult<()> {
    let provider_request_id = provider_request_id(&resources.normalizer.session_id(), &rpc_id)?;
    let object = params
        .as_object()
        .ok_or_else(|| protocol_error("server request params"))?;
    let route = resources
        .route
        .lock()
        .map_err(|_| router_state_error())?
        .clone();
    let provenance = CodexRequestProvenance {
        chat_turn_id: route.turn().chat_turn().cloned(),
        provider_turn_id: text(object, "turnId")
            .and_then(|value| ProviderTurnId::new(value.to_string()).ok()),
        provider_item_id: text(object, "itemId")
            .and_then(|value| ProviderItemId::new(value.to_string()).ok()),
    };
    if resources.organizational
        && deny_organizational_authority_escalation(
            resources,
            rpc_id.clone(),
            method,
            &route,
            &provenance,
        )
        .await?
    {
        return Ok(());
    }
    if method == ELICITATION_REQUEST_METHOD {
        return decline_elicitation(
            resources,
            rpc_id,
            object,
            &route,
            provider_request_id,
            provenance,
        )
        .await;
    }
    let (pending_kind, event) = match method {
        "item/commandExecution/requestApproval" => {
            let title = text(object, "command")
                .map(|value| bounded_text(value, MAX_REQUEST_TEXT_BYTES))
                .unwrap_or_else(|| "Run command".to_string());
            approval_request(
                &provider_request_id,
                CanonicalRequestKind::CommandExecution,
                title,
                command_approval_detail(object),
                approval_display(method, object),
                CodexApprovalResponse::Decision,
                json!({
                    "hasCommandActions": object.get("commandActions").is_some(),
                    "hasNetworkContext": object.get("networkApprovalContext").is_some(),
                }),
            )
        }
        "item/fileChange/requestApproval" => approval_request(
            &provider_request_id,
            CanonicalRequestKind::FileChange,
            "Apply file changes".to_string(),
            text(object, "reason").map(|value| bounded_text(value, MAX_REQUEST_TEXT_BYTES)),
            approval_display(method, object),
            CodexApprovalResponse::Decision,
            json!({ "requestsAdditionalRoot": object.get("grantRoot").is_some() }),
        ),
        "item/permissions/requestApproval" => {
            let requested = object
                .get("permissions")
                .filter(|value| value.is_object())
                .cloned()
                .ok_or_else(|| protocol_error("permissions"))?;
            approval_request(
                &provider_request_id,
                CanonicalRequestKind::ToolInput,
                "Grant requested permissions".to_string(),
                text(object, "reason").map(|value| bounded_text(value, MAX_REQUEST_TEXT_BYTES)),
                approval_display(method, object),
                CodexApprovalResponse::Permissions {
                    requested: requested.clone(),
                },
                permission_summary(&requested),
            )
        }
        "item/tool/requestUserInput" => structured_input_request(&provider_request_id, object)?,
        _ => {
            resources
                .client
                .respond_error(rpc_id, -32601, "Unsupported Codex server request")
                .await
                .map_err(|error| error.to_chat_error("server request response"))?;
            let unknown = resources.normalizer.request_event(
                &route,
                provider_request_id,
                provenance.provider_turn_id,
                provenance.provider_item_id,
                provenance.chat_turn_id,
                CanonicalEvent::Unknown(UnknownEvent {
                    source_type: method.to_string(),
                    summary: "OpenAI requested an unsupported client operation".to_string(),
                    safe_payload: Some(VersionedJson {
                        schema_version: 1,
                        value: json!({ "keys": bounded_keys(object) }),
                    }),
                }),
            )?;
            return resources.sink.emit(unknown).await;
        }
    };
    let pending = PendingCodexRequest {
        rpc_id,
        provider_request_id: provider_request_id.clone(),
        chat_turn_id: provenance.chat_turn_id.clone(),
        provider_turn_id: provenance.provider_turn_id.clone(),
        provider_item_id: provenance.provider_item_id.clone(),
        kind: pending_kind,
    };
    {
        let mut requests = resources
            .pending_requests
            .lock()
            .map_err(|_| router_state_error())?;
        if requests.contains_key(&provider_request_id) {
            return Err(protocol_error("duplicate provider request ID"));
        }
        requests.insert(provider_request_id.clone(), pending);
    }
    let canonical = resources.normalizer.request_event(
        &route,
        provider_request_id.clone(),
        provenance.provider_turn_id,
        provenance.provider_item_id,
        provenance.chat_turn_id,
        event,
    )?;
    if let Err(error) = resources.sink.emit(canonical).await {
        if let Ok(mut requests) = resources.pending_requests.lock() {
            requests.remove(&provider_request_id);
        }
        return Err(error);
    }
    Ok(())
}

/// Declines an MCP elicitation and records a warning, so the MCP server continues without the
/// answer instead of waiting. Ganbaru has no elicitation form, and an explicit decline tells the
/// server that no user input will arrive.
async fn decline_elicitation(
    resources: &CodexRouterResources,
    rpc_id: Value,
    object: &Map<String, Value>,
    route: &CodexRouteState,
    provider_request_id: ProviderRequestId,
    provenance: CodexRequestProvenance,
) -> ChatResult<()> {
    resources
        .client
        .respond(rpc_id, json!({ "action": "decline" }))
        .await
        .map_err(|error| error.to_chat_error("elicitation response"))?;
    let server = text(object, "serverName")
        .map(|value| bounded_text(value, MAX_ELICITATION_SERVER_BYTES))
        .unwrap_or_else(|| "An MCP server".to_string());
    let warning = resources.normalizer.request_event(
        route,
        provider_request_id,
        provenance.provider_turn_id,
        None,
        provenance.chat_turn_id,
        CanonicalEvent::RuntimeWarning(NotificationEvent {
            code: "codex_elicitation_declined".to_string(),
            title: "MCP input request declined".to_string(),
            detail: Some(format!(
                "{server} asked for input that Ganbaru cannot collect, so the request was declined"
            )),
        }),
    )?;
    resources.sink.emit(warning).await
}

/// Declines every native Codex approval of an organizational session, whatever thread sent it.
///
/// Codex asks for these only after its sandbox refused a write or command, and accepting one
/// retries the operation outside the sandbox, even when the request names no wider root, so no
/// answer other than decline keeps the scope. Requests from subagent threads carry their own
/// thread ids and are declined the same way.
async fn deny_organizational_authority_escalation(
    resources: &CodexRouterResources,
    rpc_id: Value,
    method: &str,
    route: &CodexRouteState,
    provenance: &CodexRequestProvenance,
) -> ChatResult<bool> {
    let Some(response) = organizational_approval_denial(method) else {
        return Ok(false);
    };
    resources
        .client
        .respond(rpc_id, response)
        .await
        .map_err(|error| error.to_chat_error("organizational authority denial"))?;
    resources
        .sink
        .emit(resources.normalizer.event(
            route,
            "organizational/authority-denied",
            provenance.chat_turn_id.clone(),
            provenance.provider_turn_id.clone(),
            provenance.provider_item_id.clone(),
            CanonicalEvent::RuntimeWarning(NotificationEvent {
                code: "codex_organizational_authority_escalation_denied".to_string(),
                title: "OpenAI authority expansion was denied".to_string(),
                detail: Some(
                    "The organizational assignment keeps its original channel, folder, network, and runtime boundaries."
                        .to_string(),
                ),
            }),
        )?)
        .await?;
    Ok(true)
}

/// The answer that refuses a native approval request of an organizational session, or none for
/// a request that is not a native approval.
pub(super) fn organizational_approval_denial(method: &str) -> Option<Value> {
    match method {
        "item/permissions/requestApproval" => Some(json!({
            "permissions": {},
            "scope": "turn",
        })),
        "item/fileChange/requestApproval" | "item/commandExecution/requestApproval" => {
            Some(json!({ "decision": "decline" }))
        }
        _ => None,
    }
}

/// What a Codex approval panel shows besides the provider's title, and whether Allow for session
/// may be offered.
#[derive(Debug, PartialEq)]
pub(super) struct CodexApprovalDisplay {
    pub subject: Option<ApprovalSubject>,
    pub session_grants: Vec<SessionPermissionGrant>,
    pub allow_session: bool,
}

/// Builds the subject and session grants of a Codex approval from the request itself.
///
/// A command shows its text and working directory. A file change that names `grantRoot` asks for
/// writes under that root for the rest of the session, so the root is shown as the subject and as
/// the grant Allow for session gives; when the root cannot be shown in full, Allow for session is
/// not offered. A permission request shows each access it asks for, and offers Allow for
/// session only when the subject states all of them.
pub(super) fn approval_display(method: &str, object: &Map<String, Value>) -> CodexApprovalDisplay {
    let mut display = CodexApprovalDisplay {
        subject: None,
        session_grants: Vec::new(),
        allow_session: true,
    };
    match method {
        "item/commandExecution/requestApproval" => {
            display.subject = text(object, "command")
                .filter(|command| !command.is_empty())
                .map(|command| {
                    let location = text(object, "cwd").filter(|cwd| !cwd.is_empty());
                    ApprovalSubject {
                        kind: ApprovalSubjectKind::Command,
                        text: bounded_text(command, MAX_REQUEST_TEXT_BYTES),
                        location: location.map(|cwd| bounded_text(cwd, MAX_REQUEST_TEXT_BYTES)),
                        truncated: command.len() > MAX_REQUEST_TEXT_BYTES
                            || location.is_some_and(|cwd| cwd.len() > MAX_REQUEST_TEXT_BYTES),
                    }
                });
        }
        "item/fileChange/requestApproval" => match object.get("grantRoot") {
            None | Some(Value::Null) => {}
            Some(Value::String(root)) if !root.is_empty() && root.len() <= MAX_GRANT_ROOT_BYTES => {
                display.subject = Some(ApprovalSubject {
                    kind: ApprovalSubjectKind::Path,
                    text: root.clone(),
                    location: None,
                    truncated: false,
                });
                display
                    .session_grants
                    .push(SessionPermissionGrant::Directory { path: root.clone() });
            }
            Some(_) => display.allow_session = false,
        },
        "item/permissions/requestApproval" => {
            display.subject = permission_subject(object);
            display.allow_session = display
                .subject
                .as_ref()
                .is_none_or(|subject| !subject.truncated);
        }
        _ => {}
    }
    display
}

/// The detail of a command approval: the network host it asks for, when it names one, and the
/// provider's reason.
pub(super) fn command_approval_detail(object: &Map<String, Value>) -> Option<String> {
    let network = object
        .get("networkApprovalContext")
        .and_then(Value::as_object)
        .map(|context| {
            let host = text(context, "host")
                .filter(|host| !host.is_empty())
                .unwrap_or("an unnamed host");
            match text(context, "protocol") {
                Some(protocol) => format!("Network access to {host} ({protocol})."),
                None => format!("Network access to {host}."),
            }
        });
    let detail = [network.as_deref(), text(object, "reason")]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    (!detail.is_empty()).then(|| bounded_text(&detail, MAX_REQUEST_TEXT_BYTES))
}

fn approval_request(
    request_id: &ProviderRequestId,
    kind: CanonicalRequestKind,
    title: String,
    detail: Option<String>,
    display: CodexApprovalDisplay,
    response: CodexApprovalResponse,
    safe_payload: Value,
) -> (PendingCodexRequestKind, CanonicalEvent) {
    let decisions = [
        ("accept", "Allow once", ApprovalDecisionKind::AllowOnce),
        (
            "acceptForSession",
            "Allow for session",
            ApprovalDecisionKind::AllowSession,
        ),
        ("decline", "Deny", ApprovalDecisionKind::Deny),
        ("cancel", "Cancel turn", ApprovalDecisionKind::Cancel),
    ]
    .into_iter()
    .filter(|(_, _, decision_kind)| {
        display.allow_session || *decision_kind != ApprovalDecisionKind::AllowSession
    })
    .collect::<Vec<_>>();
    let allowed_provider_decisions = decisions
        .iter()
        .map(|(id, _, _)| (*id).to_string())
        .collect();
    let allowed_decisions = decisions
        .into_iter()
        .map(|(id, label, decision_kind)| ApprovalDecisionOption {
            id: id.to_string(),
            label: label.to_string(),
            decision_kind,
            description: None,
        })
        .collect();
    (
        PendingCodexRequestKind::Approval {
            allowed_provider_decisions,
            response,
        },
        CanonicalEvent::RequestOpened(RequestOpenedEvent {
            request_id: request_id.clone(),
            kind,
            title,
            detail,
            allowed_decisions,
            safe_payload: VersionedJson {
                schema_version: 1,
                value: safe_payload,
            },
            subject: display.subject,
            session_grants: display.session_grants,
        }),
    )
}

fn structured_input_request(
    request_id: &ProviderRequestId,
    object: &Map<String, Value>,
) -> ChatResult<(PendingCodexRequestKind, CanonicalEvent)> {
    let questions = object
        .get("questions")
        .and_then(Value::as_array)
        .ok_or_else(|| protocol_error("request_user_input questions"))?;
    if questions.is_empty() || questions.len() > MAX_QUESTIONS {
        return Err(protocol_error("request_user_input question count"));
    }
    let mut option_labels = HashMap::new();
    let mut secret_question_ids = BTreeSet::new();
    let mut canonical_questions = Vec::new();
    for (question_index, question) in questions.iter().enumerate() {
        let question = question
            .as_object()
            .ok_or_else(|| protocol_error("request_user_input question"))?;
        let id = required_text(question, "id")?.to_string();
        let options = question
            .get("options")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if options.len() > MAX_OPTIONS_PER_QUESTION {
            return Err(protocol_error("request_user_input option count"));
        }
        let mut labels = HashMap::new();
        let mut canonical_options = Vec::new();
        for (option_index, option) in options.iter().enumerate() {
            let option = option
                .as_object()
                .ok_or_else(|| protocol_error("request_user_input option"))?;
            let label = bounded_text(required_text(option, "label")?, MAX_REQUEST_TEXT_BYTES);
            let option_id = format!("q{question_index}-option-{option_index}");
            labels.insert(option_id.clone(), label.clone());
            canonical_options.push(UserInputOption {
                id: option_id,
                label,
                description: text(option, "description")
                    .map(|value| bounded_text(value, MAX_REQUEST_TEXT_BYTES)),
            });
        }
        option_labels.insert(id.clone(), labels);
        if question
            .get("isSecret")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            secret_question_ids.insert(id.clone());
        }
        let free_form_allowed = options.is_empty()
            || question
                .get("isOther")
                .and_then(Value::as_bool)
                .unwrap_or(false);
        canonical_questions.push(UserInputQuestion {
            id,
            header: text(question, "header")
                .map(|value| bounded_text(value, MAX_REQUEST_TEXT_BYTES)),
            question: bounded_text(required_text(question, "question")?, MAX_REQUEST_TEXT_BYTES),
            options: canonical_options,
            multiple: false,
            free_form_allowed,
            required: true,
        });
    }
    Ok((
        PendingCodexRequestKind::UserInput {
            option_labels,
            secret_question_ids,
        },
        CanonicalEvent::UserInputRequested(UserInputRequestedEvent {
            request_id: request_id.clone(),
            questions: canonical_questions,
        }),
    ))
}

pub async fn resolve_codex_approval(
    client: &CodexRpcClient,
    pending_requests: &PendingCodexRequests,
    normalizer: &CodexEventNormalizer,
    route: &Arc<Mutex<CodexRouteState>>,
    sink: &Arc<dyn ProviderEventSink>,
    request: &ResolveApprovalRequest,
    context: &DriverOperationContext,
) -> ChatResult<()> {
    let pending = take_pending(pending_requests, &request.provider_request_id)?;
    let PendingCodexRequestKind::Approval {
        allowed_provider_decisions,
        response,
    } = &pending.kind
    else {
        restore_pending(pending_requests, pending)?;
        return Err(ChatError::invalid_transition(
            "OpenAI request expects structured user input",
        ));
    };
    let provider_decision = approval_decision(&request.decision);
    if !allowed_provider_decisions
        .iter()
        .any(|allowed| allowed == provider_decision)
    {
        restore_pending(pending_requests, pending)?;
        return Err(ChatError::validation(
            "decision",
            "OpenAI did not offer this approval decision",
        ));
    }
    let response_payload = match response {
        CodexApprovalResponse::Decision => json!({ "decision": provider_decision }),
        CodexApprovalResponse::Permissions { requested } => {
            let permissions = match request.decision.kind {
                ApprovalDecisionKind::AllowOnce | ApprovalDecisionKind::AllowSession => {
                    requested.clone()
                }
                ApprovalDecisionKind::Deny | ApprovalDecisionKind::Cancel => json!({}),
            };
            json!({
                "permissions": permissions,
                "scope": if request.decision.kind == ApprovalDecisionKind::AllowSession {
                    "session"
                } else {
                    "turn"
                },
            })
        }
    };
    if let Err(error) = client
        .respond(pending.rpc_id.clone(), response_payload)
        .await
    {
        restore_pending(pending_requests, pending)?;
        return Err(error.to_chat_error("approval response"));
    }
    // Codex holds the decision once the response is sent, so the request is resolved whatever
    // the interrupt below does.
    let state = route.lock().map_err(|_| router_state_error())?.clone();
    let event = normalizer.request_event(
        &state,
        pending.provider_request_id,
        pending.provider_turn_id,
        pending.provider_item_id,
        pending.chat_turn_id,
        CanonicalEvent::RequestResolved(RequestResolvedEvent {
            request_id: request.provider_request_id.clone(),
            state: RequestResolutionState::Resolved,
            decision: Some(request.decision.clone()),
        }),
    )?;
    sink.emit(event).await?;
    if request.decision.kind == ApprovalDecisionKind::Cancel
        && let (Some(thread_id), Some(turn_id)) = (
            state.provider_thread_id.clone(),
            state.turn().provider_turn().map(str::to_string),
        )
    {
        // Best effort: a refused interrupt leaves the turn running, and the person can still
        // interrupt it from the turn itself.
        let _ = client
            .request(
                "turn/interrupt",
                json!({ "threadId": thread_id, "turnId": turn_id }),
                context,
            )
            .await;
    }
    Ok(())
}

pub async fn resolve_codex_user_input(
    client: &CodexRpcClient,
    pending_requests: &PendingCodexRequests,
    normalizer: &CodexEventNormalizer,
    route: &Arc<Mutex<CodexRouteState>>,
    sink: &Arc<dyn ProviderEventSink>,
    request: &ResolveUserInputRequest,
) -> ChatResult<()> {
    let pending = take_pending(pending_requests, &request.provider_request_id)?;
    let PendingCodexRequestKind::UserInput {
        option_labels,
        secret_question_ids,
    } = &pending.kind
    else {
        restore_pending(pending_requests, pending)?;
        return Err(ChatError::invalid_transition(
            "OpenAI request expects an approval decision",
        ));
    };
    let answers = match build_user_input_answers(&request.answers, option_labels) {
        Ok(answers) => answers,
        Err(error) => {
            restore_pending(pending_requests, pending)?;
            return Err(error);
        }
    };
    if let Err(error) = client
        .respond(pending.rpc_id.clone(), json!({ "answers": answers }))
        .await
    {
        restore_pending(pending_requests, pending)?;
        return Err(error.to_chat_error("user input response"));
    }
    let state = route.lock().map_err(|_| router_state_error())?.clone();
    let event = normalizer.request_event(
        &state,
        pending.provider_request_id,
        pending.provider_turn_id,
        pending.provider_item_id,
        pending.chat_turn_id,
        CanonicalEvent::UserInputResolved(UserInputResolvedEvent {
            request_id: request.provider_request_id.clone(),
            state: RequestResolutionState::Resolved,
            answers: redacted_answers(&request.answers, secret_question_ids),
        }),
    )?;
    sink.emit(event).await?;
    Ok(())
}

async fn resolve_provider_cleared_request(
    resources: &CodexRouterResources,
    params: &Value,
) -> ChatResult<()> {
    let object = params
        .as_object()
        .ok_or_else(|| protocol_error("serverRequest/resolved"))?;
    let Some(raw_request_id) = object.get("requestId") else {
        return Ok(());
    };
    let provider_request_id =
        provider_request_id(&resources.normalizer.session_id(), raw_request_id)?;
    let pending = resources
        .pending_requests
        .lock()
        .map_err(|_| router_state_error())?
        .remove(&provider_request_id);
    let Some(pending) = pending else {
        return Ok(());
    };
    let state = resources
        .route
        .lock()
        .map_err(|_| router_state_error())?
        .clone();
    let event = match pending.kind {
        PendingCodexRequestKind::Approval { .. } => {
            CanonicalEvent::RequestResolved(RequestResolvedEvent {
                request_id: provider_request_id.clone(),
                state: RequestResolutionState::Interrupted,
                decision: None,
            })
        }
        PendingCodexRequestKind::UserInput { .. } => {
            CanonicalEvent::UserInputResolved(UserInputResolvedEvent {
                request_id: provider_request_id.clone(),
                state: RequestResolutionState::Interrupted,
                answers: Vec::new(),
            })
        }
    };
    let event = resources.normalizer.request_event(
        &state,
        provider_request_id,
        pending.provider_turn_id,
        pending.provider_item_id,
        pending.chat_turn_id,
        event,
    )?;
    resources.sink.emit(event).await
}

/// Ends the session when the app-server stream closes: a stop the driver began reports the
/// session stopped, and any other close fails it.
async fn route_closed(resources: &CodexRouterResources) {
    cancel_capacity_retry(resources);
    if resources.lifecycle.is_stopping() {
        let event = resources
            .route
            .lock()
            .map_err(|_| router_state_error())
            .and_then(|state| {
                session_state_event(
                    resources,
                    &state,
                    ProviderSessionState::Stopped,
                    "OpenAI session stopped",
                )
            });
        let _ = emit_events(&resources.sink, event.map(|event| vec![event])).await;
        return;
    }
    if reached_memory_limit(resources.memory_limit.as_ref()).await {
        let warning = resources
            .route
            .lock()
            .map_err(|_| router_state_error())
            .and_then(|state| {
                resources.normalizer.event(
                    &state,
                    "transport/memory_limit",
                    None,
                    None,
                    None,
                    CanonicalEvent::RuntimeWarning(memory_limit_warning()),
                )
            });
        let _ = emit_events(&resources.sink, warning.map(|event| vec![event])).await;
    }
    let error = ChatError::new(
        ChatErrorCode::TransportUnavailable,
        "OpenAI app-server stream closed unexpectedly",
        true,
    );
    fail_session(resources, error, "OpenAI app-server stream closed", |_| {
        Ok(None)
    })
    .await;
}

fn session_state_event(
    resources: &CodexRouterResources,
    state: &CodexRouteState,
    next: ProviderSessionState,
    reason: &str,
) -> ChatResult<CanonicalRuntimeEvent> {
    resources.normalizer.event(
        state,
        "transport/closed",
        None,
        None,
        None,
        CanonicalEvent::SessionStateChanged(SessionStateChangedEvent {
            session_id: resources.normalizer.session_id(),
            previous_state: state.running_session_state(),
            state: next,
            reason: Some(reason.to_string()),
        }),
    )
}

/// Ends the session after Codex sent a line over the byte bound: records the protocol error,
/// marks the session failed, and keeps that error as the terminal error so later commands
/// report it instead of a generic transport loss.
async fn route_oversized(resources: &CodexRouterResources, byte_length: usize) {
    let error = CodexRpcFailure::Oversized.to_chat_error("message");
    fail_session(
        resources,
        error,
        OVERSIZED_MESSAGE_ERROR,
        |state: &CodexRouteState| {
            resources
                .normalizer
                .oversized_event(state, byte_length)
                .map(Some)
        },
    )
    .await;
}

/// Ends the session after a message could not be routed: reports an unrecoverable error, which
/// settles the turn and its work assignment, marks the session failed, and keeps the error as
/// the terminal error so later commands report why.
async fn route_failed(resources: &CodexRouterResources, error: ChatError) {
    let reason = error.message.clone();
    let lead_error = error.clone();
    fail_session(resources, error, &reason, |state: &CodexRouteState| {
        resources
            .normalizer
            .route_failed_event(state, &lead_error)
            .map(Some)
    })
    .await;
}

/// The one fail transition of a live Codex session.
///
/// Only the first failure of a running session acts; a failure while the driver stops the
/// session is the stop's own consequence. The winner cancels the armed capacity retry, emits
/// `lead` when there is one and then the failed session state with `reason`, and stops the
/// app-server so it does not outlive the session. `error` stays the session's failure, unless
/// the emit fails, since the timeline then never learned of the failure.
async fn fail_session(
    resources: &CodexRouterResources,
    error: ChatError,
    reason: &str,
    lead: impl FnOnce(&CodexRouteState) -> ChatResult<Option<CanonicalRuntimeEvent>>,
) {
    if !resources.lifecycle.fail(error) {
        return;
    }
    cancel_capacity_retry(resources);
    let events = resources
        .route
        .lock()
        .map_err(|_| router_state_error())
        .and_then(|state| {
            let lead = lead(&state)?;
            let failed =
                session_state_event(resources, &state, ProviderSessionState::Failed, reason)?;
            Ok(lead.into_iter().chain([failed]).collect())
        });
    if let Err(emit_error) = emit_events(&resources.sink, events).await {
        resources.lifecycle.replace_failure(emit_error);
    }
    let _ = resources.kill.kill(SESSION_FAILURE_FORCE_STOP).await;
}

fn take_pending(
    requests: &PendingCodexRequests,
    request_id: &ProviderRequestId,
) -> ChatResult<PendingCodexRequest> {
    requests
        .lock()
        .map_err(|_| router_state_error())?
        .remove(request_id)
        .ok_or_else(|| {
            ChatError::new(
                ChatErrorCode::NotFound,
                "OpenAI provider request is no longer pending",
                true,
            )
        })
}

fn restore_pending(
    requests: &PendingCodexRequests,
    pending: PendingCodexRequest,
) -> ChatResult<()> {
    requests
        .lock()
        .map_err(|_| router_state_error())?
        .insert(pending.provider_request_id.clone(), pending);
    Ok(())
}

fn approval_decision(decision: &ApprovalDecision) -> &'static str {
    match decision.kind {
        ApprovalDecisionKind::AllowOnce => "accept",
        ApprovalDecisionKind::AllowSession => "acceptForSession",
        ApprovalDecisionKind::Deny => "decline",
        ApprovalDecisionKind::Cancel => "cancel",
    }
}

fn build_user_input_answers(
    answers: &[UserInputAnswer],
    option_labels: &HashMap<String, HashMap<String, String>>,
) -> ChatResult<Map<String, Value>> {
    let mut output = Map::new();
    for answer in answers {
        let labels = option_labels
            .get(&answer.question_id)
            .ok_or_else(|| ChatError::validation("answers", "OpenAI question ID is not pending"))?;
        let mut values = Vec::new();
        for option_id in &answer.selected_option_ids {
            let label = labels
                .get(option_id)
                .ok_or_else(|| ChatError::validation("answers", "OpenAI option was not offered"))?;
            values.push(Value::String(label.clone()));
        }
        if let Some(free_form) = answer.free_form_text.as_deref() {
            if free_form.len() > MAX_REQUEST_TEXT_BYTES || free_form.contains('\0') {
                return Err(ChatError::validation(
                    "answers",
                    "OpenAI free-form answer exceeds the supported limit",
                ));
            }
            if !free_form.is_empty() {
                values.push(Value::String(free_form.to_string()));
            }
        }
        if values.is_empty() {
            return Err(ChatError::validation(
                "answers",
                "OpenAI question requires an answer",
            ));
        }
        output.insert(answer.question_id.clone(), json!({ "answers": values }));
    }
    if output.len() != option_labels.len() {
        return Err(ChatError::validation(
            "answers",
            "Every OpenAI question requires an answer",
        ));
    }
    Ok(output)
}

fn redacted_answers(
    answers: &[UserInputAnswer],
    secret_question_ids: &BTreeSet<String>,
) -> Vec<UserInputAnswer> {
    answers
        .iter()
        .map(|answer| UserInputAnswer {
            question_id: answer.question_id.clone(),
            selected_option_ids: answer.selected_option_ids.clone(),
            free_form_text: if secret_question_ids.contains(&answer.question_id) {
                None
            } else {
                answer.free_form_text.clone()
            },
            attachment_ids: answer.attachment_ids.clone(),
        })
        .collect()
}

fn permission_summary(requested: &Value) -> Value {
    let file_system = requested.get("fileSystem").and_then(Value::as_object);
    let count = |key: &str| {
        file_system
            .and_then(|value| value.get(key))
            .and_then(Value::as_array)
            .map_or(0, Vec::len)
    };
    json!({
        "permissionRequest": true,
        "fileSystemEntries": count("entries"),
        "legacyReadPaths": count("read"),
        "legacyWritePaths": count("write"),
        "networkRequested": requested
            .pointer("/network/enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

/// Codex numbers server requests per app-server process, so the session keeps
/// request IDs from different processes apart in the vault's pending requests.
pub(super) fn provider_request_id(
    session_id: &ProviderSessionId,
    id: &Value,
) -> ChatResult<ProviderRequestId> {
    let serialized = serde_json::to_vec(id).map_err(|_| protocol_error("request ID"))?;
    let mut digest = Sha256::new();
    digest.update(b"ganbaru-codex-rpc-request-v1\0");
    digest.update(session_id.as_str().as_bytes());
    digest.update(b"\0");
    digest.update(serialized);
    ProviderRequestId::new(format!("codex-request-{:x}", digest.finalize()))
        .map_err(|_| protocol_error("request ID"))
}

async fn emit_events(
    sink: &Arc<dyn ProviderEventSink>,
    events: ChatResult<Vec<CanonicalRuntimeEvent>>,
) -> ChatResult<()> {
    for event in events? {
        sink.emit(event).await?;
    }
    Ok(())
}

fn required_text<'a>(object: &'a Map<String, Value>, key: &str) -> ChatResult<&'a str> {
    text(object, key).ok_or_else(|| protocol_error(key))
}

fn text<'a>(object: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    object.get(key).and_then(Value::as_str)
}

fn bounded_keys(object: &Map<String, Value>) -> Vec<String> {
    object.keys().take(32).cloned().collect()
}

fn bounded_text(value: &str, max_bytes: usize) -> String {
    if value.len() <= max_bytes {
        return value.to_string();
    }
    let mut boundary = max_bytes;
    while !value.is_char_boundary(boundary) {
        boundary -= 1;
    }
    value[..boundary].to_string()
}

fn router_state_error() -> ChatError {
    ChatError::new(
        ChatErrorCode::Internal,
        "OpenAI session router state is unavailable",
        false,
    )
}

fn protocol_error(field: &str) -> ChatError {
    ChatError::new(
        ChatErrorCode::Protocol,
        format!("OpenAI server request field '{field}' is invalid"),
        true,
    )
}
