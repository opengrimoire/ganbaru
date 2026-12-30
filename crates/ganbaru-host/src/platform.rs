//! What a platform supplies to a host.

use crate::job_timers::QuickNotesChanged;
#[cfg(desktop)]
use ganbaru_chat_providers::ProviderDriverFactory;
#[cfg(desktop)]
use ganbaru_chat_services::context::{ChatBrowser, ChatDirectories, ChatEvents, NativePrompts};
#[cfg(target_os = "android")]
use ganbaru_distractions_services::android::Guardian;
#[cfg(desktop)]
use ganbaru_distractions_services::notices::ClosedAppDelivery;
#[cfg(target_os = "android")]
use ganbaru_focus_services::FocusService;
use ganbaru_focus_services::{FocusClock, FocusSurroundings};
#[cfg(not(target_os = "ios"))]
use ganbaru_music_services::session::backend::PlaybackBackend;
#[cfg(target_os = "android")]
use ganbaru_music_services::soundscape::LoopAuthority;
#[cfg(desktop)]
use ganbaru_music_services::surroundings::MusicSurroundings;
#[cfg(target_os = "android")]
use ganbaru_music_services::track_files::TrackCopier;
use ganbaru_peers::host::{PeersEvents, PeersPlatform};
use ganbaru_people::keys::PersonKeyStore;
#[cfg(desktop)]
use ganbaru_sync_network::pairing::IdentityKeyStore;
use ganbaru_sync_replica::writer::SyncKeyStore;
use ganbaru_vault_backup::context::{BackupDocuments, BackupPlaces};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::runtime::Handle;

/// What the platform supplies to the services of a [`Host`].
pub struct HostPlatform {
    /// The folder with the device state that names the active vault.
    pub config_dir: PathBuf,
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
    /// What Focus needs. `None` runs no Focus.
    pub focus: Option<FocusPlatform>,
    /// What Music needs. `None` plays nothing.
    #[cfg(not(target_os = "ios"))]
    pub music: Option<MusicPlatform>,
    /// What the distraction blocker needs. `None` blocks nothing.
    #[cfg(not(target_os = "ios"))]
    pub distractions: Option<DistractionsPlatform>,
    /// Receives the changes of sync, contacts, and collaboration.
    pub peers_events: Arc<dyn PeersEvents>,
    /// The parts of the application shell that sync reaches.
    pub peers_platform: Arc<dyn PeersPlatform>,
    /// The folders that backups use.
    pub backup_places: BackupPlaces,
    /// The pickers and the document storage for backups.
    pub backup_documents: Arc<dyn BackupDocuments>,
    /// Tells the interface that the state of automatic backups changed.
    pub automatic_backup_changed: Arc<dyn Fn() + Send + Sync>,
    /// Tells the interface that Quick notes changed without a window.
    pub quick_notes_changed: QuickNotesChanged,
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

/// What Focus needs from the platform.
pub struct FocusPlatform {
    /// Shows and sounds what Focus committed.
    pub surroundings: Arc<dyn FocusSurroundings>,
    /// Dates the phases.
    pub clock: FocusClock,
    /// Runs with the composed owner before it starts, so that notification callbacks can check
    /// their phase. An error leaves Focus stopped.
    #[cfg(target_os = "android")]
    pub before_start: Box<dyn FnOnce(&FocusService) -> Result<(), String> + Send>,
}

/// What Music needs from the platform.
#[cfg(not(target_os = "ios"))]
pub struct MusicPlatform {
    /// The native player of this device.
    pub backend: Arc<dyn PlaybackBackend>,
    /// Decides which background sound files this device may play.
    #[cfg(target_os = "android")]
    pub loop_authority: LoopAuthority,
    /// Copies a document into the private storage of the app, to sync it.
    #[cfg(target_os = "android")]
    pub track_copier: TrackCopier,
    /// The window that hosts browser playback.
    pub primary_window: String,
    /// The windows, tray, and media controls that show the session.
    #[cfg(desktop)]
    pub surroundings: Arc<dyn MusicSurroundings>,
}

/// What the distraction blocker needs from the platform.
#[cfg(not(target_os = "ios"))]
pub struct DistractionsPlatform {
    /// Tells the person that an app was closed.
    #[cfg(desktop)]
    pub closed_app: ClosedAppDelivery,
    /// The independent Android observer that enforces the published rules.
    #[cfg(target_os = "android")]
    pub guardian: Arc<dyn Guardian>,
}
