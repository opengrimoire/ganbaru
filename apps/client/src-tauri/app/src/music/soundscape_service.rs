//! Android playback service for the soundscape engine.
//!
//! The engine reports each change of playback status to a forwarder thread, which moves the
//! native soundscape service between foreground playback, a paused notification, and stopped.
//! The service sends back the listener's notification controls and audio focus changes. A
//! notification pause, resume, or stop is a listener choice, so it is saved like a choice made in
//! the app; a transient focus loss suspends the soundscape the way a Music pause does. The
//! webview registers a channel that hears every such change, since the mobile bundle has no
//! event listener.

use std::sync::{Mutex, mpsc};
use std::time::{SystemTime, UNIX_EPOCH};

use ganbaru_mobile_media::{MobileMediaExt, MobileSoundscapeStatus};
use tauri::{Manager, ipc::Channel};

use super::handles;
use ganbaru_music_services::soundscape::{
    Soundscape, SoundscapeError, SoundscapeSnapshot, SoundscapeStatus,
};

/// A listener's playback choice made outside the webview.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NativeControl {
    Pause,
    Resume,
    Stop,
}

/// Applies a listener's choice from outside the webview from a blocking context.
fn apply_native_control(
    app: &tauri::AppHandle,
    control: NativeControl,
) -> Result<SoundscapeSnapshot, SoundscapeError> {
    let service = handles::service(app).map_err(SoundscapeError::validation)?;
    let soundscape = service.soundscape();
    match control {
        NativeControl::Pause => soundscape.pause(),
        NativeControl::Stop => soundscape.stop(),
        NativeControl::Resume => soundscape.resume(|| service.background_output_guard()),
    }
}

/// The webview channel that hears soundscape playback changes made outside the webview.
#[derive(Default)]
pub(crate) struct SoundscapeWatch(Mutex<Option<Channel<()>>>);

/// Registers the webview channel told when playback changes outside the webview: a notification
/// control, an audio focus change, or a lost output. A later registration replaces an earlier one.
#[tauri::command]
pub fn music_soundscape_watch(app: tauri::AppHandle, on_change: Channel<()>) {
    if let Ok(mut slot) = app.state::<SoundscapeWatch>().0.lock() {
        *slot = Some(on_change);
    }
}

/// Tells the webview to read soundscape playback again.
fn notify_webview(app: &tauri::AppHandle) {
    let Some(watch) = app.try_state::<SoundscapeWatch>() else {
        return;
    };
    let channel = watch.0.lock().ok().and_then(|slot| slot.clone());
    if let Some(channel) = channel
        && let Err(error) = channel.send(())
    {
        eprintln!("tell the webview about soundscape playback: {error}");
    }
}

/// What the soundscape service reports.
#[derive(serde::Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
enum ServiceEvent {
    /// The listener paused from the notification, or the system took audio focus for good.
    Pause,
    /// The listener resumed from the notification.
    Resume,
    /// The listener stopped from the notification.
    Stop,
    /// Another app took audio focus for a while.
    Suspend,
    /// Audio focus came back after a suspension.
    Unsuspend,
}

/// Connects the engine to the soundscape service. Call once, with the engine of this app.
pub(crate) fn setup(app: &tauri::AppHandle, soundscape: &Soundscape) {
    app.manage(SoundscapeWatch::default());
    let (sender, receiver) = mpsc::channel::<SoundscapeStatus>();
    let forward_app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("ganbaru-soundscape-service".into())
        .spawn(move || forward_statuses(forward_app, receiver));
    if let Err(error) = spawned {
        eprintln!("start soundscape service forwarder: {error}");
        return;
    }
    soundscape.observe_status(Box::new(move |status| {
        let _ = sender.send(status);
    }));
}

/// Gives the service each status it has not shown yet, attaching its control channel first.
fn forward_statuses(app: tauri::AppHandle, receiver: mpsc::Receiver<SoundscapeStatus>) {
    let mut attached = false;
    let mut shown = None;
    let mut heard = None;
    while let Ok(mut status) = receiver.recv() {
        // Only the latest status matters when several arrive together.
        while let Ok(next) = receiver.try_recv() {
            status = next;
        }
        if heard.replace(status).is_some() {
            notify_webview(&app);
        }
        let status = service_status(status);
        if shown == Some(status) {
            continue;
        }
        if !attached {
            match tauri::async_runtime::block_on(attach(&app)) {
                Ok(()) => attached = true,
                Err(error) => eprintln!("attach soundscape service: {error}"),
            }
        }
        match app.mobile_media().update_soundscape(status) {
            Ok(()) => shown = Some(status),
            Err(error) => eprintln!("update soundscape service: {error}"),
        }
    }
}

/// The service state for an engine status: a failed output stops the service like an idle one.
fn service_status(status: SoundscapeStatus) -> MobileSoundscapeStatus {
    match status {
        SoundscapeStatus::Playing => MobileSoundscapeStatus::Playing,
        SoundscapeStatus::Paused => MobileSoundscapeStatus::Paused,
        SoundscapeStatus::Idle | SoundscapeStatus::Error => MobileSoundscapeStatus::Idle,
    }
}

async fn attach(app: &tauri::AppHandle) -> Result<(), String> {
    let handle = app.clone();
    let channel = Channel::new(move |payload| {
        let event: ServiceEvent = payload.deserialize()?;
        let app = handle.clone();
        tauri::async_runtime::spawn(async move { handle_event(&app, event).await });
        Ok(())
    });
    app.mobile_media().attach_soundscape(channel).await
}

async fn handle_event(app: &tauri::AppHandle, event: ServiceEvent) {
    let (control, desired_playing) = match event {
        ServiceEvent::Pause => (NativeControl::Pause, false),
        ServiceEvent::Resume => (NativeControl::Resume, true),
        ServiceEvent::Stop => (NativeControl::Stop, false),
        ServiceEvent::Suspend => {
            if let Some(service) = handles::try_service(app) {
                service.soundscape().pause_with_music();
            }
            return;
        }
        ServiceEvent::Unsuspend => {
            if let Some(service) = handles::try_service(app)
                && let Ok(guard) = service.background_output_guard()
            {
                service.soundscape().resume_with_music(guard);
            }
            return;
        }
    };
    let control_app = app.clone();
    let applied =
        tauri::async_runtime::spawn_blocking(move || apply_native_control(&control_app, control))
            .await;
    match applied {
        Ok(Ok(_)) => {}
        Ok(Err(error)) => {
            eprintln!("soundscape notification control: {error:?}");
            return;
        }
        Err(error) => {
            eprintln!("soundscape notification control: {error}");
            return;
        }
    }
    if let Err(error) = save_choice(app, desired_playing).await {
        eprintln!("save soundscape notification choice: {error}");
    }
    notify_webview(app);
}

/// Saves whether the listener wants the active soundscape playing, as a choice in the app does.
async fn save_choice(app: &tauri::AppHandle, desired_playing: bool) -> Result<(), String> {
    use ganbaru_music_library::{MusicSoundscapeStateWrite, soundscapes};

    let pool = crate::db::connect_vault(app).await?;
    let state = soundscapes::state(&pool)
        .await
        .map_err(|error| error.to_string())?;
    if state.desired_playing == desired_playing && !state.automatic_intent {
        return Ok(());
    }
    let updated_at_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or_default();
    soundscapes::update_state(
        &pool,
        MusicSoundscapeStateWrite {
            active_preset_id: state.active_preset_id,
            desired_playing,
            expected_version: state.version,
            updated_at_ms,
        },
    )
    .await
    .map(|_| ())
    .map_err(|error| error.to_string())
}
