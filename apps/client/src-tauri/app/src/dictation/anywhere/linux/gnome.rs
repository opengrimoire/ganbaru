//! The shortcut as a custom keyboard shortcut of GNOME, which its own settings list too.
//!
//! GNOME is the only place that stores it, so a change there shows in Ganbaru.

use crate::dictation::anywhere::{ShortcutError, SystemShortcut};
use ganbaru_focus_services::system_command::{fixed_command_output, fixed_command_status};
use gtk::glib::{self, prelude::*};

const MEDIA_KEYS: &str = "org.gnome.settings-daemon.plugins.media-keys";
const CUSTOM_LIST: &str = "custom-keybindings";
const CUSTOM_FOLDER: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/";
/// Every other place where GNOME stores shortcuts.
const SHORTCUT_SCHEMAS: [&str; 4] = [
    "org.gnome.desktop.wm.keybindings",
    "org.gnome.shell.keybindings",
    "org.gnome.mutter.keybindings",
    MEDIA_KEYS,
];
/// The name of the shortcut in the settings of GNOME.
const NAME: &str = "Ganbaru dictation";
const MAX_VALUE_BYTES: usize = 64 * 1024;
const MAX_KEY_LENGTH: usize = 32;

/// Whether GNOME handles the shortcuts of this session.
pub fn is_running() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktops| {
        desktops
            .split(':')
            .any(|name| name.eq_ignore_ascii_case("GNOME"))
    }) && read(MEDIA_KEYS, CUSTOM_LIST).is_ok()
}

/// The custom shortcut of one installation of the app.
pub struct Binding {
    path: String,
}

impl Binding {
    /// The shortcut of the app with `identifier`, so a development build keeps its own.
    pub fn of(identifier: &str) -> Self {
        let name = identifier.replace(|c: char| !c.is_ascii_alphanumeric(), "-");
        Self {
            path: format!("{CUSTOM_FOLDER}{name}-dictation/"),
        }
    }

    fn schema(&self) -> String {
        format!("{MEDIA_KEYS}.custom-keybinding:{}", self.path)
    }

    /// The shortcut, when it is on. It runs `command` afterwards, because the app can have moved.
    pub fn read(&self, command: &str) -> Result<Option<SystemShortcut>, String> {
        if !custom_paths()?.contains(&self.path) {
            return Ok(None);
        }
        let schema = self.schema();
        let shortcut = parse_accelerator(&read_text(&schema, "binding")?);
        if shortcut.is_some() && read_text(&schema, "command")? != command {
            write(&schema, "command", &command.to_variant())?;
        }
        Ok(shortcut)
    }

    /// Turns the shortcut on, or replaces it.
    pub fn write(&self, shortcut: &SystemShortcut, command: &str) -> Result<(), ShortcutError> {
        let accelerator = accelerator(shortcut).ok_or_else(|| {
            ShortcutError::Failed("the shortcut needs a key and Control, Alt, or Super".into())
        })?;
        let mut paths = custom_paths().map_err(ShortcutError::Failed)?;
        if self
            .is_taken(shortcut, &paths)
            .map_err(ShortcutError::Failed)?
        {
            return Err(ShortcutError::Taken);
        }
        let schema = self.schema();
        let mut save = || {
            write(&schema, "name", &NAME.to_variant())?;
            write(&schema, "command", &command.to_variant())?;
            write(&schema, "binding", &accelerator.to_variant())?;
            if !paths.contains(&self.path) {
                paths.push(self.path.clone());
                write(MEDIA_KEYS, CUSTOM_LIST, &paths.to_variant())?;
            }
            Ok(())
        };
        save().map_err(ShortcutError::Failed)
    }

    /// Turns the shortcut off and leaves nothing of it behind.
    pub fn remove(&self) -> Result<(), String> {
        let mut paths = custom_paths()?;
        if paths.contains(&self.path) {
            paths.retain(|path| *path != self.path);
            write(MEDIA_KEYS, CUSTOM_LIST, &paths.to_variant())?;
        }
        let schema = self.schema();
        if fixed_command_status("gsettings", &["reset-recursively", &schema]) {
            Ok(())
        } else {
            Err(format!("gsettings reset-recursively {schema} failed"))
        }
    }

    fn is_taken(&self, shortcut: &SystemShortcut, paths: &[String]) -> Result<bool, String> {
        for path in paths.iter().filter(|path| **path != self.path) {
            let schema = format!("{MEDIA_KEYS}.custom-keybinding:{path}");
            if parse_accelerator(&read_text(&schema, "binding")?).as_ref() == Some(shortcut) {
                return Ok(true);
            }
        }
        for schema in SHORTCUT_SCHEMAS {
            // A desktop without this schema has no shortcuts in it.
            let Ok(settings) =
                fixed_command_output("gsettings", &["list-recursively", schema], MAX_VALUE_BYTES)
            else {
                continue;
            };
            if settings
                .lines()
                .filter_map(|line| line.splitn(3, ' ').nth(2))
                .flat_map(texts_of)
                .any(|text| parse_accelerator(&text).as_ref() == Some(shortcut))
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

fn custom_paths() -> Result<Vec<String>, String> {
    let list = read(MEDIA_KEYS, CUSTOM_LIST)?;
    list.get::<Vec<String>>()
        .ok_or_else(|| "GNOME lists its shortcuts in an unknown form".to_owned())
}

fn read_text(schema: &str, key: &str) -> Result<String, String> {
    read(schema, key)?
        .get::<String>()
        .ok_or_else(|| format!("gsettings {schema} {key} is not text"))
}

fn read(schema: &str, key: &str) -> Result<glib::Variant, String> {
    let value = fixed_command_output("gsettings", &["get", schema, key], MAX_VALUE_BYTES)?;
    glib::Variant::parse(None, value.trim())
        .map_err(|error| format!("gsettings {schema} {key}: {error}"))
}

fn write(schema: &str, key: &str, value: &glib::Variant) -> Result<(), String> {
    if fixed_command_status("gsettings", &["set", schema, key, &value.print(true)]) {
        Ok(())
    } else {
        Err(format!("gsettings set {schema} {key} failed"))
    }
}

/// The texts of a printed setting that holds one text or a list of them.
fn texts_of(value: &str) -> Vec<String> {
    let Ok(value) = glib::Variant::parse(None, value.trim()) else {
        return Vec::new();
    };
    value
        .get::<Vec<String>>()
        .or_else(|| value.get::<String>().map(|text| vec![text]))
        .unwrap_or_default()
}

/// The shortcut the way GNOME writes it, such as `<Control><Alt>space`. A key without Control, Alt,
/// or Super is refused, because every app would lose it.
fn accelerator(shortcut: &SystemShortcut) -> Option<String> {
    let key = &shortcut.key;
    let usable = !key.is_empty()
        && key.len() <= MAX_KEY_LENGTH
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
    if !usable || !(shortcut.control || shortcut.alt || shortcut.meta) {
        return None;
    }
    let mut text = String::new();
    for (held, name) in [
        (shortcut.meta, "<Super>"),
        (shortcut.control, "<Control>"),
        (shortcut.alt, "<Alt>"),
        (shortcut.shift, "<Shift>"),
    ] {
        if held {
            text.push_str(name);
        }
    }
    text.push_str(key);
    Some(text)
}

fn parse_accelerator(text: &str) -> Option<SystemShortcut> {
    let mut shortcut = SystemShortcut {
        control: false,
        alt: false,
        shift: false,
        meta: false,
        key: String::new(),
    };
    let mut rest = text;
    while let Some((modifier, after)) = rest
        .strip_prefix('<')
        .and_then(|inner| inner.split_once('>'))
    {
        match modifier.to_ascii_lowercase().as_str() {
            "control" | "ctrl" | "ctl" | "primary" => shortcut.control = true,
            "alt" | "mod1" => shortcut.alt = true,
            "shift" | "shft" => shortcut.shift = true,
            "super" | "mod4" => shortcut.meta = true,
            _ => return None,
        }
        rest = after;
    }
    if rest.is_empty() || rest == "disabled" {
        return None;
    }
    // GNOME writes letters in either case and other keys by their exact name.
    rest.clone_into(&mut shortcut.key);
    if rest.chars().count() == 1 {
        shortcut.key.make_ascii_lowercase();
    }
    Some(shortcut)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shortcut(control: bool, alt: bool, shift: bool, meta: bool, key: &str) -> SystemShortcut {
        SystemShortcut {
            control,
            alt,
            shift,
            meta,
            key: key.into(),
        }
    }

    #[test]
    fn a_shortcut_survives_the_form_of_gnome() {
        for chosen in [
            shortcut(true, true, false, false, "space"),
            shortcut(false, false, true, true, "d"),
            shortcut(true, false, false, false, "F9"),
        ] {
            let text = accelerator(&chosen).expect("is usable");
            assert_eq!(parse_accelerator(&text), Some(chosen));
        }
    }

    #[test]
    fn every_spelling_of_a_shortcut_is_the_same_shortcut() {
        let expected = Some(shortcut(true, true, false, false, "t"));
        for text in ["<Primary><Alt>t", "<Alt><Control>T", "<Ctrl><Mod1>t"] {
            assert_eq!(parse_accelerator(text), expected, "{text}");
        }
        for unset in ["", "disabled", "<Hyper>t"] {
            assert_eq!(parse_accelerator(unset), None, "{unset}");
        }
    }

    #[test]
    fn a_shortcut_needs_a_key_and_a_strong_modifier() {
        for refused in [
            shortcut(false, false, true, false, "d"),
            shortcut(true, false, false, false, ""),
            shortcut(true, false, false, false, "d'"),
            shortcut(true, false, false, false, "<Alt>d"),
        ] {
            assert_eq!(accelerator(&refused), None);
        }
    }

    #[test]
    fn printed_settings_hold_one_text_or_several() {
        assert_eq!(texts_of("['<Super>b', '<Alt>F4']"), ["<Super>b", "<Alt>F4"]);
        assert_eq!(texts_of("'<Super>b'"), ["<Super>b"]);
        for none in ["@as []", "true", "uint32 3"] {
            assert!(texts_of(none).is_empty(), "{none}");
        }
    }

    #[test]
    fn each_app_has_its_own_entry() {
        let production = Binding::of("org.opengrimoire.ganbaru");
        assert_eq!(
            production.path,
            "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/org-opengrimoire-ganbaru-dictation/"
        );
        assert_ne!(
            production.path,
            Binding::of("org.opengrimoire.ganbaru.dev").path
        );
    }
}
