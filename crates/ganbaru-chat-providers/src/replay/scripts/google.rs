//! Google scenario scripts. The frames are the Antigravity CLI's own, recorded against a local
//! stand-in for the model API.

use super::*;

/// Allows the open approval once.
const ALLOW_ONCE: ReplayStep = ReplayStep::Resolve {
    decision: ApprovalDecisionKind::AllowOnce,
};

/// Steers `turn-1` with the second prompt.
const STEER: ReplayStep = ReplayStep::Steer {
    turn: "turn-1",
    prompt: "Say two",
};

/// The script of the Google `scenario`, when one exists.
pub(super) fn script(scenario: &str) -> Option<ReplayScript> {
    Some(match scenario {
        "simple" => direct(vec![START, send("turn-1", "Say hello"), settled(1)]),
        // `agy` advertises the same methods signed out and refuses the session.
        "signed_out" => direct(vec![START, ReplayStep::AwaitTranscript]),
        "approval_request" => direct(vec![
            START,
            send("turn-1", "Run the command"),
            awaited("request_opened", 1),
            ALLOW_ONCE,
            settled(1),
        ]),
        "file_edits" => direct(vec![START, send("turn-1", "Edit the files"), settled(1)]),
        // The first prompt ends at once and the second one answers for the whole turn.
        "message_steering" => direct(vec![
            START,
            send("turn-1", "Say one"),
            STEER,
            settled(1),
            ReplayStep::AwaitTranscript,
        ]),
        // `agy` refuses a second prompt while it waits for an answer, and the first one goes on.
        "steering_refused" => direct(vec![
            START,
            send("turn-1", "Run the command"),
            STEER,
            awaited("request_opened", 1),
            ALLOW_ONCE,
            settled(1),
        ]),
        "turn_interrupt" => direct(vec![
            START,
            send("turn-1", "Run the long command"),
            awaited("item_started", 3),
            ReplayStep::Interrupt { turn: "turn-1" },
            awaited("turn_aborted", 1),
            send("turn-2", "Say hello"),
            settled(1),
        ]),
        _ => return None,
    })
}

replay_scenarios!(
    Google: simple,
    signed_out,
    approval_request,
    file_edits,
    message_steering,
    steering_refused,
    turn_interrupt,
);
