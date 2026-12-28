//! What the Music owner needs from the host around it, supplied by the composition root.

use super::session::SessionProjection;
use chrono::{DateTime, Utc};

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

    /// Shows the accepted session in the media controls of the operating system.
    fn show_media_controls(&self, session: &SessionProjection) -> Result<(), String>;

    /// Shows the accepted session outside the app window.
    fn show_session(&self, session: &SessionProjection) -> Result<(), String>;

    /// The last contact of the browser extension, or `None` when no valid record of one exists.
    /// Reads a file, so call it on a blocking thread.
    fn extension_contact(&self) -> Option<ExtensionContact>;
}
