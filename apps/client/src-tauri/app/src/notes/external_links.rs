use tauri::{AppHandle, Runtime};
use tauri_plugin_opener::OpenerExt;

/// Open an explicitly activated Notes link through the system after validating its destination.
#[tauri::command]
pub fn notes_open_external_url<R: Runtime>(app: AppHandle<R>, url: String) -> Result<(), String> {
    let parsed = ganbaru_notes::validation::validated_external_notes_url(&url)?;
    app.opener()
        .open_url(parsed.as_str(), None::<&str>)
        .map_err(|error| format!("open external Notes link: {error}"))
}
