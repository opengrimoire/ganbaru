//! Vault filesystem layer.
//!
//! The vault holds portable user data. The Tauri app config directory stores
//! only the active vault pointer and device-local runtime files.
//!
//! Writes are atomic: serialize to an exclusively created, randomly named
//! temporary file, fsync, rename. A crash mid-write leaves either the previous
//! good file or an ignored temporary file. Vault entries the app manages must
//! not be symlinks; see `reject_symlinked_vault_entries`.

use crate::db::resolved_vault::{ResolvedVault, resolved_vault};
use chrono::{DateTime, SecondsFormat, Utc};
use ganbaru_atomic_files::FileAccess;
#[cfg(target_os = "android")]
use ganbaru_mobile_documents::MobileDocumentsExt;
use ganbaru_sync_replica::backup::{
    MAX_VAULT_MANIFEST_BYTES, VAULT_APP_MARKER, VAULT_SCHEMA_VERSION, VaultManifest,
    parse_vault_manifest,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use tauri::{Manager, Runtime};
#[cfg(desktop)]
use tauri_plugin_dialog::{DialogExt, FilePath};
use transition_order::TransitionOwner;

static APP_STATE: std::sync::Mutex<Option<CachedAppState>> = std::sync::Mutex::new(None);
static CONFIG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

mod config;
mod documents;

// Keep Tauri commands and their generated wrappers at the vault facade.
pub use config::*;
pub use documents::*;

pub(crate) mod automatic_backup;
pub(crate) mod backup;
pub(crate) mod chat_device_state;
pub(crate) mod database_rollback;
pub(crate) mod devices;
pub(crate) mod encrypted_backup;
pub(crate) mod identity_guard;
mod journal_file;
pub(crate) mod kept_folders;
pub(crate) mod key_protection;
pub(crate) mod music_path_grants;
pub(crate) mod preferences;
#[cfg(any(mobile, test))]
pub(crate) mod process_managers;
pub(crate) mod quiescence;
pub(crate) mod replaced_vaults;
pub(crate) mod runtime_lifecycle;
mod transition_order;
pub(crate) mod vault_lock;
pub(crate) mod write_fence;

pub const APP_SQLITE_FILE: &str = ganbaru_sync_replica::backup::DATABASE_FILE;
const PRODUCTION_VAULT_NAME: &str = "Ganbaru";
const DEVELOPMENT_VAULT_NAME: &str = "Ganbaru Dev";
const APP_STATE_FILE: &str = "app-state.json";
const VAULT_MANIFEST_FILE: &str = ganbaru_sync_replica::backup::VAULT_MANIFEST_FILE;
const MAX_RECENT_VAULTS: usize = 8;
#[cfg(target_os = "android")]
const MOBILE_VAULT_IMPORT_MAX_FILES: u32 = 100_000;
#[cfg(target_os = "android")]
const MOBILE_VAULT_IMPORT_MAX_BYTES: u64 = 100 * 1024 * 1024 * 1024;
#[cfg(target_os = "android")]
const MOBILE_VAULT_IMPORT_MAX_DEPTH: u32 = 64;

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultAppState {
    #[serde(deserialize_with = "required_nullable")]
    pub device_id: Option<String>,
    #[serde(deserialize_with = "required_nullable")]
    pub active_vault_path: Option<String>,
    pub recent_vault_paths: Vec<String>,
    pub music_root_bindings: BTreeMap<String, BTreeMap<String, String>>,
    pub project_working_folders: ganbaru_working_folders::WorkingFolderDeviceState,
    pub chat: chat_device_state::ChatDeviceState,
    pub music_path_grants: music_path_grants::MusicPathGrantState,
    /// Local soundscape file paths by vault ID and sound ID; the vault keeps only the identities.
    pub music_soundscape_paths: BTreeMap<String, BTreeMap<String, String>>,
    /// Android starter vault this installation created and the user has not entered yet. Only
    /// native code sets it, and selecting any other vault or entering the app clears it.
    #[serde(deserialize_with = "required_nullable")]
    pub starter_vault_id: Option<String>,
}

/// Whether the active vault is the untouched starter vault, which a first enrollment may replace
/// without a portable backup.
fn is_untouched_starter(state: &VaultAppState, active_vault_id: &str) -> bool {
    state.starter_vault_id.as_deref() == Some(active_vault_id)
}

/// Forgets the starter vault once another vault is selected, so the record never returns.
fn forget_starter_unless(state: &mut VaultAppState, selected_vault_id: &str) {
    state
        .starter_vault_id
        .take_if(|starter| starter != selected_vault_id);
}

/// Whether the active vault is the untouched Android starter vault. Desktop never has one.
pub(crate) fn untouched_starter_vault<R: Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<bool, String> {
    if !cfg!(mobile) {
        return Ok(false);
    }
    let state = read_app_state(app)?;
    if state.starter_vault_id.is_none() {
        return Ok(false);
    }
    Ok(is_untouched_starter(&state, &active_vault_id(app)?))
}

/// Records that the user entered the app with the starter vault, which makes it user data.
#[tauri::command]
pub fn vault_release_starter(app: tauri::AppHandle) -> Result<(), String> {
    update_app_state(&app, |state| {
        state.starter_vault_id = None;
        Ok(())
    })
}

fn required_nullable<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    <Option<T> as serde::Deserialize>::deserialize(deserializer)
}

pub(crate) fn ensure_device_id<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<String, String> {
    ensure_device_id_in(&app_config_dir(app)?)
}

/// The device id stored in the app config directory `config_dir`. The first use creates the
/// pairing identity the id derives from, whether or not device enrollment is enabled. A stored id
/// keeps serving local data when the pairing state is unreadable.
pub(crate) fn ensure_device_id_in(config_dir: &Path) -> Result<String, String> {
    // Most calls find the identity already stored; avoid cloning device state for an update.
    if let Some(device_id) = read_app_state_in(config_dir)?
        .device_id
        .as_ref()
        .filter(|value| !value.trim().is_empty())
    {
        return Ok(device_id.clone());
    }
    // Minted outside the app state lock, because it writes the pairing state.
    let minted = ganbaru_sync_network::pairing::ensure_device_identity(config_dir)?;
    update_app_state_in(config_dir, |state| {
        if let Some(device_id) = state
            .device_id
            .as_ref()
            .filter(|value| !value.trim().is_empty())
        {
            return Ok(device_id.clone());
        }
        state.device_id = Some(minted.clone());
        Ok(minted)
    })
}

/// Stores the device id of the pairing identity as the one this installation uses.
pub(crate) fn record_device_id_in(config_dir: &Path, device_id: &str) -> Result<(), String> {
    if read_app_state_in(config_dir)?.device_id.as_deref() == Some(device_id) {
        return Ok(());
    }
    update_app_state_in(config_dir, |state| {
        state.device_id = Some(device_id.to_string());
        Ok(())
    })
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultInfo {
    pub path: String,
    pub database_path: String,
    pub vault_id: String,
    pub display_name: String,
    /// Whether the call that returned this info created the vault, rather than opening one already on disk.
    pub created: bool,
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

fn app_state_path_in(config_dir: &Path) -> PathBuf {
    config_dir.join(APP_STATE_FILE)
}

fn read_app_state_from_path(path: &Path) -> Result<VaultAppState, String> {
    if !path.exists() {
        return Ok(VaultAppState::default());
    }
    let contents = fs::read_to_string(path).map_err(|e| format!("read app state: {e}"))?;
    serde_json::from_str(&contents).map_err(|e| format!("parse app state: {e}"))
}

/// File identity used to detect app state changes made outside this process.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct AppStateStamp {
    len: u64,
    modified: std::time::SystemTime,
}

/// Parsed app state shared by readers until its file changes.
struct CachedAppState {
    path: PathBuf,
    stamp: Option<AppStateStamp>,
    state: Arc<VaultAppState>,
}

fn app_state_stamp(path: &Path) -> Result<Option<AppStateStamp>, String> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("inspect app state: {error}")),
    };
    let modified = metadata
        .modified()
        .map_err(|error| format!("inspect app state modification time: {error}"))?;
    Ok(Some(AppStateStamp {
        len: metadata.len(),
        modified,
    }))
}

/// Return the cached state, parsing the file only when it is new or changed.
///
/// Background owners resolve the active folder several times per second, so
/// reparsing the whole device state on each lookup is not acceptable.
fn cached_app_state(
    cache: &mut Option<CachedAppState>,
    path: &Path,
) -> Result<Arc<VaultAppState>, String> {
    // Stamp before reading so a concurrent external write is detected on the next lookup.
    let stamp = app_state_stamp(path)?;
    if let Some(cached) = cache
        .as_ref()
        .filter(|cached| cached.path == path && cached.stamp == stamp)
    {
        return Ok(Arc::clone(&cached.state));
    }
    let state = Arc::new(read_app_state_from_path(path)?);
    *cache = Some(CachedAppState {
        path: path.to_path_buf(),
        stamp,
        state: Arc::clone(&state),
    });
    Ok(state)
}

#[cfg(test)]
fn write_app_state_to_path(path: &Path, state: &VaultAppState) -> Result<(), String> {
    let json = serde_json::to_string_pretty(state).map_err(|e| e.to_string())?;
    write_app_state_json(path, &json)
}

fn write_app_state_json(path: &Path, json: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create app config dir: {e}"))?;
    }
    write_text_file_atomically(path, json, FileAccess::OwnerOnly)
}

/// Keeps the app config directory, which holds device identity, usage spools, and runtime
/// snapshots, accessible only by the current user.
#[cfg(desktop)]
pub(crate) fn secure_app_config_dir<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<(), String> {
    let path = app.path().app_config_dir().map_err(|e| e.to_string())?;
    make_directory_private(&path)
}

/// Creates `path` with owner-only access, or removes group and other access from an existing
/// directory on Unix. A symlinked directory is left as the user arranged it. On Windows the
/// per-user profile already limits access.
#[cfg(any(desktop, test))]
fn make_directory_private(path: &Path) -> Result<(), String> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(path)
        .map_err(|e| format!("create app config dir: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let metadata =
            fs::symlink_metadata(path).map_err(|e| format!("inspect app config dir: {e}"))?;
        let mode = metadata.permissions().mode();
        if metadata.is_dir() && mode & 0o077 != 0 {
            fs::set_permissions(path, fs::Permissions::from_mode(mode & !0o077))
                .map_err(|e| format!("restrict app config dir: {e}"))?;
        }
    }
    Ok(())
}

pub(crate) fn read_app_state<R: Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<Arc<VaultAppState>, String> {
    read_app_state_in(&app_config_dir(app)?)
}

/// The device state stored in the app config directory `config_dir`.
pub(crate) fn read_app_state_in(config_dir: &Path) -> Result<Arc<VaultAppState>, String> {
    let mut cache = APP_STATE
        .lock()
        .map_err(|_| "app state lock is unavailable".to_string())?;
    cached_app_state(&mut cache, &app_state_path_in(config_dir))
}

pub(crate) fn update_app_state<R: Runtime, T>(
    app: &tauri::AppHandle<R>,
    update: impl FnOnce(&mut VaultAppState) -> Result<T, String>,
) -> Result<T, String> {
    update_app_state_in(&app_config_dir(app)?, update)
}

/// Updates the device state stored in the app config directory `config_dir`.
fn update_app_state_in<T>(
    config_dir: &Path,
    update: impl FnOnce(&mut VaultAppState) -> Result<T, String>,
) -> Result<T, String> {
    let mut cache = APP_STATE
        .lock()
        .map_err(|_| "app state lock is unavailable".to_string())?;
    let path = app_state_path_in(config_dir);
    let current = cached_app_state(&mut cache, &path)?;
    let mut state = VaultAppState::clone(&current);
    let result = update(&mut state)?;
    // Idempotent updates must not rewrite and fsync the file.
    let stored = cache.as_ref().is_some_and(|cached| cached.stamp.is_some());
    if stored && state == *current {
        return Ok(result);
    }
    let json = serde_json::to_string_pretty(&state).map_err(|e| e.to_string())?;
    let written = write_app_state_json(&path, &json);
    // A failed write may still have replaced the file, so the resolved vault goes either way.
    if state.active_vault_path != current.active_vault_path {
        resolved_vault().invalidate();
    }
    written?;
    *cache = match app_state_stamp(&path) {
        Ok(stamp) => Some(CachedAppState {
            path,
            stamp,
            state: Arc::new(state),
        }),
        // The write succeeded; the next lookup reparses the file instead of trusting a stale stamp.
        Err(_) => None,
    };
    Ok(result)
}

pub(crate) fn path_to_string(path: &Path, label: &str) -> Result<String, String> {
    path.to_str()
        .map(ToOwned::to_owned)
        .ok_or_else(|| format!("{label} path contains non-utf8 characters"))
}

fn display_name_from_path(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(default_vault_name())
        .to_string()
}

fn is_development_build() -> bool {
    cfg!(debug_assertions)
}

fn default_vault_name() -> &'static str {
    if is_development_build() {
        DEVELOPMENT_VAULT_NAME
    } else {
        PRODUCTION_VAULT_NAME
    }
}

fn new_vault_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("vault-{:x}-{:x}", std::process::id(), nanos)
}

pub(crate) fn now_utc() -> DateTime<Utc> {
    std::time::SystemTime::now().into()
}

fn require_absolute_directory(path: &Path) -> Result<(), String> {
    if !path.is_absolute() {
        return Err("Ganbaru folder path must be absolute".to_string());
    }
    let metadata =
        fs::metadata(path).map_err(|e| format!("failed to inspect Ganbaru folder path: {e}"))?;
    if metadata.is_dir() {
        Ok(())
    } else {
        Err("Ganbaru path must be a folder".to_string())
    }
}

fn canonical_vault_path(path: PathBuf) -> Result<PathBuf, String> {
    require_absolute_directory(&path)?;
    fs::canonicalize(&path).map_err(|e| format!("canonicalize Ganbaru folder path: {e}"))
}

fn folder_is_empty(path: &Path) -> Result<bool, String> {
    let mut entries = fs::read_dir(path).map_err(|e| format!("read Ganbaru folder: {e}"))?;
    Ok(entries.next().is_none())
}

fn manifest_path(path: &Path) -> PathBuf {
    path.join(VAULT_MANIFEST_FILE)
}

pub(crate) fn database_path(path: &Path) -> PathBuf {
    path.join(APP_SQLITE_FILE)
}

/// Largest device preference file any reader accepts. Writes that would exceed it are refused,
/// so preferences the app saved always read back.
pub(crate) const MAX_DEVICE_PREFERENCES_BYTES: u64 = 4 * 1024 * 1024;

fn read_vault_manifest(path: &Path) -> Result<VaultManifest, String> {
    let contents = ganbaru_atomic_files::read_regular_file_capped(
        &manifest_path(path),
        MAX_VAULT_MANIFEST_BYTES,
        ganbaru_atomic_files::FinalSymlink::Refuse,
    )
    .map_err(|e| format!("read Ganbaru folder marker: {e}"))?;
    parse_vault_manifest(&contents)
}

/// Error an open returns for a vault whose marker records data but whose database is gone.
pub(crate) const VAULT_DATABASE_MISSING: &str = "this Ganbaru folder held data but its database is missing or empty, so it was not opened; restore a backup or a rollback copy into it";

/// Refuses with [`VAULT_DATABASE_MISSING`] when the marker of the vault at `root` records that it
/// held data but its database is missing or empty, so an open never silently starts it over.
pub(crate) fn refuse_lost_database(root: &Path) -> Result<(), String> {
    if !read_vault_manifest(root)?.has_data {
        return Ok(());
    }
    match fs::symlink_metadata(database_path(root)) {
        Ok(metadata) if metadata.len() > 0 => Ok(()),
        Ok(_) => Err(VAULT_DATABASE_MISSING.to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Err(VAULT_DATABASE_MISSING.to_string())
        }
        Err(error) => Err(format!("read Ganbaru database: {error}")),
    }
}

/// Records in the marker of the vault at `root` whether it holds data, rewriting the marker only
/// when it says otherwise.
pub(crate) fn record_vault_data(root: &Path, has_data: bool) -> Result<(), String> {
    let manifest = read_vault_manifest(root)?;
    if manifest.has_data == has_data {
        return Ok(());
    }
    let json = serde_json::to_string_pretty(&VaultManifest {
        has_data,
        ..manifest
    })
    .map_err(|error| format!("encode the Ganbaru folder marker: {error}"))?;
    write_text_file_atomically(&manifest_path(root), &json, FileAccess::OwnerOnly)
}

fn vault_info_from_manifest(path: &Path, manifest: VaultManifest) -> Result<VaultInfo, String> {
    Ok(VaultInfo {
        path: path_to_string(path, "Ganbaru folder")?,
        database_path: path_to_string(&database_path(path), "database")?,
        vault_id: manifest.vault_id,
        display_name: if manifest.display_name.trim().is_empty() {
            display_name_from_path(path)
        } else {
            manifest.display_name
        },
        created: false,
    })
}

pub(crate) fn vault_info_from_path(path: &Path) -> Result<VaultInfo, String> {
    let path = canonical_vault_path(path.to_path_buf())?;
    reject_symlinked_vault_entries(&path)?;
    vault_info_from_manifest(&path, read_vault_manifest(&path)?)
}

/// SQLite companion files that live next to the vault database.
const DATABASE_COMPANION_SUFFIXES: &[&str] = &["-wal", "-shm", "-journal"];

/// Directories under the vault root that the app writes into by fixed name.
const MANAGED_VAULT_DIRECTORIES: &[&str] = &["assets", "projects"];

/// Refuse a vault whose fixed entries are symlinks. A link shipped inside a
/// shared or restored vault could otherwise redirect app writes to any file
/// the user can write. The vault root itself may be reached through a link.
fn reject_symlinked_vault_entries(path: &Path) -> Result<(), String> {
    let database = APP_SQLITE_FILE.to_string();
    let entries = [
        VAULT_MANIFEST_FILE.to_string(),
        vault_lock::VAULT_LOCK_FILE.to_string(),
    ]
    .into_iter()
    .chain(
        DATABASE_COMPANION_SUFFIXES
            .iter()
            .map(|suffix| format!("{database}{suffix}")),
    )
    .chain(std::iter::once(database.clone()))
    .chain(
        MANAGED_VAULT_DIRECTORIES
            .iter()
            .map(|name| name.to_string()),
    );
    for entry in entries {
        ganbaru_atomic_files::reject_symlink(&path.join(&entry))
            .map_err(|error| format!("check Ganbaru folder entry '{entry}': {error}"))?;
    }
    Ok(())
}

/// Directories every vault holds, relative to its root.
const VAULT_SKELETON_DIRECTORIES: &[&str] = &["projects", "assets"];

fn ensure_vault_skeleton(path: &Path) -> Result<(), String> {
    for relative in VAULT_SKELETON_DIRECTORIES {
        ganbaru_atomic_files::create_directories_within(path, &path.join(relative))
            .map_err(|e| format!("create Ganbaru folder path '{relative}': {e}"))?;
    }
    match ganbaru_atomic_files::create_private_file(&database_path(path)) {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(format!("create ganbaru.sqlite: {e}")),
    }
}

/// Validates an existing vault folder before it may become active, then completes its skeleton.
///
/// The folder, its fixed entries, and its marker are checked first, so a folder with a foreign,
/// malformed, or unsupported marker is refused before anything is written into it. The database
/// is not opened here: it opens after selection, and a failure there is reported without
/// deleting or recreating it.
fn validate_vault_candidate(path: &Path) -> Result<VaultInfo, String> {
    let info = vault_info_from_path(path)?;
    ensure_vault_skeleton(Path::new(&info.path))?;
    Ok(info)
}

fn initialize_vault(path: &Path) -> Result<VaultInfo, String> {
    initialize_named_vault(path, None)
}

/// Creates a vault in the empty folder at `path`, or validates the vault already there. A new
/// vault takes `display_name`, or the folder name when it is `None`, so a vault staged beside
/// its final place can carry the name of that place.
fn initialize_named_vault(path: &Path, display_name: Option<String>) -> Result<VaultInfo, String> {
    let path = canonical_vault_path(path.to_path_buf())?;
    reject_symlinked_vault_entries(&path)?;
    if manifest_path(&path).exists() {
        return validate_vault_candidate(&path);
    }
    if !folder_is_empty(&path)? {
        return Err("selected folder is not empty and is not a Ganbaru folder".to_string());
    }
    let manifest = VaultManifest {
        app: VAULT_APP_MARKER.to_string(),
        schema_version: VAULT_SCHEMA_VERSION,
        vault_id: new_vault_id(),
        display_name: display_name.unwrap_or_else(|| display_name_from_path(&path)),
        created_at: now_utc().to_rfc3339_opts(SecondsFormat::Millis, true),
        has_data: false,
    };
    ensure_vault_skeleton(&path)?;
    let json = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    write_text_file_atomically(&manifest_path(&path), &json, FileAccess::OwnerOnly)?;
    let mut info = vault_info_from_manifest(&path, manifest)?;
    info.created = true;
    Ok(info)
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
    let quiescence = quiescence::begin_reserved_quiescence(
        app,
        transition,
        quiescence::RunningTerminals::Continue,
    )
    .await?;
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

/// Persists selection while the caller retains the native and write barriers. The selected
/// vault is fenced first, which releases the previous vault's lock, so a folder another Ganbaru
/// process has open is refused before it becomes active.
fn select_quiesced_vault<R: Runtime>(
    app: &tauri::AppHandle<R>,
    info: &VaultInfo,
    _quiescence: &quiescence::SnapshotQuiescence,
) -> Result<(), String> {
    vault_lock::process_vault_lock().acquire(Path::new(&info.path))?;
    update_app_state(app, |state| {
        state.active_vault_path = Some(info.path.clone());
        state
            .recent_vault_paths
            .retain(|path| path != &info.path && !path.trim().is_empty());
        state.recent_vault_paths.insert(0, info.path.clone());
        state.recent_vault_paths.truncate(MAX_RECENT_VAULTS);
        forget_starter_unless(state, &info.vault_id);
        if let Some(mut known) = recent_vault_ids(&state.recent_vault_paths) {
            known.insert(info.vault_id.clone());
            retain_vault_scopes(state, &known);
        }
        Ok(())
    })
}

/// Collect the vault IDs found at recent folders, or `None` when any folder is unreachable.
///
/// A missing folder may be a vault on a disconnected drive, so its ID is unknown and
/// no scope can safely be called stale. A reachable folder without a valid marker is
/// no longer a vault and contributes no ID.
fn recent_vault_ids(paths: &[String]) -> Option<BTreeSet<String>> {
    let mut known = BTreeSet::new();
    for path in paths.iter().map(Path::new) {
        if !path.try_exists().unwrap_or(false) {
            return None;
        }
        if let Ok(manifest) = read_vault_manifest(path) {
            known.insert(manifest.vault_id);
        }
    }
    Some(known)
}

/// Forget device-local settings for vaults that are known to be gone.
///
/// Scopes are keyed by vault ID, so a deleted or replaced vault would otherwise
/// keep its folder bindings and Chat provider settings forever.
fn retain_vault_scopes(state: &mut VaultAppState, known_vault_ids: &BTreeSet<String>) {
    state
        .music_root_bindings
        .retain(|vault_id, _| known_vault_ids.contains(vault_id));
    state
        .music_soundscape_paths
        .retain(|vault_id, _| known_vault_ids.contains(vault_id));
    state
        .project_working_folders
        .vaults
        .retain(|vault_id, _| known_vault_ids.contains(vault_id));
    state
        .chat
        .vaults
        .retain(|vault_id, _| known_vault_ids.contains(vault_id));
}

/// Reconciles native execution owners with the newly active, authorized vault.
pub(crate) fn resume_native_runtimes<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<(), String> {
    transition_order::resume_in_order(|owner| resume_owner(app, owner))
}

fn resume_owner<R: Runtime>(
    app: &tauri::AppHandle<R>,
    owner: TransitionOwner,
) -> Result<(), String> {
    match owner {
        TransitionOwner::Preferences => {
            preferences::reset(app);
            Ok(())
        }
        TransitionOwner::Focus => crate::pomodoro::resume_after_vault_replacement(app),
        TransitionOwner::Music => crate::music::session::resume_after_vault_replacement(app),
        #[cfg(desktop)]
        TransitionOwner::Distractions => {
            crate::distractions::runtime::resume_after_vault_replacement(app)
        }
        #[cfg(target_os = "android")]
        TransitionOwner::Distractions => {
            crate::distractions::android::runtime::resume_after_vault_replacement(app)
        }
        #[cfg(target_os = "ios")]
        TransitionOwner::Distractions => Ok(()),
        TransitionOwner::Sync => crate::sync::resume_after_vault_replacement(app),
        #[cfg(desktop)]
        TransitionOwner::ChatTerminals => {
            app.state::<crate::chat::terminal::ChatTerminalRegistry>()
                .resume_creation();
            Ok(())
        }
        #[cfg(desktop)]
        TransitionOwner::LanCoordinator => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(error) = crate::sync::lan::start_desktop_when_reachable(&app).await {
                    eprintln!("sync coordinator is unavailable: {error}");
                }
            });
            Ok(())
        }
    }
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

/// The active vault root of the app config directory `config_dir`.
pub(crate) fn active_vault_path_in(config_dir: &Path) -> Result<PathBuf, String> {
    active_vault_in(config_dir).map(|(path, _)| path)
}

/// Resolve the active folder and its validated marker with one marker read.
fn active_vault<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<(PathBuf, VaultManifest), String> {
    active_vault_in(&app_config_dir(app)?)
}

/// Resolve the active folder of the app config directory `config_dir` and its validated marker
/// with one marker read.
fn active_vault_in(config_dir: &Path) -> Result<(PathBuf, VaultManifest), String> {
    active_vault_checked_by(resolved_vault(), config_dir)
}

/// Runs every check of the active folder of `config_dir` and reports the outcome to `resolved`, so
/// a vault that fails a check anywhere stops answering from the remembered resolution.
pub(crate) fn active_vault_checked_by(
    resolved: &ResolvedVault,
    config_dir: &Path,
) -> Result<(PathBuf, VaultManifest), String> {
    let started = Instant::now();
    let found = check_active_vault(config_dir);
    resolved.observe(
        config_dir,
        started,
        found
            .as_ref()
            .ok()
            .map(|(root, manifest)| (root.as_path(), manifest)),
    );
    found
}

fn check_active_vault(config_dir: &Path) -> Result<(PathBuf, VaultManifest), String> {
    let Some(path) = read_app_state_in(config_dir)?.active_vault_path.clone() else {
        return Err("no active Ganbaru folder selected".to_string());
    };
    let path = canonical_vault_path(PathBuf::from(path))?;
    reject_symlinked_vault_entries(&path)?;
    let manifest = read_vault_manifest(&path)?;
    Ok((path, manifest))
}

/// Background observation waits during onboarding or after a selected folder was deleted.
/// Invalid manifests and filesystem access errors remain explicit failures.
#[cfg(desktop)]
pub(crate) fn available_active_vault_path<R: Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<Option<PathBuf>, String> {
    let config_dir = app_config_dir(app)?;
    let started = Instant::now();
    let found = read_app_state_in(&config_dir).and_then(|state| {
        available_vault_path(state.active_vault_path.as_ref().map(PathBuf::from))
    });
    resolved_vault().observe(
        &config_dir,
        started,
        found
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .map(|(root, manifest)| (root.as_path(), manifest)),
    );
    Ok(found?.map(|(root, _)| root))
}

#[cfg(desktop)]
fn available_vault_path(path: Option<PathBuf>) -> Result<Option<(PathBuf, VaultManifest)>, String> {
    let Some(path) = path else { return Ok(None) };
    if !path
        .try_exists()
        .map_err(|error| format!("inspect selected Ganbaru folder: {error}"))?
    {
        return Ok(None);
    }
    let path = canonical_vault_path(path)?;
    reject_symlinked_vault_entries(&path)?;
    let manifest = read_vault_manifest(&path)?;
    Ok(Some((path, manifest)))
}

pub(crate) struct WritableVaultPath {
    path: PathBuf,
    _permit: write_fence::ManagedVaultWritePermit,
}

impl WritableVaultPath {
    pub(crate) fn join(mut self, path: impl AsRef<Path>) -> Self {
        self.path.push(path);
        self
    }
}

impl std::ops::Deref for WritableVaultPath {
    type Target = Path;

    fn deref(&self) -> &Self::Target {
        &self.path
    }
}

impl AsRef<Path> for WritableVaultPath {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

pub(crate) fn active_writable_vault_path<R: Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<WritableVaultPath, String> {
    writable_vault_path_in(
        &app_config_dir(app)?,
        app.state::<write_fence::VaultWriteFence>().inner(),
    )
}

/// [`active_writable_vault_path`] for the app config directory `config_dir`, with the permit
/// taken from `fence`.
pub(crate) fn writable_vault_path_in(
    config_dir: &Path,
    fence: &write_fence::VaultWriteFence,
) -> Result<WritableVaultPath, String> {
    let permit = fence.acquire_managed_write()?;
    let (path, _) = active_vault_in(config_dir)?;
    Ok(WritableVaultPath {
        path,
        _permit: permit,
    })
}

pub(crate) fn active_vault_id<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<String, String> {
    active_vault(app).map(|(_, manifest)| manifest.vault_id)
}

/// The active vault id of the app config directory `config_dir`.
pub(crate) fn active_vault_id_in(config_dir: &Path) -> Result<String, String> {
    active_vault_in(config_dir).map(|(_, manifest)| manifest.vault_id)
}

#[cfg(desktop)]
pub fn active_database_path<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<PathBuf, String> {
    Ok(database_path(&active_vault_path(app)?))
}

/// The active vault database of the app config directory `config_dir`.
pub(crate) fn active_database_path_in(config_dir: &Path) -> Result<PathBuf, String> {
    Ok(database_path(&active_vault_path_in(config_dir)?))
}

fn require_absolute_path(path: &Path) -> Result<(), String> {
    if path.is_absolute() {
        Ok(())
    } else {
        Err("path must be absolute".to_string())
    }
}

#[cfg(desktop)]
fn dialog_path(path: FilePath) -> Result<PathBuf, String> {
    path.into_path()
        .map_err(|e| format!("selected path is not a local file: {e}"))
}

/// Creates a vault with id `vault_id` in the empty folder `vault_path` and makes it the active
/// vault of device `device_id` in the app config directory `config_dir`. Returns the path of
/// its database, which is created empty and migrates on first open.
#[cfg(test)]
pub(crate) fn activate_test_vault(
    config_dir: &Path,
    vault_path: &Path,
    vault_id: &str,
    device_id: &str,
) -> Result<PathBuf, String> {
    fs::create_dir_all(vault_path).map_err(|e| format!("create test vault: {e}"))?;
    let path = canonical_vault_path(vault_path.to_path_buf())?;
    let manifest = VaultManifest {
        app: VAULT_APP_MARKER.to_string(),
        schema_version: VAULT_SCHEMA_VERSION,
        vault_id: vault_id.to_string(),
        display_name: display_name_from_path(&path),
        created_at: now_utc().to_rfc3339_opts(SecondsFormat::Millis, true),
        has_data: false,
    };
    ensure_vault_skeleton(&path)?;
    let json = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    write_text_file_atomically(&manifest_path(&path), &json, FileAccess::OwnerOnly)?;
    let active = path.to_string_lossy().into_owned();
    update_app_state_in(config_dir, |state| {
        state.device_id = Some(device_id.to_string());
        state.active_vault_path = Some(active);
        Ok(())
    })?;
    Ok(database_path(&path))
}

/// Replace a UTF-8 text file through a synced, exclusively created temporary
/// file and a rename, so an interrupted write cannot truncate the target and a
/// symlink planted next to it cannot redirect the bytes.
fn write_text_file_atomically(
    path: &Path,
    contents: &str,
    access: FileAccess,
) -> Result<(), String> {
    require_absolute_path(path)?;
    ganbaru_atomic_files::write_file_atomically(path, contents.as_bytes(), access)
        .map_err(|e| e.to_string())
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
