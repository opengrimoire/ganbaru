//! What a Pi session is doing: its turn, the items and questions open in it, and its rules.

use super::permissions::{PiSessionGrant, PiToolPolicy};
use super::protocol::PiCurrentModel;
use crate::models::*;
use crate::turn_prompt::InstructionsDigest;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The state the router and the operations share.
#[derive(Debug)]
pub(super) struct PiRouteState {
    pub modes: TurnModeSnapshot,
    pub model: PiCurrentModel,
    pub thinking_level: Option<String>,
    pub policy: PiToolPolicy,
    pub turn: Option<PiActiveTurn>,
    /// The developer instructions that Pi has in its history.
    pub delivered_instructions: Option<InstructionsDigest>,
}

impl PiRouteState {
    pub(super) fn is_active(&self, turn_id: &ChatTurnId) -> bool {
        self.turn
            .as_ref()
            .is_some_and(|turn| &turn.turn_id == turn_id)
    }

    pub(super) fn turn_id(&self) -> Option<&ChatTurnId> {
        self.turn.as_ref().map(|turn| &turn.turn_id)
    }

    /// The mode that decides about tool calls. Work outside a turn has nobody who chose one, so
    /// it gets the strictest.
    pub(super) fn safety_mode(&self) -> SafetyMode {
        match self.turn {
            Some(_) => self.modes.safety_mode,
            None => SafetyMode::AskForApproval,
        }
    }
}

/// What the person asked for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PiTurnKind {
    Prompt,
    Compaction,
}

/// Whether the agent works on the turn. A command of an extension can answer a prompt without
/// the agent, and only the end of its own work ends a turn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PiRun {
    Awaiting,
    Running,
}

/// The turn in progress, with everything that has to settle when it ends.
#[derive(Debug)]
pub(super) struct PiActiveTurn {
    pub turn_id: ChatTurnId,
    pub kind: PiTurnKind,
    pub run: PiRun,
    pub interrupted: bool,
    /// Why the last answer of the model failed, until another answer follows.
    pub last_failure: Option<String>,
    pub changed_files: BTreeSet<String>,
    /// The developer instructions in the prompt, which count once Pi starts to work on it.
    pub instructions: Option<InstructionsDigest>,
    pub blocks: BTreeMap<u64, PiContentBlock>,
    pub tools: BTreeMap<String, PiOpenTool>,
    pub approvals: BTreeMap<String, PiPendingApproval>,
    pub dialogs: BTreeMap<String, PiDialog>,
    items: u64,
    /// The number of the model answer that streams.
    message: u64,
}

impl PiActiveTurn {
    pub(super) fn new(turn_id: ChatTurnId, kind: PiTurnKind) -> Self {
        Self {
            turn_id,
            kind,
            run: PiRun::Awaiting,
            interrupted: false,
            last_failure: None,
            changed_files: BTreeSet::new(),
            instructions: None,
            blocks: BTreeMap::new(),
            tools: BTreeMap::new(),
            approvals: BTreeMap::new(),
            dialogs: BTreeMap::new(),
            items: 0,
            message: 0,
        }
    }

    /// An item ID of this turn. Pi repeats its own IDs across turns and processes.
    pub(super) fn next_item_id(&mut self, label: &str) -> String {
        self.items += 1;
        format!("{}-{label}-{}", self.turn_id, self.items)
    }

    pub(super) fn begin_message(&mut self) {
        self.message += 1;
    }

    pub(super) fn block_item_id(&self, content_index: u64) -> String {
        format!("{}-message-{}-{content_index}", self.turn_id, self.message)
    }
}

/// How a turn ended.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum PiTurnOutcome {
    Completed,
    Interrupted,
    Failed {
        reason: String,
    },
    /// The process ended during the turn.
    Disconnected,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PiBlockKind {
    Text,
    Thinking,
}

/// A part of the model's answer. `emitted` counts the bytes that were passed on.
#[derive(Clone, Debug)]
pub(super) struct PiContentBlock {
    pub item_id: String,
    pub kind: PiBlockKind,
    pub emitted: usize,
    pub completed: bool,
}

#[derive(Clone, Debug)]
pub(super) struct PiOpenTool {
    pub item_id: String,
    pub tool_name: String,
    pub input: Value,
}

#[derive(Clone, Debug)]
pub(super) struct PiPendingApproval {
    pub session_grant: Option<PiSessionGrant>,
}

/// A question of an extension, with what its answer has to look like.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum PiDialog {
    Select(Vec<String>),
    Confirm,
    Text,
}

pub(super) fn confirm_reply(dialog_id: &str, confirmed: bool) -> Value {
    json!({"type": "extension_ui_response", "id": dialog_id, "confirmed": confirmed})
}

pub(super) fn value_reply(dialog_id: &str, value: &str) -> Value {
    json!({"type": "extension_ui_response", "id": dialog_id, "value": value})
}

pub(super) fn cancel_reply(dialog_id: &str) -> Value {
    json!({"type": "extension_ui_response", "id": dialog_id, "cancelled": true})
}

/// The command whose answer the router reads, so that it keeps its place between the events.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PiTurnCommand {
    Prompt,
    Compact,
    /// The state check after a prompt that no agent run answered.
    Settle,
}

impl PiTurnCommand {
    const ALL: [Self; 3] = [Self::Prompt, Self::Compact, Self::Settle];

    fn prefix(self) -> &'static str {
        match self {
            Self::Prompt => "prompt-",
            Self::Compact => "compact-",
            Self::Settle => "settle-",
        }
    }

    pub(super) fn request_id(self, turn_id: &ChatTurnId) -> String {
        format!("{}{turn_id}", self.prefix())
    }

    /// The command and the turn that an answer belongs to.
    pub(super) fn parse(request_id: &str) -> Option<(Self, &str)> {
        Self::ALL
            .into_iter()
            .find_map(|command| Some((command, request_id.strip_prefix(command.prefix())?)))
    }
}
