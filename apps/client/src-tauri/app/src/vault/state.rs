//! The device-local app state and the vault folder it points at.
//!
//! The vault holds portable user data. The app config directory stores only the active vault
//! pointer and device-local runtime files.
//!
//! Writes are atomic: serialize to an exclusively created, randomly named
//! temporary file, fsync, rename. A crash mid-write leaves either the previous
//! good file or an ignored temporary file. Vault entries the app manages must
//! not be symlinks; see `reject_symlinked_vault_entries`.

use super::quiescence::SnapshotQuiescence;
use super::{chat_device_state, music_path_grants, vault_lock, write_fence};
use crate::db::resolved_vault::{ResolvedVault, resolved_vault};
use chrono::{DateTime, SecondsFormat, Utc};
use ganbaru_atomic_files::FileAccess;
use ganbaru_sync_replica::backup::{
    MAX_VAULT_MANIFEST_BYTES, VAULT_APP_MARKER, VAULT_SCHEMA_VERSION, VaultManifest,
    parse_vault_manifest,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

static APP_STATE: std::sync::Mutex<Option<CachedAppState>> = std::sync::Mutex::new(None);

pub(crate) static CONFIG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

const PRODUCTION_VAULT_NAME: &str = "Ganbaru";
const DEVELOPMENT_VAULT_NAME: &str = "Ganbaru Dev";
pub const APP_SQLITE_FILE: &str = ganbaru_sync_replica::backup::DATABASE_FILE;

const APP_STATE_FILE: &str = "app-state.json";

pub(crate) const VAULT_MANIFEST_FILE: &str = ganbaru_sync_replica::backup::VAULT_MANIFEST_FILE;

const MAX_RECENT_VAULTS: usize = 8;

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

/// Whether the active vault of `config_dir` is the starter vault the user has not entered yet.
pub(crate) fn active_vault_is_untouched_starter_in(config_dir: &Path) -> Result<bool, String> {
    let state = read_app_state_in(config_dir)?;
    if state.starter_vault_id.is_none() {
        return Ok(false);
    }
    Ok(is_untouched_starter(
        &state,
        &active_vault_id_in(config_dir)?,
    ))
}

/// Forgets the starter vault once another vault is selected, so the record never returns.
fn forget_starter_unless(state: &mut VaultAppState, selected_vault_id: &str) {
    state
        .starter_vault_id
        .take_if(|starter| starter != selected_vault_id);
}

fn required_nullable<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    <Option<T> as serde::Deserialize>::deserialize(deserializer)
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

/// Creates `path` with owner-only access, or removes group and other access from an existing
/// directory on Unix. A symlinked directory is left as the user arranged it. On Windows the
/// per-user profile already limits access.
#[cfg(any(desktop, test))]
pub(crate) fn make_directory_private(path: &Path) -> Result<(), String> {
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

/// The device state stored in the app config directory `config_dir`.
pub(crate) fn read_app_state_in(config_dir: &Path) -> Result<Arc<VaultAppState>, String> {
    let mut cache = APP_STATE
        .lock()
        .map_err(|_| "app state lock is unavailable".to_string())?;
    cached_app_state(&mut cache, &app_state_path_in(config_dir))
}

/// Updates the device state stored in the app config directory `config_dir`.
pub(crate) fn update_app_state_in<T>(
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

/// Whether this build uses the development vault and app config folders.
pub(crate) fn is_development_build() -> bool {
    cfg!(debug_assertions)
}

/// The folder name of a new vault, which development builds keep apart from production.
pub(crate) fn default_vault_name() -> &'static str {
    if is_development_build() {
        DEVELOPMENT_VAULT_NAME
    } else {
        PRODUCTION_VAULT_NAME
    }
}

pub(crate) fn display_name_from_path(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(default_vault_name())
        .to_string()
}

pub(crate) fn new_vault_id() -> String {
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

pub(crate) fn canonical_vault_path(path: PathBuf) -> Result<PathBuf, String> {
    require_absolute_directory(&path)?;
    fs::canonicalize(&path).map_err(|e| format!("canonicalize Ganbaru folder path: {e}"))
}

pub(crate) fn folder_is_empty(path: &Path) -> Result<bool, String> {
    let mut entries = fs::read_dir(path).map_err(|e| format!("read Ganbaru folder: {e}"))?;
    Ok(entries.next().is_none())
}

pub(crate) fn manifest_path(path: &Path) -> PathBuf {
    path.join(VAULT_MANIFEST_FILE)
}

pub(crate) fn database_path(path: &Path) -> PathBuf {
    path.join(APP_SQLITE_FILE)
}

/// Largest device preference file any reader accepts. Writes that would exceed it are refused,
/// so preferences the app saved always read back.
pub(crate) const MAX_DEVICE_PREFERENCES_BYTES: u64 = 4 * 1024 * 1024;

pub(crate) fn read_vault_manifest(path: &Path) -> Result<VaultManifest, String> {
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

/// Whether the folder at `path` is the vault `vault_id`.
pub(crate) fn holds_vault(path: &Path, vault_id: &str) -> bool {
    vault_info_from_path(path).is_ok_and(|info| info.vault_id == vault_id)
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
pub(crate) const VAULT_SKELETON_DIRECTORIES: &[&str] = &["projects", "assets"];

pub(crate) fn ensure_vault_skeleton(path: &Path) -> Result<(), String> {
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
pub(crate) fn validate_vault_candidate(path: &Path) -> Result<VaultInfo, String> {
    let info = vault_info_from_path(path)?;
    ensure_vault_skeleton(Path::new(&info.path))?;
    Ok(info)
}

pub(crate) fn initialize_vault(path: &Path) -> Result<VaultInfo, String> {
    initialize_named_vault(path, None)
}

/// Creates a vault in the empty folder at `path`, or validates the vault already there. A new
/// vault takes `display_name`, or the folder name when it is `None`, so a vault staged beside
/// its final place can carry the name of that place.
pub(crate) fn initialize_named_vault(
    path: &Path,
    display_name: Option<String>,
) -> Result<VaultInfo, String> {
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

/// The active vault root of the app config directory `config_dir`.
pub(crate) fn active_vault_path_in(config_dir: &Path) -> Result<PathBuf, String> {
    active_vault_in(config_dir).map(|(path, _)| path)
}

/// Resolve the active folder of the app config directory `config_dir` and its validated marker
/// with one marker read.
pub(crate) fn active_vault_in(config_dir: &Path) -> Result<(PathBuf, VaultManifest), String> {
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

/// The active vault root of `config_dir`, or `None` while no vault is selected or after a
/// selected folder was deleted. Invalid manifests and filesystem errors remain explicit failures.
#[cfg(desktop)]
pub(crate) fn available_active_vault_path_in(config_dir: &Path) -> Result<Option<PathBuf>, String> {
    let started = Instant::now();
    let found = read_app_state_in(config_dir).and_then(|state| {
        available_vault_path(state.active_vault_path.as_ref().map(PathBuf::from))
    });
    resolved_vault().observe(
        config_dir,
        started,
        found
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .map(|(root, manifest)| (root.as_path(), manifest)),
    );
    Ok(found?.map(|(root, _)| root))
}

/// Selects `info` as the active vault of `config_dir` while the caller retains the native and
/// write barriers. The selected vault is fenced first, which releases the previous vault's lock,
/// so a folder another Ganbaru process has open is refused before it becomes active.
pub(crate) fn select_quiesced_vault_in(
    config_dir: &Path,
    info: &VaultInfo,
    _quiescence: &SnapshotQuiescence,
) -> Result<(), String> {
    vault_lock::process_vault_lock().acquire(Path::new(&info.path))?;
    update_app_state_in(config_dir, |state| {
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

/// The active vault root with the permit of one managed write.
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

/// The active vault root of the app config directory `config_dir`, with the permit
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

/// The active vault id of the app config directory `config_dir`.
pub(crate) fn active_vault_id_in(config_dir: &Path) -> Result<String, String> {
    active_vault_in(config_dir).map(|(_, manifest)| manifest.vault_id)
}

/// The active vault database of the app config directory `config_dir`.
pub(crate) fn active_database_path_in(config_dir: &Path) -> Result<PathBuf, String> {
    Ok(database_path(&active_vault_path_in(config_dir)?))
}

pub(crate) fn require_absolute_path(path: &Path) -> Result<(), String> {
    if path.is_absolute() {
        Ok(())
    } else {
        Err("path must be absolute".to_string())
    }
}

/// Replace a UTF-8 text file through a synced, exclusively created temporary
/// file and a rename, so an interrupted write cannot truncate the target and a
/// symlink planted next to it cannot redirect the bytes.
pub(crate) fn write_text_file_atomically(
    path: &Path,
    contents: &str,
    access: FileAccess,
) -> Result<(), String> {
    require_absolute_path(path)?;
    ganbaru_atomic_files::write_file_atomically(path, contents.as_bytes(), access)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests;
