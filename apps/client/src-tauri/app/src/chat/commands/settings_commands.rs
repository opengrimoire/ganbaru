//! Commands over [`ganbaru_chat_services::settings_commands`].

use ganbaru_chat_contracts::config::{
    ChatBehaviorPreferences, ChatConfiguration, ChatPanelPreferences, RememberedComposerSelection,
};
use ganbaru_chat_contracts::models::{
    ChatResult, ChatThreadId, CredentialReferenceId, ProjectWorkingFolderId, ProviderInstanceId,
    ProviderModelCatalog, ProviderProbeResult,
};
use ganbaru_chat_services::context::{AgentRuns, ChatStore, ProviderSettings};
use ganbaru_chat_services::settings::ProviderRuntimePrompt;
use ganbaru_chat_services::settings_commands as service;
use ganbaru_chat_services::settings_commands::{
    ChatSettingsRead, ProviderInstanceRead, ProviderRefreshResult, ProviderSetupTestRead,
    RemoveProviderResult, SaveProviderInstanceRequest,
};
use tauri::State;

#[tauri::command]
pub async fn chat_read_settings(store: State<'_, ChatStore>) -> ChatResult<ChatSettingsRead> {
    service::chat_read_settings(&store).await
}

#[tauri::command]
pub async fn chat_discover_default_providers(
    providers: State<'_, ProviderSettings>,
) -> ChatResult<ChatSettingsRead> {
    service::chat_discover_default_providers(&providers).await
}

#[tauri::command]
pub fn chat_set_last_selected_thread(
    store: State<'_, ChatStore>,
    thread_id: Option<ChatThreadId>,
) -> ChatResult<()> {
    service::chat_set_last_selected_thread(&store, thread_id)
}

#[tauri::command]
pub async fn chat_save_provider(
    providers: State<'_, ProviderSettings>,
    request: SaveProviderInstanceRequest,
    prompt: ProviderRuntimePrompt,
) -> ChatResult<Option<ProviderInstanceRead>> {
    service::chat_save_provider(&providers, request, prompt).await
}

#[tauri::command]
pub fn chat_set_provider_enabled(
    providers: State<'_, ProviderSettings>,
    instance_id: ProviderInstanceId,
    enabled: bool,
) -> ChatResult<ProviderInstanceRead> {
    service::chat_set_provider_enabled(&providers, instance_id, enabled)
}

#[tauri::command]
pub fn chat_remove_provider(
    providers: State<'_, ProviderSettings>,
    instance_id: ProviderInstanceId,
) -> ChatResult<RemoveProviderResult> {
    service::chat_remove_provider(&providers, instance_id)
}

#[tauri::command]
pub async fn chat_test_provider(
    providers: State<'_, ProviderSettings>,
    request: SaveProviderInstanceRequest,
    prompt: ProviderRuntimePrompt,
) -> ChatResult<Option<ProviderSetupTestRead>> {
    service::chat_test_provider(&providers, request, prompt).await
}

#[tauri::command]
pub async fn chat_confirm_provider_runtime(
    providers: State<'_, ProviderSettings>,
    instance_id: ProviderInstanceId,
    prompt: ProviderRuntimePrompt,
) -> ChatResult<Option<ProviderInstanceRead>> {
    service::chat_confirm_provider_runtime(&providers, instance_id, prompt).await
}

#[tauri::command]
pub async fn chat_probe_provider(
    store: State<'_, ChatStore>,
    instance_id: ProviderInstanceId,
) -> ChatResult<ProviderProbeResult> {
    service::chat_probe_provider(&store, instance_id).await
}

#[tauri::command]
pub async fn chat_refresh_all_providers(
    providers: State<'_, ProviderSettings>,
) -> ChatResult<ProviderRefreshResult> {
    service::chat_refresh_all_providers(&providers).await
}

#[tauri::command]
pub async fn chat_refresh_provider_models(
    store: State<'_, ChatStore>,
    instance_id: ProviderInstanceId,
) -> ChatResult<ProviderModelCatalog> {
    service::chat_refresh_provider_models(&store, instance_id).await
}

#[tauri::command]
pub async fn chat_update_behavior(
    runs: State<'_, AgentRuns>,
    behavior: ChatBehaviorPreferences,
) -> ChatResult<ChatConfiguration> {
    service::chat_update_behavior(&runs, behavior).await
}

#[tauri::command]
pub async fn chat_update_panels(
    providers: State<'_, ProviderSettings>,
    panels: ChatPanelPreferences,
) -> ChatResult<ChatConfiguration> {
    service::chat_update_panels(&providers, panels).await
}

#[tauri::command]
pub async fn chat_set_working_folder_provider_preference(
    providers: State<'_, ProviderSettings>,
    working_folder_id: ProjectWorkingFolderId,
    instance_id: Option<ProviderInstanceId>,
) -> ChatResult<ChatConfiguration> {
    service::chat_set_working_folder_provider_preference(&providers, working_folder_id, instance_id)
        .await
}

#[tauri::command]
pub async fn chat_remember_composer_selection(
    providers: State<'_, ProviderSettings>,
    selection: RememberedComposerSelection,
) -> ChatResult<ChatConfiguration> {
    service::chat_remember_composer_selection(&providers, selection).await
}

#[tauri::command]
pub fn chat_replace_credential(
    store: State<'_, ChatStore>,
    instance_id: ProviderInstanceId,
    environment_name: String,
    secret: String,
) -> ChatResult<CredentialReferenceId> {
    service::chat_replace_credential(&store, instance_id, environment_name, secret)
}

#[tauri::command]
pub fn chat_remove_credential(
    store: State<'_, ChatStore>,
    instance_id: ProviderInstanceId,
    environment_name: String,
) -> ChatResult<bool> {
    service::chat_remove_credential(&store, instance_id, environment_name)
}

#[tauri::command]
pub async fn chat_pick_provider_executable(
    providers: State<'_, ProviderSettings>,
    title: String,
) -> ChatResult<Option<String>> {
    service::chat_pick_provider_executable(&providers, title).await
}

#[tauri::command]
pub async fn chat_pick_provider_home(
    providers: State<'_, ProviderSettings>,
    title: String,
) -> ChatResult<Option<String>> {
    service::chat_pick_provider_home(&providers, title).await
}
