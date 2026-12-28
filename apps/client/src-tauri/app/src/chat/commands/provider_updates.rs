//! Commands over [`ganbaru_chat_services::provider_updates`].

use ganbaru_chat_contracts::models::{
    ChatResult, ProviderInstanceId, ProviderUpdateRead, ProviderUpdateRunRead,
};
use ganbaru_chat_services::context::{AgentRuns, ChatStore};
use ganbaru_chat_services::provider_updates as service;
use tauri::State;

#[tauri::command]
pub async fn chat_check_provider_updates(
    store: State<'_, ChatStore>,
) -> ChatResult<Vec<ProviderUpdateRead>> {
    service::chat_check_provider_updates(&store).await
}

#[tauri::command]
pub async fn chat_run_provider_update(
    runs: State<'_, AgentRuns>,
    instance_id: ProviderInstanceId,
    target_version: String,
) -> ChatResult<ProviderUpdateRunRead> {
    service::chat_run_provider_update(&runs, instance_id, target_version).await
}
