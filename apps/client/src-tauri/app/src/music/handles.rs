//! The Music owner of an app handle, for shell code that keeps one. An app that composes no owner
//! has nothing to pause and plays nothing.

use ganbaru_music_library::{MusicLibraryError, MusicLibraryResult};
#[cfg(desktop)]
use ganbaru_music_services::media_server::MusicHostState;
#[cfg(desktop)]
use ganbaru_music_services::path_authority::{self, MusicPathError, MusicPathKind};
use ganbaru_music_services::session::{MusicService, models::SessionIntent};
use std::path::PathBuf;
use tauri::{AppHandle, Manager, Runtime};

/// The Music owner of this app, or `None` where setup did not compose it.
pub(crate) fn try_service<R: Runtime>(app: &AppHandle<R>) -> Option<&MusicService> {
    app.try_state::<MusicService>()
        .map(|service| service.inner())
}

/// The Music owner of this app.
pub(crate) fn service<R: Runtime>(app: &AppHandle<R>) -> Result<&MusicService, String> {
    try_service(app).ok_or_else(|| "Music owner is not initialized".to_owned())
}

/// The Music owner of this app for a command that reports library errors.
pub(crate) fn command_service<R: Runtime>(app: &AppHandle<R>) -> MusicLibraryResult<&MusicService> {
    try_service(app).ok_or_else(|| {
        MusicLibraryError::runtime("music session", "native owner is not initialized")
    })
}

/// The window that hosts browser playback, which is the first window of the app configuration.
pub(crate) fn primary_window_label<R: Runtime>(app: &AppHandle<R>) -> String {
    app.config()
        .app
        .windows
        .first()
        .map(|window| window.label.clone())
        .unwrap_or_else(|| tauri::utils::config::WindowConfig::default().label)
}

/// The app cache directory, which holds downloaded pictures.
pub(crate) fn cache_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path()
        .app_cache_dir()
        .map_err(|error| format!("find app cache directory: {error}"))
}

/// Resolves a path that a grant or root binding of this device covers.
#[cfg(desktop)]
pub(crate) fn authorize<R: Runtime>(
    app: &AppHandle<R>,
    path: &str,
    kind: MusicPathKind,
) -> Result<PathBuf, MusicPathError> {
    let vault = crate::vault::access(app).map_err(|_| MusicPathError::NotGranted)?;
    path_authority::authorize(&vault, path, kind)
}

/// Lets Music open a path that the user chose in a native dialog.
#[cfg(desktop)]
pub(crate) fn grant_path<R: Runtime>(
    app: &AppHandle<R>,
    kind: MusicPathKind,
    path: &std::path::Path,
) -> Result<(), String> {
    path_authority::grant_path(&crate::vault::access(app)?, kind, path)
}

/// Hardware and tray controls enter the owner without a frontend listener.
pub(crate) fn dispatch_control<R: Runtime>(
    app: &AppHandle<R>,
    intent: SessionIntent,
) -> Result<(), String> {
    service(app)?.dispatch_control(intent)
}

/// Hands Music a committed Focus effect.
pub(crate) fn reconcile_committed_focus<R: Runtime>(
    app: &AppHandle<R>,
    effect: ganbaru_pomodoro::CommittedFocusEffect,
) -> Result<(), String> {
    service(app)?.reconcile_committed_focus(effect)
}

/// Tells the owner that the Calendar or its soundtracks changed.
#[cfg(desktop)]
pub(crate) fn calendar_changed<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    service(app)?.calendar_changed()
}

/// Releases what a closed window held: its subscription and its hosted media.
#[cfg(desktop)]
pub(crate) fn release_window(window: &tauri::Window) {
    if let Some(media) = window.try_state::<MusicHostState>() {
        media.release(window.label());
    }
    if let Some(service) = try_service(window.app_handle()) {
        service.release_window_subscription(window.label());
    }
}

/// Stops the owner before a vault transition.
pub(crate) async fn stop_for_vault_replacement<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<(), String> {
    match try_service(app) {
        Some(service) => service.stop_for_vault_replacement().await,
        None => Ok(()),
    }
}

/// Starts the owner again after a vault transition.
pub(crate) fn resume_after_vault_replacement<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    try_service(app).map_or(Ok(()), MusicService::resume_after_vault_replacement)
}

/// Opens the endpoint that lets a browser tab play for Music.
#[cfg(desktop)]
pub(crate) async fn open_tab_or_log<R: Runtime>(app: &AppHandle<R>) {
    if let Some(service) = try_service(app) {
        service.tab_player().open_or_log().await;
    }
}

/// Closes the managed browser tabs before the app exits.
#[cfg(desktop)]
pub(crate) async fn finish_tabs<R: Runtime>(app: &AppHandle<R>) {
    if let Some(service) = try_service(app) {
        service.finish_tabs().await;
    }
}
