//! The Chat contexts of an app handle, for shell code that keeps one.

use ganbaru_chat_services::context::AgentRuns;
#[cfg(desktop)]
use ganbaru_chat_services::context::{ChatStore, Workspaces};
use tauri::{AppHandle, Manager, Runtime};

/// The Chat rows of this app.
///
/// # Panics
///
/// Panics before setup composed Chat.
#[cfg(desktop)]
pub(crate) fn store<R: Runtime>(app: &AppHandle<R>) -> &ChatStore {
    app.state::<ChatStore>().inner()
}

/// The working folders and terminals of this app.
///
/// # Panics
///
/// Panics before setup composed Chat.
#[cfg(desktop)]
pub(crate) fn workspaces<R: Runtime>(app: &AppHandle<R>) -> &Workspaces {
    app.state::<Workspaces>().inner()
}

/// The running agents of this app.
///
/// # Panics
///
/// Panics before setup composed Chat.
#[cfg(desktop)]
pub(crate) fn runs<R: Runtime>(app: &AppHandle<R>) -> &AgentRuns {
    app.state::<AgentRuns>().inner()
}

/// The running agents of this app, or `None` where setup did not compose Chat.
pub(crate) fn try_runs<R: Runtime>(app: &AppHandle<R>) -> Option<&AgentRuns> {
    app.try_state::<AgentRuns>().map(|runs| runs.inner())
}
