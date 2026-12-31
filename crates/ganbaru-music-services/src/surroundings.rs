//! What the Music owner needs around it, supplied by the composition root: the platform that shows
//! the session, and the domains beside it.

#[cfg(desktop)]
use super::session::SessionProjection;
#[cfg(desktop)]
use chrono::{DateTime, Utc};

/// The last message that the messaging host got from the browser extension.
#[cfg(desktop)]
pub struct ExtensionContact {
    pub at: DateTime<Utc>,
    pub message_type: String,
}

/// The domains beside the Music owner.
pub trait MusicNeighbors: Send + Sync {
    /// Rows of the library table `table` changed outside a command the frontend sent, so open
    /// views reload.
    fn library_changed(&self, table: &'static str);

    /// The last contact of the browser extension, or `None` when no valid record of one exists.
    /// Reads a file, so call it on a blocking thread.
    #[cfg(desktop)]
    fn extension_contact(&self) -> Option<ExtensionContact>;
}

/// The platform around the Music owner.
#[cfg(desktop)]
pub trait MusicSurroundings: Send + Sync {
    /// Shows the accepted session in the media controls of the operating system.
    fn show_media_controls(&self, session: &SessionProjection) -> Result<(), String>;

    /// Shows the accepted session outside the app window.
    fn show_session(&self, session: &SessionProjection) -> Result<(), String>;
}
