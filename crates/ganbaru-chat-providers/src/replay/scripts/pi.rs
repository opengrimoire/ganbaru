//! Pi scenario scripts.

use super::*;

const ALLOW: ReplayStep = ReplayStep::Resolve {
    decision: ApprovalDecisionKind::AllowOnce,
};

const DENY: ReplayStep = ReplayStep::Resolve {
    decision: ApprovalDecisionKind::Deny,
};

/// Waits until `count` requests were opened in total.
const fn asked(count: usize) -> ReplayStep {
    awaited("request_opened", count)
}

/// Waits until `count` questions were asked in total.
const fn questioned(count: usize) -> ReplayStep {
    awaited("user_input_requested", count)
}

/// The script of the Pi `scenario`, when one exists.
pub(super) fn script(scenario: &str) -> Option<ReplayScript> {
    Some(match scenario {
        "multi_turn" => direct(vec![
            START,
            send("turn-1", "Say hello"),
            settled(1),
            send("turn-2", "Say it again"),
            settled(2),
            ReplayStep::Stop,
        ]),
        "approval_and_denial" => direct(vec![
            START,
            send("turn-1", "Run echo one"),
            asked(1),
            ALLOW,
            settled(1),
            send("turn-2", "Write a note"),
            asked(2),
            DENY,
            settled(2),
        ]),
        "message_steering" => direct(vec![
            START,
            send("turn-1", "Run the sleep"),
            asked(1),
            ALLOW,
            ReplayStep::Steer {
                turn: "turn-1",
                prompt: "Answer in one word",
            },
            settled(1),
        ]),
        // The next prompt waits until Pi says that the stopped run has ended.
        "turn_interrupt_mid_tool" => direct(vec![
            START,
            send("turn-1", "Run the sleep"),
            asked(1),
            ALLOW,
            ReplayStep::Interrupt { turn: "turn-1" },
            awaited("turn_aborted", 1),
            send("turn-2", "Say hello"),
            settled(1),
        ]),
        "interrupt_open_approval" => direct(vec![
            START,
            send("turn-1", "Run echo one"),
            asked(1),
            ReplayStep::Interrupt { turn: "turn-1" },
            awaited("turn_aborted", 1),
        ]),
        // A process that dies during a tool call settles the call, the turn, and the session.
        "crash_mid_tool" => direct(vec![
            START,
            send("turn-1", "Run the sleep"),
            asked(1),
            ALLOW,
            awaited("session_state_changed", 1),
        ]),
        // A command of an extension asks through every kind of dialog and starts no run.
        "command_dialogs" => direct(vec![
            START,
            send("turn-1", "/deploy"),
            questioned(1),
            ReplayStep::Answer { option: "Staging" },
            questioned(2),
            ReplayStep::Answer { option: "First" },
            questioned(3),
            ReplayStep::Answer { option: "Yes" },
            questioned(4),
            ReplayStep::Answer { option: "Second" },
            settled(1),
        ]),
        // A command that sends a message of its own keeps the turn until that run ends.
        "command_starts_run" => direct(vec![START, send("turn-1", "/review"), settled(1)]),
        "provider_error" => direct(vec![
            START,
            send("turn-1", "Say hello"),
            awaited("turn_aborted", 1),
        ]),
        "organizational_conversation" => organizational(vec![
            START,
            send("turn-1", "Post hi"),
            asked(1),
            ALLOW,
            settled(1),
        ]),
        _ => return None,
    })
}

replay_scenarios!(
    Pi: multi_turn,
    approval_and_denial,
    message_steering,
    turn_interrupt_mid_tool,
    interrupt_open_approval,
    crash_mid_tool,
    command_dialogs,
    command_starts_run,
    provider_error,
    organizational_conversation,
);
