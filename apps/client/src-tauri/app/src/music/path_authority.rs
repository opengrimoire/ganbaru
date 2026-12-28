//! Desktop authority for Music file paths that arrive from the webview.
//!
//! A path is usable only when a folder or file the user granted on this device covers it:
//! a native picker result or a root binding of the active vault. Grants persist in
//! device-local app state so restored sessions keep playing after a restart. Coverage is
//! lexical, so symlinks the user placed inside a granted folder keep working, while `..`
//! segments and device namespaces are rejected before any filesystem call. Network shares
//! are reachable only through such a grant.

#[cfg(desktop)]
use crate::vault::music_path_grants::is_covered;
#[cfg(desktop)]
pub(crate) use crate::vault::music_path_grants::{
    MusicPathError, MusicPathKind, PathKey, path_key,
};
#[cfg(desktop)]
use std::{
    fs,
    path::{Path, PathBuf},
};
#[cfg(desktop)]
use tauri::Runtime;

/// Records a picker result in device-local app state. Callers must not hold
/// an app state update, because this takes the same lock.
#[cfg(desktop)]
pub(crate) fn grant_path<R: Runtime>(
    app: &tauri::AppHandle<R>,
    kind: MusicPathKind,
    path: &Path,
) -> Result<(), String> {
    crate::vault::update_app_state(app, |state| {
        state.music_path_grants.grant(kind, path);
        Ok(())
    })
}

#[cfg(desktop)]
fn bound_roots(state: &crate::vault::VaultAppState, vault_id: Option<&str>) -> Vec<PathKey> {
    vault_id
        .and_then(|vault_id| state.music_root_bindings.get(vault_id))
        .into_iter()
        .flat_map(|bindings| bindings.values())
        .filter_map(|folder| path_key(Path::new(folder)).ok())
        .collect()
}

/// Reports whether this device granted the path, without touching the filesystem.
#[cfg(desktop)]
pub(crate) fn is_granted<R: Runtime>(
    app: &tauri::AppHandle<R>,
    key: &PathKey,
    kind: MusicPathKind,
) -> bool {
    let Ok(state) = crate::vault::read_app_state(app) else {
        return false;
    };
    if is_covered(key, kind, state.music_path_grants.keys(), &[]) {
        return true;
    }
    // Resolving the active vault reads its marker, so it runs only when no grant matched.
    let vault_id = crate::vault::active_vault_id(app).ok();
    is_covered(key, kind, [], &bound_roots(&state, vault_id.as_deref()))
}

/// Checks the file type with `stat`, which never opens the path and so never blocks on a
/// FIFO or device node.
#[cfg(desktop)]
pub(crate) fn require_kind(path: &Path, kind: MusicPathKind) -> Result<(), MusicPathError> {
    let metadata = fs::metadata(path).map_err(|_| MusicPathError::Unavailable)?;
    let matches = match kind {
        MusicPathKind::File => metadata.is_file(),
        MusicPathKind::Folder => metadata.is_dir(),
    };
    if matches {
        Ok(())
    } else {
        Err(MusicPathError::WrongKind)
    }
}

/// Resolves a webview path that a grant or root binding on this device covers.
#[cfg(desktop)]
pub(crate) fn authorize<R: Runtime>(
    app: &tauri::AppHandle<R>,
    path: &str,
    kind: MusicPathKind,
) -> Result<PathBuf, MusicPathError> {
    let path = PathBuf::from(path);
    let key = path_key(&path)?;
    if !is_granted(app, &key, kind) {
        return Err(MusicPathError::NotGranted);
    }
    require_kind(&path, kind)?;
    Ok(path)
}

#[cfg(all(test, desktop))]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn bound_roots_of_the_active_vault_cover_paths_without_any_grant() {
        let mut state = crate::vault::VaultAppState::default();
        state.music_root_bindings.insert(
            "vault-1".to_string(),
            [("root".to_string(), "/mnt/nas/Music".to_string())].into(),
        );
        let key = |path: &str| path_key(Path::new(path)).unwrap();
        let file = key("/mnt/nas/Music/a.flac");
        let roots = bound_roots(&state, Some("vault-1"));
        assert!(is_covered(&file, MusicPathKind::File, [], &roots));
        assert!(!is_covered(
            &key("/mnt/nas/Pictures/a.png"),
            MusicPathKind::File,
            [],
            &roots
        ));
        let other_vault = bound_roots(&state, Some("vault-2"));
        assert!(!is_covered(&file, MusicPathKind::File, [], &other_vault));
        assert!(bound_roots(&state, None).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn kind_checks_reject_fifos_and_folders_without_opening_them() {
        let root = std::env::temp_dir().join(format!("music-kind-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let fifo = root.join("pipe.mp3");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        assert_eq!(
            require_kind(&fifo, MusicPathKind::File),
            Err(MusicPathError::WrongKind)
        );
        assert_eq!(
            require_kind(&root, MusicPathKind::File),
            Err(MusicPathError::WrongKind)
        );
        assert_eq!(require_kind(&root, MusicPathKind::Folder), Ok(()));
        fs::remove_dir_all(&root).unwrap();
    }
}
