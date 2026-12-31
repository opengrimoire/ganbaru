//! Commands over [`ganbaru_chat_services::attachment_commands`].

use ganbaru_chat::repository::attachments::ChatAttachmentRead;
use ganbaru_chat_contracts::models::{ChatAttachmentId, ChatResult, ProjectWorkingFolderId};
use ganbaru_chat_services::attachment_commands as service;
use ganbaru_chat_services::attachment_commands::{
    ImportChatImageRequest, ImportChatTextSnippetRequest,
};
use ganbaru_chat_services::context::ChatStore;
use tauri::State;

#[tauri::command]
pub async fn chat_import_image(
    store: State<'_, ChatStore>,
    db_url: String,
    request: ImportChatImageRequest,
) -> ChatResult<ChatAttachmentRead> {
    service::chat_import_image(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_attachment_data_url(
    store: State<'_, ChatStore>,
    db_url: String,
    attachment_id: ChatAttachmentId,
) -> ChatResult<String> {
    service::chat_attachment_data_url(&store, db_url, attachment_id).await
}

#[tauri::command]
pub async fn chat_read_attachments(
    store: State<'_, ChatStore>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    attachment_ids: Vec<ChatAttachmentId>,
) -> ChatResult<Vec<ChatAttachmentRead>> {
    service::chat_read_attachments(&store, db_url, working_folder_id, attachment_ids).await
}

#[tauri::command]
pub async fn chat_import_text_snippet(
    store: State<'_, ChatStore>,
    db_url: String,
    request: ImportChatTextSnippetRequest,
) -> ChatResult<ChatAttachmentRead> {
    service::chat_import_text_snippet(&store, db_url, request).await
}
