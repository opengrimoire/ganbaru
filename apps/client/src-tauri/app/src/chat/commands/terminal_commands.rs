//! Commands over [`ganbaru_chat_services::terminal_commands`].

use ganbaru_chat_contracts::models::{
    ChatChannelId, ChatReplyThreadId, ChatResult, ProjectWorkingFolderId,
};
use ganbaru_chat_services::context::{ChatStore, Workspaces};
use ganbaru_chat_services::terminal::{
    ChatTerminalCloseResult, ChatTerminalId, ChatTerminalOutputChunk, ChatTerminalRead,
    ChatTerminalSnapshotRead, TerminalOutputSink,
};
use ganbaru_chat_services::terminal_commands as service;
use ganbaru_chat_services::terminal_commands::{
    ChatTerminalInputRequest, ChatTerminalLayoutRead, ChatTerminalPanelLayout,
    ChatTerminalResizeRequest, CreateChatTerminalRequest,
};
use tauri::State;
use tauri::ipc::Channel;

/// Terminal output delivered to the webview view that attached.
struct ChannelOutput(Channel<ChatTerminalOutputChunk>);

impl TerminalOutputSink for ChannelOutput {
    fn deliver(&self, chunk: &ChatTerminalOutputChunk) -> bool {
        self.0.send(chunk.clone()).is_ok()
    }
}

#[tauri::command]
pub async fn chat_list_terminals(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    channel_id: ChatChannelId,
    working_folder_id: ProjectWorkingFolderId,
    reply_thread_id: Option<ChatReplyThreadId>,
) -> ChatResult<Vec<ChatTerminalRead>> {
    service::chat_list_terminals(
        &workspaces,
        db_url,
        channel_id,
        working_folder_id,
        reply_thread_id,
    )
    .await
}

#[tauri::command]
pub async fn chat_read_terminal_layout(
    store: State<'_, ChatStore>,
    db_url: String,
    channel_id: ChatChannelId,
    working_folder_id: ProjectWorkingFolderId,
) -> ChatResult<ChatTerminalLayoutRead> {
    service::chat_read_terminal_layout(&store, db_url, channel_id, working_folder_id).await
}

#[tauri::command]
pub async fn chat_save_terminal_panel_layout(
    store: State<'_, ChatStore>,
    db_url: String,
    channel_id: ChatChannelId,
    working_folder_id: ProjectWorkingFolderId,
    panel: ChatTerminalPanelLayout,
) -> ChatResult<ChatTerminalLayoutRead> {
    service::chat_save_terminal_panel_layout(&store, db_url, channel_id, working_folder_id, panel)
        .await
}

#[tauri::command]
pub fn chat_terminal_acknowledge(
    workspaces: State<'_, Workspaces>,
    terminal_id: ChatTerminalId,
    subscription_id: String,
    bytes: u64,
) -> ChatResult<()> {
    service::chat_terminal_acknowledge(&workspaces, terminal_id, subscription_id, bytes)
}

#[tauri::command]
pub async fn chat_terminal_attach(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    terminal_id: ChatTerminalId,
    channel_id: ChatChannelId,
    working_folder_id: ProjectWorkingFolderId,
    subscription_id: String,
    channel: Channel<ChatTerminalOutputChunk>,
) -> ChatResult<ChatTerminalSnapshotRead> {
    service::chat_terminal_attach(
        &workspaces,
        db_url,
        terminal_id,
        channel_id,
        working_folder_id,
        subscription_id,
        Box::new(ChannelOutput(channel)),
    )
    .await
}

#[tauri::command]
pub async fn chat_terminal_create(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    request: CreateChatTerminalRequest,
) -> ChatResult<ChatTerminalSnapshotRead> {
    service::chat_terminal_create(&workspaces, db_url, request).await
}

#[tauri::command]
pub fn chat_terminal_detach(
    workspaces: State<'_, Workspaces>,
    terminal_id: ChatTerminalId,
    subscription_id: String,
) -> ChatResult<()> {
    service::chat_terminal_detach(&workspaces, terminal_id, subscription_id)
}

#[tauri::command]
pub async fn chat_terminal_snapshot(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    terminal_id: ChatTerminalId,
    channel_id: ChatChannelId,
    working_folder_id: ProjectWorkingFolderId,
) -> ChatResult<ChatTerminalSnapshotRead> {
    service::chat_terminal_snapshot(
        &workspaces,
        db_url,
        terminal_id,
        channel_id,
        working_folder_id,
    )
    .await
}

#[tauri::command]
pub async fn chat_terminal_input(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    request: ChatTerminalInputRequest,
) -> ChatResult<()> {
    service::chat_terminal_input(&workspaces, db_url, request).await
}

#[tauri::command]
pub async fn chat_terminal_resize(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    request: ChatTerminalResizeRequest,
) -> ChatResult<()> {
    service::chat_terminal_resize(&workspaces, db_url, request).await
}

#[tauri::command]
pub async fn chat_terminal_close(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    terminal_id: ChatTerminalId,
    channel_id: ChatChannelId,
    working_folder_id: ProjectWorkingFolderId,
    confirmed: bool,
) -> ChatResult<ChatTerminalCloseResult> {
    service::chat_terminal_close(
        &workspaces,
        db_url,
        terminal_id,
        channel_id,
        working_folder_id,
        confirmed,
    )
    .await
}
