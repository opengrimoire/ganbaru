//! What Projects tells the owner of live Chat work: a project change can end the authority of a run
//! that Projects knows nothing about.

use ganbaru_chat_services::context::AgentRuns;
use ganbaru_chat_services::sync::RevocationWake;
use sqlx::SqlitePool;
use tauri::{AppHandle, Runtime};

/// Follows committed project changes that may end the authority of Chat runs.
pub(super) struct AuthorityChanges(AgentRuns);

impl AuthorityChanges {
    /// The scope or lifecycle of a project changed.
    pub(super) fn scope_changed(&self) {
        ganbaru_chat_services::authority_epoch::bump_authority_epoch(self.0.store());
    }

    /// A delete cascaded into Chat conversations and authorizations.
    pub(super) fn authorizations_removed(&self) {
        self.0.store().wake_revocation_drain();
    }

    /// An agent left project channels, so work its memberships covered must be revoked.
    pub(super) async fn memberships_removed(&self, pool: &SqlitePool) -> Result<(), String> {
        ganbaru_chat_services::organization::access::revoke_after_membership_removal(&self.0, pool)
            .await
            .map_err(|error| error.message)
    }
}

/// The follower of this app. A command reads it before it writes, so a change that could leave a run
/// with a lost authority is refused when nothing would stop that run.
pub(super) fn of<R: Runtime>(app: &AppHandle<R>) -> Result<AuthorityChanges, String> {
    crate::chat::handles::try_runs(app)
        .map(|runs| AuthorityChanges(runs.clone()))
        .ok_or_else(|| "project changes cannot reach Chat runs yet".to_string())
}
