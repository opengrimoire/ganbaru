//! Tauri adapters of the Music owner, the soundscape, root bindings, hosted media, and browser
//! tabs.

#[cfg(desktop)]
use super::handles;
use super::handles::command_service;
use ganbaru_music_library::MusicLibraryResult;
#[cfg(desktop)]
use ganbaru_music_services::{
    media_server::MusicHostState,
    session::MusicService,
    youtube_tab::{ReadError, ReadProgress, TabPage},
};
use ganbaru_music_services::{
    root_bindings::{self, LocalRootBindingRead, LocalRootDevicesRead},
    session::{
        models::*,
        subscriptions::{NoticeSink, SessionFrame, SessionNotice},
    },
    soundscape::{
        SoundscapeError, SoundscapeLayerLevel, SoundscapeSnapshot, SoundscapeStartRequest,
    },
};
#[cfg(desktop)]
use tauri::Manager;
use tauri::{AppHandle, WebviewWindow, ipc::Channel};

/// Marks the browser host of the calling WebView as available or gone.
#[tauri::command]
pub(crate) async fn music_session_host(
    app: AppHandle,
    window: WebviewWindow,
    subscription_id: String,
    available: bool,
) -> MusicLibraryResult<()> {
    command_service(&app)?
        .renew_host(window.label(), subscription_id, available)
        .await
}

/// Registers one bounded projection stream for the calling WebView.
#[tauri::command]
pub(crate) async fn music_session_subscribe(
    app: AppHandle,
    window: WebviewWindow,
    subscription_id: String,
    channel: Channel<SessionNotice>,
) -> MusicLibraryResult<()> {
    let sink: NoticeSink =
        Box::new(move |notice| channel.send(notice).map_err(|error| error.to_string()));
    command_service(&app)?
        .subscribe(window.label(), subscription_id, sink)
        .await
}

/// Reads only a retained frame belonging to the calling WebView.
#[tauri::command]
pub(crate) async fn music_session_read_frame(
    app: AppHandle,
    window: WebviewWindow,
    subscription_id: String,
    sequence: u64,
) -> MusicLibraryResult<SessionFrame> {
    command_service(&app)?
        .read_frame(window.label(), subscription_id, sequence)
        .await
}

/// Releases a read frame of the calling WebView.
#[tauri::command]
pub(crate) async fn music_session_acknowledge(
    app: AppHandle,
    window: WebviewWindow,
    subscription_id: String,
    sequence: u64,
) -> MusicLibraryResult<()> {
    command_service(&app)?
        .acknowledge(window.label(), subscription_id, sequence)
        .await
}

/// Drops only the calling WebView's matching subscription, even during vault quiescence.
#[tauri::command]
pub(crate) async fn music_session_unsubscribe(
    app: AppHandle,
    window: WebviewWindow,
    subscription_id: String,
) -> MusicLibraryResult<()> {
    command_service(&app)?
        .unsubscribe(window.label(), subscription_id)
        .await
}

/// Starts a new queue.
#[tauri::command]
pub(crate) async fn music_session_start(
    app: AppHandle,
    request: SessionStart,
) -> MusicLibraryResult<SessionProjection> {
    command_service(&app)?.start_queue(request).await
}

/// Applies one command of the user to the session.
#[tauri::command]
pub(crate) async fn music_session_command(
    app: AppHandle,
    request: SessionCommand,
) -> MusicLibraryResult<SessionProjection> {
    command_service(&app)?.command(request).await
}

/// The session as it is now.
#[tauri::command]
pub(crate) async fn music_session_snapshot(
    app: AppHandle,
) -> MusicLibraryResult<SessionProjection> {
    command_service(&app)?.snapshot().await
}

/// Records what the player in the calling WebView reports about the current source.
#[tauri::command]
pub(crate) async fn music_session_observe(
    app: AppHandle,
    window: WebviewWindow,
    subscription_id: String,
    observation: SessionObservation,
) -> MusicLibraryResult<()> {
    command_service(&app)?
        .observe(window.label(), subscription_id, observation)
        .await
}

/// Runs soundscape work off the main thread; the worker may open files and audio devices.
async fn run_soundscape<F>(app: AppHandle, work: F) -> Result<SoundscapeSnapshot, SoundscapeError>
where
    F: FnOnce(
            &ganbaru_music_services::session::MusicService,
        ) -> Result<SoundscapeSnapshot, SoundscapeError>
        + Send
        + 'static,
{
    let service = super::handles::try_service(&app)
        .cloned()
        .ok_or_else(SoundscapeError::backend)?;
    tauri::async_runtime::spawn_blocking(move || work(&service))
        .await
        .map_err(|_| SoundscapeError::backend())?
}

/// Plays the background sounds that the listener chose.
#[tauri::command]
pub(crate) async fn music_soundscape_start(
    app: AppHandle,
    request: SoundscapeStartRequest,
) -> Result<SoundscapeSnapshot, SoundscapeError> {
    run_soundscape(app, move |service| {
        service
            .soundscape()
            .start(request, || service.background_output_guard())
    })
    .await
}

/// Pauses the background sounds.
#[tauri::command]
pub(crate) async fn music_soundscape_pause(
    app: AppHandle,
) -> Result<SoundscapeSnapshot, SoundscapeError> {
    run_soundscape(app, |service| service.soundscape().pause()).await
}

/// Resumes the background sounds.
#[tauri::command]
pub(crate) async fn music_soundscape_resume(
    app: AppHandle,
) -> Result<SoundscapeSnapshot, SoundscapeError> {
    run_soundscape(app, |service| {
        service
            .soundscape()
            .resume(|| service.background_output_guard())
    })
    .await
}

/// Stops the background sounds.
#[tauri::command]
pub(crate) async fn music_soundscape_stop(
    app: AppHandle,
) -> Result<SoundscapeSnapshot, SoundscapeError> {
    run_soundscape(app, |service| service.soundscape().stop()).await
}

/// Sets the level of the whole preset.
#[tauri::command]
pub(crate) async fn music_soundscape_set_preset_level(
    app: AppHandle,
    level: f64,
) -> Result<SoundscapeSnapshot, SoundscapeError> {
    run_soundscape(app, move |service| {
        service.soundscape().set_preset_level(level)
    })
    .await
}

/// Sets the level and the natural variation of each layer while they play.
#[tauri::command]
pub(crate) async fn music_soundscape_set_levels(
    app: AppHandle,
    levels: Vec<SoundscapeLayerLevel>,
) -> Result<SoundscapeSnapshot, SoundscapeError> {
    run_soundscape(app, move |service| service.soundscape().set_levels(levels)).await
}

/// Opens the audio output again after it failed.
#[tauri::command]
pub(crate) async fn music_soundscape_recover(
    app: AppHandle,
) -> Result<SoundscapeSnapshot, SoundscapeError> {
    run_soundscape(app, |service| {
        service
            .soundscape()
            .recover(|| service.background_output_guard())
    })
    .await
}

/// The background sounds as they are now.
#[tauri::command]
pub(crate) async fn music_soundscape_snapshot(
    app: AppHandle,
) -> Result<SoundscapeSnapshot, SoundscapeError> {
    run_soundscape(app, |service| service.soundscape().snapshot()).await
}

/// The folders on this device that the listed local roots of the active vault use.
#[tauri::command]
pub fn music_local_root_bindings(
    app: AppHandle,
    vault_id: String,
    root_ids: Vec<String>,
) -> Result<Vec<LocalRootBindingRead>, String> {
    root_bindings::read_bindings(&crate::vault::access(&app)?, &vault_id, root_ids)
}

/// Links a local root to a folder of this device.
#[tauri::command]
pub async fn music_set_local_root_binding(
    app: AppHandle,
    vault_id: String,
    root_id: String,
    folder_path: String,
) -> Result<LocalRootBindingRead, String> {
    let vault = crate::vault::access(&app)?;
    root_bindings::set_root_binding(&vault, &vault_id, &root_id, &folder_path).await
}

/// Removes the link between a local root and a folder of this device.
#[tauri::command]
pub async fn music_clear_local_root_binding(
    app: AppHandle,
    vault_id: String,
    root_id: String,
) -> Result<LocalRootBindingRead, String> {
    let vault = crate::vault::access(&app)?;
    root_bindings::clear_root_binding(&vault, &vault_id, &root_id).await
}

/// This device and every device with a folder linked to a local root of the active vault.
#[tauri::command]
pub async fn music_local_root_devices(
    app: AppHandle,
    vault_id: String,
) -> Result<LocalRootDevicesRead, String> {
    let host = crate::runtime::host(&app)?;
    root_bindings::root_devices(host.vault(), &vault_id, |own| {
        crate::vault::devices::read_with(own, &host.backups().pairing)
    })
    .await
}

/// Hosts a granted media file for the calling window and returns its URL.
#[cfg(desktop)]
#[tauri::command]
pub async fn music_register_media_file(
    window: WebviewWindow,
    path: String,
    generation: u64,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let vault = crate::vault::access(window.app_handle())?;
        window
            .state::<MusicHostState>()
            .register_file(&vault, window.label(), &path, generation)
    })
    .await
    .map_err(|error| format!("media registration task failed: {error}"))?
}

/// Hosts the cover of a playing track for the calling window, or returns `None` when the track
/// has no readable cover. `artwork_path` is the stored cover location the session reports.
#[cfg(desktop)]
#[tauri::command]
pub async fn music_register_track_artwork(
    window: WebviewWindow,
    path: String,
    artwork_path: Option<String>,
    generation: u64,
) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let vault = crate::vault::access(window.app_handle())?;
        window.state::<MusicHostState>().register_track_artwork(
            &vault,
            window.label(),
            &path,
            artwork_path.as_deref(),
            generation,
        )
    })
    .await
    .map_err(|error| format!("artwork registration task failed: {error}"))?
}

/// Keeps the listed media for the calling window and releases its other media.
#[cfg(desktop)]
#[tauri::command]
pub fn music_retain_hosted_media(
    window: WebviewWindow,
    state: tauri::State<'_, MusicHostState>,
    media_urls: Vec<String>,
    generation: u64,
) -> Result<(), String> {
    state.retain(window.label(), media_urls, generation)
}

/// Phones play media without a loopback host, so the shared command has nothing to release there.
#[cfg(target_os = "android")]
#[tauri::command]
pub fn music_retain_hosted_media(media_urls: Vec<String>, generation: u64) {
    let _ = (media_urls, generation);
}

#[cfg(desktop)]
fn tab_owner(app: &AppHandle) -> Result<&MusicService, &'static str> {
    handles::try_service(app).ok_or(ReadError::Unavailable.code())
}

/// Reads the songs of a playlist through the browser extension, without playing them.
///
/// # Errors
///
/// Returns one of the codes of [`ReadError::code`].
#[cfg(desktop)]
#[tauri::command]
pub(crate) async fn music_tab_read_playlist(
    app: AppHandle,
    service: TabService,
    playlist_id: String,
    read_id: String,
    on_progress: Channel<ReadProgress>,
) -> Result<TabPage, &'static str> {
    tab_owner(&app)?
        .tab_player()
        .read_playlist(service, playlist_id, &read_id, |progress| {
            // A window that closed no longer listens.
            let _ = on_progress.send(progress);
        })
        .await
}

/// Reads the name of one song or video through the browser extension, without playing it.
///
/// # Errors
///
/// Returns one of the codes of [`ReadError::code`].
#[cfg(desktop)]
#[tauri::command]
pub(crate) async fn music_tab_read_song(
    app: AppHandle,
    service: TabService,
    media_id: String,
    read_id: String,
) -> Result<TabPage, &'static str> {
    tab_owner(&app)?
        .tab_player()
        .read_song(service, media_id, &read_id)
        .await
}

/// Stops a read and closes its page. A read that already ended stays as it is.
#[cfg(desktop)]
#[tauri::command]
pub(crate) fn music_tab_cancel_read(app: AppHandle, read_id: String) {
    if let Some(service) = handles::try_service(&app) {
        service.tab_player().cancel_read(&read_id);
    }
}

/// Brings the managed tab of a service to the front, for a click that only the user can make.
#[cfg(desktop)]
#[tauri::command]
pub(crate) async fn music_tab_show(app: AppHandle, service: TabService) -> MusicLibraryResult<()> {
    command_service(&app)?.show_tab(service).await
}
