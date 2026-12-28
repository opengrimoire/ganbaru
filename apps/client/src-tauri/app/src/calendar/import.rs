//! Calendar iCalendar import command adapters and the picked files that wait for import.

use std::sync::{Mutex, PoisonError};

use ganbaru_calendar::ics::{IcsFileImport, IcsSourceKind, ImportedCalendar, import_ics};
use ganbaru_calendar::import::{CalendarBulkImportPayload, CalendarBulkImportSummary};
use tauri::{AppHandle, Runtime, State};

use crate::db::connect_sqlite;

/// One picked iCalendar file.
#[derive(Debug)]
pub struct IcsFile {
    /// The file name without its folder, so an archive entry `personal/work.ics` is `work.ics`.
    pub name: String,
    pub contents: String,
}

/// A picked file as the frontend sees it, which names it by its position.
#[derive(Debug, serde::Serialize)]
pub struct PickedIcsFile {
    name: String,
}

/// The files of the last pick. File contents never cross IPC.
#[derive(Default)]
pub struct PickedIcsFiles(Mutex<Vec<Option<IcsFile>>>);

impl PickedIcsFiles {
    /// Replaces the waiting files and names the new ones.
    pub(crate) fn replace(&self, files: Vec<IcsFile>) -> Vec<PickedIcsFile> {
        let picked = files
            .iter()
            .map(|file| PickedIcsFile {
                name: file.name.clone(),
            })
            .collect();
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) =
            files.into_iter().map(Some).collect();
        picked
    }

    /// Takes one waiting file, so its memory is free after the import.
    fn take(&self, position: usize) -> Result<(IcsFile, IcsSourceKind), String> {
        let mut files = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let source_kind = if files.len() > 1 {
            IcsSourceKind::ArchiveEntry
        } else {
            IcsSourceKind::File
        };
        let file = files
            .get_mut(position)
            .and_then(Option::take)
            .ok_or_else(|| "the picked calendar file is not available".to_string())?;
        Ok((file, source_kind))
    }

    /// Drops every waiting file.
    fn clear(&self) {
        self.replace(Vec::new());
    }
}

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
            file_name: &file.name,
            contents: &file.contents,
            source_kind,
            device_zone: &device_zone,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> IcsFile {
        IcsFile {
            name: name.to_string(),
            contents: String::new(),
        }
    }

    #[test]
    fn a_picked_file_can_be_taken_once_until_the_next_pick() {
        let picked = PickedIcsFiles::default();
        picked.replace(vec![file("one.ics"), file("two.ics")]);
        let (taken, kind) = picked.take(1).unwrap();
        assert_eq!(taken.name, "two.ics");
        assert_eq!(kind, IcsSourceKind::ArchiveEntry);
        assert!(picked.take(1).is_err());
        assert!(picked.take(2).is_err());
        assert_eq!(picked.take(0).unwrap().1, IcsSourceKind::ArchiveEntry);

        picked.replace(vec![file("alone.ics")]);
        assert_eq!(picked.take(0).unwrap().1, IcsSourceKind::File);
        picked.clear();
        assert!(picked.take(0).is_err());
    }
}
