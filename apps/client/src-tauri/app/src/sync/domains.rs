//! What the domains of the app give sync: the hooks that finish applied rows, the checks of
//! received asset files, and the reactions to rows a pass applied. The host supplies them when it
//! builds the contexts, so sync names no domain and never applies rows without the reactions,
//! which could leave a revoked authorization in use.

use ganbaru_sync::assets::AssetClass;
use ganbaru_sync::{ChangeNotice, Hooks};
use ganbaru_sync_replica::assets::AssetCheck;
use std::future::Future;
use std::pin::Pin;

/// The parts every host shares, with or without a window.
pub(crate) struct SyncDomains {
    /// The materialize hooks every sync engine registers, so the service, a headless pass, and
    /// recovery run the same domain code.
    pub(crate) hooks: fn() -> Hooks,
    /// The content check of each managed asset class.
    pub(crate) asset_checks: &'static [(&'static AssetClass, AssetCheck)],
}

/// What the running app does after a pass applied rows.
pub(crate) trait AppliedReactions: Send + Sync {
    /// Follows changed `tables`, given as table names and notice topics, before the frontend
    /// hears of them.
    fn tables_applied(&self, tables: &[String]);

    /// Refreshes what native owners cache of the changed rows.
    fn rows_applied<'a>(
        &'a self,
        notices: &'a [ChangeNotice],
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>>;

    /// Writes out what a domain still buffers outside the database before a vault snapshot.
    #[cfg(desktop)]
    fn before_snapshot(&self) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>>;
}
