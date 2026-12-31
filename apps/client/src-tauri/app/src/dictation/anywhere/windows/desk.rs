//! What a dictation writes with and shows on Windows. The words that can still change stand in a
//! small window, because no other app has a place for them.

use super::status_window::StatusWindow;
use crate::dictation::anywhere::AnywhereTexts;
use crate::dictation::anywhere::session::{Listening, Signal, Status};
use ganbaru_system_typing::{Focus, Moved, SystemTextInput, TypingError};
use std::sync::mpsc::Sender;
use std::time::Duration;
use tauri::AppHandle;
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Shortcut, ShortcutState};

pub struct Desk {
    app: AppHandle,
    input: SystemTextInput,
    texts: AnywhereTexts,
    window: Option<StatusWindow>,
    escape: Option<EscapeKey>,
}

impl Desk {
    /// How long the app under the caret may take to tell that a text has the focus. A browser
    /// describes its pages only after the first question.
    pub const ARRIVAL_LIMIT: Duration = Duration::from_millis(1_500);
    /// Whether words that can still change stand in the text.
    pub const WRITES_PENDING: bool = false;

    pub fn open(
        app: &AppHandle,
        texts: &AnywhereTexts,
        signals: &Sender<Signal>,
    ) -> Result<Self, TypingError> {
        Ok(Self {
            app: app.clone(),
            input: SystemTextInput::open()?,
            texts: texts.clone(),
            window: None,
            escape: EscapeKey::take(app, signals),
        })
    }

    /// The text that has the focus now.
    pub fn focus(&self) -> Focus {
        self.input.focus()
    }

    /// Writes `commit` for good at the caret. It fails while the user holds a key such as Ctrl,
    /// which would turn the words into commands.
    pub fn write(&self, visit: u64, commit: &str, _pending: &str) -> Result<(), Moved> {
        self.input.write(visit, commit)
    }

    /// Shows `status` at the bottom of the screen.
    pub fn show(&mut self, status: &Status) {
        let text = match status.listening {
            Listening::Hearing => &self.texts.listening,
            Listening::Silent => &self.texts.no_sound,
            Listening::Finishing => {
                self.escape = None;
                ""
            }
        };
        if self.window.is_none() && status.listening != Listening::Finishing {
            self.window = StatusWindow::open(&self.app, &self.texts.title);
        }
        if let Some(window) = &mut self.window {
            window.show(status, text);
        }
    }
}

/// Escape, which belongs to the dictation instead of the app under the caret while this lives.
struct EscapeKey {
    app: AppHandle,
}

impl EscapeKey {
    fn key() -> Shortcut {
        Shortcut::new(None, Code::Escape)
    }

    /// Returns `None` when another app holds the key. The shortcut still stops the dictation then.
    fn take(app: &AppHandle, signals: &Sender<Signal>) -> Option<Self> {
        let signals = signals.clone();
        let taken = app
            .global_shortcut()
            .on_shortcut(Self::key(), move |_, _, event| {
                if event.state() == ShortcutState::Pressed {
                    // A closed channel means the session ended, so nobody waits for the signal.
                    let _ = signals.send(Signal::Stop);
                }
            });
        match taken {
            Ok(()) => Some(Self { app: app.clone() }),
            Err(error) => {
                eprintln!("[dictation] Escape does not stop this dictation: {error}");
                None
            }
        }
    }
}

impl Drop for EscapeKey {
    fn drop(&mut self) {
        if let Err(error) = self.app.global_shortcut().unregister(Self::key()) {
            eprintln!("[dictation] giving Escape back: {error}");
        }
    }
}
