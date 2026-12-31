//! Commands over [`ganbaru_chat_services::diagnostics_commands`].

use ganbaru_chat_contracts::models::ChatResult;
use ganbaru_chat_providers::process::inventory::ChatProcessListRead;
use ganbaru_chat_services::context::{AgentRuns, ChatStore, Workspaces};
use ganbaru_chat_services::device_state::ChatDiagnosticPreferences;
use ganbaru_chat_services::diagnostics_commands as service;
use ganbaru_chat_services::diagnostics_commands::{
    ChatDiagnosticsRead, ChatMaintenanceConfirmation, ChatRebuildResult, ChatStopAllResult,
    ChatStopProcessRequest,
};
use tauri::State;

#[tauri::command]
pub async fn chat_read_diagnostics(
    runs: State<'_, AgentRuns>,
    db_url: String,
) -> ChatResult<ChatDiagnosticsRead> {
    service::chat_read_diagnostics(&runs, db_url).await
}

#[tauri::command]
pub fn chat_update_diagnostic_preferences(
    store: State<'_, ChatStore>,
    preferences: ChatDiagnosticPreferences,
) -> ChatResult<ChatDiagnosticPreferences> {
    service::chat_update_diagnostic_preferences(&store, preferences)
}

#[tauri::command]
pub async fn chat_delete_diagnostics(
    store: State<'_, ChatStore>,
    db_url: String,
) -> ChatResult<u64> {
    service::chat_delete_diagnostics(&store, db_url).await
}

#[tauri::command]
pub async fn chat_export_redacted_diagnostics(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    picker_title: String,
) -> ChatResult<bool> {
    service::chat_export_redacted_diagnostics(&workspaces, db_url, picker_title).await
}

#[tauri::command]
pub async fn chat_stop_all_processes(
    runs: State<'_, AgentRuns>,
    request: ChatMaintenanceConfirmation,
) -> ChatResult<ChatStopAllResult> {
    service::chat_stop_all_processes(&runs, request).await
}

#[tauri::command]
pub fn chat_list_processes() -> ChatProcessListRead {
    service::chat_list_processes()
}

#[tauri::command]
pub async fn chat_stop_process(request: ChatStopProcessRequest) -> ChatResult<()> {
    service::chat_stop_process(request).await
}

#[tauri::command]
pub async fn chat_rebuild_projections(
    runs: State<'_, AgentRuns>,
    db_url: String,
    request: ChatMaintenanceConfirmation,
) -> ChatResult<ChatRebuildResult> {
    service::chat_rebuild_projections(&runs, db_url, request).await
}
