//! Commands over [`crate::chat::acp_registry`].

use crate::chat::acp_registry as service;
use crate::chat::context::ChatStore;
use ganbaru_chat_contracts::models::{AcpRegistryRead, ChatResult};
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
