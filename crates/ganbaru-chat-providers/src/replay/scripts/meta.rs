//! Meta scenario scripts. The frames are Muse Code's own, recorded against a local stand-in for
//! the model service, so the model's words are not a real model's.

use super::*;

/// The script of the Meta `scenario`, when one exists.
pub(super) fn script(scenario: &str) -> Option<ReplayScript> {
    Some(match scenario {
        "simple" => direct(vec![START, send("turn-1", "Say hello"), settled(1)]),
        // Signed out the CLI refuses a session, and the driver does not start a sign-in.
        "signed_out" => direct(vec![START, ReplayStep::AwaitTranscript]),
        "approval_request" => direct(vec![
            START,
            send("turn-1", "Run the command"),
            awaited("request_opened", 1),
            ReplayStep::Resolve {
                decision: ApprovalDecisionKind::AllowOnce,
            },
            settled(1),
        ]),
        // The option that stops the command leaves the turn to the agent.
        "approval_denied" => direct(vec![
            START,
            send("turn-1", "Run the command"),
            awaited("request_opened", 1),
            ReplayStep::Resolve {
                decision: ApprovalDecisionKind::Deny,
            },
            settled(1),
        ]),
        // The agent takes its own open request back before it ends the cancelled prompt.
        "interrupt_open_approval" => direct(vec![
            START,
            send("turn-1", "Run the command"),
            awaited("request_opened", 1),
            ReplayStep::Interrupt { turn: "turn-1" },
            awaited("turn_aborted", 1),
            send("turn-2", "Say hello"),
            settled(1),
        ]),
        "turn_interrupt" => direct(vec![
            START,
            send("turn-1", "Say something long"),
            awaited("content_delta", 1),
            ReplayStep::Interrupt { turn: "turn-1" },
            awaited("turn_aborted", 1),
            send("turn-2", "Say hello"),
            settled(1),
        ]),
        "provider_error" => direct(vec![
            START,
            send("turn-1", "Say hello"),
            ReplayStep::AwaitTranscript,
        ]),
        // The tools the agent tries outside its list are refused by the CLI itself.
        "conversation" => organizational(vec![START, send("turn-1", "Post a note."), settled(1)]),
        // A tool list the CLI cannot honor ends the turn before the model runs.
        "conversation_unknown_tool" => organizational(vec![
            START,
            send("turn-1", "Post a note."),
            ReplayStep::AwaitTranscript,
        ]),
        _ => return None,
    })
}

replay_scenarios!(
    Meta: simple,
    signed_out,
    approval_request,
    approval_denied,
    interrupt_open_approval,
    turn_interrupt,
    provider_error,
    conversation,
    conversation_unknown_tool,
);
