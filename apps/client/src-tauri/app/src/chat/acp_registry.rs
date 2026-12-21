//! The ACP agent registry picker in Settings > Chat.
//!
//! Only these commands read the registry, and only the open picker calls them. They name
//! programs the person may add; adding one goes through the same saving and confirmation as any
//! other provider configuration.

use super::settings::{executable_search_directories, installed_program};
use ganbaru_chat_contracts::models::{
    AcpRegistryRead, ChatError, ChatErrorCode, ChatResult, ProviderInstanceConfig,
    ProviderUpdateRead,
};
use ganbaru_chat_providers::acp_registry;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::Manager;

/// The ACP agents this device can add, downloaded at most once a day.
///
/// # Errors
///
/// Fails when the registry cannot be read and no earlier list is stored on this device.
#[tauri::command]
pub async fn chat_read_acp_registry(app: tauri::AppHandle) -> ChatResult<AcpRegistryRead> {
    let cache = cache_directory(&app)?;
    let programs = executable_search_directories();
    acp_registry::read_acp_registry(&cache, now_ms(), &|program| {
        installed_program(program, &programs)
    })
    .await
}

/// The registry's agent icons as image addresses, by agent id.
///
/// # Errors
///
/// Fails when the list itself has not been read on this device.
#[tauri::command]
pub async fn chat_read_acp_registry_icons(
    app: tauri::AppHandle,
) -> ChatResult<BTreeMap<String, String>> {
    acp_registry::read_acp_registry_icons(&cache_directory(&app)?).await
}

/// The newer release the stored registry lists for an agent that was added from it. The check
/// never reaches the network, so it answers only within a day of the picker being opened.
pub(super) fn registry_update(
    app: &tauri::AppHandle,
    configuration: &ProviderInstanceConfig,
    version: &str,
) -> Option<ProviderUpdateRead> {
    let agent_id = acp_registry::registry_agent_id(configuration)?;
    let cache = cache_directory(app).ok()?;
    let latest_version =
        acp_registry::newer_acp_registry_version(&cache, now_ms(), agent_id, version)?;
    Some(ProviderUpdateRead {
        instance_id: configuration.instance_id.clone(),
        current_version: version.to_string(),
        latest_version,
        update_command: None,
        runs_in_app: false,
        changelog_url: None,
    })
}

fn cache_directory(app: &tauri::AppHandle) -> ChatResult<PathBuf> {
    app.path().app_cache_dir().map_err(|_| {
        ChatError::new(
            ChatErrorCode::Internal,
            "The app cache folder is unavailable",
            true,
        )
    })
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_millis()).ok())
        .unwrap_or_default()
}
