//! The background sounds of the library, joined with the files this device plays for them.
//!
//! The vault row of a local sound and the path of its file live in different stores, so every
//! change of one follows the other here.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ganbaru_music_library::{
    MusicLibraryError, MusicLibraryResult, MusicSoundscapeDefinition, MusicSoundscapeWrite,
    soundscapes,
};
use ganbaru_vault::access::VaultAccess;

use crate::library_work::{connect, run_file_work};
#[cfg(desktop)]
use crate::path_authority::{self, MusicPathKind};
use crate::soundscape::is_soundscape_audio_path;
use crate::soundscape_paths;

/// A saved sound, and whether this device now plays another file for it.
pub struct SavedSoundscape {
    pub definition: MusicSoundscapeDefinition,
    pub file_changed: bool,
}

/// Every background sound, with the availability of local files on this device.
pub async fn definitions(
    vault: &VaultAccess,
    db_url: &str,
) -> MusicLibraryResult<Vec<MusicSoundscapeDefinition>> {
    let (_, local_paths) = device_paths(vault)?;
    let pool = connect(vault, db_url).await?;
    run_file_work(vault, async move {
        soundscapes::definitions(&pool, &local_paths).await
    })
    .await
}

/// Creates or changes a background sound and records the file it plays on this device.
///
/// Android names what may be a loop file with `admit_file`, because only the shell can reach the
/// document that the listener picked.
pub async fn upsert(
    vault: &VaultAccess,
    db_url: &str,
    request: MusicSoundscapeWrite,
    #[cfg(target_os = "android")] admit_file: impl FnOnce(&Path) -> Result<(), String> + Send + 'static,
) -> MusicLibraryResult<SavedSoundscape> {
    let (vault_id, local_paths) = device_paths(vault)?;
    let stored_path = local_paths.get(&request.id).cloned();
    if let Some(local_path) = &request.local_path {
        if !is_soundscape_audio_path(Path::new(local_path)) {
            return Err(MusicLibraryError::validation(
                "localPath",
                "must be a supported audio file",
            ));
        }
        #[cfg(desktop)]
        admit_picked_file(vault, local_path).await?;
        #[cfg(target_os = "android")]
        admit_copied_file(vault, local_path, admit_file).await?;
    }
    let pool = connect(vault, db_url).await?;
    let previous_path = stored_path.clone();
    let definition = run_file_work(vault, async move {
        soundscapes::upsert(&pool, request, stored_path.as_deref()).await
    })
    .await?;
    // The row commits first; if this write fails, the sound reads as missing until its file is
    // picked again, and no unchanged row is ever pointed at a different file.
    let changed_path = definition
        .local_path
        .as_deref()
        .filter(|path| previous_path.as_deref() != Some(*path));
    if let Some(path) = changed_path {
        soundscape_paths::set_path(vault, &vault_id, &definition.id, path)
            .map_err(|error| MusicLibraryError::runtime("save soundscape path", error))?;
    }
    Ok(SavedSoundscape {
        file_changed: changed_path.is_some(),
        definition,
    })
}

/// Removes a background sound and forgets its file on this device.
pub async fn remove(
    vault: &VaultAccess,
    db_url: &str,
    soundscape_id: &str,
    expected_version: i64,
) -> MusicLibraryResult<()> {
    let vault_id = active_vault_id(vault)?;
    let pool = connect(vault, db_url).await?;
    soundscapes::remove(&pool, soundscape_id, expected_version).await?;
    soundscape_paths::clear_path(vault, &vault_id, soundscape_id)
        .map_err(|error| MusicLibraryError::runtime("forget soundscape path", error))
}

fn active_vault_id(vault: &VaultAccess) -> MusicLibraryResult<String> {
    vault
        .vault_id()
        .map_err(|error| MusicLibraryError::runtime("resolve soundscape vault", error))
}

/// The active vault ID with this device's local soundscape paths for it.
fn device_paths(vault: &VaultAccess) -> MusicLibraryResult<(String, BTreeMap<String, String>)> {
    let vault_id = active_vault_id(vault)?;
    let paths = soundscape_paths::paths(vault, &vault_id)
        .map_err(|error| MusicLibraryError::runtime("read soundscape paths", error))?;
    Ok((vault_id, paths))
}

/// Admits a loop file the listener picked on this desktop and renews its grant, so later picks
/// do not evict a loop still in use.
#[cfg(desktop)]
async fn admit_picked_file(vault: &VaultAccess, local_path: &str) -> MusicLibraryResult<()> {
    crate::library_files::authorize_file(vault, local_path.to_string(), "localPath").await?;
    let grant = vault.clone();
    let path = PathBuf::from(local_path);
    vault
        .runtime()
        .spawn_blocking(move || path_authority::grant_path(&grant, MusicPathKind::File, &path))
        .await
        .map_err(|error| MusicLibraryError::runtime("renew background audio grant", error))?
        .map_err(|error| MusicLibraryError::runtime("renew background audio grant", error))
}

/// Admits only this device's copy of a picked audio document.
#[cfg(target_os = "android")]
async fn admit_copied_file(
    vault: &VaultAccess,
    local_path: &str,
    admit: impl FnOnce(&Path) -> Result<(), String> + Send + 'static,
) -> MusicLibraryResult<()> {
    let path = PathBuf::from(local_path);
    vault
        .runtime()
        .spawn_blocking(move || admit(&path))
        .await
        .map_err(|error| MusicLibraryError::runtime("check background audio file", error))?
        .map_err(|error| MusicLibraryError::validation("localPath", error))
}
