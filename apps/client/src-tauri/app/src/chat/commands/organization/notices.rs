//! Commands over [`ganbaru_chat_services::organization::notices`].

use ganbaru_chat_contracts::models::ChatResult;
use ganbaru_chat_services::context::ChatStore;
use ganbaru_chat_services::organization::notices as service;
use ganbaru_chat_services::organization::notices::ChatPersonalNotice;
use tauri::State;

#[tauri::command]
pub async fn chat_list_personal_notices(
    store: State<'_, ChatStore>,
    db_url: String,
) -> ChatResult<Vec<ChatPersonalNotice>> {
    service::chat_list_personal_notices(&store, db_url).await
}
