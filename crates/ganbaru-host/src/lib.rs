//! Composition of Ganbaru services without a user interface runtime.
//!
//! [`Host::new`] builds each service through the constructor the app uses. Everything that only a
//! platform can do comes in through [`HostPlatform`].

pub mod app_run;
mod composed;
mod job_timers;
mod neighbors;
mod participants;
#[cfg(any(test, feature = "test-support", mobile))]
pub mod phone_notices;
mod platform;
pub mod process;
mod reactions;
mod vault_content;

use composed::Composed;
#[cfg(desktop)]
use ganbaru_chat_services::background;
use ganbaru_chat_services::context::{AgentRuns, ChatHost};
#[cfg(not(target_os = "ios"))]
use ganbaru_distractions_services::service::{DistractionsHost, DistractionsService};
#[cfg(desktop)]
use ganbaru_distractions_services::{state_files, usage_totals};
use ganbaru_focus_services::{FocusHost, FocusService};
#[cfg(not(target_os = "ios"))]
use ganbaru_music_services::session::{MusicHost, MusicService};
#[cfg(not(target_os = "ios"))]
use ganbaru_music_services::soundscape::Soundscape;
#[cfg(not(target_os = "ios"))]
use ganbaru_music_services::track_files;
use ganbaru_peers::context::PeersHost;
use ganbaru_peers::{Collaboration, SyncServices, collaboration, contacts, sync};
use ganbaru_people::identity::LocalPerson;
use ganbaru_pomodoro::SharedFocusPhases;
#[cfg(desktop)]
use ganbaru_sync_network::pairing::PairingManager;
use ganbaru_vault::access::VaultAccess;
use ganbaru_vault::participants::TransitionParticipants;
use ganbaru_vault::preferences::{Preferences, PreferencesState};
#[cfg(mobile)]
use ganbaru_vault::process_managers::process_managers;
use ganbaru_vault::quiescence::{
    RunningTerminals, SnapshotQuiescence, begin_reserved_quiescence, reserve_vault_transition,
};
use ganbaru_vault::transitions::VaultTransitions;
use ganbaru_vault::vault_lock::process_vault_lock;
#[cfg(desktop)]
use ganbaru_vault::write_fence::VaultWriteFence;
#[cfg(any(desktop, target_os = "android"))]
use ganbaru_vault_backup::backup;
use ganbaru_vault_backup::context::VaultBackups;
use ganbaru_vault_backup::encrypted_backup;
use ganbaru_vault_backup::vault_copies::LocalVaultCopies;
use job_timers::JobTimers;
pub use job_timers::QuickNotesChanged;
use neighbors::{HostNeighbors, HostPhases};
pub use platform::*;
use reactions::HostReactions;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
pub use vault_content::{SYNC_DOMAINS, rebuild_staged_vault, vault_pools};

/// How long the exit waits for running agents.
#[cfg(desktop)]
const EXIT_CHAT_LIMIT: Duration = Duration::from_secs(4);

/// How long the exit waits for the sync pass that tells the other devices of a Focus session
/// that this application leaves open.
#[cfg(desktop)]
const EXIT_FOCUS_SYNC_LIMIT: Duration = Duration::from_secs(3);

/// How long the exit then keeps its listeners open. A device that long polls this one learns of
/// the pass through that poll, and only then asks for the change.
#[cfg(desktop)]
const EXIT_FOCUS_PULL_GRACE: Duration = Duration::from_millis(1500);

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
    /// What the services that begin with [`start`](Self::start) wait for.
    waiting: Mutex<Waiting>,
    #[cfg(desktop)]
    listens: bool,
}

/// The platform parts of services that run as soon as they are composed.
#[derive(Default)]
struct Waiting {
    focus: Option<FocusPlatform>,
    #[cfg(not(target_os = "ios"))]
    music: Option<MusicPlatform>,
    #[cfg(not(target_os = "ios"))]
    distractions: Option<DistractionsPlatform>,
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
            vault_pools().clone(),
            write_fence,
            platform.runtime,
        );
        if let Some(keys) = platform.sync_keys {
            vault = vault.with_sync_keys(keys);
        }
        let phases: SharedFocusPhases = Arc::new(HostPhases(services.clone()));
        let person = LocalPerson::new(vault.clone(), pairing.clone(), platform.person_keys);
        let preferences_state = Arc::<PreferencesState>::default();
        let preferences = Preferences::new(vault.clone(), Arc::clone(&preferences_state));
        // Focus caches its presentation preferences together with the Calendar plan.
        let listening = services.clone();
        preferences.on_change(move |effects| {
            if effects.focus {
                neighbors::invalidate_calendar(&listening);
            }
        });
        let participants = TransitionParticipants::new(|owner| {
            participants::participant(owner, &services, &preferences_state)
        });
        let backups = VaultBackups {
            transitions: VaultTransitions::new(vault.clone(), participants.clone()),
            pairing: pairing.clone(),
            places: platform.backup_places,
            rebuild: Some(rebuild_staged_vault),
            documents: platform.backup_documents,
            automatic_backup_changed: platform.automatic_backup_changed,
        };
        let peers = Collaboration::new(PeersHost {
            vault: vault.clone(),
            person: person.clone(),
            preferences: preferences.clone(),
            #[cfg(desktop)]
            focus: Arc::clone(&phases),
            events: platform.peers_events,
            platform: platform.peers_platform,
            copies: Arc::new(LocalVaultCopies::new(backups.clone())),
            app_version: platform.app_version,
            coordinator_port: platform.sync_port.unwrap_or_default(),
            pairing,
            participants: participants.clone(),
            domains: &SYNC_DOMAINS,
            reactions: Arc::new(HostReactions {
                services: services.clone(),
                preferences: preferences.clone(),
                #[cfg(desktop)]
                vault: vault.clone(),
            }),
        });
        let chat = AgentRuns::new(ChatHost {
            vault: vault.clone(),
            person: person.clone(),
            preferences: preferences.clone(),
            focus: phases,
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
        let timers = JobTimers::new(
            &vault,
            platform.quick_notes_changed,
            #[cfg(desktop)]
            &person,
            #[cfg(desktop)]
            chat.store().scheduled_dispatch().clone(),
        );
        services.set(peers.clone(), chat.clone(), timers);
        Self {
            vault,
            person,
            preferences,
            chat,
            peers,
            backups,
            participants,
            services,
            waiting: Mutex::new(Waiting {
                focus: platform.focus,
                #[cfg(not(target_os = "ios"))]
                music: platform.music,
                #[cfg(not(target_os = "ios"))]
                distractions: platform.distractions,
            }),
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

    /// The Focus owner, once it started.
    pub fn focus(&self) -> Option<&FocusService> {
        self.services.focus()
    }

    /// The Music owner, once it started.
    #[cfg(not(target_os = "ios"))]
    pub fn music(&self) -> Option<&MusicService> {
        self.services.music()
    }

    /// The distraction blocker, once it started.
    #[cfg(not(target_os = "ios"))]
    pub fn distractions(&self) -> Option<&DistractionsService> {
        self.services.distractions()
    }

    /// The Focus phases of this host, before and after its Focus owner starts.
    pub fn phases(&self) -> SharedFocusPhases {
        Arc::new(HostPhases(self.services.clone()))
    }

    /// Finishes a vault replacement that an earlier process did not finish, and deletes what an
    /// interrupted backup left. Runs before [`start`](Self::start), while no service has the vault
    /// open.
    ///
    /// # Errors
    ///
    /// Fails on Android when an interrupted restore cannot be finished, because its only vault
    /// may be incomplete then.
    pub fn recover(&self) -> Result<(), String> {
        #[cfg(desktop)]
        if let Err(error) = backup::recover_interrupted_replacements_for_app(&self.backups) {
            eprintln!("interrupted vault replacement is not recovered: {error}");
        }
        #[cfg(target_os = "android")]
        backup::recover_interrupted_restore_for_app(&self.backups)?;
        if let Err(error) = encrypted_backup::sweep_interrupted_backups(&self.backups) {
            eprintln!("interrupted backup staging is not swept: {error}");
        }
        Ok(())
    }

    /// Starts the background work of every service except the timers. A second call does nothing.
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
                eprintln!("sync coordinator is unavailable: {error}");
            }
            background::start(&self.chat);
        }
        #[cfg(mobile)]
        {
            collaboration::forward_sync_changes(peers);
            sync::lan::receiver::start_enrollment_reconciliation(peers);
        }
        // Focus delivers its phase to the other two, so it starts after them.
        let waiting =
            std::mem::take(&mut *self.waiting.lock().unwrap_or_else(PoisonError::into_inner));
        #[cfg(not(target_os = "ios"))]
        if let Some(platform) = waiting.music {
            self.start_music(platform);
        }
        #[cfg(not(target_os = "ios"))]
        if let Some(platform) = waiting.distractions {
            self.start_distractions(platform);
        }
        if let Some(platform) = waiting.focus {
            self.start_focus(platform);
        }
        contacts::requests::start_request_polling(peers);
    }

    /// Starts the timed work of the active vault. A platform calls this once its first content is
    /// ready. Another call runs one more pass.
    pub fn start_timers(&self) {
        if let Some(timers) = self.services.timers() {
            timers.start();
        }
    }

    /// Runs the timed work now, for a return to the app after a time in which the machine may have
    /// slept or the clock may have moved.
    #[cfg(desktop)]
    pub fn wake_timers(&self) {
        if let Some(timers) = self.services.timers() {
            timers.wake();
        }
    }

    /// Follows a change of the Quick notes trash, which can move the next expiry.
    pub fn quick_notes_trash_changed(&self) {
        if let Some(timers) = self.services.timers() {
            timers.trash_changed();
        }
    }

    /// Follows a committed Notes change whose project history checkpoint is due at `deadline`.
    #[cfg(desktop)]
    pub fn follow_notes_history(&self, deadline: &str) {
        if let Some(timers) = self.services.timers() {
            timers.follow_notes_history(deadline);
        }
    }

    fn neighbors(&self) -> Arc<HostNeighbors> {
        Arc::new(HostNeighbors::new(self.services.clone()))
    }

    #[cfg(not(target_os = "ios"))]
    fn start_music(&self, platform: MusicPlatform) {
        #[cfg(desktop)]
        let soundscape = Soundscape::new(self.vault.clone());
        #[cfg(target_os = "android")]
        let soundscape = Soundscape::with_loop_authority(platform.loop_authority);
        self.services.set_music(MusicService::start(MusicHost {
            vault: self.vault.clone(),
            preferences: self.preferences.clone(),
            phases: self.phases(),
            backend: platform.backend,
            soundscape,
            primary_window: platform.primary_window,
            #[cfg(desktop)]
            surroundings: platform.surroundings,
            #[cfg(target_os = "android")]
            track_copier: platform.track_copier,
            neighbors: self.neighbors(),
        }));
        if let Some(music) = self.services.music() {
            track_files::schedule(music, track_files::TrackChange::Settled);
        }
    }

    #[cfg(not(target_os = "ios"))]
    fn start_distractions(&self, platform: DistractionsPlatform) {
        self.services
            .set_distractions(DistractionsService::start(DistractionsHost {
                vault: self.vault.clone(),
                phases: self.phases(),
                #[cfg(desktop)]
                closed_app: platform.closed_app,
                #[cfg(target_os = "android")]
                guardian: platform.guardian,
            }));
    }

    fn start_focus(&self, platform: FocusPlatform) {
        let (service, owner) = FocusService::new(FocusHost {
            vault: self.vault.clone(),
            #[cfg(desktop)]
            preferences: self.preferences.clone(),
            surroundings: platform.surroundings,
            neighbors: self.neighbors(),
            clock: platform.clock,
        });
        self.services.set_focus(service.clone());
        #[cfg(target_os = "android")]
        if let Err(error) = (platform.before_start)(&service) {
            eprintln!("start Focus: {error}");
            return;
        }
        owner.start();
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

    /// Reaches the other devices again and lets the timed work run, when the app returns to the
    /// foreground.
    #[cfg(target_os = "android")]
    pub fn enter_foreground(&self) {
        let peers = self.peers.sync();
        sync::lan::receiver::trigger_coordinator_reconciliation(peers);
        sync::controls::sync_now(peers);
        if let Some(distractions) = self.distractions() {
            distractions.resumed();
        }
        if let Some(timers) = self.services.timers() {
            timers.enter_foreground();
        }
    }

    /// Holds the timed work and moves the usage totals of this device into the vault, because
    /// Android may end the process without an exit event.
    #[cfg(target_os = "android")]
    pub fn enter_background(&self) {
        if let Some(timers) = self.services.timers() {
            timers.enter_background();
        }
        let Some(distractions) = self.distractions().cloned() else {
            return;
        };
        self.vault.runtime().spawn(async move {
            if let Err(error) = distractions.drain_and_flush_usage().await {
                eprintln!("Distractions usage totals background flush failed: {error}");
            }
        });
    }

    /// Ends distraction enforcement and deletes the files that authorize browser and app closes.
    /// Startup runs it before the blocker starts, so the files of an earlier process never
    /// authorize a close.
    ///
    /// # Errors
    ///
    /// Fails when a file cannot be deleted.
    #[cfg(desktop)]
    pub fn clear_distraction_enforcement(&self) -> Result<(), String> {
        match self.distractions() {
            Some(distractions) => distractions.stop_and_clear(),
            None => state_files::clear_enforcement_state(self.vault.config_dir()),
        }
    }

    /// Ends the work that must not outlive this process and saves what is due. The process exits
    /// next, so loops that only wait are left to it. `close_browser_tabs` closes the tabs that
    /// agents drive, once the agents ended.
    ///
    /// A Focus session that is open stays open and paused, and the other devices learn of it
    /// before the listeners stop, so the user continues it on one of them.
    #[cfg(desktop)]
    pub async fn finish_before_exit(&self, close_browser_tabs: impl FnOnce()) {
        let focus_released = match self.services.focus() {
            Some(focus) => focus.release_for_exit().await,
            None => false,
        };
        if let Some(timers) = self.services.timers() {
            timers.finish().await;
        }
        background::stop_agents(&self.chat, EXIT_CHAT_LIMIT).await;
        close_browser_tabs();
        if let Some(music) = self.music() {
            music.finish_tabs().await;
        }
        let peers = self.peers.sync();
        if focus_released {
            match sync::controls::sync_before_exit(peers, EXIT_FOCUS_SYNC_LIMIT).await {
                Ok(()) => tokio::time::sleep(EXIT_FOCUS_PULL_GRACE).await,
                Err(error) => eprintln!("Focus session was not synced before app exit: {error}"),
            }
        }
        peers.coordinator().stop();
        peers.member_listener().stop_now();
        if let Err(error) = self.clear_distraction_enforcement() {
            eprintln!("failed to clear distraction enforcement state before app exit: {error}");
        }
        if let Some(distractions) = self.distractions()
            && let Err(error) = distractions.stop_for_vault_replacement().await
        {
            eprintln!("Distractions shutdown flush failed: {error}");
        }
        if let Err(error) = usage_totals::flush_active_vault(&self.vault).await {
            eprintln!("Distractions usage totals exit flush failed: {error}");
        }
    }

    /// Frees the vault for the next process, as the last step before this one ends. A restart
    /// starts the next process earlier, and that process must find the vault free.
    pub fn release(&self) {
        sync::release_runtime_handle();
        process_vault_lock().release();
        #[cfg(target_os = "android")]
        if let Some(distractions) = self.distractions() {
            distractions.stop();
        }
    }

    /// Stops every service for good and closes the vault. Returns whether
    /// all work ended by itself. `limit` bounds Chat and sync each; the other services bound their
    /// own stop.
    ///
    /// # Errors
    ///
    /// Fails when the database pools cannot be closed.
    pub async fn stop(&self, limit: Duration) -> Result<bool, String> {
        self.services.set_started(false);
        let timers = match self.services.timers() {
            Some(timers) => timers.finish().await,
            None => true,
        };
        #[cfg(desktop)]
        let chat = background::stop(&self.chat, limit).await;
        #[cfg(mobile)]
        let chat = true;
        let owners = self.stop_owners().await;
        let peers = sync::stop(self.peers.sync(), limit).await;
        self.vault.close_pools().await?;
        Ok(timers && chat && owners && peers)
    }

    /// Ends Focus first, because its last phase still goes to Music and the distraction blocker.
    /// Returns whether each of them saved and silenced what it had.
    async fn stop_owners(&self) -> bool {
        let mut results = Vec::new();
        if let Some(focus) = self.services.focus() {
            results.push(("Focus", focus.stop().await));
        }
        #[cfg(not(target_os = "ios"))]
        if let Some(music) = self.services.music() {
            results.push(("Music", music.stop().await));
        }
        #[cfg(desktop)]
        if let Some(distractions) = self.services.distractions() {
            results.push(("the distraction blocker", distractions.stop().await));
            results.push((
                "distraction usage",
                usage_totals::flush_active_vault(&self.vault).await,
            ));
        }
        #[cfg(target_os = "android")]
        if let Some(distractions) = self.services.distractions() {
            results.push((
                "the distraction blocker",
                distractions.stop_for_vault_replacement().await,
            ));
            distractions.stop();
        }
        let mut stopped = true;
        for (owner, result) in results {
            if let Err(error) = result {
                eprintln!("stop {owner}: {error}");
                stopped = false;
            }
        }
        stopped
    }
}
