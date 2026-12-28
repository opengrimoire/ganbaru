//! Calendar iCalendar export command adapter.

use ganbaru_calendar::ics::export_ics;
use tauri::AppHandle;

use crate::db::connect_sqlite;

/// The outcome of one export.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarExportResult {
    /// False when the user cancels the save dialog.
    saved: bool,
    /// The calendar holds imports with different `METHOD` values, so the file says `PUBLISH`.
    mixed_methods: bool,
}

/// Writes one calendar to an `.ics` file that the user picks. File contents never cross IPC.
#[tauri::command]
pub async fn calendar_export_ics(
    app: AppHandle,
    db_url: String,
    calendar_id: String,
    default_name: String,
    device_zone: String,
) -> Result<CalendarExportResult, String> {
    let pool = connect_sqlite(app.clone(), db_url).await?;
    let export = export_ics(&pool, calendar_id, &device_zone).await?;
    let saved = crate::vault::save_ics_export(app, default_name, export.text).await?;
    Ok(CalendarExportResult {
        saved,
        mixed_methods: export.mixed_methods,
    })
}
