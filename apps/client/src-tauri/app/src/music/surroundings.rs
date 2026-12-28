//! What the Music owner needs from the host around it, supplied by the composition root.

use super::session::SessionProjection;
use chrono::{DateTime, Utc};
use std::sync::Arc;
use tauri::{AppHandle, Manager, Runtime};

/// The last message that the messaging host got from the browser extension.
pub(crate) struct ExtensionContact {
    pub at: DateTime<Utc>,
    pub message_type: String,
}

/// The host around the Music owner.
pub(crate) trait MusicSurroundings: Send + Sync {
    /// Rows of the library table `table` changed outside a command the frontend sent, so open
    /// views reload.
    fn library_changed(&self, table: &'static str);

    /// Shows the accepted session outside the app window.
    fn show_session(&self, session: &SessionProjection) -> Result<(), String>;

    /// Brings the main window to the front, asked for by the media controls of the desktop.
    #[cfg(target_os = "linux")]
    fn raise_window(&self);

    /// The last contact of the browser extension, or `None` when no valid record of one exists.
    /// Reads a file, so call it on a blocking thread.
    fn extension_contact(&self) -> Option<ExtensionContact>;
}

/// The registered host, as managed state.
struct Registered(Arc<dyn MusicSurroundings>);

/// Registers the host. Runs during setup, before a session starts.
pub(crate) fn register<R: Runtime>(app: &AppHandle<R>, host: Arc<dyn MusicSurroundings>) {
    app.manage(Registered(host));
}

/// The registered host. Without one, as in tests, Music plays and shows nothing elsewhere.
pub(super) fn of<R: Runtime>(app: &AppHandle<R>) -> Option<Arc<dyn MusicSurroundings>> {
    app.try_state::<Registered>()
        .map(|registered| Arc::clone(&registered.0))
}

/// Reports that rows of `table` changed.
pub(super) fn library_changed<R: Runtime>(app: &AppHandle<R>, table: &'static str) {
    if let Some(host) = of(app) {
        host.library_changed(table);
    }
}
