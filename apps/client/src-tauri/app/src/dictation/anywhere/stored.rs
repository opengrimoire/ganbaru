//! The shortcut that Windows gets at each start of the app, as a device-local file.

use super::SystemShortcut;
use ganbaru_atomic_files::{FileAccess, FinalSymlink};
use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use std::path::Path;

const VERSION: u32 = 1;
const MAX_BYTES: u64 = 4 * 1024;

#[derive(Serialize, Deserialize)]
struct Stored {
    version: u32,
    shortcut: SystemShortcut,
}

/// The shortcut in `path`, or `None` when the user has turned none on.
pub fn read(path: &Path) -> Result<Option<SystemShortcut>, String> {
    let bytes =
        match ganbaru_atomic_files::read_regular_file_capped(path, MAX_BYTES, FinalSymlink::Refuse)
        {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("read the dictation shortcut: {error}")),
        };
    let stored: Stored = serde_json::from_slice(&bytes)
        .map_err(|error| format!("read the dictation shortcut: {error}"))?;
    if stored.version != VERSION {
        return Err(format!(
            "the dictation shortcut has the unknown version {}",
            stored.version
        ));
    }
    Ok(Some(stored.shortcut))
}

/// Stores `shortcut` in `path`, or removes the file when it is absent.
pub fn write(path: &Path, shortcut: Option<&SystemShortcut>) -> Result<(), String> {
    let failed = |error: std::io::Error| format!("store the dictation shortcut: {error}");
    let Some(shortcut) = shortcut else {
        return match std::fs::remove_file(path) {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(failed(error)),
            _ => Ok(()),
        };
    };
    let json = serde_json::to_vec(&Stored {
        version: VERSION,
        shortcut: shortcut.clone(),
    })
    .map_err(|error| format!("store the dictation shortcut: {error}"))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(failed)?;
    }
    ganbaru_atomic_files::write_file_atomically(path, &json, FileAccess::Default).map_err(failed)
}

/// The name of `key` in the web standard for keyboard codes, or `None` for a key that no shortcut
/// has.
pub fn code_name(key: &str) -> Option<String> {
    if key == "space" {
        return Some("Space".into());
    }
    if let Some(number) = key.strip_prefix('F') {
        return (1..=24)
            .any(|known: u8| known.to_string() == number)
            .then(|| key.to_owned());
    }
    match key.as_bytes() {
        [letter @ b'a'..=b'z'] => Some(format!("Key{}", char::from(letter.to_ascii_uppercase()))),
        [digit @ b'0'..=b'9'] => Some(format!("Digit{}", char::from(*digit))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A folder of one test, removed at its end.
    struct Folder(PathBuf);

    impl Folder {
        fn of(test: &str) -> Self {
            let name = format!("ganbaru-dictation-shortcut-{test}-{}", std::process::id());
            let path = std::env::temp_dir().join(name);
            std::fs::create_dir_all(&path).expect("a folder");
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn shortcut(key: &str) -> SystemShortcut {
        SystemShortcut {
            control: true,
            alt: true,
            shift: false,
            meta: false,
            key: key.into(),
        }
    }

    #[test]
    fn a_shortcut_returns_until_it_is_removed() {
        let folder = Folder::of("return");
        let path = folder.0.join("settings").join("shortcut.json");
        assert_eq!(read(&path), Ok(None));
        write(&path, None).expect("nothing to remove");
        write(&path, Some(&shortcut("space"))).expect("stored");
        write(&path, Some(&shortcut("d"))).expect("replaced");
        assert_eq!(read(&path), Ok(Some(shortcut("d"))));
        write(&path, None).expect("removed");
        assert_eq!(read(&path), Ok(None));
    }

    #[test]
    fn another_version_or_a_broken_file_is_refused() {
        let folder = Folder::of("refusal");
        let path = folder.0.join("shortcut.json");
        let mut stored = serde_json::json!({ "version": 2, "shortcut": shortcut("d") });
        std::fs::write(&path, stored.to_string()).expect("written");
        assert!(read(&path).is_err());
        stored["version"] = 1.into();
        std::fs::write(&path, stored.to_string()).expect("written");
        assert_eq!(read(&path), Ok(Some(shortcut("d"))));
        std::fs::write(&path, "{").expect("written");
        assert!(read(&path).is_err());
    }

    #[test]
    fn every_key_a_page_records_has_a_code() {
        for (key, code) in [
            ("space", "Space"),
            ("d", "KeyD"),
            ("0", "Digit0"),
            ("F1", "F1"),
            ("F24", "F24"),
        ] {
            assert_eq!(code_name(key).as_deref(), Some(code));
        }
        for key in ["", "D", "é", "F0", "F01", "F25", "F", "Escape", "ab"] {
            assert_eq!(code_name(key), None, "{key}");
        }
    }
}
