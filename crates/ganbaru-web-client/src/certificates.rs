//! The certificates that Android trusts, read from the files that its own Java code reads.

use std::path::{Path, PathBuf};

use reqwest::Certificate;

/// Where Android keeps its certificates, the updatable ones first.
#[cfg(target_os = "android")]
const SYSTEM: [&str; 2] = [
    "/apex/com.android.conscrypt/cacerts",
    "/system/etc/security/cacerts",
];

/// The certificates that this device trusts. They are read once for each run of the app.
#[cfg(target_os = "android")]
pub(crate) fn of_android() -> Result<Vec<Certificate>, String> {
    static TRUSTED: std::sync::OnceLock<Vec<Certificate>> = std::sync::OnceLock::new();
    if let Some(certificates) = TRUSTED.get() {
        return Ok(certificates.clone());
    }
    let certificates = trusted(&SYSTEM.map(PathBuf::from), &turned_off_folder())?;
    Ok(TRUSTED.get_or_init(|| certificates).clone())
}

/// Where Android records the system certificates that the person turned off in its settings.
#[cfg(target_os = "android")]
fn turned_off_folder() -> PathBuf {
    use std::os::unix::fs::MetadataExt;
    /// Android gives each of its users this many user IDs.
    const IDS_PER_USER: u32 = 100_000;
    let user = std::fs::metadata("/proc/self").map_or(0, |process| process.uid() / IDS_PER_USER);
    PathBuf::from(format!("/data/misc/user/{user}/cacerts-removed"))
}

/// The certificates in the first of `folders` that has any, without the ones whose file name is
/// also in `turned_off`.
fn trusted(folders: &[PathBuf], turned_off: &Path) -> Result<Vec<Certificate>, String> {
    for folder in folders {
        let Ok(entries) = std::fs::read_dir(folder) else {
            continue;
        };
        let certificates: Vec<Certificate> = entries
            .filter_map(Result::ok)
            .filter(|entry| !turned_off.join(entry.file_name()).exists())
            .filter_map(|entry| std::fs::read(entry.path()).ok())
            .filter_map(|file| Certificate::from_pem_bundle(&file).ok())
            .flatten()
            .collect();
        if !certificates.is_empty() {
            return Ok(certificates);
        }
    }
    Err("the system has no readable certificates".into())
}

#[cfg(test)]
mod tests;
