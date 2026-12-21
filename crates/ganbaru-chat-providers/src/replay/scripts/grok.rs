//! Grok scenario scripts.

use super::*;

/// Interrupts `turn-1`.
const INTERRUPT: ReplayStep = ReplayStep::Interrupt { turn: "turn-1" };

/// Allows the open approval once.
const ALLOW_ONCE: ReplayStep = ReplayStep::Resolve {
    decision: ApprovalDecisionKind::AllowOnce,
};

/// The script of the Grok `scenario`, when one exists.
pub(super) fn script(scenario: &str) -> Option<ReplayScript> {
    Some(match scenario {
        "simple" => direct(vec![START, send("turn-1", "Say hello"), settled(1)]),
        "multi_turn" => direct(vec![
            START,
            send("turn-1", "Say hello"),
            settled(1),
            send("turn-2", "Say goodbye"),
            settled(2),
        ]),
        // The driver refuses a second prompt while one runs; queueing belongs to the caller.
        "queued_turn" => direct(vec![
            START,
            send("turn-1", "Say hello"),
            send("turn-2", "Say goodbye"),
            settled(1),
            send("turn-2", "Say goodbye"),
            settled(2),
        ]),
        "turn_interrupt" => direct(vec![
            START,
            send("turn-1", "Count slowly"),
            awaited("content_delta", 1),
            INTERRUPT,
            awaited("turn_aborted", 1),
        ]),
        // Grok sends no closing update for the command it stops, and takes the next prompt.
        "turn_interrupt_mid_tool" => direct(vec![
            START,
            send("turn-1", "Run the long command"),
            awaited("item_started", 4),
            INTERRUPT,
            awaited("turn_aborted", 1),
            send("turn-2", "Say hello"),
            settled(1),
        ]),
        "approval_request" => direct(vec![
            START,
            send("turn-1", "Write the file and copy it"),
            awaited("request_opened", 1),
            ALLOW_ONCE,
            awaited("request_opened", 2),
            ALLOW_ONCE,
            settled(1),
        ]),
        "structured_question" => direct(vec![
            START,
            send("turn-1", "Ask me for a color"),
            awaited("user_input_requested", 1),
            ReplayStep::Answer { option: "Red" },
            settled(1),
        ]),
        // Grok offers the plan in its own request first, and as a structured plan once refused.
        "plan_mode" => direct(vec![
            ReplayStep::Start {
                safety: ASK,
                interaction: InteractionMode::Plan,
            },
            ReplayStep::Send {
                turn: "turn-1",
                prompt: "Plan the file",
                safety: ASK,
                interaction: InteractionMode::Plan,
            },
            settled(1),
        ]),
        // A signed-out account is told from the advertised methods, without a request that could
        // start a sign-in.
        "signed_out" => direct(vec![START, ReplayStep::AwaitTranscript]),
        "exit_before_first_frame" => direct(vec![START, ReplayStep::AwaitTranscript]),
        // A frame that is not JSON closes the transport, so the turn ends interrupted.
        "malformed_frame" => direct(vec![
            START,
            send("turn-1", "Say hello"),
            awaited("turn_aborted", 1),
        ]),
        _ => return None,
    })
}

replay_scenarios!(
    Grok: simple,
    multi_turn,
    queued_turn,
    turn_interrupt,
    turn_interrupt_mid_tool,
    approval_request,
    structured_question,
    plan_mode,
    signed_out,
    exit_before_first_frame,
    malformed_frame,
);
