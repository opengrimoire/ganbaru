//! Composition of Ganbaru services without a user interface runtime.
//!
//! [`Host::new`] builds each service through the constructor the app uses. Everything that only a
//! platform can do comes in through [`HostPlatform`].

#[cfg(desktop)]
use ganbaru_chat_providers::ProviderDriverFactory;
use ganbaru_chat_services::background;
use ganbaru_chat_services::context::{AgentRuns, ChatHost};
#[cfg(desktop)]
use ganbaru_chat_services::context::{ChatBrowser, ChatDirectories, ChatEvents, NativePrompts};
use ganbaru_people::identity::LocalPerson;
use ganbaru_people::keys::PersonKeyStore;
use ganbaru_pomodoro::SharedFocusPhases;
use ganbaru_sync_network::pairing::PairingManager;
use ganbaru_vault::access::VaultAccess;
use ganbaru_vault::db::DatabaseState;
use ganbaru_vault::participants::{TransitionParticipant, TransitionParticipants};
use ganbaru_vault::preferences::{Preferences, PreferencesState};
use ganbaru_vault::quiescence::{
    RunningTerminals, SnapshotQuiescence, begin_reserved_quiescence, reserve_vault_transition,
};
use ganbaru_vault::transition_order::TransitionOwner;
use ganbaru_vault::write_fence::VaultWriteFence;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::runtime::Handle;

/// What the platform supplies to the services of a [`Host`].
pub struct HostPlatform {
    /// The folder with the device state that names the active vault.
    pub config_dir: PathBuf,
    /// Runs the background work of every service.
    pub runtime: Handle,
    /// Holds the signing key of the local person.
    pub person_keys: Arc<dyn PersonKeyStore>,
    /// The Focus phases other services follow.
    pub focus: SharedFocusPhases,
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
pub struct Host {
    vault: VaultAccess,
    person: LocalPerson,
    preferences: Preferences,
    chat: AgentRuns,
    participants: TransitionParticipants,
}

impl Host {
    /// Composes the services. Nothing runs until [`start`](Self::start).
    ///
    /// # Errors
    ///
    /// Fails when the pairing state of the device cannot be loaded.
    pub fn new(platform: HostPlatform) -> Result<Self, String> {
        let vault = VaultAccess::new(
            &platform.config_dir,
            DatabaseState::default(),
            VaultWriteFence::default(),
            platform.runtime,
        );
        let pairing = PairingManager::default();
        pairing.initialize(platform.config_dir)?;
        let person = LocalPerson::new(vault.clone(), pairing, platform.person_keys);
        let preferences_state = Arc::<PreferencesState>::default();
        let preferences = Preferences::new(vault.clone(), Arc::clone(&preferences_state));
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
            remote_live_work: None,
        });
        let participants =
            TransitionParticipants::new(|owner| participant(owner, &chat, &preferences_state));
        Ok(Self {
            vault,
            person,
            preferences,
            chat,
            participants,
        })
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

    /// Starts the background work of every service.
    #[cfg(desktop)]
    pub fn start(&self) {
        background::start(&self.chat);
        self.chat.store().scheduled_dispatch().start();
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

    /// Stops every service within `limit` and closes the vault. Returns whether all work ended.
    ///
    /// # Errors
    ///
    /// Fails when the database pools cannot be closed.
    #[cfg(desktop)]
    pub async fn stop(&self, limit: Duration) -> Result<bool, String> {
        let ended = background::stop(&self.chat, limit).await;
        self.vault.close_pools().await?;
        Ok(ended)
    }
}

/// What `owner` does around a vault transition. An owner this host does not compose does nothing.
fn participant(
    owner: TransitionOwner,
    chat: &AgentRuns,
    preferences: &Arc<PreferencesState>,
) -> TransitionParticipant {
    match owner {
        TransitionOwner::Preferences => {
            let preferences = Arc::clone(preferences);
            TransitionParticipant::default().on_resume(move || {
                preferences.reset();
                Ok(())
            })
        }
        #[cfg(desktop)]
        TransitionOwner::ChatTerminals => {
            let workspaces = chat.workspaces().clone();
            ganbaru_chat_services::terminal::transition_participant(move || {
                Some(workspaces.clone())
            })
        }
        #[cfg(desktop)]
        TransitionOwner::Sync => {
            let paused = chat.store().scheduled_dispatch().clone();
            let resumed = paused.clone();
            TransitionParticipant::default()
                .on_pause(move || {
                    let timer = paused.clone();
                    async move {
                        timer.pause().await;
                        Ok(())
                    }
                })
                .on_resume(move || {
                    resumed.resume();
                    Ok(())
                })
        }
        _ => TransitionParticipant::default(),
    }
}
