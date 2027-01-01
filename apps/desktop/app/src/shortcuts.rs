//! Keystrokes that differ between systems.

/// A keystroke with the main modifier of the system: Command on macOS, and Control elsewhere.
macro_rules! main_key {
    ($rest:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $rest)
        } else {
            concat!("ctrl-", $rest)
        }
    };
}

pub(crate) use main_key;
