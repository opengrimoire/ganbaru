//! Commands over [`crate::chat::checkpoint_commands`].

use crate::chat::checkpoint_commands as service;
use crate::chat::context::ProviderSettings;
use ganbaru_chat_contracts::models::ChatResult;
use tauri::State;

#[tauri::command]
pub async fn chat_run_checkpoint_cleanup(
    providers: State<'_, ProviderSettings>,
    db_url: String,
) -> ChatResult<u64> {
    service::chat_run_checkpoint_cleanup(&providers, db_url).await
}
