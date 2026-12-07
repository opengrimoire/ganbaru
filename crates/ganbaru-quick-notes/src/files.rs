//! Content-addressed note files shared by images and recordings: a file is named by the
//! lowercase hex SHA-256 of its bytes and the extension of its type, written through a synced
//! temporary file and a rename, and read back only when its bytes still match its name.

use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::Path;
use std::time::SystemTime;

use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};

/// Whether `value` is a lowercase hex SHA-256 digest.
pub(crate) fn is_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Lowercase hex SHA-256 of `bytes`.
pub(crate) fn hex_digest(bytes: &[u8]) -> String {
    digest(&SHA256, bytes)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn temporary_suffix() -> Result<String, String> {
    let mut nonce = [0_u8; 8];
    SystemRandom::new()
        .fill(&mut nonce)
        .map_err(|_| "secure random generator is unavailable".to_string())?;
    Ok(nonce.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Writes a content-addressed file through a synced temporary file and a rename, so a crash
/// never leaves a partial file under the final name. `label` names the kind of file in errors.
///
/// An identical file that already exists is kept and its modification time refreshed, so
/// cleanup treats it as new for the grace period.
pub(crate) fn write_content_file(
    dir: &Path,
    name: &str,
    bytes: &[u8],
    label: &str,
) -> Result<(), String> {
    let path = dir.join(name);
    match fs::symlink_metadata(&path) {
        // A damaged file with the right length is replaced below like any other mismatch.
        Ok(existing)
            if existing.is_file()
                && existing.len() == bytes.len() as u64
                && fs::read(&path).is_ok_and(|current| current == bytes) =>
        {
            let file = fs::OpenOptions::new()
                .write(true)
                .open(&path)
                .map_err(|error| format!("open quick note {label}: {error}"))?;
            return file
                .set_modified(SystemTime::now())
                .map_err(|error| format!("refresh quick note {label}: {error}"));
        }
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(format!("inspect quick note {label}: {error}")),
    }
    fs::create_dir_all(dir).map_err(|error| format!("create quick note {label}s: {error}"))?;
    let temporary = dir.join(format!(".{name}.{}.tmp", temporary_suffix()?));
    let written = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, &path)
    })();
    if let Err(error) = written {
        // The temporary file holds nothing a later write needs; cleanup also removes it.
        let _ = fs::remove_file(&temporary);
        return Err(format!("write quick note {label}: {error}"));
    }
    sync_dir(dir, label)
}

/// Persists the rename. Windows cannot open a directory for syncing and orders the rename
/// itself, so only Unix syncs.
#[cfg(unix)]
fn sync_dir(dir: &Path, label: &str) -> Result<(), String> {
    fs::File::open(dir)
        .and_then(|directory| directory.sync_all())
        .map_err(|error| format!("sync quick note {label}s: {error}"))
}

#[cfg(not(unix))]
fn sync_dir(_dir: &Path, _label: &str) -> Result<(), String> {
    Ok(())
}

/// Reads a file, or none when it holds more than `max_bytes`.
pub(crate) fn read_capped(path: &Path, max_bytes: u32) -> std::io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(u64::from(max_bytes) + 1)
        .read_to_end(&mut bytes)?;
    Ok((bytes.len() <= max_bytes as usize).then_some(bytes))
}

/// Reads a content-addressed file, or none when it is missing, not a regular file, larger than
/// `max_bytes`, or no longer matches `sha256`.
pub(crate) fn read_verified(
    path: &Path,
    sha256: &str,
    max_bytes: u32,
    label: &str,
) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => return Ok(None),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("inspect quick note {label}: {error}")),
    }
    let bytes = read_capped(path, max_bytes)
        .map_err(|error| format!("read quick note {label}: {error}"))?;
    Ok(bytes.filter(|bytes| hex_digest(bytes) == sha256))
}
