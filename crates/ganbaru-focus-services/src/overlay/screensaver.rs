//! The screensaver inhibition held while an overlay is open.

#[cfg(target_os = "linux")]
use crate::system_command::{fixed_command_output, fixed_command_status};

/// Inhibit the screensaver and idle state over D-Bus, returning the cookie needed to release it.
#[cfg(target_os = "linux")]
pub fn inhibit() -> Option<u32> {
    let stdout = fixed_command_output(
        "gdbus",
        &[
            "call",
            "--session",
            "--dest",
            "org.freedesktop.ScreenSaver",
            "--object-path",
            "/org/freedesktop/ScreenSaver",
            "--method",
            "org.freedesktop.ScreenSaver.Inhibit",
            "Ganbaru",
            "Break timer active",
        ],
        1024,
    )
    .ok()?;

    // Output format: "(uint32 1234,)"
    stdout
        .trim()
        .strip_prefix("(uint32 ")?
        .strip_suffix(",)")?
        .parse::<u32>()
        .ok()
}

/// Release the inhibition that `cookie` names.
#[cfg(target_os = "linux")]
pub fn uninhibit(cookie: u32) {
    let cookie = cookie.to_string();
    let _ = fixed_command_status(
        "gdbus",
        &[
            "call",
            "--session",
            "--dest",
            "org.freedesktop.ScreenSaver",
            "--object-path",
            "/org/freedesktop/ScreenSaver",
            "--method",
            "org.freedesktop.ScreenSaver.UnInhibit",
            &cookie,
        ],
    );
}

/// Reports no inhibition where the desktop offers none.
#[cfg(not(target_os = "linux"))]
pub fn inhibit() -> Option<u32> {
    None
}

/// Does nothing where the desktop offers no inhibition.
#[cfg(not(target_os = "linux"))]
pub fn uninhibit(_cookie: u32) {}
