use super::connect_notes;
use crate::vault;
#[cfg(desktop)]
use std::path::PathBuf;
#[cfg(desktop)]
use tauri::Manager;
use tauri::{AppHandle, Runtime};
#[cfg(desktop)]
use tauri_plugin_dialog::{DialogExt, FilePath};

pub use ganbaru_notes::assets::page_covers::NotePageCoverAssetDto;

#[cfg(desktop)]
#[tauri::command]
pub async fn notes_pick_page_cover_file<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
) -> Result<Option<NotePageCoverAssetDto>, String> {
    let mut picker = app
        .dialog()
        .file()
        .set_title("Upload page cover")
        .add_filter(
            "Image",
            ganbaru_notes::assets::page_covers::PAGE_COVER_ALLOWED_EXTENSIONS,
        );
    if let Some(directory) = app.path().picture_dir().ok().filter(|path| path.is_dir()) {
        picker = picker.set_directory(directory);
    }
    let picked = super::on_file_dialog_thread(move || picker.blocking_pick_file()).await?;
    let Some(path) = picked.map(dialog_path).transpose()? else {
        return Ok(None);
    };
    let original_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .map(ToOwned::to_owned);
    let bytes = ganbaru_notes::blocking::run_blocking(move || {
        ganbaru_notes::assets::page_covers::read_picked_file_capped(&path)
    })
    .await?;
    let pool = connect_notes(app.clone(), db_url).await?;
    let vault_root = vault::active_writable_vault_path(&app)?;
    ganbaru_notes::assets::page_covers::save_page_cover_bytes(
        &pool,
        &vault_root,
        bytes,
        original_name,
    )
    .await
    .map(Some)
}

#[tauri::command]
pub async fn notes_save_page_cover_data_url<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    data_url: String,
    original_name: Option<String>,
) -> Result<NotePageCoverAssetDto, String> {
    let bytes = ganbaru_notes::assets::page_covers::decode_page_cover_data_url(&data_url)?;
    let pool = connect_notes(app.clone(), db_url).await?;
    let vault_root = vault::active_writable_vault_path(&app)?;
    ganbaru_notes::assets::page_covers::save_page_cover_bytes(
        &pool,
        &vault_root,
        bytes,
        original_name,
    )
    .await
}

#[tauri::command]
pub async fn notes_page_cover_asset_data_url<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    relative_path: String,
) -> Result<String, String> {
    let pool = connect_notes(app.clone(), db_url).await?;
    let vault_root = vault::active_vault_path(&app)?;
    ganbaru_notes::assets::page_covers::page_cover_asset_data_url(&pool, &vault_root, relative_path)
        .await
}

#[cfg(desktop)]
fn dialog_path(path: FilePath) -> Result<PathBuf, String> {
    path.into_path()
        .map_err(|error| format!("selected path is not a local file: {error}"))
}
