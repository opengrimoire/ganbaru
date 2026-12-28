//! The Focus owner of an app handle, for shell code that keeps one. An app that composes no Focus
//! reports no phase, authorizes nothing, and has nothing to pause.

#[cfg(desktop)]
use ganbaru_focus_services::FocusNativeContext;
use ganbaru_focus_services::FocusService;
#[cfg(desktop)]
use ganbaru_pomodoro::FocusPhaseReader;
use ganbaru_pomodoro::{FocusErrorCode, FocusExecutionError};
use tauri::{AppHandle, Runtime};

/// The Focus owner of this app, or `None` where setup did not compose it.
pub(crate) fn try_service<R: Runtime>(app: &AppHandle<R>) -> Option<&FocusService> {
    crate::runtime::try_host(app)?.focus()
}

/// The Focus owner of this app.
pub(crate) fn service<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<&FocusService, FocusExecutionError> {
    try_service(app).ok_or_else(|| FocusExecutionError {
        code: FocusErrorCode::Unavailable,
        message: "Native Focus owner is not initialized".to_owned(),
        current_revision: None,
    })
}

/// Final presentation consumers use this around irreversible native effects.
#[cfg(desktop)]
pub(crate) fn presentation_is_current<R: Runtime>(
    app: &AppHandle<R>,
    generation: u64,
    revision: i64,
) -> bool {
    try_service(app).is_some_and(|service| service.presentation_is_current(generation, revision))
}

/// Whether an open overlay still shows the accepted phase of `context`.
#[cfg(desktop)]
pub(crate) fn overlay_context_is_current<R: Runtime>(
    app: &AppHandle<R>,
    context: &FocusNativeContext,
) -> bool {
    try_service(app).is_some_and(|service| service.overlay_context_is_current(context))
}

/// Capture the displayed native revision before creating a control or notification.
#[cfg(desktop)]
pub(crate) fn capture_native_context<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<FocusNativeContext, String> {
    try_service(app)
        .ok_or("Native Focus owner is unavailable")?
        .capture_native_context()
}

/// Sends a native button action with the context it was displayed in.
#[cfg(desktop)]
pub(crate) fn native_control_in_context<R: Runtime>(
    app: &AppHandle<R>,
    intent: ganbaru_pomodoro::FocusIntent,
    context: FocusNativeContext,
) -> Result<(), String> {
    try_service(app)
        .ok_or("Native Focus owner is unavailable")?
        .native_control(intent, context)
}

/// End the presentation streams of a native window that closed.
#[cfg(desktop)]
pub(crate) fn release_window_subscriptions<R: Runtime>(app: &AppHandle<R>, window_label: &str) {
    if let Some(service) = try_service(app) {
        service.release_window_subscriptions(window_label);
    }
}
