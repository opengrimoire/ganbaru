//! The Chat contexts of an app handle, for shell code that keeps one.

use super::context::{AgentRuns, ChatStore};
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
pub(crate) fn workspaces<R: Runtime>(app: &AppHandle<R>) -> &super::context::Workspaces {
    app.state::<super::context::Workspaces>().inner()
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

/// The Chat rows of this app, or `None` where setup did not compose Chat.
pub(crate) fn try_store<R: Runtime>(app: &AppHandle<R>) -> Option<&ChatStore> {
    app.try_state::<ChatStore>().map(|store| store.inner())
}

/// The running agents of this app, or `None` where setup did not compose Chat.
pub(crate) fn try_runs<R: Runtime>(app: &AppHandle<R>) -> Option<&AgentRuns> {
    app.try_state::<AgentRuns>().map(|runs| runs.inner())
}
