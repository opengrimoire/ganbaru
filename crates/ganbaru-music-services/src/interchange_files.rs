//! Playlist files that a person imports or exports.

#[cfg(desktop)]
use std::{
    fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

/// Largest playlist file that an import reads or an export writes.
pub const MAX_INTERCHANGE_BYTES: u64 = 8 * 1024 * 1024;

/// File extensions that an import accepts.
pub const IMPORT_EXTENSIONS: [&str; 3] = ["json", "m3u8", "m3u"];

/// Reads a picked playlist file as bounded UTF-8 text.
#[cfg(desktop)]
pub fn read_music_import(path: &Path) -> Result<String, String> {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase);
    if !extension.is_some_and(|extension| IMPORT_EXTENSIONS.contains(&extension.as_str())) {
        return Err("music import must use .json, .m3u8, or .m3u".to_string());
    }
    let metadata =
        fs::metadata(path).map_err(|error| format!("failed to inspect music import: {error}"))?;
    if metadata.len() > MAX_INTERCHANGE_BYTES {
        return Err("music import exceeds the 8 MB safety limit".to_string());
    }
    use std::io::Read;
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(MAX_INTERCHANGE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|error| format!("failed to read music import: {error}"))?;
    if bytes.len() as u64 > MAX_INTERCHANGE_BYTES {
        return Err("music import exceeds the 8 MB safety limit".to_string());
    }
    String::from_utf8(bytes).map_err(|error| format!("failed to read UTF-8 music import: {error}"))
}

/// One checked export: its text, suggested file name, and format.
pub struct MusicExport {
    /// File name offered to the person, with its extension.
    pub file_name: String,
    /// Extension that the written file must have.
    pub extension: &'static str,
    /// Name of the format in a file picker.
    pub label: &'static str,
    /// Media type of the format.
    pub mime_type: &'static str,
    /// Text of the export.
    pub contents: String,
}

impl MusicExport {
    /// Checks the size, format, and name of an export before a picker opens.
    pub fn new(default_name: &str, contents: String, format: &str) -> Result<Self, String> {
        if contents.len() as u64 > MAX_INTERCHANGE_BYTES {
            return Err("music export exceeds the 8 MB safety limit".to_string());
        }
        let (extension, label, mime_type) = match format {
            "json" => ("json", "Ganbaru music JSON", "application/json"),
            "m3u8" => (
                "m3u8",
                "UTF-8 M3U playlist",
                "application/vnd.apple.mpegurl",
            ),
            _ => return Err("unsupported music export format".to_string()),
        };
        Ok(Self {
            file_name: music_interchange_file_name(default_name, extension)?,
            extension,
            label,
            mime_type,
            contents,
        })
    }

    /// Writes the export to the picked `path`, which must keep the extension of the format.
    #[cfg(desktop)]
    pub fn write_to(&self, path: &Path) -> Result<(), String> {
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .map(str::to_ascii_lowercase);
        if extension.as_deref() != Some(self.extension) {
            return Err(format!("music export path must end in .{}", self.extension));
        }
        replace_music_export_file(path, self.contents.as_bytes())
    }
}

#[cfg(desktop)]
fn replace_music_export_file(path: &Path, contents: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "music export path has no parent".to_string())?;
    let file_name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("music-export");
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("system clock is invalid: {error}"))?
        .as_nanos();
    let temporary = parent.join(format!(".{file_name}.{nonce}.tmp"));
    let backup = parent.join(format!(".{file_name}.{nonce}.bak"));
    fs::write(&temporary, contents)
        .map_err(|error| format!("failed to write music export: {error}"))?;
    let had_existing = path.exists();
    if had_existing {
        if let Err(error) = fs::rename(path, &backup) {
            let _ = fs::remove_file(&temporary);
            return Err(format!("failed to prepare existing music export: {error}"));
        }
    }
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        if had_existing {
            let _ = fs::rename(&backup, path);
        }
        return Err(format!("failed to finish music export: {error}"));
    }
    if had_existing {
        let _ = fs::remove_file(backup);
    }
    Ok(())
}

fn music_interchange_file_name(default_name: &str, extension: &str) -> Result<String, String> {
    let safe_stem = default_name
        .chars()
        .map(|character| {
            if character.is_alphanumeric() || matches!(character, ' ' | '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    let safe_stem = safe_stem.trim().trim_end_matches('.');
    if safe_stem.is_empty() {
        return Err("music export file name is required".to_string());
    }
    Ok(format!("{safe_stem}.{extension}"))
}

#[cfg(all(test, desktop))]
mod tests {
    use super::*;

    fn unique_temporary_dir(name: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!("{name}-{nanos}"));
        fs::create_dir_all(&directory).unwrap();
        directory
    }

    #[test]
    fn an_export_replaces_only_a_file_of_its_format() {
        let root = unique_temporary_dir("ganbaru-music-export");
        let export = MusicExport::new("Deep/work", "new".to_string(), "json").unwrap();
        assert_eq!(export.file_name, "Deep_work.json");
        let path = root.join("list.JSON");
        fs::write(&path, "old").unwrap();

        export.write_to(&path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
        assert!(export.write_to(&root.join("list.m3u8")).is_err());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_export_is_checked_before_a_picker_opens() {
        assert!(MusicExport::new("list", String::new(), "m3u").is_err());
        assert!(MusicExport::new(" . ", String::new(), "json").is_ok());
        assert!(MusicExport::new("  ", String::new(), "json").is_err());
        let large = "a".repeat(MAX_INTERCHANGE_BYTES as usize + 1);
        assert!(MusicExport::new("list", large, "json").is_err());
    }

    #[test]
    fn an_import_reads_only_bounded_text_of_a_known_format() {
        let root = unique_temporary_dir("ganbaru-music-import");
        let list = root.join("list.M3U");
        fs::write(&list, "#EXTM3U").unwrap();
        assert_eq!(read_music_import(&list).unwrap(), "#EXTM3U");

        let other = root.join("list.txt");
        fs::write(&other, "text").unwrap();
        assert!(read_music_import(&other).is_err());
        let binary = root.join("list.json");
        fs::write(&binary, [0xff, 0xfe]).unwrap();
        assert!(read_music_import(&binary).is_err());
        let large = root.join("large.json");
        fs::File::create(&large)
            .and_then(|file| file.set_len(MAX_INTERCHANGE_BYTES + 1))
            .unwrap();
        assert!(read_music_import(&large).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
