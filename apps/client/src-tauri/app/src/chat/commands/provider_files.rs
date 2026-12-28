//! Commands over [`crate::chat::provider_files`].

use crate::chat::context::{ChatStore, ProviderSettings};
use crate::chat::provider_files as service;
use crate::chat::provider_files::{ProviderFileRead, SaveProviderFileRequest};
use ganbaru_chat_contracts::models::{ChatResult, ProviderInstanceId};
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
