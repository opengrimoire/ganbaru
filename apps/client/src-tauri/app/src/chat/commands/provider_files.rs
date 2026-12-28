//! Commands over [`ganbaru_chat_services::provider_files`].

use ganbaru_chat_contracts::models::{ChatResult, ProviderInstanceId};
use ganbaru_chat_services::context::{ChatStore, ProviderSettings};
use ganbaru_chat_services::provider_files as service;
use ganbaru_chat_services::provider_files::{ProviderFileRead, SaveProviderFileRequest};
use tauri::State;

#[tauri::command]
pub fn chat_read_provider_files(
    store: State<'_, ChatStore>,
    instance_id: ProviderInstanceId,
) -> ChatResult<Vec<ProviderFileRead>> {
    service::chat_read_provider_files(&store, instance_id)
}

#[tauri::command]
pub fn chat_save_provider_file(
    providers: State<'_, ProviderSettings>,
    request: SaveProviderFileRequest,
) -> ChatResult<ProviderFileRead> {
    service::chat_save_provider_file(&providers, request)
}
