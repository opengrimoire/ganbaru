//! Dictation into other apps, which a system shortcut starts and stops.
//!
//! The system runs `ganbaru --dictate` for the shortcut, and that process tells the running app.
//! When a Ganbaru window has the focus, its page dictates as its microphone button does. Otherwise
//! the page answers with its language, microphone, and texts, and a session writes into the app
//! that has the focus. Only Linux has a way to do this so far.

use super::DictationCommandError;
use ganbaru_dictation::Language;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;

#[cfg(target_os = "linux")]
mod course;
#[cfg(target_os = "linux")]
mod gnome;
#[cfg(target_os = "linux")]
mod session;
#[cfg(target_os = "linux")]
mod shortcut;

#[cfg(target_os = "linux")]
pub use shortcut::{AnywhereDictation, is_shortcut_launch, press, tell_running_app};

/// What the user reads while they dictate in another app, in their language.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct AnywhereTexts {
    title: String,
    /// Stands beside the caret while the microphone is open.
    listening: String,
    /// Stands beside the caret while the microphone delivers silence.
    no_sound: String,
    no_text: String,
    secret: String,
    unavailable: String,
    no_microphone: String,
    microphone_lost: String,
    failed: String,
}

/// A key with the modifiers held for it. `key` is a name of the X keyboard, such as `space` or `d`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemShortcut {
    control: bool,
    alt: bool,
    shift: bool,
    meta: bool,
    key: String,
}

/// How this desktop starts a dictation in another app.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub enum ShortcutSetup {
    /// Ganbaru sets the shortcut, which is off without one.
    Managed { shortcut: Option<SystemShortcut> },
    /// The user gives this command a shortcut in the settings of their desktop.
    Manual { command: String },
    /// No text of another app can be written.
    Unavailable,
}

/// Why a shortcut was not set.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "code", content = "message", rename_all = "snake_case")]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub enum ShortcutError {
    /// Something else on this desktop answers to it.
    Taken,
    Failed(String),
}

/// Writes what the user says in `language` into the app that has the focus. Works only as the
/// answer to a press of the system shortcut.
#[tauri::command]
#[cfg_attr(
    not(target_os = "linux"),
    allow(clippy::needless_pass_by_value, clippy::unused_async)
)]
pub async fn dictation_anywhere(
    app: AppHandle,
    language: Language,
    input_id: Option<String>,
    texts: AnywhereTexts,
) -> Result<(), DictationCommandError> {
    #[cfg(target_os = "linux")]
    {
        shortcut::answer(&app, language, input_id, texts)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (app, language, input_id, texts);
        Err(DictationCommandError::Unavailable(
            "this system has no way to write into other apps".into(),
        ))
    }
}

/// How dictation starts in other apps on this desktop.
#[tauri::command]
#[cfg_attr(
    not(target_os = "linux"),
    allow(clippy::needless_pass_by_value, clippy::unused_async)
)]
pub async fn dictation_shortcut(app: AppHandle) -> Result<ShortcutSetup, ShortcutError> {
    #[cfg(target_os = "linux")]
    {
        in_background(move || shortcut::setup(&app)).await
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = app;
        Ok(ShortcutSetup::Unavailable)
    }
}

/// Sets the system shortcut, or removes it when `shortcut` is absent.
#[tauri::command]
#[cfg_attr(
    not(target_os = "linux"),
    allow(clippy::needless_pass_by_value, clippy::unused_async)
)]
pub async fn dictation_set_shortcut(
    app: AppHandle,
    shortcut: Option<SystemShortcut>,
) -> Result<(), ShortcutError> {
    #[cfg(target_os = "linux")]
    {
        in_background(move || shortcut::set(&app, shortcut.as_ref())).await
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (app, shortcut);
        Err(ShortcutError::Failed(
            "this desktop is not supported".into(),
        ))
    }
}

/// Runs system commands off the async executor.
#[cfg(target_os = "linux")]
async fn in_background<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ShortcutError> + Send + 'static,
) -> Result<T, ShortcutError> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| ShortcutError::Failed(format!("shortcut task: {error}")))?
}
