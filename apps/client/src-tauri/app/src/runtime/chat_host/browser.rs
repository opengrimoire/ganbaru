//! The browser tabs beside a conversation, for the agent tools of Chat.

use crate::chat::preview::{self, ChatBrowserManager, approvals, data_store, model_access};
use ganbaru_chat_contracts::models::{
    ChatError, ChatErrorCode, ChatResult, ChatThreadId, ProjectWorkingFolderId,
};
use ganbaru_chat_services::context::{BrowserAction, BrowserReply, ChatBrowser};
use serde::Serialize;
use serde_json::Value;
use sqlx::SqlitePool;
use std::path::Path;
use tauri::{AppHandle, Manager};

pub(in crate::runtime) struct AppBrowser(pub(in crate::runtime) AppHandle);

fn encode(value: impl Serialize, failure: &'static str) -> ChatResult<Value> {
    serde_json::to_value(value).map_err(|_| ChatError::new(ChatErrorCode::Internal, failure, true))
}

impl ChatBrowser for AppBrowser {
    fn request_network_approval(&self, thread_id: &ChatThreadId) -> ChatError {
        self.0.state::<ChatBrowserManager>().request_approval(
            &self.0,
            thread_id,
            approvals::PendingPreviewApproval::Network,
        );
        approvals::approval_pending_error(
            "Using preview tools while this session's sandbox blocks network access",
        )
    }

    fn model_tab(&self, thread_id: &ChatThreadId) -> ChatResult<String> {
        model_access::mcp_model_tab(&self.0, thread_id)
    }

    fn require_tab_access(&self, thread_id: &ChatThreadId, tab_id: &str) -> ChatResult<()> {
        model_access::mcp_require_tab_access(&self.0, thread_id, tab_id)
    }

    fn status(&self, thread_id: &ChatThreadId) -> ChatResult<Value> {
        encode(
            model_access::mcp_status_reads(&self.0, thread_id)?,
            "Could not encode preview status",
        )
    }

    fn navigate<'a>(
        &'a self,
        pool: &'a SqlitePool,
        thread_id: &'a ChatThreadId,
        url: &'a str,
    ) -> BrowserReply<'a, Value> {
        Box::pin(async move {
            encode(
                preview::mcp_navigate_browser(&self.0, pool, thread_id, url).await?,
                "Could not encode preview navigation",
            )
        })
    }

    fn resize<'a>(
        &'a self,
        pool: &'a SqlitePool,
        thread_id: &'a ChatThreadId,
        width: u32,
        height: u32,
    ) -> BrowserReply<'a, Value> {
        Box::pin(async move {
            encode(
                preview::mcp_resize_browser(&self.0, pool, thread_id, width, height).await?,
                "Could not encode preview viewport",
            )
        })
    }

    fn snapshot<'a>(
        &'a self,
        thread_id: &'a ChatThreadId,
        tab_id: String,
    ) -> BrowserReply<'a, String> {
        Box::pin(preview::chat_browser_snapshot(
            self.0.clone(),
            thread_id.clone(),
            tab_id,
        ))
    }

    fn screenshot<'a>(
        &'a self,
        pool: &'a SqlitePool,
        vault_root: &'a Path,
        thread_id: &'a ChatThreadId,
        tab_id: String,
    ) -> BrowserReply<'a, Value> {
        Box::pin(async move {
            encode(
                preview::mcp_screenshot_browser(&self.0, pool, vault_root, thread_id, &tab_id)
                    .await?,
                "Could not encode browser screenshot",
            )
        })
    }

    fn act<'a>(
        &'a self,
        thread_id: &'a ChatThreadId,
        tab_id: String,
        action: BrowserAction,
    ) -> BrowserReply<'a, Value> {
        let (app, thread_id) = (self.0.clone(), thread_id.clone());
        Box::pin(async move {
            let dialogs = match action {
                BrowserAction::Click { selector } => {
                    preview::chat_browser_click(app, thread_id, tab_id, selector).await?
                }
                BrowserAction::Type { selector, text } => {
                    preview::chat_browser_type(app, thread_id, tab_id, selector, text).await?
                }
                BrowserAction::Press { key } => {
                    preview::chat_browser_press(app, thread_id, tab_id, key).await?
                }
                BrowserAction::Scroll { x, y } => {
                    preview::chat_browser_scroll(app, thread_id, tab_id, x, y).await?
                }
            };
            Ok(dialogs.tool_result())
        })
    }

    fn selector_matches<'a>(
        &'a self,
        thread_id: &'a ChatThreadId,
        tab_id: &'a str,
        selector: &'a str,
    ) -> BrowserReply<'a, bool> {
        Box::pin(preview::browser_selector_matches(
            &self.0, thread_id, tab_id, selector,
        ))
    }

    fn close_thread(&self, thread_id: &ChatThreadId) {
        self.0
            .state::<ChatBrowserManager>()
            .close_thread(&self.0, thread_id);
    }

    fn close_all(&self) {
        self.0.state::<ChatBrowserManager>().close_all(&self.0);
    }

    fn discard_preview_data(
        &self,
        working_folder_ids: &[ProjectWorkingFolderId],
    ) -> ChatResult<()> {
        data_store::discard_preview_data(&self.0, Some(working_folder_ids))
    }
}
