//! Commands of project icon files, and the picker for one. What may be saved, read, downloaded,
//! and deleted lives in [`ganbaru_projects::icon_files`].

use ganbaru_projects::icon_files::{self, ProjectIconAsset};
use tauri::{AppHandle, Runtime};

#[cfg(desktop)]
use crate::native_dialogs::pick_image_file;
use crate::{db::connect_vault, vault};

/// Asks for an image file and saves it as an icon.
#[cfg(desktop)]
#[tauri::command]
pub async fn projects_icon_pick_image_file<R: Runtime>(
    app: AppHandle<R>,
    title: String,
) -> Result<Option<ProjectIconAsset>, String> {
    let extensions = icon_files::PROJECT_ICON_ALLOWED_EXTENSIONS;
    let Some(path) = pick_image_file(&app, title, extensions).await? else {
        return Ok(None);
    };
    let bytes = icon_files::read_picked_image(&path)?;
    save_image(&app, &bytes).map(Some)
}

/// Saves the image of a data URL as an icon.
#[tauri::command]
pub fn projects_icon_save_image_data_url<R: Runtime>(
    app: AppHandle<R>,
    data_url: String,
) -> Result<ProjectIconAsset, String> {
    let bytes = icon_files::decode_project_icon_data_url(&data_url)?;
    save_image(&app, &bytes)
}

/// Downloads the image at a public URL and saves it as an icon.
#[cfg(desktop)]
#[tauri::command]
pub async fn projects_icon_download_image_url<R: Runtime>(
    app: AppHandle<R>,
    url: String,
) -> Result<ProjectIconAsset, String> {
    let bytes = icon_files::download_image(&url).await?;
    save_image(&app, &bytes)
}

fn save_image<R: Runtime>(app: &AppHandle<R>, bytes: &[u8]) -> Result<ProjectIconAsset, String> {
    let vault_root = vault::active_writable_vault_path(app)?;
    icon_files::save_image(&vault_root, bytes)
}

/// The absolute path of an icon file.
#[cfg(desktop)]
#[tauri::command]
pub fn projects_icon_asset_path<R: Runtime>(
    app: AppHandle<R>,
    relative_path: String,
) -> Result<String, String> {
    let path = icon_files::asset_path(&vault::active_vault_path(&app)?, &relative_path)?;
    path.to_str()
        .map(ToOwned::to_owned)
        .ok_or_else(|| "project icon path contains non-utf8 characters".to_string())
}

/// The data URL of an icon file.
#[tauri::command(async)]
pub fn projects_icon_asset_data_url<R: Runtime>(
    app: AppHandle<R>,
    relative_path: String,
) -> Result<String, String> {
    icon_files::read_image_data_url(&vault::active_vault_path(&app)?, &relative_path)
}

/// Deletes discarded uploads that this process created and that nothing in the vault references.
#[tauri::command]
pub async fn projects_icon_delete_assets_if_unreferenced<R: Runtime>(
    app: AppHandle<R>,
    relative_paths: Vec<String>,
) -> Result<(), String> {
    let vault_root = vault::active_writable_vault_path(&app)?;
    icon_files::delete_unreferenced(&vault_root, &relative_paths, || connect_vault(&app)).await
}
