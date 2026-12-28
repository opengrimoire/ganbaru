//! What each domain gives sync: hooks, asset checks, and reactions to applied rows.

use crate::vault::RestoreRebuild;
use ganbaru_peers::sync::domains::{AppliedReactions, SyncDomains};
use ganbaru_sync::manifest::vault::chat::ATTACHMENTS_CLASS;
use ganbaru_sync::manifest::vault::music::ARTWORK_CLASS;
use ganbaru_sync::manifest::vault::notes::{FILES_CLASS, PAGE_COVERS_CLASS, PAGE_ICONS_CLASS};
use ganbaru_sync::manifest::vault::preferences::PROFILE_CLASS;
use ganbaru_sync::manifest::vault::projects::ICON_CLASS;
use ganbaru_sync::manifest::vault::quick_notes::{IMAGES_CLASS, RECORDINGS_CLASS};
use ganbaru_sync::{ChangeNotice, Hooks};
use std::future::Future;
use std::pin::Pin;
use tauri::{AppHandle, Manager};

/// The hooks and asset checks of every domain with synced rows.
pub(crate) static SYNC_DOMAINS: SyncDomains = SyncDomains {
    hooks: vault_hooks,
    asset_checks: &[
        (
            &IMAGES_CLASS,
            ganbaru_quick_notes::images::check_synced_image,
        ),
        (
            &RECORDINGS_CLASS,
            ganbaru_quick_notes::recordings::check_synced_recording,
        ),
        (
            &ARTWORK_CLASS,
            ganbaru_music_library::managed_artwork::check_synced_artwork,
        ),
        (
            &ICON_CLASS,
            ganbaru_projects::icon_files::check_synced_project_icon,
        ),
        (
            &PROFILE_CLASS,
            ganbaru_people::profile_images::check_synced_profile_image,
        ),
        (
            &PAGE_ICONS_CLASS,
            ganbaru_notes::assets::page_icons::check_synced_page_icon,
        ),
        (
            &PAGE_COVERS_CLASS,
            ganbaru_notes::assets::page_covers::check_synced_page_cover,
        ),
        (
            &FILES_CLASS,
            ganbaru_notes::assets::files::check_synced_notes_file,
        ),
        (
            &ATTACHMENTS_CLASS,
            crate::chat::sync::check_synced_attachment,
        ),
    ],
};

fn vault_hooks() -> Hooks {
    crate::chat::sync::with_hooks(ganbaru_notes::sync_apply::with_hooks(
        ganbaru_calendar::sync_apply::with_hooks(ganbaru_music_services::sync::with_hooks(
            ganbaru_sync::domains::vault_hooks(),
        )),
    ))
}

/// Registers the domains with the restore that rebuilds a staged vault.
pub(super) fn register(app: &AppHandle) {
    app.manage(RestoreRebuild(rebuild_staged_vault));
}

/// Rebuilds the derived state of the vault staged at `staging` with the hooks of every domain.
pub(crate) fn rebuild_staged_vault(
    staging: &std::path::Path,
) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>> {
    Box::pin(ganbaru_peers::sync::rebuild_staged_vault(
        staging,
        (SYNC_DOMAINS.hooks)(),
    ))
}

/// What the app does with rows that sync applied.
pub(super) struct DomainReactions(pub(super) AppHandle);

impl AppliedReactions for DomainReactions {
    fn tables_applied(&self, tables: &[String]) {
        crate::distractions::handles::on_sync_changes(&self.0, tables);
        if let Some(store) = crate::chat::handles::try_store(&self.0) {
            crate::chat::authority_epoch::on_sync_changes(store, tables);
            #[cfg(desktop)]
            crate::chat::scheduled_dispatch::on_sync_changes(store, tables);
        }
        crate::quick_notes::trash_purge::on_sync_changes(&self.0, tables);
        #[cfg(desktop)]
        if let Some(peers) = crate::peers::try_collaboration(&self.0) {
            ganbaru_peers::collaboration::on_sync_changes(peers, tables);
        }
    }

    fn rows_applied<'a>(
        &'a self,
        notices: &'a [ChangeNotice],
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        let app = &self.0;
        Box::pin(async move {
            match crate::vault::preference_service(app) {
                Ok(preferences) => preferences.on_sync_notices(notices).await,
                Err(error) => eprintln!("react to synced preferences: {error}"),
            }
            if focus_calendar_changed(notices) {
                crate::pomodoro::invalidate_calendar(app);
            }
            #[cfg(desktop)]
            if let Some(music) = crate::music::handles::try_service(app) {
                ganbaru_music_services::sync::on_sync_notices(music, notices);
            }
            #[cfg(desktop)]
            if let Some(runs) = crate::chat::handles::try_runs(app) {
                crate::chat::sync::on_sync_notices(runs, notices);
            }
        })
    }

    #[cfg(desktop)]
    fn before_snapshot(&self) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>> {
        Box::pin(crate::distractions::handles::flush_active_vault(&self.0))
    }
}

/// Whether sync change `notices` make the native Focus Calendar projection stale. Calendar rows
/// change titles, links, and admission; applied closed runs change the history Calendar views
/// render, and applied device activity changes which occurrences automatic admission may start.
/// Calendar stores, Focus panels, and desktop notification schedules follow the applied notice
/// the frontend receives.
fn focus_calendar_changed(notices: &[ChangeNotice]) -> bool {
    notices.iter().any(|notice| {
        ganbaru_calendar::sync_apply::is_calendar_topic(notice.topic)
            || notice.topic == ganbaru_sync::domains::focus::TOPIC
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_sync::Engine;
    use ganbaru_sync::manifest::vault::calendar;

    fn notice(topic: &'static str) -> ChangeNotice {
        ChangeNotice {
            topic,
            key: "row".to_string(),
        }
    }

    #[test]
    fn every_synced_asset_class_has_a_content_check() {
        let engine = Engine::vault();
        let mut classes = 0;
        for class in engine.manifest().asset_classes() {
            classes += 1;
            assert!(
                SYNC_DOMAINS
                    .asset_checks
                    .iter()
                    .any(|(checked, _)| checked.name == class.name),
                "{} has no check",
                class.name
            );
        }
        assert_eq!(SYNC_DOMAINS.asset_checks.len(), classes);
    }

    #[test]
    fn calendar_sync_refreshes_for_any_calendar_table_and_ignores_other_domains() {
        for table in calendar::DOMAIN.tables {
            assert!(
                focus_calendar_changed(&[notice(table.name)]),
                "{}",
                table.name
            );
        }
        assert!(!focus_calendar_changed(&[notice("project_tasks")]));
        assert!(!focus_calendar_changed(&[]));
    }

    #[test]
    fn focus_sync_refreshes_only_for_focus_notices() {
        let focus = notice(ganbaru_sync::domains::focus::TOPIC);
        assert!(focus_calendar_changed(&[
            notice("project_tasks"),
            focus.clone()
        ]));
        assert!(focus_calendar_changed(&[focus]));
        assert!(!focus_calendar_changed(&[notice("chat_messages")]));
    }
}
