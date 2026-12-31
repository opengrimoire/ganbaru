//! The shortcut that Windows gives to the app while it runs.

use crate::dictation::anywhere::{ShortcutError, ShortcutSetup, SystemShortcut, press, stored};
use std::path::PathBuf;
use std::str::FromStr;
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

const FILE: &str = "dictation-shortcut.json";
/// How the plugin words the refusal of a shortcut that another app has. It keeps only the text.
const TAKEN_MESSAGE: &str = "already registered";

/// Asks Windows for the shortcut that the user turned on.
pub fn register(app: &AppHandle) {
    if let Err(error) = setup(app) {
        eprintln!("[dictation] registering the shortcut: {error:?}");
    }
}

/// The shortcut that starts a dictation now. One that another app took meanwhile is off.
pub fn setup(app: &AppHandle) -> Result<ShortcutSetup, ShortcutError> {
    let stored = stored::read(&path(app)?).map_err(ShortcutError::Failed)?;
    let Some(shortcut) = stored else {
        return Ok(ShortcutSetup::Managed { shortcut: None });
    };
    match hold(app, keys(&shortcut)?) {
        Ok(()) => Ok(ShortcutSetup::Managed {
            shortcut: Some(shortcut),
        }),
        Err(ShortcutError::Taken) => Ok(ShortcutSetup::Managed { shortcut: None }),
        Err(error) => Err(error),
    }
}

pub fn set(app: &AppHandle, shortcut: Option<&SystemShortcut>) -> Result<(), ShortcutError> {
    let path = path(app)?;
    let before = stored::read(&path).unwrap_or_else(|error| {
        eprintln!("[dictation] {error}");
        None
    });
    let before = before.and_then(|shortcut| keys(&shortcut).ok());
    let after = shortcut.map(keys).transpose()?;
    if let Some(after) = after {
        hold(app, after)?;
    }
    if let Err(error) = stored::write(&path, shortcut) {
        if let Some(after) = after.filter(|after| before != Some(*after)) {
            release(app, after)?;
        }
        return Err(ShortcutError::Failed(error));
    }
    match before.filter(|before| after != Some(*before)) {
        Some(before) => release(app, before),
        None => Ok(()),
    }
}

/// Makes `keys` start and stop a dictation.
fn hold(app: &AppHandle, keys: Shortcut) -> Result<(), ShortcutError> {
    let shortcuts = app.global_shortcut();
    if shortcuts.is_registered(keys) {
        return Ok(());
    }
    shortcuts
        .on_shortcut(keys, |app, _, event| {
            if event.state() == ShortcutState::Pressed {
                press(app);
            }
        })
        .map_err(|error| {
            let detail = error.to_string();
            if detail.contains(TAKEN_MESSAGE) {
                ShortcutError::Taken
            } else {
                ShortcutError::Failed(detail)
            }
        })
}

fn release(app: &AppHandle, keys: Shortcut) -> Result<(), ShortcutError> {
    let shortcuts = app.global_shortcut();
    if !shortcuts.is_registered(keys) {
        return Ok(());
    }
    shortcuts
        .unregister(keys)
        .map_err(|error| ShortcutError::Failed(error.to_string()))
}

fn keys(shortcut: &SystemShortcut) -> Result<Shortcut, ShortcutError> {
    let code = stored::code_name(&shortcut.key)
        .and_then(|name| Code::from_str(&name).ok())
        .ok_or_else(|| ShortcutError::Failed("the shortcut has an unknown key".into()))?;
    let held = [
        (shortcut.control, Modifiers::CONTROL),
        (shortcut.alt, Modifiers::ALT),
        (shortcut.shift, Modifiers::SHIFT),
        (shortcut.meta, Modifiers::SUPER),
    ];
    let modifiers = held
        .into_iter()
        .filter_map(|(is_held, modifier)| is_held.then_some(modifier))
        .collect();
    Ok(Shortcut::new(Some(modifiers), code))
}

fn path(app: &AppHandle) -> Result<PathBuf, ShortcutError> {
    app.path()
        .app_config_dir()
        .map(|folder| folder.join(FILE))
        .map_err(|error| ShortcutError::Failed(format!("find the settings folder: {error}")))
}
