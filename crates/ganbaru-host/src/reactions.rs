//! What the services of a host do with rows that sync applied.

use crate::composed::Composed;
use ganbaru_peers::sync::domains::AppliedReactions;
use ganbaru_sync::ChangeNotice;
use ganbaru_vault::preferences::Preferences;
use std::future::Future;
use std::pin::Pin;

/// Reactions of the services that this host composes.
pub(crate) struct HostReactions {
    pub(crate) services: Composed,
    pub(crate) preferences: Preferences,
}

impl AppliedReactions for HostReactions {
    fn tables_applied(&self, tables: &[String]) {
        if let Some(runs) = self.services.chat() {
            ganbaru_chat_services::authority_epoch::on_sync_changes(runs.store(), tables);
            #[cfg(desktop)]
            ganbaru_chat_services::scheduled_dispatch::on_sync_changes(runs.store(), tables);
        }
        #[cfg(desktop)]
        if let Some(peers) = self.services.peers() {
            ganbaru_peers::collaboration::on_sync_changes(peers, tables);
        }
    }

    fn rows_applied<'a>(
        &'a self,
        notices: &'a [ChangeNotice],
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            self.preferences.on_sync_notices(notices).await;
            #[cfg(desktop)]
            if let Some(runs) = self.services.chat() {
                ganbaru_chat_services::sync::on_sync_notices(runs, notices);
            }
        })
    }

    #[cfg(desktop)]
    fn before_snapshot(&self) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>> {
        Box::pin(std::future::ready(Ok(())))
    }
}
