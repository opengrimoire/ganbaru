//! The contexts of an app handle, for shell code that keeps one.

use super::context::{Collaboration, SyncServices};
use tauri::{AppHandle, Manager, Runtime};

/// The sync services of this app.
///
/// # Panics
///
/// Panics before setup composed them.
#[cfg(any(mobile, test))]
pub(crate) fn sync<R: Runtime>(app: &AppHandle<R>) -> &SyncServices {
    collaboration(app).sync()
}

/// The sync services of this app, or `None` where setup did not compose them.
pub(crate) fn try_sync<R: Runtime>(app: &AppHandle<R>) -> Option<&SyncServices> {
    try_collaboration(app).map(Collaboration::sync)
}

/// The collaboration services of this app.
///
/// # Panics
///
/// Panics before setup composed them.
pub(crate) fn collaboration<R: Runtime>(app: &AppHandle<R>) -> &Collaboration {
    app.state::<Collaboration>().inner()
}

/// The collaboration services of this app, or `None` where setup did not compose them.
pub(crate) fn try_collaboration<R: Runtime>(app: &AppHandle<R>) -> Option<&Collaboration> {
    app.try_state::<Collaboration>().map(|peers| peers.inner())
}
