//! Provider CLI update checks and updates for Settings > Chat.
//!
//! Checks read each family's release source with a configuration that holds no secrets, so
//! the credential store is never opened and no update process ever sees a key. Only an
//! instance whose runtime this device approved is checked or updated, because Grok's check
//! and every update run the configured program.

use super::acp_registry::registry_update;
use super::device_state::read_active_device_scope;
use super::settings::{
    device_state_error, maintenance_configuration, provider_instance_read, read_chat_config,
    read_provider, require_runtime_approved_on_device,
};
use crate::chat::context::{AgentRuns, ChatStore};
use ganbaru_chat_contracts::models::{
    ChatError, ChatResult, ProviderFamilyId, ProviderInstanceConfig, ProviderInstanceId,
    ProviderUpdateRead, ProviderUpdateRunRead,
};
use ganbaru_chat_providers::ProviderCliCommand;
use ganbaru_chat_providers::cli_updates::{
    ReleaseLookups, UpdateCheck, prepare_update_check, run_update, update_command,
};

/// One update at a time, since two installers replacing the same program would race.
static UPDATE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Newer releases for every enabled provider instance whose last probe read a version.
///
/// An instance that cannot be checked is left out, so one unreachable source or broken
/// install never hides the updates of the others.
///
/// # Errors
///
/// Fails only when the Chat settings or this device's provider state cannot be read.
pub async fn chat_check_provider_updates(store: &ChatStore) -> ChatResult<Vec<ProviderUpdateRead>> {
    let config = read_chat_config(store)?;
    let scope = read_active_device_scope(store).map_err(device_state_error)?;
    let mut updates = Vec::new();
    let checks = config
        .providers
        .iter()
        .map(|portable| provider_instance_read(portable, &scope.provider_instances))
        .filter(|read| read.configuration.enabled)
        .filter_map(|read| {
            let version = read.last_probe?.version?;
            if let Some(update) = registry_update(store, &read.configuration, &version) {
                updates.push(update);
                return None;
            }
            match prepared_check(store, &read.configuration, &version) {
                Ok(check) => check,
                Err(error) => {
                    eprintln!(
                        "[chat] provider update check skipped {}: {}",
                        read.configuration.instance_id.as_str(),
                        error.message
                    );
                    None
                }
            }
        })
        .collect::<Vec<_>>();
    let mut lookups = ReleaseLookups::default();
    for check in checks {
        let instance_id = check.instance_id().clone();
        match check.run(&mut lookups).await {
            Ok(Some(update)) => updates.push(update),
            Ok(None) => {}
            Err(error) => eprintln!(
                "[chat] provider update check failed {}: {}",
                instance_id.as_str(),
                error.message
            ),
        }
    }
    Ok(updates)
}

/// Runs the provider's own update command for `instance_id`, installing `target_version`
/// where the CLI takes a version.
/// After a successful update, open sessions of that family restart onto the new program once
/// they are idle and quiet, so running work is never interrupted.
///
/// # Errors
///
/// Fails when the instance is unknown or unapproved on this device, `target_version` is not an
/// update from its last probed version, its family has no update command, a package manager
/// owns the install, or the program cannot start in time.
pub async fn chat_run_provider_update(
    runs: &AgentRuns,
    instance_id: ProviderInstanceId,
    target_version: String,
) -> ChatResult<ProviderUpdateRunRead> {
    let (family_id, command) =
        resolved_update_command(runs.store(), &instance_id, &target_version)?;
    let _guard = UPDATE_LOCK.lock().await;
    let result = run_update(command).await?;
    if result.successful
        && let Err(error) = runs
            .runtimes()
            .restart_family_sessions_after_update(&family_id)
    {
        eprintln!(
            "Chat could not restart sessions after a provider update, code {:?}",
            error.code
        );
    }
    Ok(result)
}

fn prepared_check(
    store: &ChatStore,
    configuration: &ProviderInstanceConfig,
    version: &str,
) -> ChatResult<Option<UpdateCheck>> {
    require_runtime_approved_on_device(store, configuration)?;
    let driver = store
        .drivers()
        .create_driver(maintenance_configuration(store, configuration)?)?;
    prepare_update_check(driver.as_ref(), version)
}

fn resolved_update_command(
    store: &ChatStore,
    instance_id: &ProviderInstanceId,
    target_version: &str,
) -> ChatResult<(ProviderFamilyId, ProviderCliCommand)> {
    let provider = read_provider(store, instance_id)?;
    let current_version = provider
        .last_probe
        .and_then(|probe| probe.version)
        .ok_or_else(|| ChatError::unsupported("Check this provider before updating it"))?;
    let configuration = provider.configuration;
    require_runtime_approved_on_device(store, &configuration)?;
    let driver = store
        .drivers()
        .create_driver(maintenance_configuration(store, &configuration)?)?;
    let command = update_command(driver.as_ref(), &current_version, target_version)?;
    Ok((configuration.family_id, command))
}
