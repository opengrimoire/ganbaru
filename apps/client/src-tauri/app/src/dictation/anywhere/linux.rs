//! Dictation into other apps on Linux, as an input method of the desktop. The desktop runs the app
//! again for the shortcut.

mod desk;
mod gnome;
mod shortcut;

pub use desk::Desk;
pub use shortcut::{is_shortcut_launch, set, setup, tell_running_app};

/// Whether the user works in `window`.
pub fn has_focus<R: tauri::Runtime>(window: &tauri::Window<R>) -> bool {
    window.is_focused().unwrap_or(false)
}
