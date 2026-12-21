//! The start of a Pi session and the task that reads its messages.

use super::normalizer::{PiNormalizer, PiRouted};
use super::protocol::{PiCommand, PiSessionState, parse_commands, parse_models, protocol_error};
use super::route::{PiRouteState, PiTurnOutcome, cancel_reply};
use super::support::{SESSION_FORCE_STOP, driver_state_error};
use super::transport::{PiInboundMessage, PiRpcClient, PiRpcConnection, PiTransportFailure};
use crate::events::*;
use crate::live_session::{ConnectionKill, LiveSessionLifecycle};
use crate::models::*;
use crate::process::systemd_scope::{MemoryLimitWatch, memory_limit_warning, reached_memory_limit};
use crate::{DriverOperationContext, ProviderEventSink};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;

/// The status with which Ganbaru's extension says that it checks tool calls.
const READY_STATUS_KEY: &str = "ganbaru";
/// Messages kept for the router while the session starts.
const MAX_BUFFERED_MESSAGES: usize = 4_096;
/// How long the error output of an ended process may take to arrive.
const DIAGNOSTIC_WAIT: Duration = Duration::from_millis(500);
const DIAGNOSTIC_STEP: Duration = Duration::from_millis(25);

/// The messages of Pi, with the ones that arrived before the router runs.
pub(super) struct PiInbox {
    inbound: mpsc::Receiver<PiInboundMessage>,
    buffered: VecDeque<PiInboundMessage>,
}

impl PiInbox {
    pub(super) fn new(inbound: mpsc::Receiver<PiInboundMessage>) -> Self {
        Self {
            inbound,
            buffered: VecDeque::new(),
        }
    }

    async fn next(&mut self) -> Option<PiInboundMessage> {
        match self.buffered.pop_front() {
            Some(message) => Some(message),
            None => self.inbound.recv().await,
        }
    }

    /// Keeps a message for the router. Nobody can answer a dialog yet, and an extension that
    /// waits for one would hold up the start.
    async fn keep(
        &mut self,
        client: &PiRpcClient,
        message: PiInboundMessage,
    ) -> Result<(), PiTransportFailure> {
        if let PiInboundMessage::Message(value) = &message
            && let Some(dialog_id) = open_dialog(value)
        {
            return client.send(cancel_reply(dialog_id)).await;
        }
        if self.buffered.len() == MAX_BUFFERED_MESSAGES {
            return Err(PiTransportFailure::Malformed(
                "too many messages before the session started".to_string(),
            ));
        }
        self.buffered.push_back(message);
        Ok(())
    }

    /// Waits until Ganbaru's extension says that it is loaded.
    async fn wait_until_ready(
        &mut self,
        client: &PiRpcClient,
        nonce: &str,
        context: &DriverOperationContext,
    ) -> Result<(), PiTransportFailure> {
        let deadline = tokio::time::Instant::from_std(context.deadline);
        loop {
            let message = tokio::select! {
                biased;
                () = context.cancellation.cancelled() => return Err(PiTransportFailure::Cancelled),
                () = tokio::time::sleep_until(deadline) => return Err(PiTransportFailure::Timeout),
                message = self.inbound.recv() => message,
            };
            match message {
                Some(PiInboundMessage::Message(value)) if is_ready(&value, nonce) => return Ok(()),
                Some(PiInboundMessage::Closed) | None => return Err(PiTransportFailure::Closed),
                Some(message) => self.keep(client, message).await?,
            }
        }
    }

    /// Sends a command and keeps the messages that arrive before its answer, so that a full
    /// channel cannot hold the answer back.
    async fn request(
        &mut self,
        client: &PiRpcClient,
        command: &str,
        context: &DriverOperationContext,
    ) -> Result<Value, PiTransportFailure> {
        let answer = client.request(command, json!({}), context);
        tokio::pin!(answer);
        loop {
            tokio::select! {
                biased;
                result = &mut answer => return result,
                Some(message) = self.inbound.recv() => self.keep(client, message).await?,
            }
        }
    }
}

fn is_ready(message: &Value, nonce: &str) -> bool {
    message.get("type").and_then(Value::as_str) == Some("extension_ui_request")
        && message.get("method").and_then(Value::as_str) == Some("setStatus")
        && message.get("statusKey").and_then(Value::as_str) == Some(READY_STATUS_KEY)
        && message.get("statusText").and_then(Value::as_str) == Some(nonce)
}

fn open_dialog(message: &Value) -> Option<&str> {
    let opens = message.get("type")?.as_str()? == "extension_ui_request"
        && matches!(
            message.get("method")?.as_str()?,
            "select" | "confirm" | "input" | "editor"
        );
    message.get("id")?.as_str().filter(|_| opens)
}

/// A session that is ready for its first turn.
pub(super) struct PiOpenSession {
    pub inbox: PiInbox,
    pub state: PiSessionState,
    pub models: Vec<ProviderModel>,
    pub commands: Vec<PiCommand>,
}

/// Waits for the tool check and reads what the session offers. Without the tool check no turn may
/// start, because Pi would run every tool call.
pub(super) async fn open(
    connection: &mut PiRpcConnection,
    nonce: &str,
    context: &DriverOperationContext,
) -> ChatResult<PiOpenSession> {
    let client = connection.client();
    let mut inbox = PiInbox::new(connection.take_inbound()?);
    if let Err(failure) = inbox.wait_until_ready(&client, nonce, context).await {
        return Err(launch_error(connection, &failure).await);
    }
    let state = inbox.request(&client, "get_state", context).await;
    let state = state.map_err(|failure| failure.to_chat_error("get_state"))?;
    let models = inbox
        .request(&client, "get_available_models", context)
        .await;
    let models = models.map_err(|failure| failure.to_chat_error("get_available_models"))?;
    let commands = inbox.request(&client, "get_commands", context).await;
    let commands = commands.map_err(|failure| failure.to_chat_error("get_commands"))?;
    let models = parse_models(&models)?;
    if models.is_empty() {
        return Err(ChatError::new(
            ChatErrorCode::AuthenticationRequired,
            "Pi has no model to use until a model provider is signed in",
            true,
        ));
    }
    Ok(PiOpenSession {
        inbox,
        state: PiSessionState::parse(&state)?,
        models,
        commands: parse_commands(&commands)?,
    })
}

/// Why a process ended before it was ready.
async fn launch_error(connection: &PiRpcConnection, failure: &PiTransportFailure) -> ChatError {
    if !matches!(failure, PiTransportFailure::Closed) {
        return failure.to_chat_error("start");
    }
    let mut waited = Duration::ZERO;
    loop {
        let diagnostic = connection
            .diagnostic()
            .ok()
            .flatten()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if diagnostic.contains("no session found") {
            return ChatError::new(
                ChatErrorCode::ResumeNotFound,
                "Pi session is no longer available",
                true,
            );
        }
        if waited >= DIAGNOSTIC_WAIT {
            return failure.to_chat_error("start");
        }
        tokio::time::sleep(DIAGNOSTIC_STEP).await;
        waited += DIAGNOSTIC_STEP;
    }
}

/// What the router works with.
pub(super) struct PiRouter {
    pub client: PiRpcClient,
    pub kill: ConnectionKill,
    pub inbox: PiInbox,
    pub normalizer: Arc<PiNormalizer>,
    pub route: Arc<Mutex<PiRouteState>>,
    pub sink: Arc<dyn ProviderEventSink>,
    pub lifecycle: LiveSessionLifecycle,
    pub session_id: ProviderSessionId,
    pub memory_limit: Option<MemoryLimitWatch>,
}

impl PiRouter {
    /// Reads messages until the process ends or the session fails.
    pub(super) async fn run(mut self) {
        loop {
            let result = match self.inbox.next().await {
                Some(PiInboundMessage::Message(value)) => self.route(&value).await,
                Some(PiInboundMessage::Malformed {
                    reason,
                    byte_length,
                }) => self.malformed(&reason, byte_length).await,
                Some(PiInboundMessage::Closed) | None => return self.closed().await,
            };
            if let Err(error) = result {
                return self.fail(error).await;
            }
        }
    }

    async fn route(&self, message: &Value) -> ChatResult<()> {
        let PiRouted { events, replies } =
            self.with_route(|state, normalizer| normalizer.route(state, message))?;
        emit_events(&self.sink, events).await?;
        for reply in replies {
            self.client
                .send(reply)
                .await
                .map_err(|failure| failure.to_chat_error("answer"))?;
        }
        Ok(())
    }

    async fn malformed(&self, reason: &str, byte_length: usize) -> ChatResult<()> {
        let event = self.with_route(|state, normalizer| {
            normalizer.warning(
                state.turn_id(),
                "transport/malformed",
                "pi_malformed_message",
                "Pi sent a message that could not be read",
                Some(&format!("{reason} ({byte_length} bytes)")),
            )
        })?;
        self.sink.emit(event).await
    }

    /// Ends the session after an error that leaves its state unknown.
    async fn fail(&self, error: ChatError) {
        self.lifecycle.fail(error.clone());
        let events = self.with_route(|state, normalizer| {
            let outcome = PiTurnOutcome::Failed {
                reason: error.message.clone(),
            };
            self.ended(
                state,
                normalizer,
                "transport/failed",
                outcome,
                ProviderSessionState::Failed,
                &error.message,
            )
        });
        if let Ok(events) = events {
            let _ = emit_events(&self.sink, events).await;
        }
        let _ = self.kill.kill(SESSION_FORCE_STOP).await;
    }

    async fn closed(&self) {
        const SOURCE: &str = "transport/closed";
        let expected = self.lifecycle.is_stopping();
        if !expected && reached_memory_limit(self.memory_limit.as_ref()).await {
            let warning = self.with_route(|state, normalizer| {
                normalizer.event(
                    state.turn_id(),
                    "transport/memory_limit",
                    CanonicalEvent::RuntimeWarning(memory_limit_warning()),
                )
            });
            if let Ok(warning) = warning {
                let _ = self.sink.emit(warning).await;
            }
        }
        let (session_state, reason) = if expected {
            (ProviderSessionState::Stopped, "Pi session stopped")
        } else {
            let reason = "Pi stream closed unexpectedly";
            self.lifecycle.fail(ChatError::new(
                ChatErrorCode::TransportUnavailable,
                reason,
                true,
            ));
            (ProviderSessionState::Failed, reason)
        };
        let events = self.with_route(|state, normalizer| {
            let outcome = PiTurnOutcome::Disconnected;
            self.ended(state, normalizer, SOURCE, outcome, session_state, reason)
        });
        if let Ok(events) = events {
            let _ = emit_events(&self.sink, events).await;
        }
    }

    fn ended(
        &self,
        state: &mut PiRouteState,
        normalizer: &PiNormalizer,
        source: &str,
        outcome: PiTurnOutcome,
        session_state: ProviderSessionState,
        reason: &str,
    ) -> ChatResult<Vec<CanonicalRuntimeEvent>> {
        let previous_state = if state.turn.is_some() {
            ProviderSessionState::Active
        } else {
            ProviderSessionState::Ready
        };
        let mut events = normalizer.settle(state, source, outcome)?;
        events.push(normalizer.event(
            None,
            source,
            CanonicalEvent::SessionStateChanged(SessionStateChangedEvent {
                session_id: self.session_id.clone(),
                previous_state,
                state: session_state,
                reason: Some(reason.to_string()),
            }),
        )?);
        Ok(events)
    }

    fn with_route<T>(
        &self,
        read: impl FnOnce(&mut PiRouteState, &PiNormalizer) -> ChatResult<T>,
    ) -> ChatResult<T> {
        let mut state = self.route.lock().map_err(|_| driver_state_error())?;
        read(&mut state, &self.normalizer)
    }
}

pub(super) async fn emit_events(
    sink: &Arc<dyn ProviderEventSink>,
    events: Vec<CanonicalRuntimeEvent>,
) -> ChatResult<()> {
    for event in events {
        sink.emit(event).await?;
    }
    Ok(())
}

/// Checks that a resumed session is the one that was asked for.
pub(super) fn ensure_resumed(state: &PiSessionState, requested: &str) -> ChatResult<()> {
    if state.session_id == requested {
        Ok(())
    } else {
        Err(protocol_error("resumed session ID"))
    }
}
