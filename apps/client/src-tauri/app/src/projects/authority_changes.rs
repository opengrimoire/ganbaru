//! What Projects tells the owner of live Chat work: a project change can end the authority of a run
//! that Projects knows nothing about.

use sqlx::SqlitePool;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tauri::{AppHandle, Manager, Runtime};

/// Follows committed project changes that may end the authority of Chat runs.
pub(crate) trait AuthorityChanges: Send + Sync {
    /// The scope or lifecycle of a project changed.
    fn scope_changed(&self);

    /// A delete cascaded into Chat conversations and authorizations.
    fn authorizations_removed(&self);

    /// An agent left project channels, so work its memberships covered must be revoked.
    fn memberships_removed<'a>(
        &'a self,
        pool: &'a SqlitePool,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>;
}

/// The registered listener, as managed state.
struct Registered(Arc<dyn AuthorityChanges>);

/// Registers the listener. Runs during setup, before commands.
pub(crate) fn register<R: Runtime>(app: &AppHandle<R>, changes: Arc<dyn AuthorityChanges>) {
    app.manage(Registered(changes));
}

/// The registered listener. A command reads it before it writes, so a change that could leave a run
/// with a lost authority is refused when nothing would stop that run.
pub(super) fn of<R: Runtime>(app: &AppHandle<R>) -> Result<Arc<dyn AuthorityChanges>, String> {
    app.try_state::<Registered>()
        .map(|registered| Arc::clone(&registered.0))
        .ok_or_else(|| "project changes cannot reach Chat runs yet".to_string())
}
