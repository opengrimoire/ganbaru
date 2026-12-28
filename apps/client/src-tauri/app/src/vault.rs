//! Vault commands, folder pickers, and the shorthands that resolve the vault of an app handle.

#[cfg(target_os = "android")]
use ganbaru_mobile_documents::MobileDocumentsExt;
use ganbaru_sync_replica::backup::VaultManifest;
#[cfg(target_os = "android")]
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{Manager, Runtime};
#[cfg(desktop)]
use tauri_plugin_dialog::{DialogExt, FilePath};

mod config;
mod documents;

// Keep Tauri commands and their generated wrappers at the vault facade.
use access::VaultAccess;
pub use config::*;
pub use documents::*;
pub(crate) use state::*;

pub(crate) mod access;
pub(crate) mod automatic_backup;
pub(crate) mod backup;
pub(crate) mod backup_keys;
pub(crate) mod chat_device_state;
pub(crate) mod database_rollback;
pub(crate) mod devices;
pub(crate) mod encrypted_backup;
pub(crate) mod identity_guard;
mod journal_file;
pub(crate) mod kept_folders;
pub(crate) mod key_protection;
pub(crate) mod music_path_grants;
pub(crate) mod participants;
pub(crate) mod preferences;
#[cfg(any(mobile, test))]
pub(crate) mod process_managers;
pub(crate) mod quiescence;
pub(crate) mod replaced_vaults;
pub(crate) mod rollbacks;
pub(crate) mod runtime_lifecycle;
pub(crate) mod state;
pub(crate) mod sync_state;
#[cfg(test)]
pub(crate) mod test_support;
pub(crate) mod transition_order;
pub(crate) mod vault_lock;
pub(crate) mod working_folders;
pub(crate) mod write_fence;

#[cfg(target_os = "android")]
const MOBILE_VAULT_IMPORT_MAX_FILES: u32 = 100_000;
#[cfg(target_os = "android")]
const MOBILE_VAULT_IMPORT_MAX_BYTES: u64 = 100 * 1024 * 1024 * 1024;
#[cfg(target_os = "android")]
const MOBILE_VAULT_IMPORT_MAX_DEPTH: u32 = 64;

/// Whether the active vault is the untouched Android starter vault. Desktop never has one.
pub(crate) fn untouched_starter_vault<R: Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<bool, String> {
    if !cfg!(mobile) {
        return Ok(false);
    }
    active_vault_is_untouched_starter_in(&app_config_dir(app)?)
}

/// Records that the user entered the app with the starter vault, which makes it user data.
#[tauri::command]
pub fn vault_release_starter(app: tauri::AppHandle) -> Result<(), String> {
    update_app_state(&app, |state| {
        state.starter_vault_id = None;
        Ok(())
    })
}

pub(crate) fn ensure_device_id<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<String, String> {
    ensure_device_id_in(&app_config_dir(app)?)
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultDefaultLocation {
    pub path: String,
    pub parent_path: String,
    pub folder_name: String,
    pub development_build: bool,
    pub places: VaultDefaultPlaces,
}

/// The folder names the operating system gives its usual places, for the setup illustration's sidebar.
///
/// Each is the place's own folder name on disk, so it matches the system rather than the app's language, and is
/// absent where the platform has no such place. The home folder is left out because its name is the user's account.
#[derive(Clone, Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultDefaultPlaces {
    pub desktop: Option<String>,
    pub downloads: Option<String>,
    pub pictures: Option<String>,
}

fn app_config_dir<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<PathBuf, String> {
    app.path().app_config_dir().map_err(|e| e.to_string())
}

/// The vault access of this app, for a service that works without a Tauri handle.
pub(crate) fn access<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<VaultAccess, String> {
    let (Some(pools), Some(write_fence)) = (
        app.try_state::<crate::db::DatabaseState>(),
        app.try_state::<write_fence::VaultWriteFence>(),
    ) else {
        return Err("the vault is still starting; retry in a moment".to_string());
    };
    Ok(VaultAccess::new(
        &app_config_dir(app)?,
        pools.inner().clone(),
        write_fence.inner().clone(),
        tauri::async_runtime::handle().inner().clone(),
    ))
}

/// The preferences of the active vault of this app.
pub(crate) fn preference_service<R: Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<preferences::Preferences, String> {
    let state = app
        .try_state::<Arc<preferences::PreferencesState>>()
        .ok_or("vault preferences are unavailable")?;
    Ok(preferences::Preferences::new(
        access(app)?,
        state.inner().clone(),
    ))
}

/// Keeps the app config directory, which holds device identity, usage spools, and runtime
/// snapshots, accessible only by the current user.
#[cfg(desktop)]
pub(crate) fn secure_app_config_dir<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<(), String> {
    let path = app.path().app_config_dir().map_err(|e| e.to_string())?;
    make_directory_private(&path)
}

pub(crate) fn read_app_state<R: Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<Arc<VaultAppState>, String> {
    read_app_state_in(&app_config_dir(app)?)
}

pub(crate) fn update_app_state<R: Runtime, T>(
    app: &tauri::AppHandle<R>,
    update: impl FnOnce(&mut VaultAppState) -> Result<T, String>,
) -> Result<T, String> {
    update_app_state_in(&app_config_dir(app)?, update)
}

/// Changes the active folder only after every native owner has drained.
#[cfg(desktop)]
async fn select_vault<R: Runtime>(
    app: &tauri::AppHandle<R>,
    info: &VaultInfo,
) -> Result<(), String> {
    select_reserved_vault(app, info, quiescence::reserve_vault_transition()?).await
}

async fn select_reserved_vault<R: Runtime>(
    app: &tauri::AppHandle<R>,
    info: &VaultInfo,
    transition: quiescence::VaultTransition,
) -> Result<(), String> {
    let quiescence =
        begin_reserved_quiescence(app, transition, quiescence::RunningTerminals::Continue).await?;
    let selection_app = app.clone();
    let info = info.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let selected = select_quiesced_vault(&selection_app, &info, &quiescence);
        let resumed = quiescence.finish();
        selected.and(resumed)
    })
    .await
    .map_err(|error| format!("vault selection worker failed: {error}"))?
}

/// Persists the selection of `info` while the caller retains the native and write barriers.
fn select_quiesced_vault<R: Runtime>(
    app: &tauri::AppHandle<R>,
    info: &VaultInfo,
    quiescence: &quiescence::SnapshotQuiescence,
) -> Result<(), String> {
    select_quiesced_vault_in(&app_config_dir(app)?, info, quiescence)
}

/// Drains the native owners of this app before writes are excluded or the active database closes.
pub(crate) async fn begin_reserved_quiescence<R: Runtime>(
    app: &tauri::AppHandle<R>,
    transition: quiescence::VaultTransition,
    running_terminals: quiescence::RunningTerminals,
) -> Result<quiescence::SnapshotQuiescence, String> {
    let participants = app
        .try_state::<participants::TransitionParticipants>()
        .ok_or("the vault is still starting; retry in a moment")?
        .inner()
        .clone();
    quiescence::begin_reserved_quiescence(
        &access(app)?,
        &participants,
        transition,
        running_terminals,
    )
    .await
}

/// Briefly excludes the central writers of this app while a vault snapshot is created.
pub(crate) async fn begin_snapshot_quiescence<R: Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<quiescence::SnapshotQuiescence, String> {
    begin_reserved_quiescence(
        app,
        quiescence::reserve_vault_transition()?,
        quiescence::RunningTerminals::Continue,
    )
    .await
}

#[cfg(desktop)]
pub(crate) async fn pick_folder(
    app: &tauri::AppHandle,
    title: &str,
    start_directory: Option<PathBuf>,
) -> Result<Option<PathBuf>, String> {
    let Some(claim) = crate::native_dialogs::claim_file_dialog() else {
        return Ok(None);
    };
    let mut picker = app.dialog().file().set_title(title);
    if let Some(directory) = start_directory {
        picker = picker.set_directory(directory);
    }
    let (tx, mut rx) = tauri::async_runtime::channel(1);
    picker.pick_folder(move |path| {
        drop(claim);
        let result = path.map(dialog_path).transpose();
        let _ = tx.try_send(result);
    });
    rx.recv()
        .await
        .ok_or_else(|| "folder picker closed without returning a result".to_string())?
}

#[cfg(desktop)]
fn existing_documents_directory(app: &tauri::AppHandle) -> Option<PathBuf> {
    default_data_parent(app).ok().filter(|path| path.is_dir())
}

#[cfg(desktop)]
fn default_data_parent(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let paths = app.path();
    documents_or_home_folder(paths.document_dir().ok(), paths.home_dir().ok())
}

/// The system's Documents folder, or `Documents` in the home folder on a system that configures none, as minimal
/// Linux desktops without XDG user directories do.
#[cfg(desktop)]
fn documents_or_home_folder(
    documents: Option<PathBuf>,
    home: Option<PathBuf>,
) -> Result<PathBuf, String> {
    documents
        .or_else(|| home.map(|home| home.join("Documents")))
        .ok_or_else(|| {
            "find Documents folder: the system names neither a Documents nor a home folder"
                .to_string()
        })
}

#[cfg(mobile)]
fn default_data_parent(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map_err(|e| format!("find private application data folder: {e}"))
}

pub(crate) fn default_vault_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    Ok(default_data_parent(app)?.join(default_vault_name()))
}

fn default_location_from_path(
    path: PathBuf,
    places: VaultDefaultPlaces,
) -> Result<VaultDefaultLocation, String> {
    let parent = path
        .parent()
        .ok_or_else(|| "Ganbaru folder has no parent directory".to_string())?;
    Ok(VaultDefaultLocation {
        path: path_to_string(&path, "Ganbaru folder")?,
        parent_path: path_to_string(parent, "Ganbaru folder parent")?,
        folder_name: default_vault_name().to_string(),
        development_build: is_development_build(),
        places,
    })
}

#[cfg(desktop)]
fn default_places(app: &tauri::AppHandle) -> VaultDefaultPlaces {
    let paths = app.path();
    VaultDefaultPlaces {
        desktop: place_name(paths.desktop_dir()),
        downloads: place_name(paths.download_dir()),
        pictures: place_name(paths.picture_dir()),
    }
}

/// A phone's private storage has no browsable places beside it.
#[cfg(mobile)]
fn default_places(_app: &tauri::AppHandle) -> VaultDefaultPlaces {
    VaultDefaultPlaces::default()
}

/// The last component of a resolved place, when the system has the place and its name is valid Unicode.
#[cfg(desktop)]
fn place_name(dir: tauri::Result<PathBuf>) -> Option<String> {
    dir.ok()?.file_name()?.to_str().map(str::to_owned)
}

async fn create_and_select_vault(
    app: &tauri::AppHandle,
    path: PathBuf,
) -> Result<VaultInfo, String> {
    let transition = quiescence::reserve_vault_transition()?;
    let creation_transition = transition.clone();
    let info = tauri::async_runtime::spawn_blocking(move || {
        let _transition = creation_transition;
        ganbaru_atomic_files::create_private_directories(&path)
            .map_err(|e| format!("create Ganbaru folder: {e}"))?;
        initialize_vault(&path)
    })
    .await
    .map_err(|error| format!("vault creation worker failed: {error}"))??;
    select_reserved_vault(app, &info, transition).await?;
    Ok(info)
}

/// Reports how this process holds its active vault, for the Data settings warning.
#[tauri::command]
pub fn vault_lock_status() -> vault_lock::VaultLockStatus {
    vault_lock::process_vault_lock().status()
}

#[tauri::command]
pub fn vault_default_location(app: tauri::AppHandle) -> Result<VaultDefaultLocation, String> {
    default_location_from_path(default_vault_path(&app)?, default_places(&app))
}

#[tauri::command]
pub async fn vault_use_default(app: tauri::AppHandle) -> Result<VaultInfo, String> {
    let path = default_vault_path(&app)?;
    let creates_vault = !manifest_path(&path).exists();
    let info = create_and_select_vault(&app, path).await?;
    if cfg!(mobile) && creates_vault {
        update_app_state(&app, |state| {
            state.starter_vault_id = Some(info.vault_id.clone());
            Ok(())
        })?;
    }
    Ok(info)
}

#[tauri::command]
pub fn vault_active_info(app: tauri::AppHandle) -> Result<Option<VaultInfo>, String> {
    let Some(path) = read_app_state(&app)?.active_vault_path.clone() else {
        return Ok(None);
    };
    vault_info_from_path(&PathBuf::from(path)).map(Some)
}

#[cfg(desktop)]
#[tauri::command]
pub async fn vault_pick_create(app: tauri::AppHandle) -> Result<Option<VaultInfo>, String> {
    let Some(path) =
        pick_folder(&app, "Select a folder", existing_documents_directory(&app)).await?
    else {
        return Ok(None);
    };
    let info = create_and_select_vault(&app, path).await?;
    Ok(Some(info))
}

#[cfg(desktop)]
#[tauri::command]
pub async fn vault_pick_open(app: tauri::AppHandle) -> Result<Option<VaultInfo>, String> {
    let Some(path) = pick_folder(
        &app,
        "Import Ganbaru folder",
        existing_documents_directory(&app),
    )
    .await?
    else {
        return Ok(None);
    };
    let info = validate_vault_candidate(&path)?;
    select_vault(&app, &info).await?;
    Ok(Some(info))
}

#[cfg(target_os = "android")]
#[tauri::command]
pub async fn vault_pick_open(app: tauri::AppHandle) -> Result<Option<VaultInfo>, String> {
    let transition = quiescence::reserve_vault_transition()?;
    let import_transition = transition.clone();
    let import_app = app.clone();
    let info = tauri::async_runtime::spawn_blocking(move || {
        let _transition = import_transition;
        pick_mobile_vault(&import_app)
    })
    .await
    .map_err(|error| format!("Android vault import worker failed: {error}"))??;
    if let Some(info) = &info {
        select_reserved_vault(&app, info, transition).await?;
    }
    Ok(info)
}

#[cfg(target_os = "android")]
fn pick_mobile_vault(app: &tauri::AppHandle) -> Result<Option<VaultInfo>, String> {
    let target = default_vault_path(app)?;
    let parent = target
        .parent()
        .ok_or_else(|| "Ganbaru folder has no parent directory".to_string())?;
    fs::create_dir_all(parent).map_err(|error| format!("create app data directory: {error}"))?;
    let staging = parent.join(format!(".{}.import", default_vault_name()));
    if staging.exists() {
        fs::remove_dir_all(&staging)
            .map_err(|error| format!("remove stale folder import: {error}"))?;
    }
    if target.exists() {
        if !folder_is_empty(&target)? {
            return Err(
                "the private Ganbaru folder already exists; use it or remove its test data first"
                    .to_string(),
            );
        }
        fs::remove_dir(&target).map_err(|error| format!("remove empty Ganbaru folder: {error}"))?;
    }

    let staging_path = path_to_string(&staging, "folder import staging")?;
    let selected = app.mobile_documents().pick_vault_tree_to_path(
        &staging_path,
        MOBILE_VAULT_IMPORT_MAX_FILES,
        MOBILE_VAULT_IMPORT_MAX_BYTES,
        MOBILE_VAULT_IMPORT_MAX_DEPTH,
    )?;
    if selected.is_none() {
        return Ok(None);
    }

    let result = (|| {
        validate_vault_candidate(&staging)?;
        fs::rename(&staging, &target)
            .map_err(|error| format!("activate imported Ganbaru folder: {error}"))?;
        let info = vault_info_from_path(&target)?;
        Ok(Some(info))
    })();
    if result.is_err() && staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

#[cfg(desktop)]
#[tauri::command]
pub fn vault_reveal_active(app: tauri::AppHandle) -> Result<(), String> {
    let path = active_vault_path(&app)?;
    reveal_folder(&path)
}

pub fn active_vault_path<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<PathBuf, String> {
    active_vault(app).map(|(path, _)| path)
}

/// Resolve the active folder and its validated marker with one marker read.
fn active_vault<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<(PathBuf, VaultManifest), String> {
    active_vault_in(&app_config_dir(app)?)
}

/// Background observation waits during onboarding or after a selected folder was deleted.
/// Invalid manifests and filesystem access errors remain explicit failures.
#[cfg(desktop)]
pub(crate) fn available_active_vault_path<R: Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<Option<PathBuf>, String> {
    available_active_vault_path_in(&app_config_dir(app)?)
}

pub(crate) fn active_writable_vault_path<R: Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<WritableVaultPath, String> {
    writable_vault_path_in(
        &app_config_dir(app)?,
        app.state::<write_fence::VaultWriteFence>().inner(),
    )
}

pub(crate) fn active_vault_id<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<String, String> {
    active_vault(app).map(|(_, manifest)| manifest.vault_id)
}

#[cfg(desktop)]
pub fn active_database_path<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<PathBuf, String> {
    Ok(database_path(&active_vault_path(app)?))
}

#[cfg(desktop)]
fn dialog_path(path: FilePath) -> Result<PathBuf, String> {
    path.into_path()
        .map_err(|e| format!("selected path is not a local file: {e}"))
}

#[cfg(target_os = "linux")]
#[cfg(desktop)]
pub(crate) fn reveal_folder(path: &Path) -> Result<(), String> {
    spawn_file_manager_command("xdg-open", [path.as_os_str()])
}

#[cfg(target_os = "macos")]
#[cfg(desktop)]
pub(crate) fn reveal_folder(path: &Path) -> Result<(), String> {
    spawn_file_manager_command("open", [path.as_os_str()])
}

#[cfg(windows)]
#[cfg(desktop)]
pub(crate) fn reveal_folder(path: &Path) -> Result<(), String> {
    spawn_file_manager_command("explorer.exe", [path.as_os_str()])
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
#[cfg(desktop)]
pub(crate) fn reveal_folder(_path: &Path) -> Result<(), String> {
    Err("opening Ganbaru folders is not implemented for this platform".to_string())
}

#[cfg(desktop)]
fn spawn_file_manager_command<I, S>(program: &str, args: I) -> Result<(), String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("open Ganbaru folder: {e}"))
}

#[cfg(test)]
mod tests;
