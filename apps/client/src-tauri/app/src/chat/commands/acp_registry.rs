//! Commands over [`ganbaru_chat_services::acp_registry`].

use ganbaru_chat_contracts::models::{AcpRegistryRead, ChatResult};
use ganbaru_chat_services::acp_registry as service;
use ganbaru_chat_services::context::ChatStore;
use std::collections::BTreeMap;
use tauri::State;

#[tauri::command]
pub async fn chat_read_acp_registry(store: State<'_, ChatStore>) -> ChatResult<AcpRegistryRead> {
    service::chat_read_acp_registry(&store).await
}

#[tauri::command]
pub async fn chat_read_acp_registry_icons(
    store: State<'_, ChatStore>,
) -> ChatResult<BTreeMap<String, String>> {
    service::chat_read_acp_registry_icons(&store).await
}
