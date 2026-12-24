//! Kiro scenario scripts. The frames are the Kiro CLI's own, recorded without an account, so
//! none of them holds a turn.

use super::*;

/// The script of the Kiro `scenario`, when one exists.
pub(super) fn script(scenario: &str) -> Option<ReplayScript> {
    Some(match scenario {
        // Signed out the CLI offers no sessions to load and refuses a new one.
        "signed_out" => direct(vec![START, ReplayStep::AwaitTranscript]),
        // A session starts with autopilot on, and a thread that asks turns it off.
        "approvals_on" => direct(vec![START, ReplayStep::AwaitTranscript]),
        // The session has to take the agent that holds it to the tools of Ganbaru.
        "conversation" => organizational(vec![START, ReplayStep::AwaitTranscript]),
        // Without its agent the conversation does not start.
        "conversation_without_agent" => organizational(vec![START, ReplayStep::AwaitTranscript]),
        _ => return None,
    })
}

replay_scenarios!(
    Kiro: signed_out,
    approvals_on,
    conversation,
    conversation_without_agent,
);
