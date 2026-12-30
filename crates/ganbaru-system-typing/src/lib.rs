//! Writes text where the caret is in any app of a Linux desktop.
//!
//! IBus is the input method service of GNOME and most other Linux desktops. While a
//! [`SystemTextInput`] is open, Ganbaru is the input method of the session: it sees which kind of
//! text has the focus, writes whole characters whatever the keyboard layout, and shows words that
//! can still change as underlined text at the caret. Closing it gives the input method of the user
//! back.
//!
//! Every key press of the user passes through an input method. This one looks only for Escape and
//! for whether a key arrived; it neither keeps nor reports what the user types.

#[cfg(target_os = "linux")]
mod address;
#[cfg(target_os = "linux")]
mod engine;
#[cfg(target_os = "linux")]
mod state;
#[cfg(target_os = "linux")]
mod wire;

#[cfg(target_os = "linux")]
pub use address::is_available;
#[cfg(target_os = "linux")]
pub use engine::SystemTextInput;
#[cfg(target_os = "linux")]
pub use state::{Focus, Moved, Place, TypingEvent};

/// Why no text can be written into other apps.
#[cfg(target_os = "linux")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypingError {
    /// No input method service runs in this desktop session.
    Unavailable,
    /// The input method service refused or did not answer.
    Failed(String),
}

#[cfg(target_os = "linux")]
impl std::fmt::Display for TypingError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable => formatter.write_str("no input method service runs"),
            Self::Failed(detail) => write!(formatter, "input method service: {detail}"),
        }
    }
}

#[cfg(target_os = "linux")]
impl std::error::Error for TypingError {}
