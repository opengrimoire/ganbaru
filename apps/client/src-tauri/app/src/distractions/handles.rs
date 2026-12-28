//! The distraction owner of an app handle, for shell code that keeps one. An app that composes no
//! owner has nothing to pause and enforces nothing.

use ganbaru_distractions_services::rule_store;
use ganbaru_distractions_services::service::DistractionsService;
#[cfg(desktop)]
use ganbaru_distractions_services::usage_totals;
use tauri::{AppHandle, Manager, Runtime};

/// The distraction owner of this app, or `None` where setup did not compose it.
pub(crate) fn try_service<R: Runtime>(app: &AppHandle<R>) -> Option<&DistractionsService> {
    app.try_state::<DistractionsService>()
        .map(|service| service.inner())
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

/// Drops and republishes what enforcement read from the rules after a local edit.
pub(crate) fn after_rules_changed<R: Runtime>(app: &AppHandle<R>) {
    rule_store::after_rules_changed(try_service(app));
}

/// Applies synced changes of the rule tables to enforcement.
pub(crate) fn on_sync_changes<R: Runtime>(app: &AppHandle<R>, changed: &[String]) {
    rule_store::on_sync_changes(try_service(app), changed);
}

/// Drains the owner before a vault transition.
#[cfg(any(desktop, target_os = "android"))]
pub(crate) async fn stop_for_vault_replacement<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<(), String> {
    match try_service(app) {
        Some(service) => service.stop_for_vault_replacement().await,
        None => Ok(()),
    }
}

/// Starts the owner again after a vault transition.
#[cfg(any(desktop, target_os = "android"))]
pub(crate) fn resume_after_vault_replacement<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    try_service(app).map_or(Ok(()), DistractionsService::resume_after_vault_replacement)
}

/// Moves the native samples and block events of this device into the active vault.
#[cfg(desktop)]
pub(crate) async fn flush_active_vault<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    usage_totals::flush_active_vault(&crate::vault::access(app)?).await
}

/// Ends enforcement and deletes the files that authorize browser and app closes. Startup runs it
/// before the owner is composed, so the files of an earlier process never authorize a close.
#[cfg(desktop)]
pub(crate) fn clear_distractions_enforcement_state<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<(), String> {
    match try_service(app) {
        Some(service) => service.stop_and_clear(),
        None => {
            let config_dir = app
                .path()
                .app_config_dir()
                .map_err(|error| format!("find app config dir: {error}"))?;
            ganbaru_distractions_services::state_files::clear_enforcement_state(&config_dir)
        }
    }
}
