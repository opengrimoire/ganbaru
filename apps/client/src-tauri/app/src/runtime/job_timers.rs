//! The timers that run due work of the active vault: expired Quick notes trash on every platform,
//! and Chat scheduled messages and Notes project history on desktop.
//!
//! The timers wait until the webview has painted its first content, so they never compete with
//! the first window.

use crate::quick_notes::trash_purge;
use ganbaru_vault::job_timer::JobTimer;
use tauri::{AppHandle, Runtime};

/// How long the exit waits for running passes and the last Notes history flush.
#[cfg(desktop)]
const EXIT_LIMIT: std::time::Duration = std::time::Duration::from_secs(5);

/// Registers the timers. None runs a pass before [`start`].
pub(super) fn register(app: &AppHandle) {
    trash_purge::register(app);
    #[cfg(desktop)]
    crate::notes::history_timer::register(app);
}

/// The registered timers. A host without a domain has none for it.
fn timers<R: Runtime>(app: &AppHandle<R>) -> Vec<JobTimer> {
    let mut timers = Vec::new();
    timers.extend(trash_purge::timer(app));
    #[cfg(desktop)]
    {
        timers.extend(crate::notes::history_timer::timer(app));
        timers.extend(
            crate::chat::handles::try_store(app).map(|store| store.scheduled_dispatch().clone()),
        );
    }
    timers
}

/// Starts every timer with a pass. Another call, as after a page reload, runs one more pass.
pub(super) fn start<R: Runtime>(app: &AppHandle<R>) {
    for timer in timers(app) {
        timer.start();
    }
}

/// Runs a pass of every timer now, for a return to the app after a time in which the machine may
/// have slept or the clock may have moved.
#[cfg(desktop)]
pub(super) fn wake<R: Runtime>(app: &AppHandle<R>) {
    for timer in timers(app) {
        timer.wake();
    }
}

/// Holds every timer for a vault transition and waits until no pass runs.
pub(super) async fn pause<R: Runtime>(app: &AppHandle<R>) {
    for timer in timers(app) {
        timer.pause().await;
    }
}

/// Lets every timer run again with a pass for the vault that is active now.
pub(super) fn resume<R: Runtime>(app: &AppHandle<R>) {
    for timer in timers(app) {
        timer.resume();
    }
}

/// Holds every timer while the app is in the background.
#[cfg(target_os = "android")]
pub(super) fn enter_background<R: Runtime>(app: &AppHandle<R>) {
    for timer in timers(app) {
        timer.enter_background();
    }
}

/// Ends the hold of [`enter_background`]. Work that became due in the meantime runs now.
#[cfg(target_os = "android")]
pub(super) fn enter_foreground<R: Runtime>(app: &AppHandle<R>) {
    for timer in timers(app) {
        timer.enter_foreground();
    }
}

/// Ends every timer before the app exits and writes the Notes history that is due.
#[cfg(desktop)]
pub(super) async fn finish<R: Runtime>(app: &AppHandle<R>) {
    let finished = tokio::time::timeout(EXIT_LIMIT, async {
        if let Some(store) = crate::chat::handles::try_store(app) {
            store.scheduled_dispatch().stop().await;
        }
        if let Some(timer) = trash_purge::timer(app) {
            timer.stop().await;
        }
        crate::notes::history_timer::finish(app).await
    })
    .await;
    match finished {
        Ok(Ok(())) => {}
        Ok(Err(error)) => eprintln!("Notes project history exit flush failed: {error}"),
        Err(_) => eprintln!("Timed work did not finish before the exit"),
    }
}

/// Starts the timers once the mobile shell shows its content.
#[cfg(mobile)]
#[tauri::command]
pub(super) fn start_job_timers(app: AppHandle) {
    start(&app);
}
