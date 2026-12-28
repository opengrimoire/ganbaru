//! What the domains of the app give sync: the hooks that finish applied rows, the checks of
//! received asset files, and the reactions to rows a pass applied. The composition root registers
//! them once, so sync names no domain. A host without them refuses to build an engine or open the
//! asset store, because rows applied without the reactions could leave a revoked authorization in
//! use.

use ganbaru_sync::assets::AssetClass;
use ganbaru_sync::{ChangeNotice, Hooks};
use ganbaru_sync_replica::assets::AssetCheck;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tauri::{AppHandle, Manager, Runtime};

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

/// The registered parts, as managed state.
struct RegisteredDomains {
    domains: &'static SyncDomains,
    reactions: Arc<dyn AppliedReactions>,
}

/// Registers what the domains give sync. Runs during setup, before anything syncs.
pub(crate) fn register<R: Runtime>(
    app: &AppHandle<R>,
    domains: &'static SyncDomains,
    reactions: Arc<dyn AppliedReactions>,
) {
    app.manage(RegisteredDomains { domains, reactions });
}

/// The parts the composition root registered.
pub(super) fn of<R: Runtime>(app: &AppHandle<R>) -> Result<&'static SyncDomains, String> {
    registered(app).map(|registered| registered.domains)
}

/// The reactions the composition root registered.
pub(super) fn reactions<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<Arc<dyn AppliedReactions>, String> {
    registered(app).map(|registered| Arc::clone(&registered.reactions))
}

fn registered<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<tauri::State<'_, RegisteredDomains>, String> {
    app.try_state::<RegisteredDomains>()
        .ok_or_else(|| "the domains that sync serves are not registered".to_string())
}
