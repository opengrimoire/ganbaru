//! Commands over [`crate::chat::settings_commands_mobile`].

use crate::chat::context::ChatStore;
use crate::chat::settings_commands_mobile as service;
use crate::chat::settings_commands_mobile::ChatSettingsRead;
use ganbaru_chat_contracts::config::{
    ChatBehaviorPreferences, ChatConfiguration, ChatPanelPreferences,
};
use ganbaru_chat_contracts::models::ChatResult;
use tauri::State;

#[tauri::command]
pub async fn chat_read_settings(store: State<'_, ChatStore>) -> ChatResult<ChatSettingsRead> {
    service::chat_read_settings(&store).await
}

#[tauri::command]
pub async fn chat_discover_default_providers(
    store: State<'_, ChatStore>,
) -> ChatResult<ChatSettingsRead> {
    service::chat_discover_default_providers(&store).await
}

#[tauri::command]
pub async fn chat_update_behavior(
    store: State<'_, ChatStore>,
    behavior: ChatBehaviorPreferences,
) -> ChatResult<ChatConfiguration> {
    service::chat_update_behavior(&store, behavior).await
}

#[tauri::command]
pub async fn chat_update_panels(
    store: State<'_, ChatStore>,
    panels: ChatPanelPreferences,
) -> ChatResult<ChatConfiguration> {
    service::chat_update_panels(&store, panels).await
}
