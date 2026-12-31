//! Commands for in-app updates of the direct Android APK.
//!
//! Builds without the `direct-apk-updates` feature (store builds) and non-Android mobile
//! targets register the same commands, which report the updater as unavailable.

use tauri::{AppHandle, Runtime, ipc::Channel};

#[cfg(all(target_os = "android", feature = "direct-apk-updates"))]
use ganbaru_mobile_updates::{
    InstallOutcome, MobileUpdatesExt, UpdateError, UpdateEvent, UpdateNotice,
};

/// Whether this installation can update itself in the app.
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct MobileUpdateAvailability {
    available: bool,
}

/// Report whether the in-app APK update is available.
#[cfg(all(target_os = "android", feature = "direct-apk-updates"))]
#[tauri::command]
pub async fn mobile_update_availability<R: Runtime>(app: AppHandle<R>) -> MobileUpdateAvailability {
    MobileUpdateAvailability {
        available: app.mobile_updates().available().await,
    }
}

/// Download, verify, and install release `version`, streaming progress to `on_event`.
#[cfg(all(target_os = "android", feature = "direct-apk-updates"))]
#[tauri::command]
pub async fn mobile_update_install<R: Runtime>(
    app: AppHandle<R>,
    version: String,
    on_event: Channel<UpdateEvent>,
) -> Result<InstallOutcome, UpdateError> {
    let installed = app.package_info().version.to_string();
    let result = app
        .mobile_updates()
        .install_release(&installed, &version, move |event| {
            if let Err(error) = on_event.send(event) {
                eprintln!("APK update progress was not delivered: {error}");
            }
        })
        .await;
    if let Err(error) = &result {
        eprintln!("APK update to {version} failed: {error}");
    }
    result
}

/// Post the notification that offers `notice`, or remove it when nothing newer than this build is out.
#[cfg(all(target_os = "android", feature = "direct-apk-updates"))]
#[tauri::command]
pub async fn mobile_update_sync_notice<R: Runtime>(
    app: AppHandle<R>,
    notice: Option<UpdateNotice>,
) -> Result<(), UpdateError> {
    match notice {
        Some(notice) => app.mobile_updates().post_notice(&notice).await,
        None => app.mobile_updates().clear_notice().await,
    }
}

/// Report whether a tap on the update notification opened the app since the last call.
#[cfg(all(target_os = "android", feature = "direct-apk-updates"))]
#[tauri::command]
pub async fn mobile_update_take_notice_tap<R: Runtime>(
    app: AppHandle<R>,
) -> Result<bool, UpdateError> {
    app.mobile_updates().take_notice_tap().await
}

/// Report that this build does not update itself in the app.
#[cfg(not(all(target_os = "android", feature = "direct-apk-updates")))]
#[tauri::command]
pub async fn mobile_update_availability<R: Runtime>(
    _app: AppHandle<R>,
) -> MobileUpdateAvailability {
    MobileUpdateAvailability { available: false }
}

/// The error this build returns for every update request.
#[cfg(not(all(target_os = "android", feature = "direct-apk-updates")))]
#[derive(Debug, serde::Serialize)]
pub struct UnavailableUpdate {
    code: &'static str,
    message: &'static str,
}

/// Refuse the update: this build does not update itself in the app.
#[cfg(not(all(target_os = "android", feature = "direct-apk-updates")))]
#[tauri::command]
pub async fn mobile_update_install<R: Runtime>(
    _app: AppHandle<R>,
    _version: String,
    _on_event: Channel<serde_json::Value>,
) -> Result<(), UnavailableUpdate> {
    Err(UnavailableUpdate {
        code: "unavailable",
        message: "this build does not update itself",
    })
}

/// Ignore the notification: this build never offers a version.
#[cfg(not(all(target_os = "android", feature = "direct-apk-updates")))]
#[tauri::command]
pub async fn mobile_update_sync_notice<R: Runtime>(
    _app: AppHandle<R>,
    _notice: Option<serde_json::Value>,
) {
}

/// Report no tap: this build posts no update notification.
#[cfg(not(all(target_os = "android", feature = "direct-apk-updates")))]
#[tauri::command]
pub async fn mobile_update_take_notice_tap<R: Runtime>(_app: AppHandle<R>) -> bool {
    false
}
