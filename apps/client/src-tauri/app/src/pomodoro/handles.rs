//! The Focus owner of an app handle, for shell code that keeps one. An app that composes no Focus
//! reports no phase, authorizes nothing, and has nothing to pause.

#[cfg(desktop)]
use ganbaru_focus_services::FocusNativeContext;
use ganbaru_focus_services::FocusService;
use ganbaru_pomodoro::{
    CommittedFocusEffect, FocusErrorCode, FocusExecutionError, FocusPhaseActivity,
    FocusPhaseReader, SharedFocusPhases,
};
use std::future::Future;
use std::pin::Pin;
use std::time::Instant;
use tauri::{AppHandle, Manager, Runtime};

/// The Focus owner of this app, or `None` where setup did not compose it.
pub(crate) fn try_service<R: Runtime>(app: &AppHandle<R>) -> Option<&FocusService> {
    app.try_state::<FocusService>()
        .map(|service| service.inner())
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

/// Marks the Calendar projection of Focus stale.
pub(crate) fn invalidate_calendar<R: Runtime>(app: &AppHandle<R>) {
    if let Some(service) = try_service(app) {
        service.invalidate_calendar();
    }
}

/// Drain accepted work and release the cached pool before vault quiescence.
pub(crate) async fn stop_for_vault_replacement<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<(), String> {
    match try_service(app) {
        Some(service) => service.stop_for_vault_replacement().await,
        None => Ok(()),
    }
}

/// Reload only the current authorized vault after the connection/write gates open.
pub(crate) fn resume_after_vault_replacement<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    try_service(app).map_or(Ok(()), FocusService::resume_after_vault_replacement)
}

/// The reader other domains get at composition, before or after the owner itself starts.
pub(crate) fn phases<R: Runtime>(app: &AppHandle<R>) -> SharedFocusPhases {
    std::sync::Arc::new(FocusPhases(app.clone()))
}

struct FocusPhases<R: Runtime>(AppHandle<R>);

impl<R: Runtime> FocusPhaseReader for FocusPhases<R> {
    fn activity(&self) -> Pin<Box<dyn Future<Output = Option<FocusPhaseActivity>> + Send + '_>> {
        Box::pin(async { try_service(&self.0)?.activity().await })
    }

    fn current_effect(&self, wall_ms: i64) -> Result<Option<CommittedFocusEffect>, String> {
        try_service(&self.0).map_or(Ok(None), |service| service.current_effect(wall_ms))
    }

    fn effect_is_current(
        &self,
        effect: &CommittedFocusEffect,
        wall_ms: i64,
    ) -> Result<bool, String> {
        try_service(&self.0).map_or(Ok(false), |service| {
            service.effect_is_current(effect, wall_ms)
        })
    }

    fn presentation_is_current(&self, generation: u64, revision: i64) -> bool {
        presentation_is_current(&self.0, generation, revision)
    }

    fn capture_music_delivery(&self) -> Option<(CommittedFocusEffect, Instant)> {
        try_service(&self.0)?.capture_music_delivery()
    }

    fn music_delivery_is_current(
        &self,
        candidate: &CommittedFocusEffect,
        expires_at: Instant,
    ) -> bool {
        try_service(&self.0)
            .is_some_and(|service| service.music_delivery_is_current(candidate, expires_at))
    }
}
