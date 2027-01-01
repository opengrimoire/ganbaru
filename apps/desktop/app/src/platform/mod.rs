//! What this app supplies to the services of [`ganbaru_host::Host`].

mod focus;
mod folders;
mod key_stores;
mod shell;

pub use folders::AppFolders;
pub use key_stores::KeyStores;
pub use shell::QuietShell;

use ganbaru_chat_providers::ProviderDriverRegistry;
use ganbaru_chat_services::context::{ChatDirectories, ChatEvents, NativePrompts, NoBrowser};
use ganbaru_host::HostPlatform;
use ganbaru_peers::host::{PeersEvents, PeersPlatform};
use ganbaru_vault_backup::context::{BackupDocuments, BackupPlaces};
use std::sync::Arc;
use tokio::runtime::Handle;

/// The identity of this app. It names the folders and the credential entries, so that the app
/// never shares device state with an installed Ganbaru.
pub const APP_IDENTIFIER: &str = "org.opengrimoire.ganbaru.gpui";

/// The receivers of what the services report and ask.
pub struct Receivers {
    pub chat_events: Arc<dyn ChatEvents>,
    pub peers_events: Arc<dyn PeersEvents>,
    pub peers_platform: Arc<dyn PeersPlatform>,
    pub prompts: Arc<dyn NativePrompts>,
    pub backup_documents: Arc<dyn BackupDocuments>,
    pub quick_notes_changed: Arc<dyn Fn() + Send + Sync>,
}

/// The platform of this app: no listening port, player, or distraction blocker, and a Focus owner
/// whose surroundings show nothing.
pub fn host_platform(
    folders: &AppFolders,
    runtime: Handle,
    keys: KeyStores,
    receivers: Receivers,
) -> HostPlatform {
    HostPlatform {
        config_dir: folders.config.clone(),
        runtime,
        person_keys: keys.person,
        identity_keys: keys.identity,
        sync_keys: Some(keys.sync),
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        sync_port: None,
        focus: Some(focus::platform()),
        music: None,
        distractions: None,
        peers_events: receivers.peers_events,
        peers_platform: receivers.peers_platform,
        backup_places: BackupPlaces {
            default_vault: Err("this app opens only the vault it was started with".to_owned()),
            app_cache: Ok(folders.cache.clone()),
            replaced_vaults: Ok(folders.data.join("replaced-vaults")),
            build: APP_IDENTIFIER.to_owned(),
        },
        backup_documents: receivers.backup_documents,
        automatic_backup_changed: Arc::new(|| {}),
        quick_notes_changed: receivers.quick_notes_changed,
        chat_directories: ChatDirectories {
            cache: folders.cache.clone(),
            local_data: folders.data.clone(),
            documents: None,
        },
        chat_drivers: Arc::new(ProviderDriverRegistry),
        chat_events: receivers.chat_events,
        prompts: receivers.prompts,
        browser: Arc::new(NoBrowser),
    }
}
