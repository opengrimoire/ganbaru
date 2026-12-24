//! The prompts of a live ACP session: which one owns the running turn, and the task that waits
//! for each answer.

use super::driver::{AcpLiveSession, SESSION_FORCE_STOP};
use super::profile::AcpProfile;
use super::session::driver_state_error;
use super::transport::AcpRpcFailure;
use crate::models::{ChatError, ChatResult};
use crate::turn_prompt::InstructionsDigest;
use crate::{DriverCancellation, DriverOperationContext};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

const PROMPT_TIMEOUT: Duration = Duration::from_secs(24 * 60 * 60);

/// The prompts of a session the agent has not answered, oldest first.
///
/// An agent that takes steering answers the earlier prompt as soon as it accepts the next one,
/// so only the answer of the newest prompt ends the turn.
#[derive(Clone, Debug, Default)]
pub(super) struct OpenPrompts {
    next: u64,
    open: Vec<u64>,
}

/// What the end of one prompt means for the turn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PromptEnd {
    /// The prompt owned the turn, which ends with it.
    EndsTurn,
    /// Another prompt owns the turn, which goes on.
    TurnContinues,
}

impl OpenPrompts {
    /// Opens the next prompt, which then owns the turn.
    pub(super) fn open(&mut self) -> u64 {
        self.next += 1;
        self.open.push(self.next);
        self.next
    }

    /// Records the agent's answer to `number`. Nothing older can still own the turn.
    pub(super) fn answered(&mut self, number: u64) -> PromptEnd {
        if !self.open.contains(&number) {
            return PromptEnd::TurnContinues;
        }
        self.open.retain(|open| *open > number);
        if self.open.is_empty() {
            PromptEnd::EndsTurn
        } else {
            PromptEnd::TurnContinues
        }
    }

    /// Records that the agent refused `number`, so any other open prompt keeps the turn.
    pub(super) fn refused(&mut self, number: u64) -> PromptEnd {
        if !self.open.contains(&number) {
            return PromptEnd::TurnContinues;
        }
        self.open.retain(|open| *open != number);
        if self.open.is_empty() {
            PromptEnd::EndsTurn
        } else {
            PromptEnd::TurnContinues
        }
    }
}

/// One prompt to send.
pub(super) struct PromptRun {
    pub number: u64,
    pub content: Vec<Value>,
    /// The instructions the prompt carries, which the session holds once the agent answers.
    pub instructions: Option<InstructionsDigest>,
    /// Receives the error when the agent refuses the prompt while the turn goes on.
    pub refused: Option<oneshot::Sender<ChatError>>,
}

/// Sends `run` and settles the turn with its answer when it still owns the turn.
pub(super) fn spawn_prompt(
    live: &AcpLiveSession,
    profile: &'static AcpProfile,
    context: &DriverOperationContext,
    run: PromptRun,
) -> ChatResult<JoinHandle<()>> {
    let client = live.connection.client();
    let route = Arc::clone(&live.route);
    let normalizer = Arc::clone(&live.normalizer);
    let sink = Arc::clone(&live.sink);
    let delivered_instructions = Arc::clone(&live.delivered_instructions);
    let lifecycle = live.lifecycle.clone();
    let kill = live.connection.kill_handle();
    let provider_thread_id = route
        .lock()
        .map_err(|_| driver_state_error())?
        .provider_thread_id
        .clone();
    let context_limit = live
        .setup
        .lock()
        .map_err(|_| driver_state_error())?
        .models
        .as_ref()
        .and_then(super::protocol::AcpModelState::current_context_limit);
    let prompt_context = DriverOperationContext {
        operation_id: context.operation_id.clone(),
        deadline: Instant::now() + PROMPT_TIMEOUT,
        cancellation: DriverCancellation::default(),
    };
    Ok(tokio::spawn(async move {
        let PromptRun {
            number,
            content,
            instructions,
            refused,
        } = run;
        let response = client
            .request(
                "session/prompt",
                json!({ "sessionId": provider_thread_id, "prompt": content }),
                &prompt_context,
            )
            .await;
        let events = match response {
            Ok(response) => {
                // The agent answered the prompt, so its context holds the instructions
                // whatever the stop reason.
                if let (Some(digest), Ok(mut delivered)) =
                    (instructions, delivered_instructions.lock())
                {
                    *delivered = Some(digest);
                }
                let stop_reason = response
                    .get("stopReason")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                let usage = profile
                    .session
                    .prompt_usage
                    .and_then(|read| read(&response, context_limit));
                route
                    .lock()
                    .map_err(|_| driver_state_error())
                    .and_then(|mut state| match state.prompts.answered(number) {
                        PromptEnd::EndsTurn => {
                            normalizer.finish_turn(&mut state, stop_reason, usage)
                        }
                        PromptEnd::TurnContinues => Ok(Vec::new()),
                    })
            }
            // A lost transport fails the session, which the router owns: stopping the
            // agent ends its output, so the router sees the close even when only the
            // writer failed, and it interrupts the turn as part of the failure.
            Err(AcpRpcFailure::Closed) if lifecycle.is_running() => {
                let _ = kill.kill(SESSION_FORCE_STOP).await;
                Ok(Vec::new())
            }
            // Any other failed prompt ends only its turn, and a steering prompt the agent refuses
            // ends nothing.
            Err(error) => {
                let timed_out = error == AcpRpcFailure::Timeout;
                let chat_error = error.to_chat_error("prompt");
                let end = route
                    .lock()
                    .map_err(|_| driver_state_error())
                    .map(|mut state| {
                        if timed_out {
                            state.prompts.answered(number)
                        } else {
                            state.prompts.refused(number)
                        }
                    });
                match end {
                    Ok(PromptEnd::EndsTurn) => {
                        // An agent whose prompt timed out may still run it, so it is asked to
                        // cancel before the next turn.
                        if timed_out {
                            let _ = client
                                .notify(
                                    "session/cancel",
                                    json!({ "sessionId": provider_thread_id }),
                                )
                                .await;
                        }
                        route
                            .lock()
                            .map_err(|_| driver_state_error())
                            .and_then(|mut state| {
                                normalizer.interrupted(&mut state, &chat_error.message)
                            })
                    }
                    Ok(PromptEnd::TurnContinues) => {
                        if let Some(refused) = refused {
                            let _ = refused.send(chat_error);
                        }
                        Ok(Vec::new())
                    }
                    Err(error) => Err(error),
                }
            }
        };
        if let Ok(events) = events {
            for event in events {
                let _ = sink.emit(event).await;
            }
            let _ = sink.flush().await;
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_prompt_ends_the_turn() {
        let mut prompts = OpenPrompts::default();
        let first = prompts.open();
        let steer = prompts.open();
        assert_eq!(prompts.answered(first), PromptEnd::TurnContinues);
        assert_eq!(prompts.answered(steer), PromptEnd::EndsTurn);
    }

    #[test]
    fn a_late_answer_to_an_older_prompt_ends_nothing() {
        let mut prompts = OpenPrompts::default();
        let first = prompts.open();
        let steer = prompts.open();
        assert_eq!(prompts.answered(steer), PromptEnd::EndsTurn);
        assert_eq!(prompts.answered(first), PromptEnd::TurnContinues);
    }

    #[test]
    fn a_refused_steer_leaves_the_turn_to_the_running_prompt() {
        let mut prompts = OpenPrompts::default();
        let first = prompts.open();
        let steer = prompts.open();
        assert_eq!(prompts.refused(steer), PromptEnd::TurnContinues);
        assert_eq!(prompts.answered(first), PromptEnd::EndsTurn);
    }

    #[test]
    fn a_refused_first_prompt_ends_the_turn_unless_a_steer_owns_it() {
        let mut prompts = OpenPrompts::default();
        let only = prompts.open();
        assert_eq!(prompts.refused(only), PromptEnd::EndsTurn);
        let first = prompts.open();
        let steer = prompts.open();
        assert_eq!(prompts.refused(first), PromptEnd::TurnContinues);
        assert_eq!(prompts.answered(steer), PromptEnd::EndsTurn);
    }
}
