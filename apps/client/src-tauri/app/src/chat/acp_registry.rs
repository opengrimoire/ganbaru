//! The ACP agent registry picker in Settings > Chat.
//!
//! Only these commands read the registry, and only the open picker calls them. They name
//! programs the person may add; adding one goes through the same saving and confirmation as any
//! other provider configuration.

use super::settings::{executable_search_directories, installed_program};
use crate::chat::context::ChatStore;
use ganbaru_chat_contracts::models::{
    AcpRegistryRead, ChatResult, ProviderInstanceConfig, ProviderUpdateRead,
};
use ganbaru_chat_providers::acp_registry;
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

/// The ACP agents this device can add, downloaded at most once a day.
///
/// # Errors
///
/// Fails when the registry cannot be read and no earlier list is stored on this device.
pub async fn chat_read_acp_registry(store: &ChatStore) -> ChatResult<AcpRegistryRead> {
    let cache = &store.directories().cache;
    let programs = executable_search_directories();
    acp_registry::read_acp_registry(cache, now_ms(), &|program| {
        installed_program(program, &programs)
    })
    .await
}

/// The registry's agent icons as image addresses, by agent id.
///
/// # Errors
///
/// Fails when the list itself has not been read on this device.
pub async fn chat_read_acp_registry_icons(
    store: &ChatStore,
) -> ChatResult<BTreeMap<String, String>> {
    acp_registry::read_acp_registry_icons(&store.directories().cache).await
}

/// The newer release the stored registry lists for an agent that was added from it. The check
/// never reaches the network, so it answers only within a day of the picker being opened.
pub(super) fn registry_update(
    store: &ChatStore,
    configuration: &ProviderInstanceConfig,
    version: &str,
) -> Option<ProviderUpdateRead> {
    let agent_id = acp_registry::registry_agent_id(configuration)?;
    let cache = &store.directories().cache;
    let latest_version =
        acp_registry::newer_acp_registry_version(cache, now_ms(), agent_id, version)?;
    Some(ProviderUpdateRead {
        instance_id: configuration.instance_id.clone(),
        current_version: version.to_string(),
        latest_version,
        update_command: None,
        runs_in_app: false,
        changelog_url: None,
    })
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_millis()).ok())
        .unwrap_or_default()
}
