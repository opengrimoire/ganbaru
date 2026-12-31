//! Quick note voice recording commands. The webview records and measures the audio; these
//! commands store the bytes in the active vault and read them back verified. Recordings move as
//! raw IPC bytes on desktop and as base64 text on Android, like images.

use ganbaru_quick_notes::recordings::MAX_RECORDING_BYTES;
use ganbaru_quick_notes::vault_files;
use ganbaru_quick_notes::{
    QuickNoteRecordingError, QuickNoteRecordingFile, QuickNoteTranscriptWord,
};
use tauri::ipc::{Request, Response};
use tauri::{AppHandle, Runtime};

use super::request_body::{self, BodyError};
use crate::db::connect_sqlite;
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

/// Returns the words this device recognized in a recording, or `None` before it did.
#[tauri::command]
pub async fn quick_notes_recording_transcript<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    sha256: String,
) -> Result<Option<Vec<QuickNoteTranscriptWord>>, String> {
    let pool = connect_sqlite(app, db_url).await?;
    ganbaru_quick_notes::load_transcript_from_pool(&pool, &sha256).await
}

/// Keeps the words this device recognized in a recording.
#[tauri::command]
pub async fn quick_notes_save_recording_transcript<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    sha256: String,
    words: Vec<QuickNoteTranscriptWord>,
) -> Result<(), String> {
    let pool = connect_sqlite(app, db_url).await?;
    ganbaru_quick_notes::save_transcript_from_pool(&pool, &sha256, &words).await
}
