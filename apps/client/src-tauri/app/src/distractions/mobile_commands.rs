//! Android commands around the native Guardian publisher.

use ganbaru_distractions_services::android::NotificationCopy;
use tauri::{AppHandle, Runtime};

/// Update localized notification text without accepting frontend enforcement policy.
#[tauri::command]
pub fn distractions_mobile_update_copy<R: Runtime>(
    app: AppHandle<R>,
    copy: NotificationCopy,
) -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        super::handles::service(&app)?.update_notification_copy(copy)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, copy);
        Err("Guardian is available only on Android".into())
    }
}

/// Read the independent native owner's last accepted, bounded usage projection.
#[tauri::command]
pub fn distractions_mobile_load_usage_projection<R: Runtime>(
    app: AppHandle<R>,
) -> Result<serde_json::Value, String> {
    #[cfg(target_os = "android")]
    {
        super::handles::service(&app)?.usage_projection()
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        Err("Guardian is available only on Android".into())
    }
}
