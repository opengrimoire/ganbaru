//! Desktop commands that read what the distraction owner and this device report.

use super::handles;
use ganbaru_distractions_services::catalog::{self, DesktopAppListRequest};
use ganbaru_distractions_services::limits_read::UsageProjection;
use ganbaru_distractions_services::{
    DistractionsDesktopAppCandidate, DistractionsExtensionStatus, state_files,
};
use tauri::{AppHandle, Runtime};

/// Reads when the browser extension last connected.
#[tauri::command]
pub async fn distractions_extension_status<R: Runtime>(
    app: AppHandle<R>,
    fresh_after: Option<String>,
) -> Result<DistractionsExtensionStatus, String> {
    state_files::extension_status(&crate::vault::access(&app)?, fresh_after.as_deref()).await
}

/// Read the owner's last accepted projection without scheduling observation or enforcement work.
#[tauri::command]
pub fn distractions_load_usage_projection<R: Runtime>(
    app: AppHandle<R>,
) -> Result<UsageProjection, String> {
    handles::service(&app)?.usage_projection()
}

/// Lists the installed desktop apps a person can block. A newer request empties an older one.
#[tauri::command]
pub async fn distractions_list_desktop_apps() -> Result<Vec<DistractionsDesktopAppCandidate>, String>
{
    let request = DesktopAppListRequest::begin();
    tauri::async_runtime::spawn_blocking(move || catalog::list_desktop_apps(request))
        .await
        .map_err(|error| format!("desktop app worker failed: {error}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn command_adapters_are_registered_at_their_defining_modules() {
        let handlers = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/runtime/desktop.rs"
        ));
        for command in [
            "distractions::extension_install::distractions_install_browser_extension",
            "distractions::extension_install::distractions_reveal_browser_extension",
            "distractions::commands::distractions_extension_status",
            "distractions::commands::distractions_load_usage_projection",
        ] {
            assert!(handlers.contains(command), "missing handler {command}");
        }
        for removed in [
            "distractions_close_desktop_app",
            "distractions_close_current_foreground_desktop_app",
            "distractions_list_blocked_desktop_app_matches",
            "distractions_record_usage_samples",
            "distractions_record_usage_sample",
            "distractions_list_usage_samples",
            "distractions_record_desktop_block_event",
        ] {
            assert!(
                !handlers.contains(removed),
                "frontend execution handler remains: {removed}"
            );
        }
        assert!(handlers.contains("distractions_host::compose(app.handle())"));
    }
}
