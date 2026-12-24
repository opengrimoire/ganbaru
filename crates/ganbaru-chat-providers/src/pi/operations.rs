//! What a person does with a live Pi session.

use super::normalizer::{PiNormalizer, QUESTION_ID, provider_turn_id, request_id_of};
use super::protocol::{EFFORT_OPTION, PiCurrentModel, selected_thinking_level, split_model_id};
use super::route::{
    PiActiveTurn, PiDialog, PiRouteState, PiRun, PiTurnCommand, PiTurnKind, PiTurnOutcome,
    cancel_reply, confirm_reply, value_reply,
};
use super::session::emit_events;
use super::support::{
    SESSION_FORCE_STOP, SESSION_GRACEFUL_STOP, conflict, driver_state_error, operation_receipt,
};
use super::transport::{PiRpcConnection, PiTransportFailure};
use crate::event_values::{now_utc, safe_shape};
use crate::events::*;
use crate::live_session::LiveSessionLifecycle;
use crate::models::*;
use crate::turn_prompt::{
    append_instructions, append_mentions, attached_text, checked_prompt, image_content,
};
use crate::{DriverOperationContext, ProviderEventSink};
use ganbaru_chat_contracts::provider_names::PI_DISPLAY_NAME;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::task::JoinHandle;

const MAX_STEER_BYTES: usize = 4 * 1024 * 1024;
const MAX_FREE_FORM_BYTES: usize = 4_096;

/// A running session with the task that reads its messages.
pub(super) struct PiLiveSession {
    pub connection: PiRpcConnection,
    pub router_task: JoinHandle<()>,
    pub route: Arc<Mutex<PiRouteState>>,
    pub normalizer: Arc<PiNormalizer>,
    pub sink: Arc<dyn ProviderEventSink>,
    pub lifecycle: LiveSessionLifecycle,
    pub session_id: ProviderSessionId,
}

impl Drop for PiLiveSession {
    fn drop(&mut self) {
        self.lifecycle.begin_stop();
        self.router_task.abort();
    }
}

impl PiLiveSession {
    pub(super) fn state(&self) -> ChatResult<MutexGuard<'_, PiRouteState>> {
        self.route.lock().map_err(|_| driver_state_error())
    }

    fn ensure_running(&self) -> ChatResult<()> {
        self.lifecycle.failure().map_or(Ok(()), Err)
    }

    fn ensure_idle(&self) -> ChatResult<()> {
        if self.state()?.turn.is_some() {
            Err(busy(
                "Pi already has an active turn; steer or queue the prompt",
            ))
        } else {
            Ok(())
        }
    }

    /// Selects the model and the thinking level of the next turn. Pi keeps both as the choice of
    /// the session and does not change the person's defaults.
    pub(super) async fn configure(
        &self,
        model_id: Option<&ModelId>,
        options: &[ModelOptionSelection],
        context: &DriverOperationContext,
    ) -> ChatResult<()> {
        let client = self.connection.client();
        let level = selected_thinking_level(options)?;
        let changed_model = model_id.filter(|model| {
            self.state()
                .is_ok_and(|state| state.model.id != model.as_str())
        });
        if let Some(model_id) = changed_model {
            let (provider, model) = split_model_id(model_id)?;
            let answer = client
                .request(
                    "set_model",
                    json!({"provider": provider, "modelId": model}),
                    context,
                )
                .await
                .map_err(|failure| failure.to_chat_error("set_model"))?;
            self.state()?.model = PiCurrentModel::parse(Some(&answer))?;
        }
        let current = self.state()?.thinking_level.clone();
        // Another model brings its own level, which Pi reports in an event that may come later.
        if let Some(level) =
            level.filter(|level| changed_model.is_some() || current.as_deref() != Some(level))
        {
            client
                .request("set_thinking_level", json!({"level": level}), context)
                .await
                .map_err(|failure| failure.to_chat_error("set_thinking_level"))?;
            self.state()?.thinking_level = Some(level.to_string());
        }
        Ok(())
    }

    pub(super) async fn send_turn(
        &self,
        request: SendTurnRequest,
        context: &DriverOperationContext,
    ) -> ChatResult<TurnDispatchReceipt> {
        self.ensure_session(
            &request.session_id,
            "Pi turn does not match the active session",
        )?;
        self.ensure_running()?;
        self.ensure_idle()?;
        let mut message = checked_prompt(&request, PI_DISPLAY_NAME)?;
        append_mentions(&mut message, &request.mentions);
        let (delivered, conversation) = {
            let state = self.state()?;
            (state.delivered_instructions, state.policy.is_conversation())
        };
        // Everything after the name of a command is its argument, so the instructions wait for a
        // prompt to the model.
        let instructions = if conversation || !message.starts_with('/') {
            append_instructions(&mut message, &request, delivered, PI_DISPLAY_NAME)?
        } else {
            None
        };
        let mut images = Vec::new();
        for attachment in &request.attachments {
            match attachment.kind.as_str() {
                "image" => images.push(image_content(attachment, PI_DISPLAY_NAME).await?),
                "text_snippet" => {
                    message.push_str("\n\n");
                    message.push_str(attached_text(attachment, PI_DISPLAY_NAME)?);
                }
                _ => {
                    return Err(ChatError::unsupported(
                        "Pi prompt attachment kind is unsupported",
                    ));
                }
            }
        }
        if message.trim().is_empty() && images.is_empty() {
            return Err(ChatError::validation(
                "prompt",
                "Pi turn requires text or an image",
            ));
        }
        self.configure(request.model_id.as_ref(), &request.model_options, context)
            .await?;
        let mut turn = PiActiveTurn::new(request.turn_id.clone(), PiTurnKind::Prompt);
        turn.instructions = instructions;
        self.begin_turn(turn, Some(request.modes), request.model_options)
            .await?;
        let mut prompt = json!({
            "id": PiTurnCommand::Prompt.request_id(&request.turn_id),
            "type": "prompt",
            "message": message,
        });
        if !images.is_empty() {
            prompt["images"] = Value::Array(images);
        }
        self.dispatch(prompt, &request.turn_id).await?;
        Ok(TurnDispatchReceipt {
            provider_turn_id: Some(provider_turn_id(&request.turn_id)?),
            turn_id: request.turn_id,
            state: ChatTurnState::Active,
            accepted_at: now_utc()?,
            sandbox_network_access: None,
        })
    }

    pub(super) async fn compact(
        &self,
        request: CompactContextRequest,
        context: &DriverOperationContext,
    ) -> ChatResult<DriverOperationReceipt> {
        self.ensure_session(
            &request.session_id,
            "Pi compaction does not match the active session",
        )?;
        self.ensure_running()?;
        let turn = PiActiveTurn::new(request.turn_id.clone(), PiTurnKind::Compaction);
        self.begin_turn(turn, None, Vec::new()).await?;
        self.dispatch(
            json!({
                "id": PiTurnCommand::Compact.request_id(&request.turn_id),
                "type": "compact",
            }),
            &request.turn_id,
        )
        .await?;
        Ok(operation_receipt(
            &context.operation_id,
            "Pi context compaction started",
        ))
    }

    /// Makes `turn` the active one and announces it.
    async fn begin_turn(
        &self,
        turn: PiActiveTurn,
        modes: Option<TurnModeSnapshot>,
        mut model_options: Vec<ModelOptionSelection>,
    ) -> ChatResult<()> {
        let turn_id = turn.turn_id.clone();
        let event = {
            let mut state = self.state()?;
            if state.turn.is_some() {
                return Err(busy("Pi already has an active turn"));
            }
            model_options.retain(|option| option.key == EFFORT_OPTION);
            let modes = modes.unwrap_or(state.modes);
            let event = self.normalizer.event(
                Some(&turn_id),
                "turn/started",
                CanonicalEvent::TurnStarted(TurnStartedEvent {
                    provider_turn_id: Some(provider_turn_id(&turn_id)?),
                    state: ChatTurnState::Active,
                    modes,
                    model_id: ModelId::new(state.model.id.clone()).ok(),
                    model_options,
                }),
            )?;
            state.modes = modes;
            state.turn = Some(turn);
            event
        };
        if let Err(error) = self.sink.emit(event).await {
            self.state()?.turn = None;
            return Err(error);
        }
        Ok(())
    }

    /// Sends the command of the active turn. The router reads its answer.
    async fn dispatch(&self, command: Value, turn_id: &ChatTurnId) -> ChatResult<()> {
        let Err(failure) = self.connection.client().send(command).await else {
            return Ok(());
        };
        let error = failure.to_chat_error("prompt");
        let events = {
            let mut state = self.state()?;
            if state.is_active(turn_id) {
                let outcome = PiTurnOutcome::Failed {
                    reason: error.message.clone(),
                };
                self.normalizer
                    .settle(&mut state, "turn/dispatch_failed", outcome)?
            } else {
                Vec::new()
            }
        };
        emit_events(&self.sink, events).await?;
        Err(error)
    }

    pub(super) async fn steer(
        &self,
        request: SteerTurnRequest,
        context: &DriverOperationContext,
    ) -> ChatResult<DriverOperationReceipt> {
        const MISMATCH: &str = "Pi steering does not match the active turn";
        self.ensure_session(&request.session_id, MISMATCH)?;
        self.ensure_running()?;
        if request.prompt.trim().is_empty()
            || request.prompt.len() > MAX_STEER_BYTES
            || request.prompt.contains('\0')
        {
            return Err(ChatError::validation(
                "prompt",
                "Pi steering requires a bounded prompt",
            ));
        }
        let steerable = self.state()?.turn.as_ref().is_some_and(|turn| {
            turn.turn_id == request.turn_id && turn.run == PiRun::Running && !turn.interrupted
        });
        if !steerable {
            return Err(conflict(MISMATCH));
        }
        let client = self.connection.client();
        client
            .request("steer", json!({"message": request.prompt}), context)
            .await
            .map_err(|failure| failure.to_chat_error("steer"))?;
        if !self.state()?.is_active(&request.turn_id) {
            // The turn ended in the meantime. A message that Pi still holds must not join the next
            // turn, and an empty queue means that the ended turn took it.
            let held = client
                .request("clear_queue", json!({}), context)
                .await
                .map_err(|failure| failure.to_chat_error("clear_queue"))?;
            let taken = held["steering"].as_array().is_some_and(Vec::is_empty);
            if !taken {
                return Err(conflict(MISMATCH));
            }
        }
        Ok(operation_receipt(
            request.command.client_command_id.as_str(),
            "Pi accepted steering input",
        ))
    }

    /// Stops the turn. Pi answers once its work has ended, so the next prompt cannot meet it.
    pub(super) async fn interrupt(
        &self,
        request: InterruptTurnRequest,
        context: &DriverOperationContext,
    ) -> ChatResult<DriverOperationReceipt> {
        const MISMATCH: &str = "Pi interrupt does not match the active turn";
        self.ensure_session(&request.session_id, MISMATCH)?;
        let receipt_id = request.command.client_command_id.as_str();
        let replies = {
            let mut state = self.state()?;
            let Some(turn) = state.turn.as_mut() else {
                return Ok(operation_receipt(receipt_id, "Pi turn was already settled"));
            };
            if turn.turn_id != request.turn_id {
                return Err(conflict(MISMATCH));
            }
            turn.interrupted = true;
            withdrawals(turn)
        };
        if let Err(failure) = self.abort(replies, context).await {
            if let Some(turn) = self
                .state()?
                .turn
                .as_mut()
                .filter(|turn| turn.turn_id == request.turn_id)
            {
                turn.interrupted = false;
            }
            return Err(failure.to_chat_error("abort"));
        }
        let events = {
            let mut state = self.state()?;
            if state.is_active(&request.turn_id) {
                self.normalizer.settle(
                    &mut state,
                    "turn/interrupted",
                    PiTurnOutcome::Interrupted,
                )?
            } else {
                Vec::new()
            }
        };
        emit_events(&self.sink, events).await?;
        Ok(operation_receipt(receipt_id, "Pi turn interrupt requested"))
    }

    async fn abort(
        &self,
        replies: Vec<Value>,
        context: &DriverOperationContext,
    ) -> Result<(), PiTransportFailure> {
        let client = self.connection.client();
        for reply in replies {
            client.send(reply).await?;
        }
        client.request("clear_queue", json!({}), context).await?;
        client.request("abort", json!({}), context).await?;
        Ok(())
    }

    pub(super) async fn resolve_approval(
        &self,
        request: ResolveApprovalRequest,
    ) -> ChatResult<DriverOperationReceipt> {
        const NOT_PENDING: &str = "Pi approval is no longer pending in this session";
        self.ensure_session(&request.session_id, NOT_PENDING)?;
        self.ensure_running()?;
        let dialog_id = request.provider_request_id.as_str();
        let allowed = match request.decision.kind {
            ApprovalDecisionKind::AllowOnce | ApprovalDecisionKind::AllowSession => true,
            ApprovalDecisionKind::Deny | ApprovalDecisionKind::Cancel => false,
        };
        let event = {
            let mut state = self.state()?;
            let conversation = state.policy.is_conversation();
            let turn = state
                .turn
                .as_mut()
                .filter(|turn| !turn.interrupted)
                .ok_or_else(|| conflict(NOT_PENDING))?;
            let pending = turn
                .approvals
                .get(dialog_id)
                .cloned()
                .ok_or_else(|| conflict(NOT_PENDING))?;
            let grant = if request.decision.kind == ApprovalDecisionKind::AllowSession {
                if conversation {
                    return Err(ChatError::validation(
                        "decision",
                        "An agent run approves each request once",
                    ));
                }
                Some(pending.session_grant.ok_or_else(|| {
                    ChatError::validation(
                        "decision",
                        "Pi request cannot be allowed for the session",
                    )
                })?)
            } else {
                None
            };
            turn.approvals.remove(dialog_id);
            let turn_id = turn.turn_id.clone();
            if let Some(grant) = grant {
                state.policy.grant(grant);
            }
            self.normalizer.event(
                Some(&turn_id),
                "tool_call",
                CanonicalEvent::RequestResolved(RequestResolvedEvent {
                    request_id: request_id_of(dialog_id)?,
                    state: RequestResolutionState::Resolved,
                    decision: Some(request.decision),
                }),
            )?
        };
        self.answer(confirm_reply(dialog_id, allowed), event)
            .await?;
        Ok(operation_receipt(
            request.command.client_command_id.as_str(),
            "Pi approval response accepted",
        ))
    }

    pub(super) async fn resolve_user_input(
        &self,
        request: ResolveUserInputRequest,
    ) -> ChatResult<DriverOperationReceipt> {
        const NOT_PENDING: &str = "Pi question is no longer pending in this session";
        self.ensure_session(&request.session_id, NOT_PENDING)?;
        self.ensure_running()?;
        let dialog_id = request.provider_request_id.as_str();
        let (reply, event) = {
            let mut state = self.state()?;
            let turn = state
                .turn
                .as_mut()
                .filter(|turn| !turn.interrupted)
                .ok_or_else(|| conflict(NOT_PENDING))?;
            let dialog = turn
                .dialogs
                .get(dialog_id)
                .ok_or_else(|| conflict(NOT_PENDING))?;
            let reply = dialog_reply(dialog_id, dialog, &request.answers)?;
            turn.dialogs.remove(dialog_id);
            let event = self.normalizer.event(
                Some(&turn.turn_id),
                "question",
                CanonicalEvent::UserInputResolved(UserInputResolvedEvent {
                    request_id: request_id_of(dialog_id)?,
                    state: RequestResolutionState::Resolved,
                    answers: request.answers,
                }),
            )?;
            (reply, event)
        };
        self.answer(reply, event).await?;
        Ok(operation_receipt(
            request.command.client_command_id.as_str(),
            "Pi question response accepted",
        ))
    }

    async fn answer(&self, reply: Value, event: CanonicalRuntimeEvent) -> ChatResult<()> {
        self.connection
            .client()
            .send(reply)
            .await
            .map_err(|failure| failure.to_chat_error("answer"))?;
        self.sink.emit(event).await
    }

    pub(super) async fn read_history(
        &self,
        request: ReadHistoryRequest,
        context: &DriverOperationContext,
    ) -> ChatResult<ProviderHistoryPage> {
        self.ensure_session(
            &request.session_id,
            "Pi history does not match the active session",
        )?;
        self.ensure_running()?;
        let invalid = || ChatError::validation("cursor", "Pi history cursor is invalid");
        let start = match &request.cursor {
            Some(cursor) => cursor.parse::<usize>().map_err(|_| invalid())?,
            None => 0,
        };
        let limit = usize::try_from(request.limit.max(1)).map_err(|_| invalid())?;
        let answer = self
            .connection
            .client()
            .request("get_messages", json!({}), context)
            .await
            .map_err(|failure| failure.to_chat_error("get_messages"))?;
        let messages = answer
            .get("messages")
            .and_then(Value::as_array)
            .ok_or_else(|| super::protocol::protocol_error("history"))?;
        let end = start.saturating_add(limit).min(messages.len());
        let items = messages
            .get(start..end)
            .ok_or_else(invalid)?
            .iter()
            .map(|message| ProviderHistoryItem {
                provider_item_id: None,
                provider_turn_id: None,
                kind: format!(
                    "pi_{}_message",
                    message
                        .get("role")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown")
                ),
                data: safe_shape(message),
            })
            .collect();
        Ok(ProviderHistoryPage {
            items,
            next_cursor: (end < messages.len()).then(|| end.to_string()),
        })
    }

    pub(super) async fn stop(&mut self) -> ChatResult<()> {
        let (events, withdrawn) = {
            let mut state = self.state()?;
            let withdrawn = state.turn.as_ref().map(withdrawals);
            let events = self.normalizer.settle(
                &mut state,
                "session/stopped",
                PiTurnOutcome::Interrupted,
            )?;
            (events, withdrawn)
        };
        self.lifecycle.begin_stop();
        self.router_task.abort();
        if let Some(replies) = withdrawn {
            let client = self.connection.client();
            for message in replies.into_iter().chain([json!({"type": "abort"})]) {
                let _ = client.send(message).await;
            }
        }
        let stopped = self
            .connection
            .stop(SESSION_GRACEFUL_STOP, SESSION_FORCE_STOP)
            .await;
        emit_events(&self.sink, events).await?;
        self.sink
            .emit(self.normalizer.event(
                None,
                "session/stopped",
                CanonicalEvent::SessionExited(SessionExitedEvent {
                    session_id: self.session_id.clone(),
                    expected: true,
                    exit_code: None,
                    reason: Some("Pi session stopped".to_string()),
                }),
            )?)
            .await?;
        self.sink.flush().await?;
        stopped
    }

    fn ensure_session(&self, session_id: &ProviderSessionId, mismatch: &str) -> ChatResult<()> {
        if session_id == &self.session_id {
            Ok(())
        } else {
            Err(conflict(mismatch))
        }
    }
}

fn busy(message: &str) -> ChatError {
    ChatError::new(ChatErrorCode::Busy, message, true)
}

/// The answers that close every question of `turn`. A command of an extension may wait for its
/// question through an abort, while the abort itself withdraws an open tool approval.
fn withdrawals(turn: &PiActiveTurn) -> Vec<Value> {
    turn.dialogs.keys().map(|id| cancel_reply(id)).collect()
}

/// The answer to a question. No answers mean that the person turned it down.
fn dialog_reply(
    dialog_id: &str,
    dialog: &PiDialog,
    answers: &[UserInputAnswer],
) -> ChatResult<Value> {
    let invalid = |message: &str| ChatError::validation("answers", message);
    let answer = match answers {
        [] => return Ok(cancel_reply(dialog_id)),
        [answer] => answer,
        _ => return Err(invalid("Pi question answers are incomplete")),
    };
    if answer.question_id != QUESTION_ID || !answer.attachment_ids.is_empty() {
        return Err(invalid("Pi question answer does not match the prompt"));
    }
    if *dialog == PiDialog::Text {
        let value = answer
            .free_form_text
            .as_deref()
            .filter(|value| value.len() <= MAX_FREE_FORM_BYTES && !value.contains('\0'))
            .filter(|_| answer.selected_option_ids.is_empty())
            .ok_or_else(|| invalid("Pi free-form question answer is invalid"))?;
        return Ok(value_reply(dialog_id, value));
    }
    let [option] = answer.selected_option_ids.as_slice() else {
        return Err(invalid("Pi question answers are incomplete"));
    };
    let index = option
        .strip_prefix("option-")
        .and_then(|number| number.parse::<usize>().ok())
        .and_then(|number| number.checked_sub(1))
        .ok_or_else(|| invalid("Pi question option is invalid"))?;
    match dialog {
        PiDialog::Select(labels) => labels
            .get(index)
            .map(|label| value_reply(dialog_id, label))
            .ok_or_else(|| invalid("Pi question option is unavailable")),
        _ if index < 2 => Ok(confirm_reply(dialog_id, index == 0)),
        _ => Err(invalid("Pi question option is unavailable")),
    }
}
