//! The Tauri commands of the native Focus owner.

use super::handles::service;
use ganbaru_focus_services::{
    DismissUndoRequest, FocusCommandResult, FocusNotice, FocusProjection, FocusRequest,
    NotificationCopy, RemoteControlRequest,
};
#[cfg(desktop)]
use ganbaru_focus_services::{IdleOverlayScope, IdleWarningWindow};
use ganbaru_peers::SyncServices;
use ganbaru_pomodoro::FocusExecutionError;
use tauri::{State, ipc::Channel};

/// Executes one Focus command.
#[tauri::command]
pub(crate) async fn focus_command(
    app: tauri::AppHandle,
    request: FocusRequest,
) -> Result<FocusCommandResult, FocusExecutionError> {
    service(&app)?.command(request).await
}

/// Reads the current native projection.
/// Asks another device to change the run it executes, and runs a sync pass so the request leaves at
/// once.
#[tauri::command]
pub(crate) async fn focus_request_remote_control(
    app: tauri::AppHandle,
    peers: State<'_, SyncServices>,
    request: RemoteControlRequest,
) -> Result<(), FocusExecutionError> {
    service(&app)?.request_remote_control(request).await?;
    ganbaru_peers::sync::controls::sync_now(&peers);
    Ok(())
}

#[tauri::command]
pub(crate) async fn focus_snapshot(
    app: tauri::AppHandle,
) -> Result<FocusProjection, FocusExecutionError> {
    service(&app)?.snapshot().await
}

/// The native overlay and its main-window fallback can report a painted warning.
#[cfg(desktop)]
#[tauri::command]
pub(crate) async fn focus_idle_overlay_visible(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    scope: IdleOverlayScope,
) -> Result<(), FocusExecutionError> {
    let warning = match window.label() {
        super::overlay::POMODORO_OVERLAY_MAIN_LABEL => Some(IdleWarningWindow::Overlay),
        "main" => Some(IdleWarningWindow::MainFallback),
        _ => None,
    };
    service(&app)?.idle_overlay_visible(scope, warning).await
}

/// Frontend localization supplies copy only; the native owner supplies phase state.
#[tauri::command]
pub(crate) async fn focus_notification_copy(
    app: tauri::AppHandle,
    copy: NotificationCopy,
) -> Result<(), FocusExecutionError> {
    service(&app)?.configure_notification_copy(copy).await
}

/// Bind presentation to the invoking native window rather than caller input.
#[tauri::command]
pub(crate) async fn focus_subscribe(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    subscription_id: String,
    channel: Channel<FocusNotice>,
) -> Result<(), FocusExecutionError> {
    let sink = Box::new(move |notice| channel.send(notice).map_err(|error| error.to_string()));
    service(&app)?
        .subscribe(subscription_id, window.label().into(), sink)
        .await
}

/// Renew one bounded stream and read the current native projection.
#[tauri::command]
pub(crate) async fn focus_renew_subscription(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    subscription_id: String,
) -> Result<FocusProjection, FocusExecutionError> {
    service(&app)?
        .renew_subscription(subscription_id, window.label().into())
        .await
}

/// A window can release only its own presentation stream.
#[tauri::command]
pub(crate) async fn focus_unsubscribe(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    subscription_id: String,
) -> Result<(), FocusExecutionError> {
    service(&app)?
        .unsubscribe(subscription_id, window.label().into())
        .await
}

/// Dismiss only the named process-local opportunity; a delayed older toast
/// cannot discard a newer deletion or mutate durable data.
#[tauri::command]
pub(crate) async fn calendar_dismiss_delete_undo(
    app: tauri::AppHandle,
    request: DismissUndoRequest,
) -> Result<(), String> {
    service(&app)
        .map_err(|error| error.message)?
        .dismiss_delete_undo(request)
        .await
}
