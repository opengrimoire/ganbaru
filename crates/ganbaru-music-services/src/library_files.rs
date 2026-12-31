//! Library changes that read local music files: a folder refresh, a relink, and an item repair.
//!
//! Each one reads only folders and files that this device granted, whatever the caller names.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use ganbaru_music_library::{
    MusicAvailableRootPath, MusicItemRepairApply, MusicItemRepairPreview, MusicLibraryError,
    MusicLibraryResult, MusicLocalRefreshRequest, MusicRefreshJobProgress, MusicRelinkPlanRequest,
    MusicRelinkPlanSummary, MusicWriteReceipt, item_repair, local_refresh, relink,
};
use ganbaru_vault::access::VaultAccess;

use crate::library_work::{connect, run_file_work};
use crate::path_authority::{self, MusicPathError, MusicPathKind};

/// Starts a refresh of one bound folder in the background and returns its first progress.
pub async fn start_refresh(
    vault: &VaultAccess,
    db_url: &str,
    request: MusicLocalRefreshRequest,
) -> MusicLibraryResult<MusicRefreshJobProgress> {
    let pool = connect(vault, db_url).await?;
    let request = bind_refresh_request(vault, request)?;
    let progress = local_refresh::prepare(&pool, &request).await?;
    let runtime = vault.runtime().clone();
    vault.runtime().spawn_blocking(move || {
        let _ = runtime.block_on(local_refresh::run_prepared(&pool, request));
    });
    Ok(progress)
}

/// Plans how the items of a source map to the files of a replacement folder.
pub async fn create_relink_plan(
    vault: &VaultAccess,
    db_url: &str,
    request: MusicRelinkPlanRequest,
) -> MusicLibraryResult<MusicRelinkPlanSummary> {
    let folder = request.replacement_folder_path.clone();
    let check = vault.clone();
    vault
        .runtime()
        .spawn_blocking(move || path_authority::authorize(&check, &folder, MusicPathKind::Folder))
        .await
        .map_err(|error| MusicLibraryError::runtime("authorize relink folder", error))?
        .map_err(|error| path_error("replacementFolderPath", error))?;
    let pool = connect(vault, db_url).await?;
    run_file_work(
        vault,
        async move { relink::create_plan(&pool, request).await },
    )
    .await
}

/// Compares a missing item with the file that the user chose for it.
pub async fn preview_item_repair(
    vault: &VaultAccess,
    db_url: &str,
    item_id: String,
    file_path: String,
) -> MusicLibraryResult<MusicItemRepairPreview> {
    authorize_file(vault, file_path.clone(), "filePath").await?;
    let pool = connect(vault, db_url).await?;
    run_file_work(vault, async move {
        item_repair::preview(&pool, &item_id, &file_path).await
    })
    .await
}

/// Points a missing item at the file that the user chose, and grants the folder of that file.
pub async fn apply_item_repair(
    vault: &VaultAccess,
    db_url: &str,
    request: MusicItemRepairApply,
) -> MusicLibraryResult<MusicWriteReceipt> {
    // Repair binds a new root to the chosen file's own folder, so the request must name
    // exactly that file's parent and name before the folder is granted.
    let folder = PathBuf::from(&request.folder_path);
    let mut names = Path::new(&request.relative_path).components();
    let (Some(Component::Normal(_)), None) = (names.next(), names.next()) else {
        return Err(MusicLibraryError::validation(
            "relativePath",
            "must be the repaired file name",
        ));
    };
    let file = folder.join(&request.relative_path);
    authorize_file(vault, file.to_string_lossy().into_owned(), "folderPath").await?;
    let pool = connect(vault, db_url).await?;
    let receipt = run_file_work(
        vault,
        async move { item_repair::apply(&pool, request).await },
    )
    .await?;
    let grant = vault.clone();
    vault
        .runtime()
        .spawn_blocking(move || path_authority::grant_path(&grant, MusicPathKind::Folder, &folder))
        .await
        .map_err(|error| MusicLibraryError::runtime("grant repaired folder", error))?
        .map_err(|error| MusicLibraryError::runtime("grant repaired folder", error))?;
    Ok(receipt)
}

/// Maps a refused Music path to a path-free validation error on the named field.
fn path_error(field: &str, error: MusicPathError) -> MusicLibraryError {
    MusicLibraryError::validation(field, error.message())
}

/// Authorizes a named file path off the async runtime, because `stat` can block on network
/// shares.
pub(crate) async fn authorize_file(
    vault: &VaultAccess,
    path: String,
    field: &str,
) -> MusicLibraryResult<()> {
    let check = vault.clone();
    vault
        .runtime()
        .spawn_blocking(move || path_authority::authorize(&check, &path, MusicPathKind::File))
        .await
        .map_err(|error| MusicLibraryError::runtime("authorize music file", error))?
        .map(|_| ())
        .map_err(|error| path_error(field, error))
}

/// Replaces the folders that a caller names with this device's root bindings for the active
/// vault, so a scan only ever reads folders the user chose here.
fn bind_refresh_request(
    vault: &VaultAccess,
    request: MusicLocalRefreshRequest,
) -> MusicLibraryResult<MusicLocalRefreshRequest> {
    let vault_id = vault
        .vault_id()
        .map_err(|error| MusicLibraryError::runtime("resolve active vault", error))?;
    let state = vault
        .app_state()
        .map_err(|error| MusicLibraryError::runtime("read music root bindings", error))?;
    apply_native_bindings(request, state.music_root_bindings.get(&vault_id))
}

fn apply_native_bindings(
    mut request: MusicLocalRefreshRequest,
    bindings: Option<&BTreeMap<String, String>>,
) -> MusicLibraryResult<MusicLocalRefreshRequest> {
    request.folder_path = bindings
        .and_then(|bindings| bindings.get(&request.root_id))
        .cloned()
        .ok_or_else(|| MusicLibraryError::validation("rootId", "has no folder on this device"))?;
    request.available_roots = bindings
        .into_iter()
        .flatten()
        .map(|(root_id, folder_path)| MusicAvailableRootPath {
            root_id: root_id.clone(),
            folder_path: folder_path.clone(),
        })
        .collect();
    Ok(request)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(root_id: &str, folder_path: &str) -> MusicLocalRefreshRequest {
        MusicLocalRefreshRequest {
            job_id: "job".into(),
            root_id: root_id.into(),
            collection_id: "collection".into(),
            folder_path: folder_path.into(),
            available_roots: vec![MusicAvailableRootPath {
                root_id: "forged".into(),
                folder_path: "/".into(),
            }],
            requested_at_ms: 0,
        }
    }

    #[test]
    fn refresh_scans_only_the_native_binding_whatever_the_request_names() {
        let bindings = BTreeMap::from([
            ("soundtracks".to_string(), "/music/soundtracks".to_string()),
            ("ambient".to_string(), "/music/ambient".to_string()),
        ]);
        let bound = apply_native_bindings(request("soundtracks", "/"), Some(&bindings)).unwrap();
        assert_eq!(bound.folder_path, "/music/soundtracks");
        let mut roots: Vec<_> = bound
            .available_roots
            .iter()
            .map(|root| (root.root_id.as_str(), root.folder_path.as_str()))
            .collect();
        roots.sort();
        assert_eq!(
            roots,
            [
                ("ambient", "/music/ambient"),
                ("soundtracks", "/music/soundtracks")
            ]
        );
    }

    #[test]
    fn refresh_of_a_root_unbound_on_this_device_is_refused() {
        let bindings = BTreeMap::from([("ambient".to_string(), "/music/ambient".to_string())]);
        assert!(apply_native_bindings(request("soundtracks", "/music"), Some(&bindings)).is_err());
        assert!(apply_native_bindings(request("soundtracks", "/music"), None).is_err());
    }
}
