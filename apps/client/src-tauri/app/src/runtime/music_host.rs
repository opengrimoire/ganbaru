//! The app around the Music owner: the native player, the media controls, the tray, and the
//! sync subscribers.

use crate::music::handles;
#[cfg(desktop)]
use crate::music::media_controls;
#[cfg(target_os = "android")]
use crate::music::{android_playback::AndroidPlayback, soundscape_loops, soundscape_service};
use ganbaru_music_services::{
    session::{MusicHost, MusicService},
    soundscape::Soundscape,
};
#[cfg(desktop)]
use ganbaru_music_services::{
    session::{SessionProjection, backend::desktop::DesktopPlayback},
    surroundings::{ExtensionContact, MusicNeighbors, MusicSurroundings},
};
use std::sync::Arc;
use tauri::{AppHandle, Manager};

/// Composes the Music owner of this app and starts it.
pub(super) fn compose(app: &AppHandle) -> Result<(), String> {
    let vault = crate::vault::access(app)?;
    #[cfg(desktop)]
    let soundscape = Soundscape::new(vault.clone());
    #[cfg(target_os = "android")]
    let soundscape = {
        let app = app.clone();
        Soundscape::with_loop_authority(Box::new(move |path| {
            soundscape_loops::authorize(&app, std::path::Path::new(path)).map(|_| ())
        }))
    };
    let service = MusicService::start(MusicHost {
        vault,
        preferences: crate::vault::preference_service(app)?,
        phases: crate::focus_phase::of(app),
        #[cfg(desktop)]
        backend: Arc::new(DesktopPlayback::default()),
        #[cfg(target_os = "android")]
        backend: Arc::new(AndroidPlayback(app.clone())),
        soundscape,
        primary_window: handles::primary_window_label(app),
        #[cfg(desktop)]
        surroundings: Arc::new(AppSurroundings(app.clone())),
        #[cfg(desktop)]
        neighbors: Arc::new(AppNeighbors(app.clone())),
    });
    app.manage(service.clone());
    #[cfg(target_os = "android")]
    soundscape_service::setup(app, service.soundscape());
    Ok(())
}

#[cfg(desktop)]
struct AppSurroundings(AppHandle);

#[cfg(desktop)]
impl MusicSurroundings for AppSurroundings {
    fn show_media_controls(&self, session: &SessionProjection) -> Result<(), String> {
        media_controls::publish_session(session)
    }

    fn show_session(&self, session: &SessionProjection) -> Result<(), String> {
        crate::tray::publish_music_session(&self.0, session)
    }
}

/// The domains of this app beside Music.
#[cfg(desktop)]
struct AppNeighbors(AppHandle);

#[cfg(desktop)]
impl MusicNeighbors for AppNeighbors {
    fn library_changed(&self, table: &'static str) {
        if let Some(peers) = crate::peers::try_sync(&self.0) {
            ganbaru_peers::sync::emit_applied(peers, &[table.to_string()]);
        }
    }

    fn extension_contact(&self) -> Option<ExtensionContact> {
        let config_dir = self.0.path().app_config_dir().ok()?;
        let contact =
            ganbaru_distractions_services::state_files::last_extension_contact(&config_dir)?;
        Some(ExtensionContact {
            at: contact.at,
            message_type: contact.message_type,
        })
    }
}
