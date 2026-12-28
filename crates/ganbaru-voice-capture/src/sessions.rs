//! The one voice capture a process runs at a time.

use super::{CaptureError, EventSink, VoiceCapture, VoiceInput};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// The capture that is running, under the session id its caller addresses it by.
struct ActiveCapture {
    session: u64,
    capture: VoiceCapture,
}

/// Holds the running capture. Starting another stops the previous one. Clones share it.
#[derive(Clone, Default)]
pub struct VoiceCaptures {
    next_session: Arc<AtomicU64>,
    active: Arc<Mutex<Option<ActiveCapture>>>,
}

impl VoiceCaptures {
    /// Records `input_id`, or the default microphone when it is gone or not given, until the
    /// session finishes, is cancelled, or passes `max_bytes`. Returns the session id and the
    /// microphone. Blocks while GStreamer changes state.
    ///
    /// # Errors
    ///
    /// Fails when GStreamer or a microphone is missing, or when the pipeline does not start. The
    /// previous capture is stopped even then.
    pub fn start(
        &self,
        input_id: Option<&str>,
        max_bytes: u64,
        events: EventSink,
    ) -> Result<(u64, Option<VoiceInput>), CaptureError> {
        // The microphone is free before the next pipeline opens it.
        if let Some(previous) = self.replace(None) {
            previous.capture.cancel();
        }
        let capture = VoiceCapture::start(input_id, max_bytes, events)?;
        let session = self.next_session.fetch_add(1, Ordering::Relaxed);
        let input = capture.input().cloned();
        if let Some(previous) = self.replace(Some(ActiveCapture { session, capture })) {
            previous.capture.cancel();
        }
        Ok((session, input))
    }

    /// Takes the running capture out to finish or cancel it, `None` when `session` is not the one
    /// that runs.
    pub fn take(&self, session: u64) -> Option<VoiceCapture> {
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

    fn replace(&self, next: Option<ActiveCapture>) -> Option<ActiveCapture> {
        std::mem::replace(
            &mut *self.active.lock().unwrap_or_else(PoisonError::into_inner),
            next,
        )
    }
}
