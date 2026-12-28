//! Installation of the bundled browser extension from the app.

use ganbaru_distractions_services::extension_install::{
    self as extension, BrowserExtensionInstall, ExtensionPlaces,
};
use tauri::{Manager, Runtime};

fn places<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<ExtensionPlaces, String> {
    let paths = app.path();
    #[cfg(windows)]
    let browser_base = paths.local_data_dir();
    #[cfg(not(windows))]
    let browser_base = paths.config_dir();
    Ok(ExtensionPlaces {
        identifier: app.config().identifier.clone(),
        config_dir: paths.app_config_dir().map_err(|error| error.to_string())?,
        browser_base: browser_base.map_err(|error| error.to_string())?,
        install_folder: paths
            .app_local_data_dir()
            .map_err(|error| error.to_string())?
            .join("browser-extension"),
    })
}

/// Brings an extension installed from the app up to date with this version, in the background.
pub(crate) fn refresh_installed<R: Runtime>(app: &tauri::AppHandle<R>) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(error) = places(&app).and_then(|places| extension::refresh_installed(&places)) {
            eprintln!("the browser extension is not refreshed: {error}");
        }
    });
}

/// Places the extension on this device and registers its host with the installed browsers, which
/// leaves only loading the folder in the browser. Safe to repeat.
#[tauri::command]
pub async fn distractions_install_browser_extension(
    app: tauri::AppHandle,
) -> Result<BrowserExtensionInstall, String> {
    let places = places(&app)?;
    tauri::async_runtime::spawn_blocking(move || extension::install(&places))
        .await
        .map_err(|error| error.to_string())?
}

/// Opens the folder that holds the extension folder, so the person can drag the latter into a browser.
#[tauri::command]
pub fn distractions_reveal_browser_extension(app: tauri::AppHandle) -> Result<(), String> {
    crate::vault::reveal_folder(&places(&app)?.install_folder)
}
