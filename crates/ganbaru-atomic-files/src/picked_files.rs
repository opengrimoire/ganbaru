//! Checks and bounded reads of text files a person picked, whose path and size are untrusted.

use std::fs;
use std::io::Read;
use std::path::Path;

/// Refuses a relative path, which would depend on the working directory of the process.
pub fn require_absolute_path(path: &Path) -> Result<(), String> {
    if path.is_absolute() {
        Ok(())
    } else {
        Err("path must be absolute".to_string())
    }
}

/// Refuses a relative path and an extension outside `allowed`. `label` names the file in the
/// error.
pub fn require_extension(path: &Path, allowed: &[&str], label: &str) -> Result<(), String> {
    require_absolute_path(path)?;
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    if allowed
        .iter()
        .any(|allowed_ext| ext.eq_ignore_ascii_case(allowed_ext))
    {
        Ok(())
    } else {
        Err(format!(
            "{label} file must use one of: {}",
            allowed.join(", ")
        ))
    }
}

/// Reads UTF-8 text from `reader`, stopping one byte past `max_bytes` to refuse longer content.
pub fn read_utf8_capped(
    reader: &mut impl Read,
    max_bytes: u64,
    label: &str,
) -> Result<String, String> {
    let mut contents = String::new();
    let mut limited = reader.take(max_bytes + 1);
    limited
        .read_to_string(&mut contents)
        .map_err(|e| format!("failed to read {label} as UTF-8: {e}"))?;
    if contents.len() as u64 > max_bytes {
        return Err(format!("{label} exceeds the limit of {max_bytes} bytes"));
    }
    Ok(contents)
}

/// Reads the UTF-8 text file at the absolute `path`, up to `max_bytes`.
pub fn read_text_file_capped(path: &Path, max_bytes: u64, label: &str) -> Result<String, String> {
    require_absolute_path(path)?;
    let metadata = fs::metadata(path).map_err(|e| format!("failed to inspect {label}: {e}"))?;
    if metadata.len() > max_bytes {
        return Err(format!(
            "{label} is {} bytes, exceeding the limit of {max_bytes} bytes",
            metadata.len()
        ));
    }

    let mut file = fs::File::open(path).map_err(|e| format!("failed to open {label}: {e}"))?;
    read_utf8_capped(&mut file, max_bytes, label)
}

#[cfg(test)]
mod tests;
