//! What sync, contacts, and collaboration ask of the application around them.

use crate::sync::status::SyncStatusView;
use std::future::Future;
#[cfg(any(mobile, test))]
use std::path::Path;
use std::pin::Pin;

/// The answer of a host call that waits.
pub(crate) type HostAnswer<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A change the views of the application follow.
pub(crate) enum PeersEvent<'a> {
    /// The sync status changed.
    SyncStatus(&'a SyncStatusView),
    /// Replicated changes rewrote rows of these tables. Never empty.
    RowsApplied(&'a [String]),
    /// Collaboration records, received invitations, or contacts changed.
    CollaborationChanged,
}

/// Delivers changes to the views. A host without views drops them, and logs a failed delivery
/// itself, because the change is already committed.
pub(crate) trait PeersEvents: Send + Sync {
    fn emit(&self, event: PeersEvent<'_>);
}

/// The background restrictions Android puts on the app.
#[cfg(target_os = "android")]
pub(crate) struct BackgroundRestrictions {
    pub(crate) background: bool,
    pub(crate) standby: bool,
}

/// What the background sync worker of the platform needs to know.
#[cfg(target_os = "android")]
pub(crate) struct BackgroundSync<'a> {
    pub(crate) enrolled: bool,
    pub(crate) pending: bool,
    pub(crate) relay: bool,
    pub(crate) config_dir: &'a Path,
}

/// The parts of the operating system and the application shell that only the host reaches.
pub(crate) trait PeersPlatform: Send + Sync {
    /// Loads the views again after another vault became active.
    fn reload_views(&self) -> Result<(), String>;

    /// Marks the unread rows of the notifications list as announced on the phone.
    #[cfg(any(mobile, test))]
    fn mark_notices_seen<'a>(&'a self, config_dir: &'a Path) -> HostAnswer<'a, Result<(), String>>;

    /// Removes the posted phone notifications and returns whether one of them opened the app. It
    /// blocks on the platform.
    #[cfg(any(mobile, test))]
    fn take_phone_notices(&self) -> Result<bool, String>;

    /// The background restrictions now. It blocks on the platform.
    #[cfg(target_os = "android")]
    fn background_restrictions(&self) -> Result<BackgroundRestrictions, String>;

    /// Hands `state` to the background sync worker. It blocks on the platform.
    #[cfg(target_os = "android")]
    fn configure_background_sync(&self, state: BackgroundSync<'_>) -> Result<(), String>;
}
