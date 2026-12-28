//! Commands over [`ganbaru_chat_services::checkpoint_commands`].

use ganbaru_chat_contracts::models::ChatResult;
use ganbaru_chat_services::checkpoint_commands as service;
use ganbaru_chat_services::context::ProviderSettings;
use tauri::State;

#[tauri::command]
pub async fn chat_run_checkpoint_cleanup(
    providers: State<'_, ProviderSettings>,
    db_url: String,
) -> ChatResult<u64> {
    service::chat_run_checkpoint_cleanup(&providers, db_url).await
}
