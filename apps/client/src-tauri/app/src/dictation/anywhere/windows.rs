//! Dictation into other apps on Windows, through the accessibility interface of the app under the
//! caret and typed characters. The app itself answers to the shortcut while it runs.

mod desk;
mod shortcut;
mod status_window;

pub use desk::Desk;
pub use shortcut::{register, set, setup};

/// Whether the user works in `window`. The window itself loses the focus to its page, so this asks
/// for the window that the user sees in front.
pub fn has_focus<R: tauri::Runtime>(window: &tauri::Window<R>) -> bool {
    window
        .hwnd()
        .is_ok_and(|handle| ganbaru_system_typing::foreground_window() == Some(handle.0 as isize))
}
