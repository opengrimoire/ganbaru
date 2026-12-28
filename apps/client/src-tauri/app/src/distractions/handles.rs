//! The distraction owner of an app handle, for shell code that keeps one. An app that composes no
//! owner has nothing to pause and enforces nothing.

use ganbaru_distractions_services::service::DistractionsService;
use tauri::{AppHandle, Runtime};

/// The distraction owner of this app, or `None` where setup did not compose it.
pub(crate) fn try_service<R: Runtime>(app: &AppHandle<R>) -> Option<&DistractionsService> {
    crate::runtime::try_host(app)?.distractions()
}

/// The distraction owner of this app.
#[cfg(any(desktop, target_os = "android"))]
pub(crate) fn service<R: Runtime>(app: &AppHandle<R>) -> Result<&DistractionsService, String> {
    #[cfg(desktop)]
    let unavailable = "native Distractions runtime is unavailable";
    #[cfg(target_os = "android")]
    let unavailable = "native Guardian publisher is unavailable";
    try_service(app).ok_or_else(|| unavailable.to_owned())
}
