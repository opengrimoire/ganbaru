//! What the domains tell each other through the composition root, so none names another.

use crate::chat::sync::RevocationWake;
#[cfg(desktop)]
use crate::music::surroundings::{self as music_surroundings, MusicSurroundings};
use crate::projects::authority_changes::{self, AuthorityChanges};
use sqlx::SqlitePool;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tauri::AppHandle;
#[cfg(desktop)]
use tauri::Manager;

/// Registers every listener. Runs during setup, before commands.
pub(super) fn register(app: &AppHandle) {
    authority_changes::register(app, Arc::new(ChatAuthority(app.clone())));
    #[cfg(desktop)]
    {
        music_surroundings::register(app, Arc::new(MusicHost(app.clone())));
        let notified = app.clone();
        crate::distractions::notices::register(app, move |notice| {
            deliver_closed_app(&notified, notice);
        });
    }
}

/// Shows the notice of an app that the distraction blocker closed.
#[cfg(desktop)]
fn deliver_closed_app(app: &AppHandle, notice: crate::distractions::notices::ClosedAppNotice) {
    use crate::notifications::desktop::{
        show_distractions_desktop_block_notification, show_distractions_desktop_limit_notification,
    };
    let sounds = app.state::<crate::sound_effects::AppSoundState>();
    match notice.limit_name {
        Some(limit) => {
            show_distractions_desktop_limit_notification(
                app.clone(),
                notice.app_name,
                limit,
                sounds,
            );
        }
        None => {
            show_distractions_desktop_block_notification(app.clone(), notice.app_name, sounds);
        }
    }
}

/// The app around the Music owner.
#[cfg(desktop)]
struct MusicHost(AppHandle);

#[cfg(desktop)]
impl MusicSurroundings for MusicHost {
    fn library_changed(&self, table: &'static str) {
        crate::sync::emit_applied(&self.0, vec![table.to_string()]);
    }

    fn show_session(
        &self,
        session: &crate::music::session::SessionProjection,
    ) -> Result<(), String> {
        crate::tray::publish_music_session(&self.0, session)
    }

    #[cfg(target_os = "linux")]
    fn raise_window(&self) {
        crate::app_windows::raise_app_window(&self.0);
    }

    fn extension_contact(&self) -> Option<music_surroundings::ExtensionContact> {
        let contact = crate::distractions::state_files::last_extension_contact(&self.0)?;
        Some(music_surroundings::ExtensionContact {
            at: contact.at,
            message_type: contact.message_type,
        })
    }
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
