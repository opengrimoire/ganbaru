//! Commands over [`ganbaru_chat_services::threads`].

use ganbaru_chat_contracts::models::{
    ChatError, ChatErrorCode, ChatResult, ChatThreadId, ChatThreadShellRead, ChatTimelinePageRead,
    ProjectWorkingFolderId,
};
use ganbaru_chat_services::context::{AgentRuns, ChatStore};
use ganbaru_chat_services::threads as service;
use ganbaru_chat_services::threads::ForkChatThreadCommand;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

#[tauri::command]
pub async fn chat_list_thread_window(
    store: State<'_, ChatStore>,
    db_url: String,
    working_folder_id: Option<ProjectWorkingFolderId>,
    archived: bool,
    limit: u32,
) -> ChatResult<Vec<ChatThreadShellRead>> {
    service::chat_list_thread_window(&store, db_url, working_folder_id, archived, limit).await
}

#[tauri::command]
pub async fn chat_read_thread_shell(
    store: State<'_, ChatStore>,
    db_url: String,
    thread_id: ChatThreadId,
) -> ChatResult<ChatThreadShellRead> {
    service::chat_read_thread_shell(&store, db_url, thread_id).await
}

#[tauri::command]
pub async fn chat_read_timeline_page(
    store: State<'_, ChatStore>,
    db_url: String,
    thread_id: ChatThreadId,
    cursor: Option<String>,
    limit: u32,
) -> ChatResult<ChatTimelinePageRead> {
    service::chat_read_timeline_page(&store, db_url, thread_id, cursor, limit).await
}

#[tauri::command]
pub async fn chat_read_timeline_turn(
    store: State<'_, ChatStore>,
    db_url: String,
    thread_id: ChatThreadId,
    turn_id: ganbaru_chat_contracts::models::ChatTurnId,
) -> ChatResult<ChatTimelinePageRead> {
    service::chat_read_timeline_turn(&store, db_url, thread_id, turn_id).await
}

#[tauri::command]
pub async fn chat_read_timeline_since(
    store: State<'_, ChatStore>,
    db_url: String,
    thread_id: ChatThreadId,
    after_change: u64,
    limit: u32,
) -> ChatResult<ganbaru_chat_contracts::models::ChatTimelineDeltaRead> {
    service::chat_read_timeline_since(&store, db_url, thread_id, after_change, limit).await
}

#[tauri::command]
pub async fn chat_read_activity_detail(
    store: State<'_, ChatStore>,
    db_url: String,
    thread_id: ChatThreadId,
    activity_id: ganbaru_chat_contracts::models::ChatActivityId,
) -> ChatResult<ganbaru_chat_contracts::models::ChatActivityDetailRead> {
    service::chat_read_activity_detail(&store, db_url, thread_id, activity_id).await
}

#[tauri::command]
pub async fn chat_fork_thread(
    store: State<'_, ChatStore>,
    db_url: String,
    request: ForkChatThreadCommand,
) -> ChatResult<ChatThreadShellRead> {
    service::chat_fork_thread(&store, db_url, request).await
}

#[tauri::command]
pub fn chat_open_external_url(app: AppHandle, url: String) -> ChatResult<()> {
    let parsed = service::validate_external_url(&url)?;
    app.opener()
        .open_url(parsed.as_str(), None::<&str>)
        .map_err(|_| {
            ChatError::new(
                ChatErrorCode::Permission,
                "Chat link could not be opened",
                true,
            )
        })
}

#[tauri::command]
pub async fn chat_rename_thread(
    store: State<'_, ChatStore>,
    db_url: String,
    thread_id: ChatThreadId,
    title: String,
    expected_revision: u64,
) -> ChatResult<ChatThreadShellRead> {
    service::chat_rename_thread(&store, db_url, thread_id, title, expected_revision).await
}

#[tauri::command]
pub async fn chat_set_thread_read(
    store: State<'_, ChatStore>,
    db_url: String,
    thread_id: ChatThreadId,
    read: bool,
    expected_revision: u64,
) -> ChatResult<ChatThreadShellRead> {
    service::chat_set_thread_read(&store, db_url, thread_id, read, expected_revision).await
}

#[tauri::command]
pub async fn chat_archive_thread(
    runs: State<'_, AgentRuns>,
    db_url: String,
    thread_id: ChatThreadId,
    expected_revision: u64,
) -> ChatResult<ChatThreadShellRead> {
    service::chat_archive_thread(&runs, db_url, thread_id, expected_revision).await
}

#[tauri::command]
pub async fn chat_restore_thread(
    runs: State<'_, AgentRuns>,
    db_url: String,
    thread_id: ChatThreadId,
    expected_revision: u64,
) -> ChatResult<ChatThreadShellRead> {
    service::chat_restore_thread(&runs, db_url, thread_id, expected_revision).await
}

#[tauri::command]
pub async fn chat_delete_thread_permanently(
    runs: State<'_, AgentRuns>,
    db_url: String,
    thread_id: ChatThreadId,
    expected_revision: u64,
    confirmed_title: String,
) -> ChatResult<()> {
    service::chat_delete_thread_permanently(
        &runs,
        db_url,
        thread_id,
        expected_revision,
        confirmed_title,
    )
    .await
}
