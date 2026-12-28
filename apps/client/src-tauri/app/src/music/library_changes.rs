//! Library rows Music changed outside a command the frontend sent, so open views reload.

use tauri::{AppHandle, Manager, Runtime};

/// The registered listener, as managed state. It receives the name of the changed table.
struct Listener(Box<dyn Fn(&'static str) + Send + Sync>);

/// Registers the listener. Runs during setup, before a session starts.
pub(crate) fn register<R: Runtime>(
    app: &AppHandle<R>,
    listener: impl Fn(&'static str) + Send + Sync + 'static,
) {
    app.manage(Listener(Box::new(listener)));
}

/// Reports that rows of `table` changed.
pub(super) fn publish<R: Runtime>(app: &AppHandle<R>, table: &'static str) {
    if let Some(listener) = app.try_state::<Listener>() {
        (listener.0)(table);
    }
}
