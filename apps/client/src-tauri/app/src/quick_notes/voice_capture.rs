//! Native voice capture for Quick note recordings on Linux. WebKitGTK's media recorder writes
//! empty files on common distributions, so the app records the chosen microphone through
//! GStreamer and stores the Ogg Opus bytes in the active vault like a webview recording.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use ganbaru_quick_notes::recordings::{self, MAX_RECORDING_BYTES};
use ganbaru_quick_notes::{QuickNoteRecordingError, QuickNoteRecordingFile};
use ganbaru_voice_capture::{CaptureError, CaptureEvent, EventSink, VoiceCapture, VoiceInput};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Runtime, State};

use crate::vault;

/// Voice capture outcomes the recorder dialog tells apart.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "code", content = "message", rename_all = "snake_case")]
pub enum VoiceCaptureError {
    /// GStreamer or an element capture needs is missing.
    Unavailable(String),
    /// The audio server lists no microphone.
    NoMicrophone,
    /// The recording reached the size limit.
    TooLarge,
    /// No capture with this session is running.
    NotRecording,
    Failed(String),
}

impl From<CaptureError> for VoiceCaptureError {
    fn from(error: CaptureError) -> Self {
        match error {
            CaptureError::Unavailable(detail) => Self::Unavailable(detail),
            CaptureError::NoMicrophone => Self::NoMicrophone,
            CaptureError::TooLarge => Self::TooLarge,
            CaptureError::Failed(detail) => Self::Failed(detail),
        }
    }
}

impl From<QuickNoteRecordingError> for VoiceCaptureError {
    fn from(error: QuickNoteRecordingError) -> Self {
        match error {
            QuickNoteRecordingError::TooLarge => Self::TooLarge,
            QuickNoteRecordingError::Failed(detail) => Self::Failed(detail),
            other => Self::Failed(format!("{other:?}")),
        }
    }
}

impl From<String> for VoiceCaptureError {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

/// The capture that is running, under the session id the webview addresses it by.
struct ActiveCapture {
    session: u64,
    capture: VoiceCapture,
}

/// The one capture the app runs at a time. Starting another stops the previous one.
#[derive(Default)]
pub struct VoiceCaptureState {
    next_session: AtomicU64,
    active: Mutex<Option<ActiveCapture>>,
}

impl VoiceCaptureState {
    fn replace(&self, next: Option<ActiveCapture>) -> Option<ActiveCapture> {
        std::mem::replace(
            &mut *self.active.lock().unwrap_or_else(PoisonError::into_inner),
            next,
        )
    }

    fn take(&self, session: u64) -> Option<VoiceCapture> {
        let mut active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        if active
            .as_ref()
            .is_some_and(|current| current.session == session)
        {
            active.take().map(|current| current.capture)
        } else {
            None
        }
    }
}

/// A capture that started, and the microphone it records.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceCaptureStarted {
    session: u64,
    input: Option<VoiceInput>,
}

/// Lists the microphones the audio server offers, the default first.
#[tauri::command]
pub async fn quick_notes_recording_inputs() -> Result<Vec<VoiceInput>, VoiceCaptureError> {
    blocking(|| ganbaru_voice_capture::list_inputs().map_err(VoiceCaptureError::from)).await
}

/// Starts recording `input_id`, or the default microphone when it is gone or not given, and
/// streams level events to `on_event` until the capture finishes or is cancelled.
#[tauri::command]
pub async fn quick_notes_recording_start<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, VoiceCaptureState>,
    input_id: Option<String>,
    on_event: Channel<CaptureEvent>,
) -> Result<VoiceCaptureStarted, VoiceCaptureError> {
    vault::active_writable_vault_path(&app)?;
    if let Some(previous) = state.replace(None) {
        blocking(move || {
            previous.capture.cancel();
            Ok(())
        })
        .await?;
    }
    let events: EventSink = Arc::new(move |event| {
        // A closed channel means the dialog went away; cancel or the next start stops capture.
        let _ = on_event.send(event);
    });
    let capture = blocking(move || {
        VoiceCapture::start(input_id.as_deref(), u64::from(MAX_RECORDING_BYTES), events)
            .map_err(VoiceCaptureError::from)
    })
    .await?;
    let session = state.next_session.fetch_add(1, Ordering::Relaxed);
    let input = capture.input().cloned();
    if let Some(previous) = state.replace(Some(ActiveCapture { session, capture })) {
        previous.capture.cancel();
    }
    Ok(VoiceCaptureStarted { session, input })
}

/// Stops the capture and stores its audio in the active vault.
#[tauri::command]
pub async fn quick_notes_recording_finish<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, VoiceCaptureState>,
    session: u64,
) -> Result<QuickNoteRecordingFile, VoiceCaptureError> {
    let capture = state.take(session).ok_or(VoiceCaptureError::NotRecording)?;
    let vault_root = vault::active_writable_vault_path(&app)?;
    blocking(move || {
        let bytes = capture.finish()?;
        Ok(recordings::import_recording(&vault_root, &bytes)?)
    })
    .await
}

/// Stops the capture and discards its audio. A session that already ended is not an error.
#[tauri::command]
pub async fn quick_notes_recording_cancel(
    state: State<'_, VoiceCaptureState>,
    session: u64,
) -> Result<(), VoiceCaptureError> {
    if let Some(capture) = state.take(session) {
        blocking(move || {
            capture.cancel();
            Ok(())
        })
        .await?;
    }
    Ok(())
}

/// Runs GStreamer state changes and file work off the async executor.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, VoiceCaptureError> + Send + 'static,
) -> Result<T, VoiceCaptureError> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| VoiceCaptureError::Failed(format!("voice capture task failed: {error}")))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_errors_serialize_with_stable_codes() {
        let cases = [
            (
                VoiceCaptureError::NoMicrophone,
                serde_json::json!({ "code": "no_microphone" }),
            ),
            (
                VoiceCaptureError::TooLarge,
                serde_json::json!({ "code": "too_large" }),
            ),
            (
                VoiceCaptureError::NotRecording,
                serde_json::json!({ "code": "not_recording" }),
            ),
            (
                VoiceCaptureError::Unavailable("opusenc".into()),
                serde_json::json!({ "code": "unavailable", "message": "opusenc" }),
            ),
        ];
        for (error, expected) in cases {
            assert_eq!(serde_json::to_value(&error).expect("serializes"), expected);
        }
    }
}
