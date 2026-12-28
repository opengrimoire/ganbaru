//! What the services of a host do with rows that sync applied.

use crate::composed::Composed;
use crate::neighbors::invalidate_calendar;
#[cfg(not(target_os = "ios"))]
use ganbaru_distractions_services::rule_store;
#[cfg(desktop)]
use ganbaru_distractions_services::usage_totals;
use ganbaru_peers::sync::domains::AppliedReactions;
use ganbaru_sync::ChangeNotice;
#[cfg(desktop)]
use ganbaru_vault::access::VaultAccess;
use ganbaru_vault::preferences::Preferences;
use std::future::Future;
use std::pin::Pin;

/// Reactions of the services that this host composes.
pub(crate) struct HostReactions {
    pub(crate) services: Composed,
    pub(crate) preferences: Preferences,
    #[cfg(desktop)]
    pub(crate) vault: VaultAccess,
}

impl AppliedReactions for HostReactions {
    fn tables_applied(&self, tables: &[String]) {
        #[cfg(not(target_os = "ios"))]
        rule_store::on_sync_changes(self.services.distractions(), tables);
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
            if focus_calendar_changed(notices) {
                invalidate_calendar(&self.services);
            }
            #[cfg(desktop)]
            if let Some(music) = self.services.music() {
                ganbaru_music_services::sync::on_sync_notices(music, notices);
            }
            #[cfg(desktop)]
            if let Some(runs) = self.services.chat() {
                ganbaru_chat_services::sync::on_sync_notices(runs, notices);
            }
        })
    }

    #[cfg(desktop)]
    fn before_snapshot(&self) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>> {
        Box::pin(async {
            match self.services.distractions() {
                Some(_) => usage_totals::flush_active_vault(&self.vault).await,
                None => Ok(()),
            }
        })
    }
}

/// Whether sync change `notices` make the Calendar projection of Focus stale. Calendar rows
/// change titles, links, and admission; applied closed runs change the history Calendar views
/// render, and applied device activity changes which occurrences automatic admission may start.
fn focus_calendar_changed(notices: &[ChangeNotice]) -> bool {
    notices.iter().any(|notice| {
        ganbaru_calendar::sync_apply::is_calendar_topic(notice.topic)
            || notice.topic == ganbaru_sync::domains::focus::TOPIC
    })
}
