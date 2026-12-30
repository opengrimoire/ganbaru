//! Sync domains and paired devices for tests of this and dependent crates.

use crate::sync::domains::SyncDomains;
#[cfg(desktop)]
pub use crate::sync::paired_vault::{LedgerPass, LedgerService, PairedVault};
use ganbaru_sync::Hooks;
use ganbaru_sync::manifest::vault::chat::ATTACHMENTS_CLASS;
use ganbaru_sync::manifest::vault::music::{ARTWORK_CLASS, TRACK_CLASS};
use ganbaru_sync::manifest::vault::notes::{FILES_CLASS, PAGE_COVERS_CLASS, PAGE_ICONS_CLASS};
use ganbaru_sync::manifest::vault::preferences::PROFILE_CLASS;
use ganbaru_sync::manifest::vault::projects::ICON_CLASS;
use ganbaru_sync::manifest::vault::quick_notes::{IMAGES_CLASS, RECORDINGS_CLASS};

/// The application version test hosts report.
pub(crate) const APP_VERSION: &str = "0.0.0-test";

/// The domains this crate can reach. A host registers the hooks of the crates above it too.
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
        ganbaru_calendar::sync_apply::with_hooks(ganbaru_sync::domains::vault_hooks()),
    ))
}

/// Rebuilds the derived state of the vault staged at `staging` with the hooks of [`SYNC_DOMAINS`].
pub fn rebuild_staged_vault(
    staging: &std::path::Path,
) -> std::pin::Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>> {
    Box::pin(crate::sync::rebuild_staged_vault(staging, vault_hooks()))
}

/// The process pool registry, ready to open vaults. Test vaults hold nothing a previous process
/// left behind, so opening one settles nothing.
pub fn vault_pools() -> &'static ganbaru_vault::db::DatabaseState {
    ganbaru_vault::db::settle_opened_vaults_with(std::sync::Arc::new(|_| {
        Box::pin(std::future::ready(Ok(())))
    }));
    ganbaru_vault::db::vault_pools()
}
