//! Platform composition roots that register plugins, managed state, and command handlers.

#[cfg(target_os = "android")]
mod android_keystore;
#[cfg(target_os = "android")]
mod android_sync;
#[cfg(desktop)]
mod desktop;
// Desktop test builds also compile the mobile root so its handler paths stay type-checked.
#[cfg(any(mobile, all(test, desktop)))]
#[cfg_attr(not(mobile), allow(dead_code))]
mod mobile;

#[cfg(desktop)]
mod chat_host;
#[cfg(not(target_os = "ios"))]
mod distractions_host;
mod focus_host;
#[cfg(not(target_os = "ios"))]
mod music_host;
pub(crate) mod peers_host;
mod platform;

use ganbaru_host::Host;
use tauri::{AppHandle, Manager, Runtime};

#[cfg(desktop)]
pub(crate) use desktop::quit_app;
#[cfg(desktop)]
pub use desktop::run;
#[cfg(mobile)]
pub use mobile::run;

/// The services of this app, or `None` before setup built them.
pub(crate) fn try_host<R: Runtime>(app: &AppHandle<R>) -> Option<&Host> {
    app.try_state::<Host>().map(|host| host.inner())
}

/// The services of this app.
///
/// # Errors
///
/// Fails before setup built them.
pub(crate) fn host<R: Runtime>(app: &AppHandle<R>) -> Result<&Host, String> {
    try_host(app).ok_or_else(|| "the vault is still starting; retry in a moment".to_string())
}

#[cfg(test)]
mod tests;
