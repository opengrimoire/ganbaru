//! Pi message normalization into provider-neutral Chat events.

use super::protocol::{PiCurrentModel, is_streaming, protocol_error};
use super::route::{
    PiActiveTurn, PiBlockKind, PiRouteState, PiRun, PiTurnCommand, PiTurnKind, PiTurnOutcome,
};
use crate::event_values::{bounded_text, now_utc, safe_shape, text};
use crate::events::*;
use crate::models::*;
use serde_json::{Map, Value, json};
use std::sync::atomic::{AtomicU64, Ordering};

mod dialogs;
mod items;

pub(super) use dialogs::QUESTION_ID;

const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;
const MAX_NOTICE_BYTES: usize = 4 * 1024;

/// What one message of Pi leads to: the events come first, then the answers to Pi.
#[derive(Debug, Default)]
pub(super) struct PiRouted {
    pub events: Vec<CanonicalRuntimeEvent>,
    pub replies: Vec<Value>,
}

impl From<Vec<CanonicalRuntimeEvent>> for PiRouted {
    fn from(events: Vec<CanonicalRuntimeEvent>) -> Self {
        Self {
            events,
            replies: Vec::new(),
        }
    }
}

#[derive(Debug)]
pub(super) struct PiNormalizer {
    instance_id: ProviderInstanceId,
    thread_id: ChatThreadId,
    session_id: ProviderSessionId,
    next_event_sequence: AtomicU64,
}

impl PiNormalizer {
    pub(super) fn new(
        instance_id: ProviderInstanceId,
        thread_id: ChatThreadId,
        session_id: ProviderSessionId,
    ) -> Self {
        Self {
            instance_id,
            thread_id,
            session_id,
            next_event_sequence: AtomicU64::new(1),
        }
    }

    /// Wraps `event` for the turn it belongs to.
    pub(super) fn event(
        &self,
        turn_id: Option<&ChatTurnId>,
        source: &str,
        event: CanonicalEvent,
    ) -> ChatResult<CanonicalRuntimeEvent> {
        let sequence = self.next_event_sequence.fetch_add(1, Ordering::Relaxed);
        let item_id = match &event {
            CanonicalEvent::ItemStarted(item)
            | CanonicalEvent::ItemUpdated(item)
            | CanonicalEvent::ItemCompleted(item) => Some(item.item_id.as_str()),
            CanonicalEvent::ContentDelta(delta) => Some(delta.item_id.as_str()),
            _ => None,
        };
        let request_id = match &event {
            CanonicalEvent::RequestOpened(request) => Some(&request.request_id),
            CanonicalEvent::RequestResolved(request) => Some(&request.request_id),
            CanonicalEvent::UserInputRequested(request) => Some(&request.request_id),
            CanonicalEvent::UserInputResolved(request) => Some(&request.request_id),
            _ => None,
        };
        Ok(CanonicalRuntimeEvent {
            schema_version: CANONICAL_EVENT_SCHEMA_VERSION,
            event_id: ChatEventId::new(format!("{}:event:{sequence}", self.session_id))
                .map_err(|_| protocol_error("event ID"))?,
            provider_family_id: ProviderFamilyId::new("pi")
                .map_err(|_| protocol_error("provider family ID"))?,
            provider_instance_id: self.instance_id.clone(),
            thread_id: self.thread_id.clone(),
            created_at: now_utc()?,
            turn_id: turn_id.cloned(),
            provider_turn_id: turn_id.map(provider_turn_id).transpose()?,
            provider_item_id: item_id
                .map(ProviderItemId::new)
                .transpose()
                .map_err(|_| protocol_error("item ID"))?,
            provider_request_id: request_id.cloned(),
            provider_task_id: None,
            provider_reference: Some(VersionedJson {
                schema_version: 1,
                value: json!({"source": source, "sessionId": self.session_id}),
            }),
            event,
            redacted_diagnostic: None,
        })
    }

    pub(super) fn warning(
        &self,
        turn_id: Option<&ChatTurnId>,
        source: &str,
        code: &str,
        title: &str,
        detail: Option<&str>,
    ) -> ChatResult<CanonicalRuntimeEvent> {
        self.event(
            turn_id,
            source,
            CanonicalEvent::RuntimeWarning(NotificationEvent {
                code: code.to_string(),
                title: title.to_string(),
                detail: detail
                    .filter(|detail| !detail.trim().is_empty())
                    .map(|detail| bounded_text(detail, MAX_NOTICE_BYTES)),
            }),
        )
    }

    /// Reads one message. An error means that the session cannot go on.
    pub(super) fn route(&self, state: &mut PiRouteState, message: &Value) -> ChatResult<PiRouted> {
        let message = message
            .as_object()
            .ok_or_else(|| protocol_error("message"))?;
        let kind = text(message, "type").ok_or_else(|| protocol_error("message type"))?;
        if kind == "extension_ui_request" {
            return self.dialog(state, message);
        }
        if kind == "response" {
            return self.response(state, message);
        }
        let events = match kind {
            "agent_start" => {
                if let Some(turn) = prompt_turn(state) {
                    turn.run = PiRun::Running;
                }
                Vec::new()
            }
            "agent_settled" => {
                let aborted = message.get("aborted").and_then(Value::as_bool) == Some(true);
                let outcome = prompt_turn(state)
                    .filter(|turn| turn.run == PiRun::Running)
                    .map(|turn| outcome(turn, aborted));
                match outcome {
                    Some(outcome) => self.settle(state, kind, outcome)?,
                    None => Vec::new(),
                }
            }
            "message_start" => {
                if is_assistant(message)
                    && let Some(turn) = state.turn.as_mut()
                {
                    self.begin_message(turn)?
                } else {
                    Vec::new()
                }
            }
            "message_update" => self.message_update(state, message)?,
            "message_end" => self.message_end(state, message)?,
            "tool_execution_start" => self.tool_started(state, message)?,
            "tool_execution_end" => self.tool_ended(state, message)?,
            "compaction_end" => self.compaction_ended(state, message)?,
            "auto_retry_start" => vec![self.warning(
                state.turn_id(),
                kind,
                "pi_retry",
                "Pi tries the model request again",
                text(message, "errorMessage"),
            )?],
            "extension_error" => vec![self.warning(
                state.turn_id(),
                kind,
                "pi_extension_error",
                "A Pi extension failed",
                text(message, "error"),
            )?],
            "thinking_level_changed" => {
                if let Some(level) = text(message, "level") {
                    state.thinking_level = Some(level.to_string());
                }
                Vec::new()
            }
            "agent_end"
            | "auto_retry_end"
            | "bash_execution_update"
            | "compaction_start"
            | "entry_appended"
            | "queue_update"
            | "session_info_changed"
            | "summarization_retry_attempt_start"
            | "summarization_retry_finished"
            | "summarization_retry_scheduled"
            | "tool_execution_update"
            | "turn_end"
            | "turn_start" => Vec::new(),
            other => vec![self.event(
                state.turn_id(),
                other,
                CanonicalEvent::Unknown(UnknownEvent {
                    source_type: format!("pi/{}", bounded_text(other, 128)),
                    summary: "Pi sent an event that Ganbaru does not know".to_string(),
                    safe_payload: Some(safe_shape(&Value::Object(message.clone()))),
                }),
            )?],
        };
        Ok(events.into())
    }

    /// Reads the answer to a command that starts or checks a turn. An answer for a turn that
    /// ended, or to a command nobody waits for, changes nothing.
    fn response(
        &self,
        state: &mut PiRouteState,
        message: &Map<String, Value>,
    ) -> ChatResult<PiRouted> {
        let Some((command, turn_id)) = text(message, "id").and_then(PiTurnCommand::parse) else {
            return Ok(PiRouted::default());
        };
        let Some(turn) = state
            .turn
            .as_mut()
            .filter(|turn| turn.turn_id.as_str() == turn_id)
        else {
            return Ok(PiRouted::default());
        };
        let source = text(message, "command").unwrap_or("response").to_string();
        if message.get("success").and_then(Value::as_bool) != Some(true) {
            let outcome = if turn.interrupted {
                PiTurnOutcome::Interrupted
            } else {
                PiTurnOutcome::Failed {
                    reason: failure_text(text(message, "error")),
                }
            };
            return Ok(self.settle(state, &source, outcome)?.into());
        }
        let data = message.get("data").unwrap_or(&Value::Null);
        match command {
            PiTurnCommand::Compact => {
                let outcome = outcome(turn, false);
                Ok(self.settle(state, &source, outcome)?.into())
            }
            PiTurnCommand::Prompt => match data.get("disposition").and_then(Value::as_str) {
                Some("handled") => Ok(PiRouted {
                    events: Vec::new(),
                    replies: vec![json!({
                        "id": PiTurnCommand::Settle.request_id(&turn.turn_id),
                        "type": "get_state",
                    })],
                }),
                Some("started" | "queued") => {
                    turn.run = PiRun::Running;
                    if turn.instructions.is_some() {
                        state.delivered_instructions = turn.instructions;
                    }
                    Ok(PiRouted::default())
                }
                _ => Err(protocol_error("prompt answer")),
            },
            PiTurnCommand::Settle => {
                if turn.run == PiRun::Running || is_streaming(data) {
                    return Ok(PiRouted::default());
                }
                let outcome = outcome(turn, false);
                if let Ok(model) = PiCurrentModel::parse(data.get("model")) {
                    state.model = model;
                }
                Ok(self.settle(state, &source, outcome)?.into())
            }
        }
    }

    /// Ends the active turn with everything that is open in it. Nothing happens without one.
    pub(super) fn settle(
        &self,
        state: &mut PiRouteState,
        source: &str,
        outcome: PiTurnOutcome,
    ) -> ChatResult<Vec<CanonicalRuntimeEvent>> {
        let Some(turn) = state.turn.take() else {
            return Ok(Vec::new());
        };
        let turn_id = Some(&turn.turn_id);
        let mut events = self.close_open_work(&turn, source, &outcome)?;
        events.push(
            self.event(
                turn_id,
                source,
                match outcome {
                    PiTurnOutcome::Completed => CanonicalEvent::TurnCompleted(TurnCompletedEvent {
                        state: ChatTurnState::Completed,
                        stop_reason: None,
                        usage: None,
                        changed_files: turn
                            .changed_files
                            .iter()
                            .map(|path| ChangedFileSummary {
                                relative_path: path.clone(),
                                previous_relative_path: None,
                                additions: None,
                                deletions: None,
                                binary: false,
                                status: "modified".to_string(),
                            })
                            .collect(),
                    }),
                    PiTurnOutcome::Interrupted => CanonicalEvent::TurnAborted(TurnAbortedEvent {
                        state: ChatTurnState::Interrupted,
                        reason: "Interrupted by user".to_string(),
                        recoverable: true,
                    }),
                    PiTurnOutcome::Disconnected => CanonicalEvent::TurnAborted(TurnAbortedEvent {
                        state: ChatTurnState::Interrupted,
                        reason: "Pi stream closed".to_string(),
                        recoverable: true,
                    }),
                    PiTurnOutcome::Failed { reason } => {
                        CanonicalEvent::TurnAborted(TurnAbortedEvent {
                            state: ChatTurnState::Failed,
                            reason,
                            recoverable: true,
                        })
                    }
                },
            )?,
        );
        Ok(events)
    }

    fn close_open_work(
        &self,
        turn: &PiActiveTurn,
        source: &str,
        outcome: &PiTurnOutcome,
    ) -> ChatResult<Vec<CanonicalRuntimeEvent>> {
        let turn_id = Some(&turn.turn_id);
        let status = match outcome {
            PiTurnOutcome::Completed => ActivityStatus::Completed,
            PiTurnOutcome::Interrupted | PiTurnOutcome::Disconnected => ActivityStatus::Interrupted,
            PiTurnOutcome::Failed { .. } => ActivityStatus::Failed,
        };
        let mut events = Vec::new();
        for request_id in turn.approvals.keys() {
            events.push(self.event(
                turn_id,
                source,
                CanonicalEvent::RequestResolved(RequestResolvedEvent {
                    request_id: request_id_of(request_id)?,
                    state: RequestResolutionState::Interrupted,
                    decision: None,
                }),
            )?);
        }
        for request_id in turn.dialogs.keys() {
            events.push(self.event(
                turn_id,
                source,
                CanonicalEvent::UserInputResolved(UserInputResolvedEvent {
                    request_id: request_id_of(request_id)?,
                    state: RequestResolutionState::Interrupted,
                    answers: Vec::new(),
                }),
            )?);
        }
        events.extend(self.close_blocks(turn, source, status)?);
        for tool in turn.tools.values() {
            events.push(self.tool_closed(turn, source, tool, ActivityStatus::Interrupted)?);
        }
        Ok(events)
    }
}

/// The active turn, if the agent works for it.
fn prompt_turn(state: &mut PiRouteState) -> Option<&mut PiActiveTurn> {
    state
        .turn
        .as_mut()
        .filter(|turn| turn.kind == PiTurnKind::Prompt)
}

fn outcome(turn: &PiActiveTurn, aborted: bool) -> PiTurnOutcome {
    if aborted || turn.interrupted {
        PiTurnOutcome::Interrupted
    } else if let Some(reason) = &turn.last_failure {
        PiTurnOutcome::Failed {
            reason: reason.clone(),
        }
    } else {
        PiTurnOutcome::Completed
    }
}

pub(super) fn failure_text(error: Option<&str>) -> String {
    error
        .map(str::trim)
        .filter(|error| !error.is_empty())
        .map_or_else(
            || "Pi could not finish the turn".to_string(),
            |error| bounded_text(error, MAX_NOTICE_BYTES),
        )
}

pub(super) fn provider_turn_id(turn_id: &ChatTurnId) -> ChatResult<ProviderTurnId> {
    ProviderTurnId::new(format!("pi-{turn_id}")).map_err(|_| protocol_error("turn ID"))
}

pub(super) fn request_id_of(value: &str) -> ChatResult<ProviderRequestId> {
    ProviderRequestId::new(value).map_err(|_| protocol_error("dialog ID"))
}

fn is_assistant(message: &Map<String, Value>) -> bool {
    message
        .get("message")
        .and_then(|message| message.get("role"))
        .and_then(Value::as_str)
        == Some("assistant")
}

fn stream_of(kind: PiBlockKind) -> (CanonicalItemKind, ContentStreamKind) {
    match kind {
        PiBlockKind::Text => (
            CanonicalItemKind::AssistantMessage,
            ContentStreamKind::AssistantText,
        ),
        PiBlockKind::Thinking => (
            CanonicalItemKind::Reasoning,
            ContentStreamKind::ReasoningText,
        ),
    }
}
