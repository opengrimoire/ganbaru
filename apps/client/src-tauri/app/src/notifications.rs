//! Platform notification commands. Desktop shows native notifications and plays alert sounds;
//! Android reports exact-alarm and notification permission capabilities.

// Desktop test builds also compile the Android capabilities so their handler paths stay checked.
#[cfg(any(test, mobile))]
pub(crate) mod android;
#[cfg(desktop)]
pub(crate) mod desktop;
#[cfg(any(test, mobile))]
pub(crate) mod phone;

/// Stores the localized text that Android system notifications for the notifications list use,
/// so a background pass with no webview can post them in the app's language.
#[cfg(any(test, mobile))]
#[tauri::command]
pub fn notifications_save_phone_labels<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    labels: ganbaru_notifications::phone::PhoneLabels,
) -> Result<(), String> {
    use tauri::Manager;
    let config_dir = app
        .path()
        .app_config_dir()
        .map_err(|error| format!("find app config directory: {error}"))?;
    ganbaru_notifications::phone::save_labels(&config_dir, &labels)
}
