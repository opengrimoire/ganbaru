use super::{
    ChatActivityId, ChatAgentRunId, ChatErrorCode, ChatExecutionEnvironmentId,
    ChatScratchGenerationId, ChatThreadId, ChatThreadState, ChatTurnId, ChatTurnState,
    ContinuationGroupId, ModelId, ModelOptionSelection, ProjectConfigurationAccess,
    ProjectWorkingFolderId, ProviderCapabilities, ProviderFamilyId, ProviderInstanceId,
    ProviderSessionId, ProviderSessionState, ProviderThreadId, TurnModeSnapshot, UtcTimestamp,
    VersionedJson,
};
use crate::events::{ChangedFileSummary, ThreadUsageUpdatedEvent};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSessionSnapshot {
    pub session_id: ProviderSessionId,
    pub state: ProviderSessionState,
    pub provider_thread_id: Option<ProviderThreadId>,
    pub continuation_group_id: ContinuationGroupId,
    pub resume_cursor: Option<VersionedJson>,
    pub effective_modes: TurnModeSnapshot,
    pub capabilities: ProviderCapabilities,
    pub started_at: UtcTimestamp,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnDispatchReceipt {
    pub turn_id: ChatTurnId,
    pub state: ChatTurnState,
    pub provider_turn_id: Option<super::ProviderTurnId>,
    pub accepted_at: UtcTimestamp,
    /// Whether the provider sandbox lets this turn's commands reach the network, when the
    /// adapter sets that policy itself. `None` means the adapter declares no network policy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox_network_access: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverOperationReceipt {
    pub accepted: bool,
    pub operation_id: String,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactContextRequest {
    pub session_id: ProviderSessionId,
    pub turn_id: ChatTurnId,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpStatusRequest {
    pub session_id: Option<ProviderSessionId>,
    pub working_directory: Option<PathBuf>,
    /// Whether a status read without a live session may load the working
    /// directory's project configuration.
    #[serde(default)]
    pub project_configuration: ProjectConfigurationAccess,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerStatusRead {
    pub name: String,
    pub auth_status: Option<String>,
    pub enabled: bool,
    pub runtime_status: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpStatusRead {
    pub servers: Vec<McpServerStatusRead>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatPromptCatalogEntry {
    pub value: String,
    pub label: String,
    pub description: Option<String>,
    pub argument_hint: Option<String>,
    pub kind: String,
    pub source: String,
    pub stale: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderHistoryItem {
    pub provider_item_id: Option<super::ProviderItemId>,
    pub provider_turn_id: Option<super::ProviderTurnId>,
    pub kind: String,
    pub data: VersionedJson,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderHistoryPage {
    pub items: Vec<ProviderHistoryItem>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatThreadShellRead {
    pub id: ChatThreadId,
    pub working_folder_id: Option<ProjectWorkingFolderId>,
    pub execution_environment_id: ChatExecutionEnvironmentId,
    pub scratch_generation_id: Option<ChatScratchGenerationId>,
    pub project_id: String,
    pub title: String,
    pub provider_family_id: ProviderFamilyId,
    pub provider_instance_id: ProviderInstanceId,
    pub provider_thread_id: Option<ProviderThreadId>,
    pub model_id: Option<ModelId>,
    pub model_options: Vec<ModelOptionSelection>,
    pub modes: TurnModeSnapshot,
    pub state: ChatThreadState,
    pub latest_turn_state: Option<ChatTurnState>,
    pub latest_preview: Option<String>,
    pub message_count: u64,
    pub revision: u64,
    pub last_event_sequence: u64,
    pub last_activity_at: UtcTimestamp,
    pub unread_at: Option<UtcTimestamp>,
    pub archived_at: Option<UtcTimestamp>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatChangeNotification {
    pub thread_id: ChatThreadId,
    /// The newest event sequence the notification covers, or the thread's last event sequence
    /// when a writer changed rows without an event.
    pub sequence: u64,
    /// The first event sequence the notification covers; equal to `sequence` for one event or
    /// for a change without an event.
    pub since_sequence: u64,
    pub revision: u64,
    pub changed_projection_keys: Vec<ChatProjectionKey>,
}

/// A projection a change notification touched, so a reader rereads only what changed.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatProjectionKey {
    Thread,
    Turns,
    Messages,
    Activities,
    Plans,
    PendingRequests,
    Organizational,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTimelineItemRead {
    pub activity_id: ChatActivityId,
    pub turn_id: Option<ChatTurnId>,
    pub sequence_anchor: u64,
    /// The thread change clock value of the row's last write.
    pub change_sequence: u64,
    pub kind: String,
    pub data: VersionedJson,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_thread_id: Option<ChatThreadId>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTimelineTurnRead {
    pub turn_id: ChatTurnId,
    pub state: ChatTurnState,
    pub started_at: Option<UtcTimestamp>,
    pub completed_at: Option<UtcTimestamp>,
    pub stop_reason: Option<String>,
    /// Code of the error that failed the turn, when it failed with a stored structured error.
    pub error_code: Option<ChatErrorCode>,
    pub model_id: Option<ModelId>,
    pub model_options: Vec<ModelOptionSelection>,
    pub modes: TurnModeSnapshot,
    pub usage: Option<ThreadUsageUpdatedEvent>,
    pub changed_files: Vec<ChangedFileSummary>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTimelinePageRead {
    pub thread_id: ChatThreadId,
    pub items: Vec<ChatTimelineItemRead>,
    pub turns: Vec<ChatTimelineTurnRead>,
    pub previous_cursor: Option<String>,
    pub next_cursor: Option<String>,
    pub thread_revision: u64,
    /// The thread change clock the rows were read at; a since-read after it returns later changes.
    pub change_cursor: u64,
}

/// Timeline rows that changed after a change clock value.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTimelineDeltaRead {
    pub thread_id: ChatThreadId,
    /// Visible rows written after the cursor, ordered by change.
    pub items: Vec<ChatTimelineItemRead>,
    /// Visible turns written after the cursor and the turns of the returned rows.
    pub turns: Vec<ChatTimelineTurnRead>,
    /// Rows deleted or hidden by an invalidated turn after the cursor and not visible again.
    pub removed_item_ids: Vec<ChatActivityId>,
    pub change_cursor: u64,
    /// More changes follow `change_cursor` than one read returns.
    pub has_more: bool,
    /// Removals after the cursor were pruned, so the reader must reload the timeline.
    pub reset_required: bool,
    pub thread_revision: u64,
}

/// The live execution of one work assignment, read by an enrolled phone from the device that
/// executes it. Rows carry only the presentation fields the read-only timeline needs, with long
/// text shortened, and no request, approval, provider, environment, or folder data.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatLiveExecutionRead {
    pub assignment_id: String,
    /// The newest run, once a run started; the agent posts the run projects into the thread name it.
    pub run_id: Option<ChatAgentRunId>,
    /// The thread the newest run writes, once a run started.
    pub thread_id: Option<ChatThreadId>,
    /// The turn of the newest run, once a run started.
    pub turn_id: Option<ChatTurnId>,
    pub provider_family_id: Option<ProviderFamilyId>,
    pub model_id: Option<ModelId>,
    /// Rows of the run's turn written after the cursor, ordered by change.
    pub items: Vec<ChatTimelineItemRead>,
    /// The run's turn, with no changed files.
    pub turns: Vec<ChatTimelineTurnRead>,
    /// Rows of the run's turn deleted or hidden after the cursor.
    pub removed_item_ids: Vec<ChatActivityId>,
    pub change_cursor: u64,
    /// More changes follow `change_cursor` than one read returns.
    pub has_more: bool,
    /// The cursor no longer applies, so the reader must read again from the start.
    pub reset_required: bool,
    /// The run ended or the assignment left its active states, so no further changes follow.
    pub settled: bool,
}

/// The whole detail of one activity, read when its disclosure opens because timeline reads carry
/// only a shortened preview.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatActivityDetailRead {
    pub activity_id: ChatActivityId,
    pub detail: Option<String>,
    pub updated_at: UtcTimestamp,
}
