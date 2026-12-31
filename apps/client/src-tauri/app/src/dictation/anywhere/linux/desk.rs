//! What a dictation writes with and shows on Linux: an input method, which has a place for words
//! that can still change and for a status beside the caret.

use crate::dictation::anywhere::AnywhereTexts;
use crate::dictation::anywhere::session::{Listening, Signal, Status};
use ganbaru_system_typing::{Focus, Moved, Place, SystemTextInput, TypingError, TypingEvent};
use std::sync::mpsc::Sender;
use std::time::Duration;
use tauri::AppHandle;

pub struct Desk {
    input: SystemTextInput,
    listening: String,
    no_sound: String,
    /// The caret position and the status that stands beside it.
    shown: Option<(u64, Listening)>,
}

impl Desk {
    /// How long the app under the caret may take to tell that a text has the focus.
    pub const ARRIVAL_LIMIT: Duration = Duration::from_millis(500);
    /// Whether words that can still change stand in the text.
    pub const WRITES_PENDING: bool = true;

    pub fn open(
        _app: &AppHandle,
        texts: &AnywhereTexts,
        signals: &Sender<Signal>,
    ) -> Result<Self, TypingError> {
        let signals = signals.clone();
        let input = SystemTextInput::open(&texts.title, move |event| {
            // A closed channel means the session ended, so nobody waits for the signal.
            let _ = signals.send(match event {
                TypingEvent::FocusChanged => Signal::FocusChanged,
                TypingEvent::Escape => Signal::Stop,
                TypingEvent::Lost => Signal::Abort,
            });
        })?;
        Ok(Self {
            input,
            listening: texts.listening.clone(),
            no_sound: texts.no_sound.clone(),
            shown: None,
        })
    }

    /// The text that has the focus now.
    pub fn focus(&self) -> Focus {
        self.input.focus()
    }

    /// Writes `commit` for good at the caret, and shows `pending` after it.
    pub fn write(&self, visit: u64, commit: &str, pending: &str) -> Result<(), Moved> {
        self.input.write(visit, commit, pending)
    }

    /// Shows `status` beside the caret.
    pub fn show(&mut self, status: &Status) {
        let focus = self.input.focus();
        if focus.place != Place::Text {
            self.shown = None;
            return;
        }
        // The desktop hides the status when the focus changes.
        let shown = Some((focus.visit, status.listening));
        if self.shown == shown {
            return;
        }
        self.input.show_status(match status.listening {
            Listening::Hearing => &self.listening,
            Listening::Silent => &self.no_sound,
            Listening::Finishing => "",
        });
        self.shown = shown;
    }
}
