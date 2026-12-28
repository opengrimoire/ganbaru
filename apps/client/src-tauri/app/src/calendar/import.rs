//! Calendar iCalendar import command adapters.

use ganbaru_calendar::ics::{IcsFileImport, ImportedCalendar, PickedIcsFiles, import_ics};
use ganbaru_calendar::import::{CalendarBulkImportPayload, CalendarBulkImportSummary};
use tauri::{AppHandle, Runtime, State};

use crate::db::connect_sqlite;

/// Imports one file of the last pick into the calendar that carries its name.
///
/// An import stops at its first failure, so a failure drops the files that still wait.
#[tauri::command]
pub async fn calendar_import_picked_ics<R: Runtime>(
    app: AppHandle<R>,
    picked: State<'_, PickedIcsFiles>,
    db_url: String,
    position: usize,
    device_zone: String,
) -> Result<ImportedCalendar, String> {
    let (file, source_kind) = picked.take(position)?;
    let import = async {
        let pool = connect_sqlite(app, db_url).await?;
        let file = IcsFileImport {
            file_name: file.name,
            contents: file.contents,
            source_kind,
            device_zone,
        };
        import_ics(&pool, file).await
    };
    import.await.inspect_err(|_| picked.clear())
}

/// Validates and imports prepared events into their target calendar in one transaction.
#[tauri::command]
pub async fn calendar_bulk_import<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    payload: CalendarBulkImportPayload,
) -> Result<CalendarBulkImportSummary, String> {
    let pool = connect_sqlite(app, db_url).await?;
    ganbaru_calendar::import::bulk_import(&pool, payload).await
}
