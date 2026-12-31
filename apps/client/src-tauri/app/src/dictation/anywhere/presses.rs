//! The presses of the system shortcut, and the one dictation they start and stop.

use super::session::{self, Choices, Signal};
use super::{AnywhereTexts, system};
use crate::dictation::DictationCommandError;
use ganbaru_dictation::Language;
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// Asks the page of the focused window to dictate at its caret.
const PAGE_EVENT: &str = "dictation-shortcut";
/// Asks the page of the host window to call `dictation_anywhere`.
const ANYWHERE_EVENT: &str = "dictation-anywhere-shortcut";
/// How long a press waits for the answer of the page.
const ANSWER_LIMIT: Duration = Duration::from_secs(3);
/// How long the exit of the app waits for the end of a dictation.
#[cfg(target_os = "linux")]
const ABORT_LIMIT: Duration = Duration::from_secs(2);
#[cfg(target_os = "linux")]
const ABORT_CHECK: Duration = Duration::from_millis(10);

/// The dictation of the system shortcut.
#[derive(Default)]
pub struct AnywhereDictation {
    phase: Mutex<Phase>,
}

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    /// The shortcut was pressed, and the page has not answered yet.
    Asked { at: Instant },
    Running {
        signals: Sender<Signal>,
        thread: JoinHandle<()>,
    },
}

impl AnywhereDictation {
    fn phase(&self) -> MutexGuard<'_, Phase> {
        self.phase.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Stops the running dictation. Returns `false` when none runs.
    fn stop(&self) -> bool {
        match &*self.phase() {
            Phase::Running { signals, thread } if !thread.is_finished() => {
                signals.send(Signal::Stop).is_ok()
            }
            _ => false,
        }
    }

    /// Takes the press that an answer belongs to. An answer without one is refused, so a page
    /// cannot open the microphone for other apps by itself.
    fn take_press(phase: &mut Phase) -> bool {
        let pressed = matches!(phase, Phase::Asked { at } if at.elapsed() < ANSWER_LIMIT);
        if pressed {
            *phase = Phase::Idle;
        }
        pressed
    }

    /// Ends the dictation before the app exits, so the user gets their input method back.
    #[cfg(target_os = "linux")]
    pub fn abort(&self) {
        let phase = std::mem::take(&mut *self.phase());
        let Phase::Running { signals, thread } = phase else {
            return;
        };
        if signals.send(Signal::Abort).is_err() {
            return;
        }
        let asked = Instant::now();
        // A microphone or a desktop that does not answer must not keep the app from its exit.
        while !thread.is_finished() && asked.elapsed() < ABORT_LIMIT {
            std::thread::sleep(ABORT_CHECK);
        }
    }
}

/// Starts or stops dictation where the focus is.
pub fn press(app: &AppHandle) {
    let state = app.state::<AnywhereDictation>();
    if state.stop() {
        return;
    }
    let focused = app.windows().into_iter().find(|(label, window)| {
        crate::app_windows::is_app_window(label) && system::has_focus(window)
    });
    let (label, event) = match &focused {
        Some((label, _)) => (label.as_str(), PAGE_EVENT),
        None => {
            *state.phase() = Phase::Asked { at: Instant::now() };
            (crate::app_windows::HOST_WINDOW_LABEL, ANYWHERE_EVENT)
        }
    };
    if let Err(error) = app.emit_to(label, event, ()) {
        eprintln!("[dictation] telling {label} about the shortcut: {error}");
    }
}

/// Starts the dictation that the last press asked for.
pub fn answer(
    app: &AppHandle,
    languages: Vec<Language>,
    input_id: Option<String>,
    texts: AnywhereTexts,
) -> Result<(), DictationCommandError> {
    let state = app.state::<AnywhereDictation>();
    let mut phase = state.phase();
    if !AnywhereDictation::take_press(&mut phase) {
        return Err(DictationCommandError::Ended);
    }
    let choices = Choices {
        languages,
        input_id,
        texts,
    };
    let (signals, received) = mpsc::channel();
    let (sender, app) = (signals.clone(), app.clone());
    let thread = std::thread::Builder::new()
        .name("dictation-anywhere".into())
        .spawn(move || session::run(&app, &choices, &sender, &received))
        .map_err(|error| DictationCommandError::Failed(format!("start a dictation: {error}")))?;
    *phase = Phase::Running { signals, thread };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_answers_one_press_once_and_soon() {
        let mut phase = Phase::Idle;
        assert!(!AnywhereDictation::take_press(&mut phase));
        phase = Phase::Asked { at: Instant::now() };
        assert!(AnywhereDictation::take_press(&mut phase));
        assert!(!AnywhereDictation::take_press(&mut phase));
        if let Some(at) = Instant::now().checked_sub(ANSWER_LIMIT) {
            assert!(!AnywhereDictation::take_press(&mut Phase::Asked { at }));
        }
    }
}
