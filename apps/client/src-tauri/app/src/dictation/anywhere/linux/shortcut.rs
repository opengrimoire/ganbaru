//! The shortcut of the desktop, which runs `ganbaru --dictate`.

use super::gnome;
use crate::dictation::anywhere::{ShortcutError, ShortcutSetup, SystemShortcut};
use crate::system_command::{is_valid_relaunch_target, relaunch_target_path};
use gtk::gio;
use gtk::glib::prelude::*;
use tauri::AppHandle;

/// The argument of the process that the system starts for the shortcut.
const DICTATE_FLAG: &str = "--dictate";
/// How long the app may take to accept a press.
const TELL_TIMEOUT_MS: i32 = 2_000;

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
    fn a_path_stays_one_word_of_the_command() {
        assert_eq!(quoted("/usr/bin/ganbaru"), "/usr/bin/ganbaru");
        assert_eq!(quoted("/home/a b/it's"), r"'/home/a b/it'\''s'");
    }
}
