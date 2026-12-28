//! Commands over [`crate::chat::organization::notices`].

use crate::chat::context::ChatStore;
use crate::chat::organization::notices as service;
use crate::chat::organization::notices::ChatPersonalNotice;
use ganbaru_chat_contracts::models::ChatResult;
use tauri::State;

#[tauri::command]
pub async fn chat_list_personal_notices(
    store: State<'_, ChatStore>,
    db_url: String,
) -> ChatResult<Vec<ChatPersonalNotice>> {
    service::chat_list_personal_notices(&store, db_url).await
}
