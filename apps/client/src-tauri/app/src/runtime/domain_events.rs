//! What the domains tell each other through the composition root, so none names another.

use crate::chat::sync::RevocationWake;
use crate::projects::authority_changes::{self, AuthorityChanges};
use sqlx::SqlitePool;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tauri::AppHandle;

/// Registers every listener. Runs during setup, before commands.
pub(super) fn register(app: &AppHandle) {
    authority_changes::register(app, Arc::new(ChatAuthority(app.clone())));
}

/// Ends the live authority of Chat runs after project changes.
struct ChatAuthority(AppHandle);

impl AuthorityChanges for ChatAuthority {
    fn scope_changed(&self) {
        if let Some(store) = crate::chat::handles::try_store(&self.0) {
            crate::chat::authority_epoch::bump_authority_epoch(store);
        }
    }

    fn authorizations_removed(&self) {
        if let Some(store) = crate::chat::handles::try_store(&self.0) {
            store.wake_revocation_drain();
        }
    }

    fn memberships_removed<'a>(
        &'a self,
        pool: &'a SqlitePool,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            let runs = crate::chat::handles::try_runs(&self.0)
                .ok_or("Chat is still starting; retry in a moment")?;
            crate::chat::organization::access::revoke_after_membership_removal(runs, pool)
                .await
                .map_err(|error| error.message)
        })
    }
}
