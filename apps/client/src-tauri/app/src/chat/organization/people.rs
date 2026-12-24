//! The people who can read a conversation, which the composer offers as mentions.

use super::chat_pool;
use ganbaru_chat_contracts::models::*;

/// The people who can read conversation `conversation_id`, the local person first: the active
/// members of a shared conversation's space, named by contact name or else the name they publish,
/// or the local person alone in a personal conversation.
#[tauri::command]
pub async fn chat_list_conversation_people(
    app: tauri::AppHandle,
    db_url: String,
    conversation_id: ChatConversationId,
) -> ChatResult<Vec<ChatConversationPersonRead>> {
    let pool = chat_pool(app, db_url).await?;
    crate::chat::shared_authors::conversation_people(&pool, conversation_id.as_str()).await
}
