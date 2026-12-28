use super::connect_notes;
use crate::vault;
use tauri::{AppHandle, Runtime};

pub use ganbaru_notes::assets::page_icons::NotePageIconAssetDto;

#[cfg(desktop)]
#[tauri::command]
pub async fn notes_pick_page_icon_file<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
) -> Result<Option<NotePageIconAssetDto>, String> {
    let picked = crate::native_dialogs::pick_image_file(
        &app,
        "Upload page icon",
        ganbaru_notes::assets::page_icons::PAGE_ICON_ALLOWED_EXTENSIONS,
    )
    .await?;
    let Some(path) = picked else {
        return Ok(None);
    };
    let original_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .map(ToOwned::to_owned);
    let bytes = ganbaru_notes::blocking::run_blocking(move || {
        ganbaru_notes::assets::page_icons::read_picked_file_capped(&path)
    })
    .await?;
    let pool = connect_notes(app.clone(), db_url).await?;
    let vault_root = vault::active_writable_vault_path(&app)?;
    ganbaru_notes::assets::page_icons::save_page_icon_bytes(
        &pool,
        &vault_root,
        bytes,
        original_name,
    )
    .await
    .map(Some)
}

#[tauri::command]
pub async fn notes_save_page_icon_data_url<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    data_url: String,
    original_name: Option<String>,
) -> Result<NotePageIconAssetDto, String> {
    let bytes = ganbaru_notes::assets::page_icons::decode_page_icon_data_url(&data_url)?;
    let pool = connect_notes(app.clone(), db_url).await?;
    let vault_root = vault::active_writable_vault_path(&app)?;
    ganbaru_notes::assets::page_icons::save_page_icon_bytes(
        &pool,
        &vault_root,
        bytes,
        original_name,
    )
    .await
}

#[tauri::command]
pub async fn notes_page_icon_asset_data_url<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    relative_path: String,
) -> Result<String, String> {
    let pool = connect_notes(app.clone(), db_url).await?;
    let vault_root = vault::active_vault_path(&app)?;
    ganbaru_notes::assets::page_icons::page_icon_asset_data_url(&pool, &vault_root, relative_path)
        .await
}
