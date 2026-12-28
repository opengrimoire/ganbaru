//! Commands over [`ganbaru_chat_services::interaction_commands`].

use ganbaru_chat::composer::workspace_mentions::ProjectWorkingFolderPathPage;
use ganbaru_chat::repository::attachments::ChatAttachmentRead;
use ganbaru_chat_contracts::models::{
    ChatCommandId, ChatPromptCatalogEntry, ChatResult, ChatThreadId, DriverOperationReceipt,
    McpStatusRead, ProjectWorkingFolderId, ProviderInstanceId, VersionedJson,
};
use ganbaru_chat_services::context::{AgentRuns, ChatStore, Workspaces};
use ganbaru_chat_services::interaction_commands as service;
use ganbaru_chat_services::interaction_commands::{
    ChatInteractionStateRead, ChatQueuedFollowupRead, ChatUserInputDraftRead,
    PickChatImagesRequest, SaveQueuedFollowupRequest, SearchWorkingFolderPathsRequest,
};
use tauri::State;

#[tauri::command]
pub async fn chat_pick_images(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    request: PickChatImagesRequest,
) -> ChatResult<Vec<ChatAttachmentRead>> {
    service::chat_pick_images(&workspaces, db_url, request).await
}

#[tauri::command]
pub async fn chat_search_working_folder_paths(
    store: State<'_, ChatStore>,
    db_url: String,
    request: SearchWorkingFolderPathsRequest,
) -> ChatResult<ProjectWorkingFolderPathPage> {
    service::chat_search_working_folder_paths(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_validate_working_folder_mentions(
    store: State<'_, ChatStore>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    relative_paths: Vec<String>,
    execution_environment_id: Option<String>,
) -> ChatResult<()> {
    service::chat_validate_working_folder_mentions(
        &store,
        db_url,
        working_folder_id,
        relative_paths,
        execution_environment_id,
    )
    .await
}

#[tauri::command]
pub async fn chat_list_prompt_catalog(
    runs: State<'_, AgentRuns>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    provider_instance_id: ProviderInstanceId,
    thread_id: Option<ChatThreadId>,
) -> ChatResult<Vec<ChatPromptCatalogEntry>> {
    service::chat_list_prompt_catalog(
        &runs,
        db_url,
        working_folder_id,
        provider_instance_id,
        thread_id,
    )
    .await
}

#[tauri::command]
pub async fn chat_recover_interrupted_turns(
    runs: State<'_, AgentRuns>,
    db_url: String,
) -> ChatResult<()> {
    service::chat_recover_interrupted_turns(&runs, db_url).await
}

#[tauri::command]
pub async fn chat_read_interaction_state(
    runs: State<'_, AgentRuns>,
    db_url: String,
    thread_id: ChatThreadId,
) -> ChatResult<ChatInteractionStateRead> {
    service::chat_read_interaction_state(&runs, db_url, thread_id).await
}

#[tauri::command]
pub async fn chat_compact_context(
    runs: State<'_, AgentRuns>,
    db_url: String,
    thread_id: ChatThreadId,
    client_command_id: ChatCommandId,
) -> ChatResult<DriverOperationReceipt> {
    service::chat_compact_context(&runs, db_url, thread_id, client_command_id).await
}

#[tauri::command]
pub async fn chat_read_mcp_status(
    runs: State<'_, AgentRuns>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    provider_instance_id: ProviderInstanceId,
    thread_id: Option<ChatThreadId>,
) -> ChatResult<McpStatusRead> {
    service::chat_read_mcp_status(
        &runs,
        db_url,
        working_folder_id,
        provider_instance_id,
        thread_id,
    )
    .await
}

#[tauri::command]
pub fn chat_set_full_access_trust(
    store: State<'_, ChatStore>,
    provider_instance_id: ProviderInstanceId,
    working_folder_id: ProjectWorkingFolderId,
    trusted: bool,
) -> ChatResult<bool> {
    service::chat_set_full_access_trust(&store, provider_instance_id, working_folder_id, trusted)
}

#[tauri::command]
pub fn chat_has_full_access_trust(
    store: State<'_, ChatStore>,
    provider_instance_id: ProviderInstanceId,
    working_folder_id: ProjectWorkingFolderId,
) -> ChatResult<bool> {
    service::chat_has_full_access_trust(&store, provider_instance_id, working_folder_id)
}

#[tauri::command]
pub async fn chat_save_queued_followup(
    store: State<'_, ChatStore>,
    db_url: String,
    request: SaveQueuedFollowupRequest,
) -> ChatResult<ChatQueuedFollowupRead> {
    service::chat_save_queued_followup(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_cancel_queued_followup(
    store: State<'_, ChatStore>,
    db_url: String,
    thread_id: ChatThreadId,
) -> ChatResult<bool> {
    service::chat_cancel_queued_followup(&store, db_url, thread_id).await
}

#[tauri::command]
pub async fn chat_mark_queued_followup_dispatched(
    store: State<'_, ChatStore>,
    db_url: String,
    thread_id: ChatThreadId,
    queued_followup_id: String,
) -> ChatResult<bool> {
    service::chat_mark_queued_followup_dispatched(&store, db_url, thread_id, queued_followup_id)
        .await
}

#[tauri::command]
pub async fn chat_read_user_input_draft(
    store: State<'_, ChatStore>,
    db_url: String,
    request_id: String,
) -> ChatResult<Option<ChatUserInputDraftRead>> {
    service::chat_read_user_input_draft(&store, db_url, request_id).await
}

#[tauri::command]
pub async fn chat_save_user_input_draft(
    store: State<'_, ChatStore>,
    db_url: String,
    request_id: String,
    answers: VersionedJson,
) -> ChatResult<ChatUserInputDraftRead> {
    service::chat_save_user_input_draft(&store, db_url, request_id, answers).await
}

#[tauri::command]
pub async fn chat_stop_session(
    runs: State<'_, AgentRuns>,
    db_url: String,
    thread_id: ChatThreadId,
    force: bool,
    client_command_id: ChatCommandId,
) -> ChatResult<DriverOperationReceipt> {
    service::chat_stop_session(&runs, db_url, thread_id, force, client_command_id).await
}
