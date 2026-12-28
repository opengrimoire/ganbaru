//! Composes sync, contacts, and collaboration for the app and manages their contexts.

use ganbaru_peers::Collaboration;
use ganbaru_peers::context::PeersHost;
use ganbaru_sync_network::pairing::PairingManager;
use ganbaru_vault::participants::TransitionParticipants;
use ganbaru_vault_backup::vault_copies::LocalVaultCopies;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

pub(crate) mod events;
mod platform;

/// Loads the device pairing, or disables pairing when it cannot be loaded. Runs during setup before [`compose`].
pub(super) fn load_pairing(app: &AppHandle) {
    let pairing = app.state::<PairingManager>();
    let config_dir = app
        .path()
        .app_config_dir()
        .map_err(|error| format!("find app config directory: {error}"));
    ganbaru_peers::sync::lan::initialize(
        pairing.inner(),
        config_dir,
        #[cfg(desktop)]
        Arc::new(ganbaru_peers::sync::lan::KeyringIdentityKeyStore),
    );
}

/// Builds the contexts and manages each of them for the commands. Runs during setup, after
/// device pairing is loaded and before Chat and anything that applies synced rows.
///
/// # Errors
///
/// Fails when a folder of the app cannot be resolved.
pub(super) fn compose(app: &AppHandle) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    ganbaru_peers::sync::lan::supply_computer_name(|| {
        crate::system_command::fixed_command_output("scutil", &["--get", "ComputerName"], 1024).ok()
    });
    let peers = Collaboration::new(PeersHost {
        vault: crate::vault::access(app)?,
        person: crate::people::local_person(app)?,
        preferences: crate::vault::preference_service(app)?,
        #[cfg(desktop)]
        focus: crate::focus_phase::of(app),
        events: Arc::new(events::AppEvents(app.clone())),
        platform: Arc::new(platform::AppPlatform(app.clone())),
        copies: Arc::new(LocalVaultCopies::new(crate::vault::backups(app)?)),
        app_version: app.package_info().version.to_string(),
        coordinator_port: ganbaru_peers::sync::lan::coordinator_port(&app.config().identifier),
        pairing: app.state::<PairingManager>().inner().clone(),
        participants: app.state::<TransitionParticipants>().inner().clone(),
        domains: &super::sync_domains::SYNC_DOMAINS,
        reactions: Arc::new(super::sync_domains::DomainReactions(app.clone())),
    });
    let sync = peers.sync().clone();
    app.manage((*sync).clone());
    app.manage(sync);
    app.manage(peers);
    Ok(())
}
