//! What this app gives Chat.

use ganbaru_chat_services::context::ChatDirectories;
use tauri::{AppHandle, Manager};

pub(super) mod browser;
pub(super) mod events;
pub(super) mod prompts;

/// The folders of this app that Chat uses.
pub(super) fn directories(app: &AppHandle) -> Result<ChatDirectories, String> {
    let paths = app.path();
    Ok(ChatDirectories {
        cache: paths
            .app_cache_dir()
            .map_err(|error| format!("find app cache directory: {error}"))?,
        local_data: paths
            .app_local_data_dir()
            .map_err(|error| format!("find app local data directory: {error}"))?,
        documents: paths.document_dir().ok(),
    })
}
