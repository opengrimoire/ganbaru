//! Builds the services of this app: what the shell gives the host, and the contexts that commands
//! take as managed state.

use ganbaru_host::{Host, HostPlatform};
use serde_json::json;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};

/// Tells every open window that Quick notes changed outside of it.
const QUICK_NOTES_CHANGED_EVENT: &str = "quick-notes-window-sync";

/// Builds the host and manages it with the contexts that commands take. Runs first in setup, before
/// anything opens the vault. Nothing starts here.
///
/// # Errors
///
/// Fails when a folder of the app cannot be resolved.
pub(super) fn compose(app: &AppHandle) -> Result<&Host, String> {
    #[cfg(target_os = "macos")]
    ganbaru_peers::sync::lan::supply_computer_name(|| {
        crate::system_command::fixed_command_output("scutil", &["--get", "ComputerName"], 1024).ok()
    });
    let host = Host::new(host_platform(app)?);
    let chat = host.chat();
    app.manage(chat.store().clone());
    #[cfg(desktop)]
    {
        app.manage(chat.providers().clone());
        app.manage(chat.workspaces().clone());
    }
    app.manage(chat.clone());
    app.manage((**host.sync()).clone());
    app.manage(host.sync().clone());
    app.manage(host.collaboration().clone());
    app.manage(host);
    super::host(app)
}

/// What this app gives its services.
fn host_platform(app: &AppHandle) -> Result<HostPlatform, String> {
    let config_dir = app
        .path()
        .app_config_dir()
        .map_err(|error| format!("find app config directory: {error}"))?;
    let quick_notes_app = app.clone();
    Ok(HostPlatform {
        #[cfg(desktop)]
        person_keys: Arc::new(ganbaru_people::keys::KeyringPersonKeys),
        #[cfg(mobile)]
        person_keys: Arc::new(ganbaru_people::keys::SealedPersonKeys::new(
            config_dir.clone(),
            ganbaru_vault::process_managers::process_managers().key_wrapper(),
        )),
        config_dir,
        runtime: tauri::async_runtime::handle().inner().clone(),
        #[cfg(desktop)]
        identity_keys: Arc::new(ganbaru_peers::sync::lan::KeyringIdentityKeyStore),
        sync_keys: None,
        app_version: app.package_info().version.to_string(),
        sync_port: Some(ganbaru_peers::sync::lan::coordinator_port(
            &app.config().identifier,
        )),
        focus: Some(super::focus_host::platform(app)),
        #[cfg(not(target_os = "ios"))]
        music: Some(super::music_host::platform(app)),
        #[cfg(not(target_os = "ios"))]
        distractions: Some(super::distractions_host::platform(app)),
        peers_events: Arc::new(super::peers_host::events::AppEvents(app.clone())),
        peers_platform: Arc::new(super::peers_host::platform::AppPlatform(app.clone())),
        backup_places: crate::vault::backup_host::places(app),
        backup_documents: Arc::new(crate::vault::backup_host::AppBackupDocuments(app.clone())),
        automatic_backup_changed: crate::vault::backup_host::automatic_backup_changed(app),
        quick_notes_changed: Arc::new(move || {
            let changed = json!({ "sourceId": "native", "payload": { "kind": "data-changed" } });
            if let Err(error) = quick_notes_app.emit(QUICK_NOTES_CHANGED_EVENT, changed) {
                eprintln!("Quick notes trash purge notification failed: {error}");
            }
        }),
        #[cfg(desktop)]
        chat_directories: super::chat_host::directories(app)?,
        #[cfg(desktop)]
        chat_drivers: Arc::new(ganbaru_chat_providers::ProviderDriverRegistry),
        #[cfg(desktop)]
        chat_events: Arc::new(super::chat_host::events::AppEvents(app.clone())),
        #[cfg(desktop)]
        prompts: Arc::new(super::chat_host::prompts::AppPrompts(app.clone())),
        #[cfg(desktop)]
        browser: Arc::new(super::chat_host::browser::AppBrowser(app.clone())),
    })
}
