//! What the domains of a vault give sync, restore, and the database pools.

use ganbaru_peers::sync::domains::SyncDomains;
use ganbaru_sync::Hooks;
use ganbaru_sync::manifest::vault::chat::ATTACHMENTS_CLASS;
use ganbaru_sync::manifest::vault::music::{ARTWORK_CLASS, TRACK_CLASS};
use ganbaru_sync::manifest::vault::notes::{FILES_CLASS, PAGE_COVERS_CLASS, PAGE_ICONS_CLASS};
use ganbaru_sync::manifest::vault::preferences::PROFILE_CLASS;
use ganbaru_sync::manifest::vault::projects::ICON_CLASS;
use ganbaru_sync::manifest::vault::quick_notes::{IMAGES_CLASS, RECORDINGS_CLASS};
use ganbaru_vault::db::DatabaseState;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;

/// The hooks and asset checks of every domain with synced rows.
pub static SYNC_DOMAINS: SyncDomains = SyncDomains {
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
            &TRACK_CLASS,
            ganbaru_music_library::track_files::check_synced_track,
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
            ganbaru_chat_services::sync::check_synced_attachment,
        ),
    ],
};

fn vault_hooks() -> Hooks {
    ganbaru_chat_services::sync::with_hooks(ganbaru_notes::sync_apply::with_hooks(
        ganbaru_calendar::sync_apply::with_hooks(ganbaru_music_services::sync::with_hooks(
            ganbaru_sync::domains::vault_hooks(),
        )),
    ))
}

/// Rebuilds the derived state of the vault staged at `staging` with the hooks of every domain.
pub fn rebuild_staged_vault(
    staging: &Path,
) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>> {
    Box::pin(ganbaru_peers::sync::rebuild_staged_vault(
        staging,
        (SYNC_DOMAINS.hooks)(),
    ))
}

/// The process pool registry, ready to open vaults. Every process entry, with or without a
/// window, takes the registry from here before it opens a vault.
pub fn vault_pools() -> &'static DatabaseState {
    ganbaru_vault::db::settle_opened_vaults_with(Arc::new(|pool| {
        Box::pin(async move { settle_music_refreshes(&pool).await })
    }));
    ganbaru_vault::db::vault_pools()
}

/// Settles Music refreshes a previous process left queued or running. Local refreshes run
/// only on desktop.
#[cfg(desktop)]
async fn settle_music_refreshes(pool: &sqlx::SqlitePool) -> Result<(), String> {
    let settled_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| format!("read the clock to settle music refreshes: {error}"))?
        .as_millis();
    let settled_at = i64::try_from(settled_at)
        .map_err(|error| format!("read the clock to settle music refreshes: {error}"))?;
    ganbaru_music_library::local_refresh::settle_interrupted(pool, settled_at)
        .await
        .map_err(|error| format!("settle interrupted music refreshes: {error}"))
}

/// Local Music refreshes do not run on mobile, so there is nothing to settle.
#[cfg(mobile)]
async fn settle_music_refreshes(_pool: &sqlx::SqlitePool) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_sync::Engine;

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
}
