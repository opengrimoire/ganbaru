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
    #[cfg(desktop)]
    {
        let listening = app.clone();
        crate::music::library_changes::register(app, move |table| {
            crate::sync::emit_applied(&listening, vec![table.to_string()]);
        });
    }
}

/// Ends the live authority of Chat runs after project changes.
struct ChatAuthority(AppHandle);

impl AuthorityChanges for ChatAuthority {
    fn scope_changed(&self) {
        crate::chat::authority_epoch::bump_authority_epoch(&self.0);
    }

    fn authorizations_removed(&self) {
        self.0.wake_revocation_drain();
    }

    fn memberships_removed<'a>(
        &'a self,
        pool: &'a SqlitePool,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            crate::chat::organization::access::revoke_after_membership_removal(&self.0, pool)
                .await
                .map_err(|error| error.message)
        })
    }
}
