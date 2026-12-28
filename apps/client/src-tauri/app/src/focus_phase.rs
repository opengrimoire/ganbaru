//! The Focus phase reader of this process, for the domains that follow Focus.

use ganbaru_pomodoro::{NoFocusPhases, SharedFocusPhases};
use std::sync::Arc;
use tauri::{AppHandle, Manager, Runtime};

/// The reader the composition root registered. A host that composes no Focus gets one that reports
/// no phase and authorizes nothing.
pub(crate) fn of<R: Runtime>(app: &AppHandle<R>) -> SharedFocusPhases {
    app.try_state::<SharedFocusPhases>().map_or_else(
        || Arc::new(NoFocusPhases) as SharedFocusPhases,
        |phases| Arc::clone(&phases),
    )
}
