//! What this app gives Music: the native player, the media controls, and the tray.

use crate::music::handles;
#[cfg(desktop)]
use crate::music::media_controls;
#[cfg(target_os = "android")]
use crate::music::{android_playback::AndroidPlayback, soundscape_loops};
use ganbaru_host::MusicPlatform;
#[cfg(desktop)]
use ganbaru_music_services::{
    session::{SessionProjection, backend::desktop::DesktopPlayback},
    surroundings::MusicSurroundings,
};
use std::sync::Arc;
use tauri::AppHandle;

/// The player of this app and what shows its session.
pub(super) fn platform(app: &AppHandle) -> MusicPlatform {
    #[cfg(target_os = "android")]
    let loops_app = app.clone();
    #[cfg(target_os = "android")]
    let copies_app = app.clone();
    MusicPlatform {
        #[cfg(desktop)]
        backend: Arc::new(DesktopPlayback::default()),
        #[cfg(target_os = "android")]
        backend: Arc::new(AndroidPlayback(app.clone())),
        #[cfg(target_os = "android")]
        loop_authority: Box::new(move |path| {
            soundscape_loops::authorize(&loops_app, std::path::Path::new(path)).map(|_| ())
        }),
        #[cfg(target_os = "android")]
        track_copier: Box::new(move |locator, target, max_bytes| {
            use ganbaru_mobile_media::MobileMediaExt;
            let app = copies_app.clone();
            Box::pin(async move {
                let target = target
                    .to_str()
                    .ok_or_else(|| "The music copy path is not valid text".to_string())?;
                app.mobile_media()
                    .copy_audio_document(&locator, target, max_bytes)
                    .await
            })
        }),
        primary_window: handles::primary_window_label(app),
        #[cfg(desktop)]
        surroundings: Arc::new(AppSurroundings(app.clone())),
    }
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
