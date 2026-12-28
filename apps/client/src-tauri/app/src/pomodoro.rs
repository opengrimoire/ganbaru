//! Native Focus commands and canonical history reads. WebViews cannot write execution.

use crate::db::connect_sqlite;
use ganbaru_focus_services::device_activity::{self, FocusOtherDeviceActivity};
pub use ganbaru_pomodoro::*;
use tauri::{AppHandle, Runtime};

pub(crate) mod commands;
pub(crate) mod handles;
#[cfg(desktop)]
pub(crate) mod overlay;
#[cfg(desktop)]
pub(crate) use ganbaru_focus_services::FocusNativeContext;
#[cfg(desktop)]
pub(crate) use handles::{capture_native_context, native_control_in_context};
pub(crate) use handles::{
    invalidate_calendar, resume_after_vault_replacement, stop_for_vault_replacement,
};

/// Read what other enrolled devices are focusing on: their fresh running or paused activity rows,
/// newest first. Expired rows never count as focusing.
#[tauri::command]
pub async fn focus_device_activity<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
) -> Result<Vec<FocusOtherDeviceActivity>, String> {
    let devices = crate::vault::devices::read(&app)?;
    let local_device_id = crate::vault::devices::stable_device_id(&app)?;
    let now_ms = i64::try_from(ganbaru_sync_replica::now_ms()?)
        .map_err(|_| "The device clock is outside the Focus activity range".to_owned())?;
    let pool = connect_sqlite(app, db_url).await?;
    device_activity::other_device_activity(&pool, &local_device_id, now_ms, &devices).await
}

/// Read canonical execution history, resolving current occurrence aliases for the Calendar rail.
#[tauri::command]
pub async fn pomodoro_load_segments_for_events<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    event_ids: Vec<String>,
) -> Result<Vec<PomodoroSegmentRead>, String> {
    ganbaru_pomodoro::pomodoro_load_segments_for_events(
        connect_sqlite(app, db_url).await?,
        event_ids,
    )
    .await
}
