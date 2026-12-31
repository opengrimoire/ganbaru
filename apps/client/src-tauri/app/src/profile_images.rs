//! Commands of the profile image, and the picker for one. What may be saved, read, and deleted
//! lives in [`ganbaru_people::profile_images`].

use ganbaru_people::profile_images::{self, ProfileImageAsset};
use tauri::{AppHandle, Runtime};

#[cfg(desktop)]
use crate::native_dialogs::pick_image_file;
use crate::vault;

/// Asks for an image file and saves it as a profile image.
#[cfg(desktop)]
#[tauri::command]
pub async fn profile_image_pick_file<R: Runtime>(
    app: AppHandle<R>,
    title: String,
) -> Result<Option<ProfileImageAsset>, String> {
    let extensions = profile_images::PROFILE_IMAGE_ALLOWED_EXTENSIONS;
    let Some(path) = pick_image_file(&app, title, extensions).await? else {
        return Ok(None);
    };
    let bytes = profile_images::read_picked_image(&path)?;
    profile_images::save_image(&vault::access(&app)?, &bytes).map(Some)
}

/// Saves the image of a data URL as a profile image.
#[tauri::command]
pub fn profile_image_save_data_url<R: Runtime>(
    app: AppHandle<R>,
    data_url: String,
) -> Result<ProfileImageAsset, String> {
    let bytes = profile_images::decode_profile_image_data_url(&data_url)?;
    profile_images::save_image(&vault::access(&app)?, &bytes)
}

/// The data URL of a saved profile image.
#[tauri::command]
pub fn profile_image_asset_data_url<R: Runtime>(
    app: AppHandle<R>,
    relative_path: String,
) -> Result<String, String> {
    profile_images::read_image_data_url(&vault::access(&app)?, &relative_path)
}

/// Deletes a replaced or discarded profile image, never the one the profile uses.
#[tauri::command]
pub async fn profile_image_delete_file<R: Runtime>(
    app: AppHandle<R>,
    relative_path: String,
) -> Result<(), String> {
    let preferences = vault::preference_service(&app)?;
    profile_images::delete_image(&vault::access(&app)?, &preferences, &relative_path).await
}
