//! The iCalendar files a person picked: bounded reads of one `.ics` file or of every calendar in a
//! `.zip` bundle, and the files that wait for import.

use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use ganbaru_atomic_files::picked_files::{read_text_file_capped, require_extension};

use super::IcsSourceKind;

/// One picked iCalendar file.
#[derive(Debug)]
pub struct IcsFile {
    /// The file name without its folder, so an archive entry `personal/work.ics` is `work.ics`.
    pub name: String,
    pub contents: String,
}

/// A picked file as the frontend sees it, which names it by its position.
#[derive(Debug, serde::Serialize)]
pub struct PickedIcsFile {
    name: String,
}

/// The files of the last pick. File contents never cross IPC.
#[derive(Default)]
pub struct PickedIcsFiles(Mutex<Vec<Option<IcsFile>>>);

impl PickedIcsFiles {
    /// Replaces the waiting files and names the new ones.
    pub fn replace(&self, files: Vec<IcsFile>) -> Vec<PickedIcsFile> {
        let picked = files
            .iter()
            .map(|file| PickedIcsFile {
                name: file.name.clone(),
            })
            .collect();
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) =
            files.into_iter().map(Some).collect();
        picked
    }

    /// Takes one waiting file, so its memory is free after the import.
    pub fn take(&self, position: usize) -> Result<(IcsFile, IcsSourceKind), String> {
        let mut files = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let source_kind = if files.len() > 1 {
            IcsSourceKind::ArchiveEntry
        } else {
            IcsSourceKind::File
        };
        let file = files
            .get_mut(position)
            .and_then(Option::take)
            .ok_or_else(|| "the picked calendar file is not available".to_string())?;
        Ok((file, source_kind))
    }

    /// Drops every waiting file.
    pub fn clear(&self) {
        self.replace(Vec::new());
    }
}

/// Size and count limits for one ICS zip import.
#[derive(Clone, Copy, Debug)]
struct IcsZipLimits {
    /// Entries inspected inside one zip, far above the one `.ics` per calendar
    /// that Google and Apple exports contain.
    max_entries: usize,
    /// Decompressed bytes of one entry, enough for a multi-decade calendar with
    /// thousands of events (text-only iCalendar averages about 1 KiB per event).
    max_entry_bytes: u64,
    /// Decompressed bytes across all entries, counted from bytes actually read,
    /// and sized for what the import comfortably holds in memory.
    max_total_bytes: u64,
}

const ICS_ZIP_LIMITS: IcsZipLimits = IcsZipLimits {
    max_entries: 1024,
    max_entry_bytes: 25 * 1024 * 1024,
    max_total_bytes: 64 * 1024 * 1024,
};

/// Plain `.ics` imports share the zip per-entry cap so the import flow has
/// one clear maximum payload size regardless of container.
pub const ICS_PLAIN_MAX_BYTES: u64 = 25 * 1024 * 1024;

/// Reads the picked file at `path`: one `.ics` file, or every `.ics` entry of a `.zip` bundle.
pub fn read_ics_import(path: &Path) -> Result<Vec<IcsFile>, String> {
    require_extension(path, &["ics", "zip"], "ICS import")?;
    let is_zip = path
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"));
    if is_zip {
        read_ics_zip_entries_from_path(path)
    } else {
        read_plain_ics_entry_from_path(path).map(|file| vec![file])
    }
}

/// Read every `.ics` entry inside the zip at `path` and return their decoded
/// contents. Used by the calendar import flow so a Google or Apple export
/// (which always arrives as a `.ics.zip` bundle) can be imported in one
/// step instead of forcing the user to unzip first.
///
/// Safety contract:
///
/// - `path` comes from a native picker, never from IPC, and must have a
///   `.zip` extension.
/// - Entry paths are validated through `enclosed_name`, which rejects any
///   entry that tries to escape (zip-slip via `..` or absolute paths).
/// - Encrypted entries are refused; only the deflate feature is enabled.
/// - Declared sizes are an early reject only. The zip reader does not enforce
///   them, so every read goes through a `Take` adapter bounded by the per-entry
///   cap and the bytes left in the aggregate budget, counted from real bytes.
/// - Only entries whose extension matches `.ics` are returned. Anything
///   else (`__MACOSX/`, `.DS_Store`, signature files, archived metadata)
///   is silently skipped so the importer never sees them.
fn read_ics_zip_entries_from_path(path: &Path) -> Result<Vec<IcsFile>, String> {
    read_ics_zip_entries_with_limits(path, ICS_ZIP_LIMITS)
}

fn read_ics_zip_entries_with_limits(
    path: &Path,
    limits: IcsZipLimits,
) -> Result<Vec<IcsFile>, String> {
    require_extension(path, &["zip"], "ICS zip import")?;

    let file = fs::File::open(path).map_err(|e| format!("failed to open zip: {e}"))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("not a valid zip archive: {e}"))?;

    if archive.len() > limits.max_entries {
        return Err(format!(
            "zip has {} entries, exceeding the limit of {}",
            archive.len(),
            limits.max_entries
        ));
    }

    let mut entries: Vec<IcsFile> = Vec::new();
    let mut total_declared: u64 = 0;
    let mut total_read: u64 = 0;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("failed to read zip entry {i}: {e}"))?;

        if entry.is_dir() {
            continue;
        }

        // `enclosed_name` returns `None` for any entry whose path escapes
        // the archive root (zip-slip protection). Treat that as fatal so a
        // tampered bundle is never silently imported.
        let enclosed = match entry.enclosed_name() {
            Some(name) => name,
            None => {
                return Err("zip contains an entry with an unsafe path".to_string());
            }
        };

        let ext_is_ics = enclosed
            .extension()
            .map(|e| e.eq_ignore_ascii_case("ics"))
            .unwrap_or(false);
        if !ext_is_ics {
            continue;
        }

        if entry.encrypted() {
            return Err(format!(
                "zip entry '{}' is encrypted; encrypted .ics imports are not supported",
                enclosed.display()
            ));
        }

        let reported_size = entry.size();
        if reported_size > limits.max_entry_bytes {
            return Err(format!(
                "zip entry '{}' uncompressed size ({reported_size} bytes) exceeds the per-entry limit of {} bytes",
                enclosed.display(),
                limits.max_entry_bytes
            ));
        }
        total_declared = total_declared.saturating_add(reported_size);
        if total_declared > limits.max_total_bytes || total_read >= limits.max_total_bytes {
            return Err(aggregate_limit_error(limits));
        }

        let display_name = enclosed
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("entry-{i}.ics"));

        // Capture only the basename for the frontend before borrowing the
        // entry mutably for the read.
        drop(enclosed);

        // Header sizes can lie, so the read stops one byte past whichever
        // budget is smaller and real byte counts decide which limit failed.
        let remaining_total = limits.max_total_bytes - total_read;
        let read_limit = limits.max_entry_bytes.min(remaining_total);
        let mut bytes = Vec::new();
        entry
            .by_ref()
            .take(read_limit + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("failed to read zip entry '{display_name}': {e}"))?;
        let read = bytes.len() as u64;
        if read > limits.max_entry_bytes {
            return Err(format!(
                "zip entry '{display_name}' exceeds the per-entry size limit during decompression"
            ));
        }
        if read > remaining_total {
            return Err(aggregate_limit_error(limits));
        }
        total_read += read;
        let contents = String::from_utf8(bytes)
            .map_err(|e| format!("failed to read zip entry '{display_name}' as UTF-8: {e}"))?;

        entries.push(IcsFile {
            name: display_name,
            contents,
        });
    }

    Ok(entries)
}

fn aggregate_limit_error(limits: IcsZipLimits) -> String {
    format!(
        "zip total uncompressed size exceeds the limit of {} bytes",
        limits.max_total_bytes
    )
}

/// Reads the `.ics` file at `path`.
fn read_plain_ics_entry_from_path(path: &Path) -> Result<IcsFile, String> {
    require_extension(path, &["ics"], "ICS import")?;
    let contents = read_text_file_capped(path, ICS_PLAIN_MAX_BYTES, "ICS import")?;
    let name = path
        .file_name()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| "calendar.ics".to_string());
    Ok(IcsFile { name, contents })
}

#[cfg(test)]
mod tests;
