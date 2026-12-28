//! Commands over [`ganbaru_chat_services::organization::access`].

#[cfg(desktop)]
use ganbaru_chat::coordination::contracts::ListChatAssignmentTargetsCommand;
use ganbaru_chat::coordination::contracts::{
    AddChatChannelAgentCommand, PreviewChatChannelMembershipRemovalCommand,
    RemoveChatChannelAgentCommand, UpdateChatAppAgentSettingsCommand,
    UpdateChatChannelAgentSettingsCommand, UpdateChatProjectAgentSettingsCommand,
};
use ganbaru_chat_contracts::models::{
    ChatAppAgentSettingsRead, ChatChannelAgentSettingsRead, ChatChannelId,
    ChatChannelMembershipRemovalPreview, ChatProjectAgentSettingsRead, ChatResult,
};
#[cfg(desktop)]
use ganbaru_chat_contracts::models::{ChatAssignmentTargetRead, ChatChannelRosterRead};
use ganbaru_chat_services::context::{AgentRuns, ChatStore};
use ganbaru_chat_services::organization::access as service;
use tauri::State;

#[tauri::command]
pub async fn chat_read_app_agent_settings(
    store: State<'_, ChatStore>,
    db_url: String,
) -> ChatResult<ChatAppAgentSettingsRead> {
    service::chat_read_app_agent_settings(&store, db_url).await
}

#[tauri::command]
pub async fn chat_update_app_agent_settings(
    runs: State<'_, AgentRuns>,
    db_url: String,
    request: UpdateChatAppAgentSettingsCommand,
) -> ChatResult<ChatAppAgentSettingsRead> {
    service::chat_update_app_agent_settings(&runs, db_url, request).await
}

#[tauri::command]
pub async fn chat_read_project_agent_settings(
    store: State<'_, ChatStore>,
    db_url: String,
    project_id: String,
) -> ChatResult<ChatProjectAgentSettingsRead> {
    service::chat_read_project_agent_settings(&store, db_url, project_id).await
}

#[tauri::command]
pub async fn chat_update_project_agent_settings(
    runs: State<'_, AgentRuns>,
    db_url: String,
    request: UpdateChatProjectAgentSettingsCommand,
) -> ChatResult<ChatProjectAgentSettingsRead> {
    service::chat_update_project_agent_settings(&runs, db_url, request).await
}

#[tauri::command]
pub async fn chat_read_channel_agent_settings(
    store: State<'_, ChatStore>,
    db_url: String,
    channel_id: ChatChannelId,
) -> ChatResult<ChatChannelAgentSettingsRead> {
    service::chat_read_channel_agent_settings(&store, db_url, channel_id).await
}

#[tauri::command]
pub async fn chat_update_channel_agent_settings(
    runs: State<'_, AgentRuns>,
    db_url: String,
    request: UpdateChatChannelAgentSettingsCommand,
) -> ChatResult<ChatChannelAgentSettingsRead> {
    service::chat_update_channel_agent_settings(&runs, db_url, request).await
}

#[tauri::command]
pub async fn chat_add_channel_agent(
    store: State<'_, ChatStore>,
    db_url: String,
    request: AddChatChannelAgentCommand,
) -> ChatResult<ChatChannelAgentSettingsRead> {
    service::chat_add_channel_agent(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_remove_channel_agent(
    runs: State<'_, AgentRuns>,
    db_url: String,
    request: RemoveChatChannelAgentCommand,
) -> ChatResult<ChatChannelAgentSettingsRead> {
    service::chat_remove_channel_agent(&runs, db_url, request).await
}

#[cfg(desktop)]
#[tauri::command]
pub async fn chat_read_channel_roster(
    store: State<'_, ChatStore>,
    db_url: String,
    channel_id: ChatChannelId,
) -> ChatResult<ChatChannelRosterRead> {
    service::chat_read_channel_roster(&store, db_url, channel_id).await
}

#[cfg(desktop)]
#[tauri::command]
pub async fn chat_list_assignment_targets(
    store: State<'_, ChatStore>,
    db_url: String,
    request: ListChatAssignmentTargetsCommand,
) -> ChatResult<Vec<ChatAssignmentTargetRead>> {
    service::chat_list_assignment_targets(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_preview_channel_membership_removal(
    store: State<'_, ChatStore>,
    db_url: String,
    request: PreviewChatChannelMembershipRemovalCommand,
) -> ChatResult<ChatChannelMembershipRemovalPreview> {
    service::chat_preview_channel_membership_removal(&store, db_url, request).await
}
