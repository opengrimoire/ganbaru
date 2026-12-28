//! Commands over [`crate::chat::quiet_periods`].

use crate::chat::context::ChatStore;
use crate::chat::quiet_periods as service;
use crate::chat::quiet_periods::ChatQuietStateRead;
use ganbaru_chat::scheduling::QuietPeriodPreferences;
use ganbaru_chat_contracts::models::ChatResult;
use tauri::State;

#[tauri::command]
pub fn chat_read_quiet_periods(store: State<'_, ChatStore>) -> ChatResult<QuietPeriodPreferences> {
    service::chat_read_quiet_periods(&store)
}

#[tauri::command]
pub fn chat_save_quiet_periods(
    store: State<'_, ChatStore>,
    preferences: QuietPeriodPreferences,
) -> ChatResult<QuietPeriodPreferences> {
    service::chat_save_quiet_periods(&store, preferences)
}

#[tauri::command]
pub async fn chat_read_quiet_state(store: State<'_, ChatStore>) -> ChatResult<ChatQuietStateRead> {
    service::chat_read_quiet_state(&store).await
}
