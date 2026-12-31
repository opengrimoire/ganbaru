//! Writes text where the caret is in any app of a desktop.
//!
//! On Linux, IBus is the input method service of GNOME and most other desktops. While a
//! [`SystemTextInput`] is open, Ganbaru is the input method of the session: it sees which kind of
//! text has the focus, writes whole characters whatever the keyboard layout, and shows words that
//! can still change as underlined text at the caret. Closing it gives the input method of the user
//! back. Every key press of the user passes through an input method. This one looks only for Escape
//! and for whether a key arrived; it neither keeps nor reports what the user types.
//!
//! On Windows, UI Automation tells which text has the focus, and the words arrive as typed
//! characters. Words that can still change have no place in the text there. Nothing sees the keys
//! that the user presses.

#![deny(clippy::undocumented_unsafe_blocks, unsafe_op_in_unsafe_fn)]

#[cfg(target_os = "linux")]
mod address;
#[cfg(target_os = "linux")]
mod engine;
#[cfg(any(target_os = "linux", windows))]
mod focus;
#[cfg(any(windows, all(test, target_os = "linux")))]
mod reading;
#[cfg(target_os = "linux")]
mod state;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "linux")]
mod wire;

#[cfg(target_os = "linux")]
pub use address::is_available;
#[cfg(target_os = "linux")]
pub use engine::SystemTextInput;
#[cfg(any(target_os = "linux", windows))]
pub use focus::{Focus, Moved, Place};
#[cfg(target_os = "linux")]
pub use state::TypingEvent;
#[cfg(windows)]
pub use windows::{SystemTextInput, foreground_window};

/// Why no text can be written into other apps.
#[cfg(any(target_os = "linux", windows))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypingError {
    /// The desktop session has no service that Ganbaru can write through.
    Unavailable,
    /// The service refused or did not answer.
    Failed(String),
}

#[cfg(any(target_os = "linux", windows))]
impl std::fmt::Display for TypingError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable => formatter.write_str("no service writes into other apps"),
            Self::Failed(detail) => write!(formatter, "writing into other apps: {detail}"),
        }
    }
}

#[cfg(any(target_os = "linux", windows))]
impl std::error::Error for TypingError {}
