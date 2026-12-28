//! Quick note voice recording commands. The webview records and measures the audio; these
//! commands store the bytes in the active vault and read them back verified. Recordings move as
//! raw IPC bytes on desktop and as base64 text on Android, like images.

use ganbaru_quick_notes::recordings::MAX_RECORDING_BYTES;
use ganbaru_quick_notes::vault_files;
use ganbaru_quick_notes::{QuickNoteRecordingError, QuickNoteRecordingFile};
use tauri::ipc::{Request, Response};
use tauri::{AppHandle, Runtime};

use super::request_body::{self, BodyError};
use crate::vault;

/// Stores recorded audio in the active vault and returns the file a note references once the
/// webview adds the length it measured.
///
/// Desktop sends the bytes as the raw request body. Android sends `{ "base64": "..." }`.
#[tauri::command]
pub async fn quick_notes_import_recording<R: Runtime>(
    app: AppHandle<R>,
    request: Request<'_>,
) -> Result<QuickNoteRecordingFile, QuickNoteRecordingError> {
    let bytes =
        request_body::request_bytes(request.body(), MAX_RECORDING_BYTES).map_err(|error| {
            match error {
                BodyError::Missing => {
                    QuickNoteRecordingError::Failed("recording import has no bytes".into())
                }
                BodyError::TooLarge => QuickNoteRecordingError::TooLarge,
                BodyError::Malformed => QuickNoteRecordingError::Unsupported,
            }
        })?;
    let vault = vault::access(&app)?;
    vault_files::store_recording(vault.runtime(), vault.writable_vault_path()?, bytes).await
}

/// Reads a verified recording file of the active vault as raw bytes.
#[tauri::command]
pub async fn quick_notes_read_recording<R: Runtime>(
    app: AppHandle<R>,
    file: QuickNoteRecordingFile,
) -> Result<Response, QuickNoteRecordingError> {
    let vault = vault::access(&app)?;
    let bytes = vault_files::read_recording(vault.runtime(), vault.vault_path()?, file).await?;
    Ok(Response::new(bytes))
}
