//! Composition of Ganbaru services without a user interface runtime.
//!
//! [`Host::new`] builds each service through the constructor the app uses. Everything that only a
//! platform can do comes in through [`HostPlatform`].

mod composed;
mod participants;
mod reactions;

use composed::Composed;
#[cfg(desktop)]
use ganbaru_chat_providers::ProviderDriverFactory;
#[cfg(desktop)]
use ganbaru_chat_services::background;
use ganbaru_chat_services::context::{AgentRuns, ChatHost};
#[cfg(desktop)]
use ganbaru_chat_services::context::{ChatBrowser, ChatDirectories, ChatEvents, NativePrompts};
use ganbaru_peers::context::PeersHost;
use ganbaru_peers::host::{PeersEvents, PeersPlatform};
use ganbaru_peers::sync::domains::SyncDomains;
use ganbaru_peers::{Collaboration, SyncServices, collaboration, contacts, sync};
use ganbaru_people::identity::LocalPerson;
use ganbaru_people::keys::PersonKeyStore;
use ganbaru_pomodoro::SharedFocusPhases;
#[cfg(desktop)]
use ganbaru_sync_network::pairing::{IdentityKeyStore, PairingManager};
use ganbaru_sync_replica::writer::SyncKeyStore;
use ganbaru_vault::access::VaultAccess;
use ganbaru_vault::db::DatabaseState;
use ganbaru_vault::participants::TransitionParticipants;
use ganbaru_vault::preferences::{Preferences, PreferencesState};
#[cfg(mobile)]
use ganbaru_vault::process_managers::process_managers;
use ganbaru_vault::quiescence::{
    RunningTerminals, SnapshotQuiescence, begin_reserved_quiescence, reserve_vault_transition,
};
use ganbaru_vault::transitions::VaultTransitions;
#[cfg(desktop)]
use ganbaru_vault::write_fence::VaultWriteFence;
use ganbaru_vault_backup::context::{BackupDocuments, BackupPlaces, VaultBackups};
use ganbaru_vault_backup::encrypted_backup::StagedRebuild;
use ganbaru_vault_backup::vault_copies::LocalVaultCopies;
use reactions::HostReactions;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::runtime::Handle;

/// What the platform supplies to the services of a [`Host`].
pub struct HostPlatform {
    /// The folder with the device state that names the active vault.
    pub config_dir: PathBuf,
    /// The pools of this process, ready to open vaults.
    pub pools: DatabaseState,
    /// Runs the background work of every service.
    pub runtime: Handle,
    /// Holds the signing key of the local person.
    pub person_keys: Arc<dyn PersonKeyStore>,
    /// Holds the network key that identifies this device to the devices it is paired with.
    #[cfg(desktop)]
    pub identity_keys: Arc<dyn IdentityKeyStore>,
    /// Holds the sync keys of this installation. `None` keeps them where the platform does.
    pub sync_keys: Option<Arc<dyn SyncKeyStore>>,
    /// The version of the application, which paired devices compare.
    pub app_version: String,
    /// The port for connections from other devices. `None` does not listen at the start, and uses
    /// a free port once a service asks to listen.
    pub sync_port: Option<u16>,
    /// The Focus phases other services follow.
    pub focus: SharedFocusPhases,
    /// What each domain gives sync.
    pub sync_domains: &'static SyncDomains,
    /// Receives the changes of sync, contacts, and collaboration.
    pub peers_events: Arc<dyn PeersEvents>,
    /// The parts of the application shell that sync reaches.
    pub peers_platform: Arc<dyn PeersPlatform>,
    /// The folders that backups use.
    pub backup_places: BackupPlaces,
    /// The pickers and the document storage for backups.
    pub backup_documents: Arc<dyn BackupDocuments>,
    /// Rebuilds the derived state of a restored vault with the hooks of `sync_domains`.
    pub backup_rebuild: StagedRebuild,
    /// Tells the interface that the state of automatic backups changed.
    pub automatic_backup_changed: Arc<dyn Fn() + Send + Sync>,
    /// The folders Chat keeps device files in.
    #[cfg(desktop)]
    pub chat_directories: ChatDirectories,
    /// Opens the provider drivers that agents run on.
    #[cfg(desktop)]
    pub chat_drivers: Arc<dyn ProviderDriverFactory>,
    /// Receives the change events of Chat.
    #[cfg(desktop)]
    pub chat_events: Arc<dyn ChatEvents>,
    /// Asks the person at this device.
    #[cfg(desktop)]
    pub prompts: Arc<dyn NativePrompts>,
    /// Drives the browser tabs beside a conversation.
    #[cfg(desktop)]
    pub browser: Arc<dyn ChatBrowser>,
}

/// The services of one process on one device.
///
/// A process has one host, because sync registers its service and the vault its transitions for
/// the whole process.
pub struct Host {
    vault: VaultAccess,
    person: LocalPerson,
    preferences: Preferences,
    chat: AgentRuns,
    peers: Collaboration,
    backups: VaultBackups,
    participants: TransitionParticipants,
    services: Composed,
    #[cfg(desktop)]
    listens: bool,
}

impl Host {
    /// Composes the services. Nothing runs until [`start`](Self::start).
    ///
    /// A device whose pairing state cannot be loaded runs with pairing turned off.
    pub fn new(platform: HostPlatform) -> Self {
        #[cfg(desktop)]
        let listens = platform.sync_port.is_some();
        #[cfg(desktop)]
        let services = Composed::new(platform.runtime.clone(), listens);
        #[cfg(mobile)]
        let services = Composed::new();
        #[cfg(desktop)]
        let (pairing, write_fence) = (PairingManager::default(), VaultWriteFence::default());
        // A headless sync pass of this process shares these.
        #[cfg(mobile)]
        let (pairing, write_fence) = (
            process_managers().pairing().clone(),
            process_managers().write_fence().clone(),
        );
        sync::lan::initialize(
            &pairing,
            Ok(platform.config_dir.clone()),
            #[cfg(desktop)]
            platform.identity_keys,
        );
        let mut vault = VaultAccess::new(
            &platform.config_dir,
            platform.pools,
            write_fence,
            platform.runtime,
        );
        if let Some(keys) = platform.sync_keys {
            vault = vault.with_sync_keys(keys);
        }
        let person = LocalPerson::new(vault.clone(), pairing.clone(), platform.person_keys);
        let preferences_state = Arc::<PreferencesState>::default();
        let preferences = Preferences::new(vault.clone(), Arc::clone(&preferences_state));
        let participants = TransitionParticipants::new(|owner| {
            participants::participant(owner, &services, &preferences_state)
        });
        let backups = VaultBackups {
            transitions: VaultTransitions::new(vault.clone(), participants.clone()),
            pairing: pairing.clone(),
            places: platform.backup_places,
            rebuild: Some(platform.backup_rebuild),
            documents: platform.backup_documents,
            automatic_backup_changed: platform.automatic_backup_changed,
        };
        let peers = Collaboration::new(PeersHost {
            vault: vault.clone(),
            person: person.clone(),
            preferences: preferences.clone(),
            #[cfg(desktop)]
            focus: Arc::clone(&platform.focus),
            events: platform.peers_events,
            platform: platform.peers_platform,
            copies: Arc::new(LocalVaultCopies::new(backups.clone())),
            app_version: platform.app_version,
            coordinator_port: platform.sync_port.unwrap_or_default(),
            pairing,
            participants: participants.clone(),
            domains: platform.sync_domains,
            reactions: Arc::new(HostReactions {
                services: services.clone(),
                preferences: preferences.clone(),
            }),
        });
        let chat = AgentRuns::new(ChatHost {
            vault: vault.clone(),
            person: person.clone(),
            preferences: preferences.clone(),
            focus: platform.focus,
            #[cfg(desktop)]
            directories: platform.chat_directories,
            #[cfg(desktop)]
            drivers: platform.chat_drivers,
            #[cfg(desktop)]
            events: platform.chat_events,
            #[cfg(desktop)]
            prompts: platform.prompts,
            #[cfg(desktop)]
            browser: platform.browser,
            #[cfg(mobile)]
            remote_live_work: Some(sync::chat_live::remote_live_work(peers.sync())),
        });
        peers.serve_chat(chat.clone());
        services.set(peers.clone(), chat.clone());
        Self {
            vault,
            person,
            preferences,
            chat,
            peers,
            backups,
            participants,
            services,
            #[cfg(desktop)]
            listens,
        }
    }

    /// The active vault.
    pub fn vault(&self) -> &VaultAccess {
        &self.vault
    }

    /// The person who uses the active vault.
    pub fn person(&self) -> &LocalPerson {
        &self.person
    }

    /// The preferences of the active vault.
    pub fn preferences(&self) -> &Preferences {
        &self.preferences
    }

    /// Chat and the agents of this device.
    pub fn chat(&self) -> &AgentRuns {
        &self.chat
    }

    /// Sync between the devices of the local person.
    pub fn sync(&self) -> &SyncServices {
        self.peers.sync()
    }

    /// Sharing with other people.
    pub fn collaboration(&self) -> &Collaboration {
        &self.peers
    }

    /// Backup, restore, and replacement of the active vault.
    pub fn backups(&self) -> &VaultBackups {
        &self.backups
    }

    /// Starts the background work of every service. A second call does nothing.
    pub fn start(&self) {
        if self.services.started() {
            return;
        }
        self.services.set_started(true);
        let peers = self.peers.sync();
        sync::setup(peers);
        #[cfg(desktop)]
        {
            collaboration::setup(&self.peers);
            if self.listens
                && let Err(error) = sync::lan::start_desktop(peers)
            {
                eprintln!("start the sync coordinator: {error}");
            }
            background::start(&self.chat);
            self.chat.store().scheduled_dispatch().start();
        }
        #[cfg(mobile)]
        {
            collaboration::forward_sync_changes(peers);
            sync::lan::receiver::start_enrollment_reconciliation(peers);
        }
        contacts::requests::start_request_polling(peers);
    }

    /// Pauses every service and keeps the vault closed until the returned value finishes or drops.
    ///
    /// # Errors
    ///
    /// Fails when another transition runs, or when a service does not pause. The services that did
    /// pause run again then.
    pub async fn begin_vault_transition(
        &self,
        terminals: RunningTerminals,
    ) -> Result<SnapshotQuiescence, String> {
        let transition = reserve_vault_transition()?;
        begin_reserved_quiescence(&self.vault, &self.participants, transition, terminals).await
    }

    /// Stops every service for good, each within `limit`, and closes the vault. Returns whether
    /// all work ended by itself.
    ///
    /// # Errors
    ///
    /// Fails when the database pools cannot be closed.
    pub async fn stop(&self, limit: Duration) -> Result<bool, String> {
        self.services.set_started(false);
        #[cfg(desktop)]
        let chat = background::stop(&self.chat, limit).await;
        #[cfg(mobile)]
        let chat = true;
        let peers = sync::stop(self.peers.sync(), limit).await;
        self.vault.close_pools().await?;
        Ok(chat && peers)
    }
}
