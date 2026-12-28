//! Import of one iCalendar file into the calendar that carries its name.

use serde::Serialize;
use sqlx::SqlitePool;

use crate::calendars::{CalendarRead, find_or_add_imported_calendar};
use crate::import::{CalendarBulkImportPayload, CalendarBulkImportSummary, bulk_import_on};
use crate::recovery;

use super::import_payload::{ImportIds, import_event};
use super::preserve::preserve;
use super::project::project_events;
use super::reader::read_calendars;
use super::warnings::{IcsWarning, WarningLog};
use super::zones::NamedZone;

/// How the user picked a file, which preserved source components record.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IcsSourceKind {
    /// The file was picked alone.
    File,
    /// The file is one of several in an archive.
    ArchiveEntry,
}

impl IcsSourceKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::File => "import-file",
            Self::ArchiveEntry => "import-zip-entry",
        }
    }
}

/// One file to import.
pub struct IcsFileImport {
    /// The file name, which names the calendar and finds it again on the next import.
    pub file_name: String,
    pub contents: String,
    pub source_kind: IcsSourceKind,
    /// The IANA zone of the device, used for times without a zone.
    pub device_zone: String,
}

/// What an import did.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedCalendar {
    /// The target calendar, absent when the file had nothing to import.
    calendar: Option<CalendarRead>,
    summary: Option<CalendarBulkImportSummary>,
    /// Problems found while reading the file.
    file_warnings: Vec<IcsWarning>,
}

/// Import rows of a file, without a target calendar.
pub(super) struct FileRows {
    pub(super) preservation: crate::import::CalendarImportPreservation,
    pub(super) events: Vec<crate::import::CalendarImportEvent>,
}

/// Reads a file into import rows. A refused file has no rows and one warning.
pub(super) fn read_file(
    file: &IcsFileImport,
    ids: &mut ImportIds,
) -> Result<(Option<FileRows>, Vec<IcsWarning>), String> {
    let calendars = match read_calendars(&file.contents) {
        Ok(calendars) => calendars,
        Err(warning) => return Ok((None, vec![warning])),
    };
    let device_zone = NamedZone::find(&file.device_zone)
        .ok_or_else(|| format!("unknown device time zone: {}", file.device_zone))?;
    let mut warnings = WarningLog::default();
    let events = project_events(&calendars, &device_zone, &mut warnings)?;
    let warnings = warnings.into_entries();
    let diagnostics: Vec<String> = warnings.iter().map(ToString::to_string).collect();
    let preservation = preserve(
        &calendars,
        &file.contents,
        &diagnostics,
        &file.file_name,
        file.source_kind.as_str(),
        ids,
    );
    let events = events
        .into_iter()
        .map(|event| import_event(event, &preservation, &device_zone.zone, ids))
        .collect::<Result<_, _>>()?;
    Ok((
        Some(FileRows {
            preservation,
            events,
        }),
        warnings,
    ))
}

/// Imports a file into the calendar with its name, which is created when missing, in one transaction.
///
/// A file that cannot be read changes nothing and returns its warning. The file is read on a blocking
/// worker while no pool connection is held, so a slow file does not delay other database work.
pub async fn import_ics(
    pool: &SqlitePool,
    file: IcsFileImport,
) -> Result<ImportedCalendar, String> {
    let seed = {
        let mut conn = pool.acquire().await.map_err(|e| format!("acquire: {e}"))?;
        recovery::new_id(&mut conn).await?
    };
    let (rows, file_warnings, file_name, mut ids) = tokio::task::spawn_blocking(move || {
        let mut ids = ImportIds::new(seed);
        let (rows, warnings) = read_file(&file, &mut ids)?;
        Ok::<_, String>((rows, warnings, file.file_name, ids))
    })
    .await
    .map_err(|error| format!("read Calendar import worker: {error}"))??;
    let Some(rows) = rows else {
        return Ok(ImportedCalendar {
            calendar: None,
            summary: None,
            file_warnings,
        });
    };
    let mut tx = pool.begin().await.map_err(|e| format!("begin: {e}"))?;
    let now = recovery::now(&mut tx).await?;
    let calendar = find_or_add_imported_calendar(&mut tx, &file_name, ids.next(), &now).await?;
    let payload = CalendarBulkImportPayload {
        target_calendar_id: calendar.id().to_string(),
        now,
        preservation: Some(rows.preservation),
        events: rows.events,
    };
    let summary = bulk_import_on(&mut tx, payload).await?;
    tx.commit().await.map_err(|e| format!("commit: {e}"))?;
    Ok(ImportedCalendar {
        calendar: Some(calendar),
        summary: Some(summary),
        file_warnings,
    })
}
