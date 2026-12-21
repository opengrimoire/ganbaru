//! GitHub scenario scripts. The frames are the Copilot CLI's own, recorded against a local
//! stand-in for the model API.

use super::*;

/// Allows the open approval once.
const ALLOW_ONCE: ReplayStep = ReplayStep::Resolve {
    decision: ApprovalDecisionKind::AllowOnce,
};

/// The script of the GitHub `scenario`, when one exists.
pub(super) fn script(scenario: &str) -> Option<ReplayScript> {
    Some(match scenario {
        "simple" => direct(vec![START, send("turn-1", "Say hello"), settled(1)]),
        // The CLI lists its methods signed out too and refuses the session.
        "signed_out" => direct(vec![START, ReplayStep::AwaitTranscript]),
        "approval_request" => direct(vec![
            START,
            send("turn-1", "Run the command"),
            awaited("request_opened", 1),
            ALLOW_ONCE,
            settled(1),
        ]),
        "approval_denied" => direct(vec![
            START,
            send("turn-1", "Run the command"),
            awaited("request_opened", 1),
            ReplayStep::Resolve {
                decision: ApprovalDecisionKind::Deny,
            },
            settled(1),
        ]),
        // The CLI takes the message into the running prompt, which alone ends the turn.
        "message_steering" => direct(vec![
            START,
            send("turn-1", "Run the slow command"),
            awaited("item_started", 1),
            ReplayStep::Steer {
                turn: "turn-1",
                prompt: "Say two",
            },
            settled(1),
        ]),
        // The message came when the CLI had no turn to take it into.
        "steering_refused" => direct(vec![
            START,
            send("turn-1", "Run the command"),
            awaited("thread_usage_updated", 1),
            ReplayStep::Steer {
                turn: "turn-1",
                prompt: "Say two",
            },
            awaited("request_opened", 1),
            ReplayStep::Resolve {
                decision: ApprovalDecisionKind::Deny,
            },
            settled(1),
        ]),
        "turn_interrupt" => direct(vec![
            START,
            send("turn-1", "Run the slow command"),
            awaited("item_started", 1),
            ReplayStep::Interrupt { turn: "turn-1" },
            awaited("turn_aborted", 1),
            send("turn-2", "Say hello"),
            settled(1),
        ]),
        _ => return None,
    })
}

replay_scenarios!(
    Github: simple,
    signed_out,
    approval_request,
    approval_denied,
    message_steering,
    steering_refused,
    turn_interrupt,
);
