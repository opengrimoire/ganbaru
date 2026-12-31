//! The presses of the system shortcut, and the one dictation they start and stop.

use super::session::{self, Choices, Signal};
use super::{AnywhereTexts, ShortcutError, ShortcutSetup, SystemShortcut, gnome};
use crate::dictation::DictationCommandError;
use crate::system_command::{is_valid_relaunch_target, relaunch_target_path};
use ganbaru_dictation::Language;
use gtk::gio;
use gtk::glib::prelude::*;
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// The argument of the process that the system starts for the shortcut.
const DICTATE_FLAG: &str = "--dictate";
/// Asks the page of the focused window to dictate at its caret.
const PAGE_EVENT: &str = "dictation-shortcut";
/// Asks the page of the host window to call `dictation_anywhere`.
const ANYWHERE_EVENT: &str = "dictation-anywhere-shortcut";
/// How long a press waits for the answer of the page.
const ANSWER_LIMIT: Duration = Duration::from_secs(3);
/// How long the exit of the app waits for the end of a dictation.
const ABORT_LIMIT: Duration = Duration::from_secs(2);
const ABORT_CHECK: Duration = Duration::from_millis(10);
/// How long the app may take to accept a press.
const TELL_TIMEOUT_MS: i32 = 2_000;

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

/// Whether the system started this process for the shortcut.
pub fn is_shortcut_launch(arguments: &[String]) -> bool {
    arguments
        .get(1)
        .is_some_and(|argument| argument == DICTATE_FLAG)
}

/// Tells the running app that the shortcut was pressed, without the start of a second app. Returns
/// `false` when no app with `identifier` runs.
pub fn tell_running_app(identifier: &str) -> bool {
    // The names of `tauri-plugin-single-instance`.
    let name = format!("{identifier}.SingleInstance");
    let path = format!("/{}", name.replace('.', "/").replace('-', "_"));
    let arguments = vec![String::new(), DICTATE_FLAG.to_owned()];
    let told = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).and_then(|bus| {
        bus.call_sync(
            Some(&name),
            &path,
            "org.SingleInstance.DBus",
            "ExecuteCallback",
            Some(&(arguments, String::new()).to_variant()),
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            TELL_TIMEOUT_MS,
            gio::Cancellable::NONE,
        )
    });
    told.is_ok()
}

/// Starts or stops dictation where the focus is.
pub fn press(app: &AppHandle) {
    let state = app.state::<AnywhereDictation>();
    if state.stop() {
        return;
    }
    let focused = app.windows().into_iter().find(|(label, window)| {
        crate::app_windows::is_app_window(label) && window.is_focused().unwrap_or(false)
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
    language: Language,
    input_id: Option<String>,
    texts: AnywhereTexts,
) -> Result<(), DictationCommandError> {
    let state = app.state::<AnywhereDictation>();
    let mut phase = state.phase();
    if !AnywhereDictation::take_press(&mut phase) {
        return Err(DictationCommandError::Ended);
    }
    let choices = Choices {
        language,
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

/// How the shortcut is set on this desktop.
pub fn setup(app: &AppHandle) -> Result<ShortcutSetup, ShortcutError> {
    if !ganbaru_system_typing::is_available() {
        return Ok(ShortcutSetup::Unavailable);
    }
    let command = command()?;
    let binding = gnome::Binding::of(&app.config().identifier);
    if !gnome::is_running() {
        return Ok(ShortcutSetup::Manual { command });
    }
    let shortcut = binding.read(&command).map_err(ShortcutError::Failed)?;
    Ok(ShortcutSetup::Managed { shortcut })
}

pub fn set(app: &AppHandle, shortcut: Option<&SystemShortcut>) -> Result<(), ShortcutError> {
    let binding = gnome::Binding::of(&app.config().identifier);
    match shortcut {
        Some(shortcut) => binding.write(shortcut, &command()?),
        None => binding.remove().map_err(ShortcutError::Failed),
    }
}

/// The command that the system runs for the shortcut.
fn command() -> Result<String, ShortcutError> {
    let program = std::env::current_exe()
        .map(|current| relaunch_target_path(&current))
        .map_err(|error| ShortcutError::Failed(format!("find the app: {error}")))?;
    let program = program
        .to_str()
        .filter(|_| is_valid_relaunch_target(&program))
        .ok_or_else(|| ShortcutError::Failed("the app has no usable path".into()))?;
    Ok(format!("{} {DICTATE_FLAG}", quoted(program)))
}

/// `word` as one word of a command line.
fn quoted(word: &str) -> String {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"/._-+".contains(&byte);
    if word.bytes().all(plain) {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_flag_marks_a_shortcut_launch() {
        let launch = |arguments: &[&str]| {
            is_shortcut_launch(
                &arguments
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>(),
            )
        };
        assert!(launch(&["ganbaru", "--dictate"]));
        assert!(!launch(&["ganbaru"]));
        assert!(!launch(&["--dictate"]));
        assert!(!launch(&["ganbaru", "note", "--dictate"]));
    }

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

    #[test]
    fn a_path_stays_one_word_of_the_command() {
        assert_eq!(quoted("/usr/bin/ganbaru"), "/usr/bin/ganbaru");
        assert_eq!(quoted("/home/a b/it's"), r"'/home/a b/it'\''s'");
    }
}
