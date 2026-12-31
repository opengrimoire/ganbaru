//! Access to the Chat state this device keeps for the active vault.

use crate::context::ChatStore;
#[cfg(any(test, feature = "test-support", mobile))]
use ganbaru_chat::scheduling::QuietPeriodPreferences;

pub use ganbaru_vault::chat_device_state::*;

pub fn read_active_device_scope(store: &ChatStore) -> Result<ChatDeviceScope, String> {
    let vault_id = store.vault().vault_id()?;
    let device_id = store.vault().device_id()?;
    let state = store.vault().app_state()?;
    Ok(state
        .chat
        .scope(&vault_id, &device_id)
        .cloned()
        .unwrap_or_default())
}

/// The quiet windows of this device for the active vault of the app config directory
/// `config_dir`, read without a Tauri runtime, as a background pass does.
#[cfg(any(test, feature = "test-support", mobile))]
pub fn quiet_periods_in(config_dir: &std::path::Path) -> Result<QuietPeriodPreferences, String> {
    let vault_id = ganbaru_vault::active_vault_id_in(config_dir)?;
    let device_id = ganbaru_vault::ensure_device_id_in(config_dir)?;
    let state = ganbaru_vault::read_app_state_in(config_dir)?;
    Ok(state
        .chat
        .scope(&vault_id, &device_id)
        .map(|scope| scope.quiet_periods.clone())
        .unwrap_or_default())
}

pub fn update_active_device_scope<T>(
    store: &ChatStore,
    update: impl FnOnce(&mut ChatDeviceScope) -> Result<T, String>,
) -> Result<T, String> {
    let vault_id = store.vault().vault_id()?;
    let device_id = store.vault().device_id()?;
    let updated = store.vault().update_app_state(|state| {
        if state.chat.schema_version != CHAT_DEVICE_STATE_SCHEMA_VERSION {
            return Err("Chat device state schema is unsupported".to_string());
        }
        update(state.chat.scope_mut(&vault_id, &device_id))
    })?;
    // Probes, catalogs, and plan limits land in the device state, so enrolled devices hear of them.
    #[cfg(desktop)]
    crate::provider_status::wake(store);
    Ok(updated)
}
