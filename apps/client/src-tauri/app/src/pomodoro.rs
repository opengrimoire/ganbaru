//! Native Focus commands and canonical history reads. WebViews cannot write execution.

use crate::db::connect_sqlite;
use ganbaru_focus_services::FocusService;
use ganbaru_focus_services::device_activity::{self, FocusOtherDeviceActivity};
use ganbaru_pomodoro::PomodoroSegmentRead;
use tauri::{AppHandle, Runtime};

pub(crate) mod commands;
pub(crate) mod handles;
#[cfg(desktop)]
pub(crate) mod overlay;
#[cfg(desktop)]
pub(crate) use ganbaru_focus_services::FocusNativeContext;
#[cfg(desktop)]
pub(crate) use handles::{capture_native_context, native_control_in_context};

/// Read what other enrolled devices are focusing on: their fresh running or paused activity rows,
/// newest first. Expired rows never count as focusing. The row of the run that this device asked to
/// change carries the state of that request.
#[tauri::command]
pub async fn focus_device_activity<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
) -> Result<Vec<FocusOtherDeviceActivity>, String> {
    let devices = crate::vault::devices::read(&app)?;
    let local_device_id = crate::vault::devices::stable_device_id(&app)?;
    let now_ms = i64::try_from(ganbaru_sync_replica::now_ms()?)
        .map_err(|_| "The device clock is outside the Focus activity range".to_owned())?;
    let control = handles::try_service(&app)
        .map(FocusService::outgoing_control)
        .unwrap_or_default();
    let pool = connect_sqlite(app, db_url).await?;
    device_activity::other_device_activity(&pool, &local_device_id, now_ms, &devices, &control)
        .await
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
