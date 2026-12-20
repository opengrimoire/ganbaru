//! Approvals and questions, which both arrive as dialogs of an extension.

use super::super::permissions::{PiToolCall, PiToolDecision};
use super::super::route::{PiDialog, PiPendingApproval, cancel_reply, confirm_reply};
use super::*;

/// The title of the dialogs with which Ganbaru's extension asks about a tool call.
pub(super) const TOOL_CALL_TITLE: &str = "ganbaru.tool_call.v1";
const MAX_QUESTION_BYTES: usize = 4_096;
const MAX_OPTION_BYTES: usize = 512;
const MAX_OPTIONS: usize = 64;
/// Dialogs open at once in a turn.
const MAX_PENDING: usize = 128;

impl PiNormalizer {
    pub(super) fn dialog(
        &self,
        state: &mut PiRouteState,
        message: &Map<String, Value>,
    ) -> ChatResult<PiRouted> {
        let method = text(message, "method").ok_or_else(|| protocol_error("dialog method"))?;
        match method {
            "confirm" if text(message, "title") == Some(TOOL_CALL_TITLE) => {
                self.tool_call(state, message)
            }
            "select" | "confirm" | "input" | "editor" => self.question(state, message, method),
            "notify" => self.notice(state, message),
            // These draw in Pi's own terminal.
            _ => Ok(PiRouted::default()),
        }
    }

    fn tool_call(
        &self,
        state: &mut PiRouteState,
        message: &Map<String, Value>,
    ) -> ChatResult<PiRouted> {
        let dialog_id = dialog_id(message)?;
        let call = PiToolCall::parse(
            text(message, "message").ok_or_else(|| protocol_error("tool call check"))?,
        )?;
        if state.policy.decide(&call, state.safety_mode())? == PiToolDecision::Allow {
            return Ok(reply(confirm_reply(dialog_id, true)));
        }
        let conversation = state.policy.is_conversation();
        let Some(turn) = state
            .turn
            .as_mut()
            .filter(|turn| !turn.interrupted && turn.approvals.len() < MAX_PENDING)
        else {
            return Ok(reply(confirm_reply(dialog_id, false)));
        };
        // An agent run approves each request once.
        let session_grant = call.session_grant().filter(|_| !conversation);
        let request_id = request_id_of(dialog_id)?;
        let mut allowed_decisions = vec![
            option("once", "Allow once", ApprovalDecisionKind::AllowOnce),
            option("reject", "Deny", ApprovalDecisionKind::Deny),
        ];
        if session_grant.is_some() {
            allowed_decisions.insert(
                1,
                option(
                    "always",
                    "Allow for session",
                    ApprovalDecisionKind::AllowSession,
                ),
            );
        }
        let subject = call.subject();
        let event = self.event(
            Some(&turn.turn_id),
            "tool_call",
            CanonicalEvent::RequestOpened(RequestOpenedEvent {
                request_id,
                kind: call.request_kind(),
                title: format!("Pi wants to use {}", bounded_text(&call.tool_name, 256)),
                detail: Some(subject.text.clone()),
                allowed_decisions,
                safe_payload: VersionedJson {
                    schema_version: 1,
                    value: json!({
                        "tool": call.tool_name,
                        "input": safe_shape(&call.input).value,
                    }),
                },
                subject: Some(subject),
                session_grants: session_grant
                    .iter()
                    .map(|grant| grant.permission())
                    .collect(),
            }),
        )?;
        turn.approvals
            .insert(dialog_id.to_string(), PiPendingApproval { session_grant });
        Ok(vec![event].into())
    }

    fn question(
        &self,
        state: &mut PiRouteState,
        message: &Map<String, Value>,
        method: &str,
    ) -> ChatResult<PiRouted> {
        let dialog_id = dialog_id(message)?;
        let title = text(message, "title").unwrap_or_default();
        let labels = message
            .get("options")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect::<Vec<_>>();
        let (dialog, body, options) = match method {
            "select" => (PiDialog::Select(labels.clone()), None, labels),
            "confirm" => (
                PiDialog::Confirm,
                text(message, "message"),
                vec!["Yes".to_string(), "No".to_string()],
            ),
            "input" => (PiDialog::Text, text(message, "placeholder"), Vec::new()),
            _ => (PiDialog::Text, text(message, "prefill"), Vec::new()),
        };
        let answerable = match &dialog {
            PiDialog::Select(labels) => (1..=MAX_OPTIONS).contains(&labels.len()),
            PiDialog::Confirm | PiDialog::Text => true,
        };
        let conversation = state.policy.is_conversation();
        let turn = state.turn.as_mut().filter(|turn| {
            answerable && !conversation && !turn.interrupted && turn.dialogs.len() < MAX_PENDING
        });
        let Some(turn) = turn else {
            return Ok(PiRouted {
                events: vec![self.warning(
                    state.turn_id(),
                    method,
                    "pi_question_refused",
                    "Pi asked a question that could not be shown",
                    Some(title),
                )?],
                replies: vec![cancel_reply(dialog_id)],
            });
        };
        let question = [Some(title), body]
            .into_iter()
            .flatten()
            .filter(|part| !part.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        let event = self.event(
            Some(&turn.turn_id),
            method,
            CanonicalEvent::UserInputRequested(UserInputRequestedEvent {
                request_id: request_id_of(dialog_id)?,
                questions: vec![UserInputQuestion {
                    id: QUESTION_ID.to_string(),
                    header: Some("Pi".to_string()),
                    question: if question.is_empty() {
                        "Pi asks for an answer".to_string()
                    } else {
                        bounded_text(&question, MAX_QUESTION_BYTES)
                    },
                    options: options
                        .iter()
                        .enumerate()
                        .map(|(index, label)| UserInputOption {
                            id: format!("option-{}", index + 1),
                            label: bounded_text(label, MAX_OPTION_BYTES),
                            description: None,
                        })
                        .collect(),
                    multiple: false,
                    free_form_allowed: dialog == PiDialog::Text,
                    required: true,
                }],
            }),
        )?;
        turn.dialogs.insert(dialog_id.to_string(), dialog);
        Ok(vec![event].into())
    }

    /// Passes on a message of an extension. A command that only tells something has no other
    /// answer, so it becomes the answer of the turn.
    fn notice(
        &self,
        state: &mut PiRouteState,
        message: &Map<String, Value>,
    ) -> ChatResult<PiRouted> {
        let body = text(message, "message").unwrap_or_default();
        if body.trim().is_empty() {
            return Ok(PiRouted::default());
        }
        if matches!(text(message, "notifyType"), Some("warning" | "error")) {
            return Ok(vec![self.warning(
                state.turn_id(),
                "notify",
                "pi_notice",
                "A message from a Pi extension",
                Some(body),
            )?]
            .into());
        }
        match prompt_turn(state).filter(|turn| turn.run == PiRun::Awaiting) {
            Some(turn) => Ok(self.command_message(turn, body)?.into()),
            None => Ok(PiRouted::default()),
        }
    }
}

/// The ID of the one question of a dialog.
pub(in super::super) const QUESTION_ID: &str = "question-1";

fn dialog_id(message: &Map<String, Value>) -> ChatResult<&str> {
    text(message, "id")
        .filter(|id| !id.is_empty())
        .ok_or_else(|| protocol_error("dialog ID"))
}

fn reply(reply: Value) -> PiRouted {
    PiRouted {
        events: Vec::new(),
        replies: vec![reply],
    }
}

fn option(id: &str, label: &str, decision_kind: ApprovalDecisionKind) -> ApprovalDecisionOption {
    ApprovalDecisionOption {
        id: id.to_string(),
        label: label.to_string(),
        decision_kind,
        description: None,
    }
}
