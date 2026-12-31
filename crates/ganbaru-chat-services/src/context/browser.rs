//! The browser tabs beside a conversation, as the agent tools use them.
//!
//! The host that shows the tabs owns every rule about them: which pages the agent may read, which
//! origins need approval, and which tab belongs to which thread.

use ganbaru_chat_contracts::models::{
    ChatError, ChatErrorCode, ChatResult, ChatThreadId, ProjectWorkingFolderId,
};
use serde_json::Value;
use sqlx::SqlitePool;
use std::path::Path;
use std::pin::Pin;

/// A browser operation in progress.
pub type BrowserReply<'a, T> = Pin<Box<dyn Future<Output = ChatResult<T>> + Send + 'a>>;

/// Input an agent sends to a page.
#[derive(Clone, Debug)]
pub enum BrowserAction {
    Click { selector: String },
    Type { selector: String, text: String },
    Press { key: String },
    Scroll { x: f64, y: f64 },
}

/// The browser of a host. Every operation names the thread whose tabs it may touch.
pub trait ChatBrowser: Send + Sync {
    /// Asks the user to approve the preview tools of a thread whose sandbox denies network
    /// access, and returns the error that tells the agent to wait.
    fn request_network_approval(&self, thread_id: &ChatThreadId) -> ChatError;

    /// The tab of the thread the agent may use now.
    ///
    /// # Errors
    ///
    /// Fails when the thread has no tab or its page is not approved for the agent.
    fn model_tab(&self, thread_id: &ChatThreadId) -> ChatResult<String>;

    /// Checks again that the agent may use `tab_id`.
    ///
    /// # Errors
    ///
    /// Fails when the tab is gone or its page is not approved for the agent.
    fn require_tab_access(&self, thread_id: &ChatThreadId, tab_id: &str) -> ChatResult<()>;

    /// The tabs of the thread, without the content of pages the agent may not read.
    ///
    /// # Errors
    ///
    /// Fails when the tabs cannot be read.
    fn status(&self, thread_id: &ChatThreadId) -> ChatResult<Value>;

    /// Opens `url` in the tab of the thread, after any approval its origin needs.
    fn navigate<'a>(
        &'a self,
        pool: &'a SqlitePool,
        thread_id: &'a ChatThreadId,
        url: &'a str,
    ) -> BrowserReply<'a, Value>;

    /// Changes the viewport of the tab of the thread.
    fn resize<'a>(
        &'a self,
        pool: &'a SqlitePool,
        thread_id: &'a ChatThreadId,
        width: u32,
        height: u32,
    ) -> BrowserReply<'a, Value>;

    /// Describes the page of a tab as text.
    fn snapshot<'a>(
        &'a self,
        thread_id: &'a ChatThreadId,
        tab_id: String,
    ) -> BrowserReply<'a, String>;

    /// Stores a picture of the page of a tab as a resource of the thread.
    fn screenshot<'a>(
        &'a self,
        pool: &'a SqlitePool,
        vault_root: &'a Path,
        thread_id: &'a ChatThreadId,
        tab_id: String,
    ) -> BrowserReply<'a, Value>;

    /// Sends input to the page of a tab and reports the dialogs it opened.
    fn act<'a>(
        &'a self,
        thread_id: &'a ChatThreadId,
        tab_id: String,
        action: BrowserAction,
    ) -> BrowserReply<'a, Value>;

    /// Whether `selector` matches an element of the page of a tab.
    fn selector_matches<'a>(
        &'a self,
        thread_id: &'a ChatThreadId,
        tab_id: &'a str,
        selector: &'a str,
    ) -> BrowserReply<'a, bool>;

    /// Closes the tabs of a thread.
    fn close_thread(&self, thread_id: &ChatThreadId);

    /// Closes every tab.
    fn close_all(&self);

    /// Deletes the browsing data kept for the previews of `working_folder_ids`.
    ///
    /// # Errors
    ///
    /// Fails when the data cannot be found or removed.
    fn discard_preview_data(&self, working_folder_ids: &[ProjectWorkingFolderId])
    -> ChatResult<()>;
}

/// The browser of a host without one.
pub struct NoBrowser;

fn unavailable() -> ChatError {
    ChatError::new(
        ChatErrorCode::CapabilityUnsupported,
        "This host has no browser",
        false,
    )
}

impl ChatBrowser for NoBrowser {
    fn request_network_approval(&self, _thread_id: &ChatThreadId) -> ChatError {
        unavailable()
    }

    fn model_tab(&self, _thread_id: &ChatThreadId) -> ChatResult<String> {
        Err(unavailable())
    }

    fn require_tab_access(&self, _thread_id: &ChatThreadId, _tab_id: &str) -> ChatResult<()> {
        Err(unavailable())
    }

    fn status(&self, _thread_id: &ChatThreadId) -> ChatResult<Value> {
        Err(unavailable())
    }

    fn navigate<'a>(
        &'a self,
        _pool: &'a SqlitePool,
        _thread_id: &'a ChatThreadId,
        _url: &'a str,
    ) -> BrowserReply<'a, Value> {
        Box::pin(async { Err(unavailable()) })
    }

    fn resize<'a>(
        &'a self,
        _pool: &'a SqlitePool,
        _thread_id: &'a ChatThreadId,
        _width: u32,
        _height: u32,
    ) -> BrowserReply<'a, Value> {
        Box::pin(async { Err(unavailable()) })
    }

    fn snapshot<'a>(
        &'a self,
        _thread_id: &'a ChatThreadId,
        _tab_id: String,
    ) -> BrowserReply<'a, String> {
        Box::pin(async { Err(unavailable()) })
    }

    fn screenshot<'a>(
        &'a self,
        _pool: &'a SqlitePool,
        _vault_root: &'a Path,
        _thread_id: &'a ChatThreadId,
        _tab_id: String,
    ) -> BrowserReply<'a, Value> {
        Box::pin(async { Err(unavailable()) })
    }

    fn act<'a>(
        &'a self,
        _thread_id: &'a ChatThreadId,
        _tab_id: String,
        _action: BrowserAction,
    ) -> BrowserReply<'a, Value> {
        Box::pin(async { Err(unavailable()) })
    }

    fn selector_matches<'a>(
        &'a self,
        _thread_id: &'a ChatThreadId,
        _tab_id: &'a str,
        _selector: &'a str,
    ) -> BrowserReply<'a, bool> {
        Box::pin(async { Err(unavailable()) })
    }

    fn close_thread(&self, _thread_id: &ChatThreadId) {}

    fn close_all(&self) {}

    fn discard_preview_data(
        &self,
        _working_folder_ids: &[ProjectWorkingFolderId],
    ) -> ChatResult<()> {
        Ok(())
    }
}
