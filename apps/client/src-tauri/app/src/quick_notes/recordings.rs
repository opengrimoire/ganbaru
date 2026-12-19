//! Quick note voice recording commands. The webview records and measures the audio; these
//! commands store the bytes in the active vault and read them back verified. Recordings move as
//! raw IPC bytes on desktop and as base64 text on Android, like images.

use ganbaru_quick_notes::recordings::{self, MAX_RECORDING_BYTES};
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
    let vault_root = vault::active_writable_vault_path(&app)?;
    blocking(move || recordings::import_recording(&vault_root, &bytes)).await
}

/// Reads a verified recording file of the active vault as raw bytes.
#[tauri::command]
pub async fn quick_notes_read_recording<R: Runtime>(
    app: AppHandle<R>,
    file: QuickNoteRecordingFile,
) -> Result<Response, QuickNoteRecordingError> {
    let vault_root = vault::active_vault_path(&app)?;
    let bytes = blocking(move || recordings::read_recording(&vault_root, &file)).await?;
    Ok(Response::new(bytes))
}

/// Runs file work off the async executor.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, QuickNoteRecordingError> + Send + 'static,
) -> Result<T, QuickNoteRecordingError> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| {
            QuickNoteRecordingError::Failed(format!("recording task failed: {error}"))
        })?
}
