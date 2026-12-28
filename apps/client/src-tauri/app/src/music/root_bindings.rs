use ganbaru_music_library::root_links::{linked_root_devices, reconcile_root_links};
use ganbaru_sync::devices::DeviceRef;
use serde::Serialize;
use std::collections::BTreeMap;
#[cfg(desktop)]
use std::{fs, path::Path};
use tauri::Runtime;

use crate::vault::{VaultAppState, active_vault_id, read_app_state, update_app_state};

const MAX_ROOT_IDS_PER_REQUEST: usize = 1_000;
const MAX_ROOT_ID_BYTES: usize = 200;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LocalRootBindingStatus {
    Available,
    Missing,
    /// The root exists in the vault but this device has no folder chosen for it.
    Unbound,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalRootBindingRead {
    pub root_id: String,
    pub folder_path: Option<String>,
    pub status: LocalRootBindingStatus,
}

/// One device with a folder linked to a local root.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalRootDeviceLink {
    pub root_id: String,
    pub device: DeviceRef,
}

/// This device and every device with a folder linked to a local root of the active vault.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalRootDevicesRead {
    pub this_device: DeviceRef,
    pub links: Vec<LocalRootDeviceLink>,
}

fn validate_root_id(root_id: &str) -> Result<&str, String> {
    let root_id = root_id.trim();
    if root_id.is_empty() {
        return Err("music root id is required".to_string());
    }
    if root_id.len() > MAX_ROOT_ID_BYTES {
        return Err(format!(
            "music root id exceeds the {MAX_ROOT_ID_BYTES} byte limit"
        ));
    }
    Ok(root_id)
}

fn require_active_vault<R: Runtime>(
    app: &tauri::AppHandle<R>,
    requested_vault_id: &str,
) -> Result<String, String> {
    let requested_vault_id = requested_vault_id.trim();
    if requested_vault_id.is_empty() {
        return Err("vault id is required".to_string());
    }
    let active_vault_id = active_vault_id(app)?;
    if requested_vault_id != active_vault_id {
        return Err("music root bindings can only be changed for the active vault".to_string());
    }
    Ok(active_vault_id)
}

#[cfg(desktop)]
fn canonical_existing_directory(folder_path: &str) -> Result<String, String> {
    let path = std::path::PathBuf::from(folder_path.trim());
    if !path.is_absolute() {
        return Err("music root folder path must be absolute".to_string());
    }
    let metadata = fs::metadata(&path)
        .map_err(|error| format!("failed to inspect music root folder: {error}"))?;
    if !metadata.is_dir() {
        return Err("music root folder path must be a directory".to_string());
    }
    fs::canonicalize(path)
        .map_err(|error| format!("canonicalize music root folder: {error}"))?
        .to_str()
        .ok_or_else(|| "music root folder path contains non-utf8 characters".to_string())
        .map(str::to_string)
}

#[cfg(target_os = "android")]
fn canonical_existing_directory(folder_path: &str) -> Result<String, String> {
    let folder_path = folder_path.trim();
    if !folder_path.starts_with("content://") || folder_path.len() > 8_192 {
        return Err("music root must be a selected Android document folder".to_string());
    }
    Ok(folder_path.to_string())
}

fn root_bindings_for_vault<'a>(
    state: &'a VaultAppState,
    vault_id: &str,
) -> Option<&'a BTreeMap<String, String>> {
    state.music_root_bindings.get(vault_id)
}

#[cfg(desktop)]
fn binding_status(path: Option<&str>) -> LocalRootBindingStatus {
    match path {
        None => LocalRootBindingStatus::Unbound,
        Some(path) if Path::new(path).is_dir() => LocalRootBindingStatus::Available,
        Some(_) => LocalRootBindingStatus::Missing,
    }
}

#[cfg(target_os = "android")]
fn binding_status(path: Option<&str>) -> LocalRootBindingStatus {
    match path {
        Some(path) if path.starts_with("content://") => LocalRootBindingStatus::Available,
        Some(_) => LocalRootBindingStatus::Missing,
        None => LocalRootBindingStatus::Unbound,
    }
}

fn binding_read(state: &VaultAppState, vault_id: &str, root_id: &str) -> LocalRootBindingRead {
    let folder_path = root_bindings_for_vault(state, vault_id)
        .and_then(|bindings| bindings.get(root_id))
        .cloned();
    LocalRootBindingRead {
        root_id: root_id.to_string(),
        status: binding_status(folder_path.as_deref()),
        folder_path,
    }
}

/// The roots `state` binds a folder to in `vault_id`.
fn bound_root_ids(state: &VaultAppState, vault_id: &str) -> Vec<String> {
    root_bindings_for_vault(state, vault_id)
        .map(|bindings| bindings.keys().cloned().collect())
        .unwrap_or_default()
}

fn link_time_ms() -> Result<i64, String> {
    i64::try_from(ganbaru_sync_replica::now_ms()?)
        .map_err(|_| "the device clock is outside the music root link range".to_string())
}

/// Records in the vault which of its roots this device has a folder bound to, so other devices
/// can tell whose folder each local source comes from. Fails without writing when the active
/// vault is no longer `vault_id`.
async fn record_root_links(app: &tauri::AppHandle, vault_id: &str) -> Result<(), String> {
    let device_id = crate::vault::ensure_device_id(app)?;
    let bound = bound_root_ids(&*read_app_state(app)?, vault_id);
    let pool = crate::db::connect_vault(app).await?;
    if active_vault_id(app)? != vault_id {
        return Err("the active vault changed before music root links were recorded".to_string());
    }
    reconcile_root_links(&pool, &device_id, &bound, link_time_ms()?)
        .await
        .map_err(|error| format!("record music root links: {error}"))
}

/// Records this device's root links after a binding changed. The binding is already saved, so
/// a failure is reported here and the links are recorded again when Music opens the vault or
/// lists root devices.
async fn record_root_links_after_binding(app: &tauri::AppHandle, vault_id: &str) {
    if let Err(error) = record_root_links(app, vault_id).await {
        eprintln!("music root links: {error}");
    }
}

fn set_binding(state: &mut VaultAppState, vault_id: &str, root_id: &str, folder_path: String) {
    state
        .music_root_bindings
        .entry(vault_id.to_string())
        .or_default()
        .insert(root_id.to_string(), folder_path);
}

fn clear_binding(state: &mut VaultAppState, vault_id: &str, root_id: &str) {
    let remove_vault = state
        .music_root_bindings
        .get_mut(vault_id)
        .is_some_and(|bindings| {
            bindings.remove(root_id);
            bindings.is_empty()
        });
    if remove_vault {
        state.music_root_bindings.remove(vault_id);
    }
}

#[tauri::command]
pub fn music_local_root_bindings(
    app: tauri::AppHandle,
    vault_id: String,
    root_ids: Vec<String>,
) -> Result<Vec<LocalRootBindingRead>, String> {
    let vault_id = require_active_vault(&app, &vault_id)?;
    if root_ids.len() > MAX_ROOT_IDS_PER_REQUEST {
        return Err(format!(
            "music root binding request exceeds the {MAX_ROOT_IDS_PER_REQUEST} item limit"
        ));
    }
    let state = read_app_state(&app)?;
    root_ids
        .into_iter()
        .map(|root_id| {
            let root_id = validate_root_id(&root_id)?;
            Ok(binding_read(&state, &vault_id, root_id))
        })
        .collect()
}

#[tauri::command]
pub async fn music_set_local_root_binding(
    app: tauri::AppHandle,
    vault_id: String,
    root_id: String,
    folder_path: String,
) -> Result<LocalRootBindingRead, String> {
    let vault_id = require_active_vault(&app, &vault_id)?;
    let root_id = validate_root_id(&root_id)?.to_string();
    // Only a folder chosen on this device may become a root; this runs before the app state
    // update because both take the same lock.
    #[cfg(desktop)]
    super::path_authority::authorize(
        &app,
        folder_path.trim(),
        super::path_authority::MusicPathKind::Folder,
    )?;
    let folder_path = canonical_existing_directory(&folder_path)?;
    let read = update_app_state(&app, |state| {
        set_binding(state, &vault_id, &root_id, folder_path);
        Ok(binding_read(state, &vault_id, &root_id))
    })?;
    record_root_links_after_binding(&app, &vault_id).await;
    Ok(read)
}

#[tauri::command]
pub async fn music_clear_local_root_binding(
    app: tauri::AppHandle,
    vault_id: String,
    root_id: String,
) -> Result<LocalRootBindingRead, String> {
    let vault_id = require_active_vault(&app, &vault_id)?;
    let root_id = validate_root_id(&root_id)?.to_string();
    let read = update_app_state(&app, |state| {
        clear_binding(state, &vault_id, &root_id);
        Ok(binding_read(state, &vault_id, &root_id))
    })?;
    record_root_links_after_binding(&app, &vault_id).await;
    Ok(read)
}

/// This device and every device with a folder linked to a local root of the active vault, after
/// recording this device's own links from its bindings.
#[tauri::command]
pub async fn music_local_root_devices(
    app: tauri::AppHandle,
    vault_id: String,
) -> Result<LocalRootDevicesRead, String> {
    let vault_id = require_active_vault(&app, &vault_id)?;
    record_root_links(&app, &vault_id).await?;
    let pool = crate::db::connect_vault(&app).await?;
    let links = linked_root_devices(&pool)
        .await
        .map_err(|error| format!("read music root links: {error}"))?;
    let own_id = crate::vault::ensure_device_id(&app)?;
    let devices = crate::vault::devices::read(&app)?;
    Ok(LocalRootDevicesRead {
        this_device: devices.describe(&own_id),
        links: links
            .into_iter()
            .map(|link| LocalRootDeviceLink {
                device: devices.describe(&link.device_id),
                root_id: link.root_id,
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> VaultAppState {
        VaultAppState {
            device_id: None,
            active_vault_path: None,
            recent_vault_paths: Vec::new(),
            music_root_bindings: BTreeMap::new(),
            project_working_folders: Default::default(),
            chat: Default::default(),
            music_path_grants: Default::default(),
            music_soundscape_paths: Default::default(),
            starter_vault_id: None,
        }
    }

    #[test]
    fn two_devices_bind_the_same_logical_root_independently() {
        let mut first_device = state();
        let mut second_device = state();

        set_binding(
            &mut first_device,
            "vault-1",
            "soundtracks",
            "/mnt/first/Music".to_string(),
        );
        set_binding(
            &mut second_device,
            "vault-1",
            "soundtracks",
            "/media/second/Soundtracks".to_string(),
        );

        assert_eq!(
            root_bindings_for_vault(&first_device, "vault-1")
                .unwrap()
                .get("soundtracks")
                .map(String::as_str),
            Some("/mnt/first/Music"),
        );
        assert_eq!(
            root_bindings_for_vault(&second_device, "vault-1")
                .unwrap()
                .get("soundtracks")
                .map(String::as_str),
            Some("/media/second/Soundtracks"),
        );
    }

    #[test]
    fn clearing_one_vault_binding_keeps_other_vaults_isolated() {
        let mut app_state = state();
        set_binding(
            &mut app_state,
            "vault-1",
            "soundtracks",
            "/music/one".to_string(),
        );
        set_binding(
            &mut app_state,
            "vault-2",
            "soundtracks",
            "/music/two".to_string(),
        );

        clear_binding(&mut app_state, "vault-1", "soundtracks");

        assert!(!app_state.music_root_bindings.contains_key("vault-1"));
        assert!(app_state.music_root_bindings.contains_key("vault-2"));
    }

    #[test]
    fn bound_root_ids_name_only_the_vaults_own_bindings() {
        let mut app_state = state();
        assert!(bound_root_ids(&app_state, "vault-1").is_empty());
        set_binding(&mut app_state, "vault-1", "root-b", "/music/b".to_string());
        set_binding(&mut app_state, "vault-1", "root-a", "/music/a".to_string());
        set_binding(&mut app_state, "vault-2", "root-c", "/music/c".to_string());
        assert_eq!(bound_root_ids(&app_state, "vault-1"), ["root-a", "root-b"]);
        clear_binding(&mut app_state, "vault-1", "root-a");
        assert_eq!(bound_root_ids(&app_state, "vault-1"), ["root-b"]);
    }

    #[test]
    fn absent_and_stale_bindings_have_distinct_repair_states() {
        let app_state = state();
        assert_eq!(
            binding_read(&app_state, "vault-1", "soundtracks").status,
            LocalRootBindingStatus::Unbound,
        );
        assert_eq!(
            binding_status(Some("/a/path/that/does/not/exist")),
            LocalRootBindingStatus::Missing,
        );
    }
}
