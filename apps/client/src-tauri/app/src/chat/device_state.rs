//! Access to the Chat state this device keeps for the active vault.

use crate::vault::{active_vault_id, ensure_device_id, read_app_state, update_app_state};
#[cfg(any(mobile, test))]
use ganbaru_chat::scheduling::QuietPeriodPreferences;
use tauri::Runtime;

pub use crate::vault::chat_device_state::*;

pub fn read_active_device_scope<R: Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<ChatDeviceScope, String> {
    let vault_id = active_vault_id(app)?;
    let device_id = ensure_device_id(app)?;
    let state = read_app_state(app)?;
    Ok(state
        .chat
        .scope(&vault_id, &device_id)
        .cloned()
        .unwrap_or_default())
}

/// The quiet windows of this device for the active vault of the app config directory
/// `config_dir`, read without a Tauri runtime, as a background pass does.
#[cfg(any(mobile, test))]
pub(crate) fn quiet_periods_in(
    config_dir: &std::path::Path,
) -> Result<QuietPeriodPreferences, String> {
    let vault_id = crate::vault::active_vault_id_in(config_dir)?;
    let device_id = crate::vault::ensure_device_id_in(config_dir)?;
    let state = crate::vault::read_app_state_in(config_dir)?;
    Ok(state
        .chat
        .scope(&vault_id, &device_id)
        .map(|scope| scope.quiet_periods.clone())
        .unwrap_or_default())
}

pub fn update_active_device_scope<R: Runtime, T>(
    app: &tauri::AppHandle<R>,
    update: impl FnOnce(&mut ChatDeviceScope) -> Result<T, String>,
) -> Result<T, String> {
    let vault_id = active_vault_id(app)?;
    let device_id = ensure_device_id(app)?;
    let updated = update_app_state(app, |state| {
        if state.chat.schema_version != CHAT_DEVICE_STATE_SCHEMA_VERSION {
            return Err("Chat device state schema is unsupported".to_string());
        }
        update(state.chat.scope_mut(&vault_id, &device_id))
    })?;
    // Probes, catalogs, and plan limits land in the device state, so enrolled devices hear of them.
    #[cfg(desktop)]
    crate::chat::provider_status::wake(app);
    Ok(updated)
}
