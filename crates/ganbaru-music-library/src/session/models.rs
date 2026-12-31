//! Typed application session commands and projections shared by native media adapters.

use crate::{MusicItemAvailability, MusicRepeatMode, MusicWeight};
use serde::{Deserialize, Serialize};

pub const MAX_QUEUE_ENTRIES: usize = 10_000;
pub const MAX_HISTORY: usize = 512;
pub const MAX_RECENT: usize = 5;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SourceKind {
    LocalFile,
    YoutubeVideo,
    SpotifyTrack,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionSource {
    pub kind: SourceKind,
    pub identity: String,
    pub original_input: String,
    pub title: String,
    /// Display artist for media metadata; `None` leaves the decoder's file tags in place.
    pub artist: Option<String>,
    /// Display album for media metadata; `None` leaves the decoder's file tags in place.
    pub album: Option<String>,
    pub path: Option<String>,
    pub artwork_path: Option<String>,
    pub video_id: Option<String>,
    /// Spotify track that the browser tab plays.
    #[serde(default)]
    pub track_id: Option<String>,
    /// Cover image of a Spotify track.
    #[serde(default)]
    pub image_id: Option<String>,
    pub start_ms: Option<u64>,
    pub end_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SessionBackend {
    NativeAudio,
    /// Local media that only a WebView can decode.
    Browser,
    /// Every YouTube source, played by one tab of the user's own browser.
    YoutubeTab,
    /// Every Spotify source, played by another tab of the user's own browser.
    SpotifyTab,
}

impl SessionBackend {
    /// Returns the service whose browser tab plays the source.
    pub const fn tab_service(self) -> Option<TabService> {
        match self {
            Self::NativeAudio | Self::Browser => None,
            Self::YoutubeTab => Some(TabService::Youtube),
            Self::SpotifyTab => Some(TabService::Spotify),
        }
    }
}

/// A music service that plays in a tab of the user's own browser.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum TabService {
    Youtube,
    Spotify,
}

impl TabService {
    pub const ALL: [Self; 2] = [Self::Youtube, Self::Spotify];
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SessionStatus {
    Idle,
    Loading,
    Ready,
    Playing,
    Paused,
    Ended,
    Error,
}

impl SessionStatus {
    /// Returns the stable transport label shared with operating-system adapters.
    #[cfg(desktop)]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Loading => "loading",
            Self::Ready => "ready",
            Self::Playing => "playing",
            Self::Paused => "paused",
            Self::Ended => "ended",
            Self::Error => "error",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum PlaybackOrder {
    InOrder,
    Shuffle,
    Mix,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SessionOwner {
    Manual,
    Review,
    CalendarEvent,
    Pomodoro,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SkipReason {
    Disabled,
    Snoozed,
    Offline,
    Unavailable,
    YoutubePlayerUnavailable,
    SpotifyPlayerUnavailable,
    PhaseConstraint,
    UnboundRoot,
    InvalidSource,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SessionIssue {
    BrowserHostUnavailable,
    /// No browser with the Ganbaru extension is connected, and the entry is a YouTube video.
    YoutubePlayerUnavailable,
    /// The browser runs an extension that cannot play for this version and needs a reload.
    YoutubeExtensionOutdated,
    /// The browser tab waits for the user to show it or to press play in it.
    YoutubeAttention,
    /// The user has not turned YouTube on in the browser extension.
    YoutubeAccessNeeded,
    /// The browser tab did not start in time and is left alone for a short while.
    YoutubePlayerUnresponsive,
    SpotifyPlayerUnavailable,
    SpotifyExtensionOutdated,
    SpotifyAttention,
    SpotifyAccessNeeded,
    SpotifyPlayerUnresponsive,
    NoEligibleItems,
    SourceFailure,
    PersistenceFailure,
    Interrupted,
    /// The checkpoint was restored paused at startup. This is expected and not shown to the
    /// user, but the first explicit Play reloads the selection like an interruption.
    Restored,
}

/// Whether the browser tab of one service can play on this device right now.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum TabPlayer {
    /// This platform has no tab player.
    Unsupported,
    /// No browser is connected.
    Waiting,
    /// The installed extension is too old for this app.
    Outdated,
    /// The connected tab cannot start until the user acts in it.
    Attention,
    /// The tab cannot open until the user turns the service on in the extension.
    AccessNeeded,
    /// The connected tab failed to start and rests before the next try.
    Cooldown,
    Connected,
}

impl TabPlayer {
    /// Returns the state before any browser connected on this platform.
    pub const fn initial() -> Self {
        if cfg!(desktop) {
            Self::Waiting
        } else {
            Self::Unsupported
        }
    }

    /// Returns what keeps the tab from playing, or `None` while it can play.
    pub const fn issue(self, service: TabService) -> Option<SessionIssue> {
        Some(match (service, self) {
            (_, Self::Connected) => return None,
            (TabService::Youtube, Self::Unsupported | Self::Waiting) => {
                SessionIssue::YoutubePlayerUnavailable
            }
            (TabService::Youtube, Self::Outdated) => SessionIssue::YoutubeExtensionOutdated,
            (TabService::Youtube, Self::Attention) => SessionIssue::YoutubeAttention,
            (TabService::Youtube, Self::AccessNeeded) => SessionIssue::YoutubeAccessNeeded,
            (TabService::Youtube, Self::Cooldown) => SessionIssue::YoutubePlayerUnresponsive,
            (TabService::Spotify, Self::Unsupported | Self::Waiting) => {
                SessionIssue::SpotifyPlayerUnavailable
            }
            (TabService::Spotify, Self::Outdated) => SessionIssue::SpotifyExtensionOutdated,
            (TabService::Spotify, Self::Attention) => SessionIssue::SpotifyAttention,
            (TabService::Spotify, Self::AccessNeeded) => SessionIssue::SpotifyAccessNeeded,
            (TabService::Spotify, Self::Cooldown) => SessionIssue::SpotifyPlayerUnresponsive,
        })
    }

    /// Returns whether the tab keeps the request to play and starts once the user acts.
    pub const fn waits_for_user(self) -> bool {
        matches!(self, Self::Attention | Self::AccessNeeded)
    }
}

/// What the browser tab of each service can do.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TabPlayers {
    pub youtube: TabPlayer,
    pub spotify: TabPlayer,
}

impl TabPlayers {
    /// Returns the state before any browser connected on this platform.
    pub const fn initial() -> Self {
        Self::same(TabPlayer::initial())
    }

    /// Returns the same state for every service.
    pub const fn same(player: TabPlayer) -> Self {
        Self {
            youtube: player,
            spotify: player,
        }
    }

    pub const fn get(self, service: TabService) -> TabPlayer {
        match service {
            TabService::Youtube => self.youtube,
            TabService::Spotify => self.spotify,
        }
    }

    pub const fn set(&mut self, service: TabService, player: TabPlayer) {
        match service {
            TabService::Youtube => self.youtube = player,
            TabService::Spotify => self.spotify = player,
        }
    }

    /// Returns what keeps the tab of a service from playing, or `None` while it can play.
    pub const fn issue(self, service: TabService) -> Option<SessionIssue> {
        self.get(service).issue(service)
    }
}

impl SessionIssue {
    /// Returns the service whose tab the issue describes. The issue ends with the recovery of
    /// that tab.
    pub const fn tab_service(self) -> Option<TabService> {
        match self {
            Self::YoutubePlayerUnavailable
            | Self::YoutubeExtensionOutdated
            | Self::YoutubeAttention
            | Self::YoutubeAccessNeeded
            | Self::YoutubePlayerUnresponsive => Some(TabService::Youtube),
            Self::SpotifyPlayerUnavailable
            | Self::SpotifyExtensionOutdated
            | Self::SpotifyAttention
            | Self::SpotifyAccessNeeded
            | Self::SpotifyPlayerUnresponsive => Some(TabService::Spotify),
            Self::BrowserHostUnavailable
            | Self::NoEligibleItems
            | Self::SourceFailure
            | Self::PersistenceFailure
            | Self::Interrupted
            | Self::Restored => None,
        }
    }

    pub const fn is_tab_player(self) -> bool {
        self.tab_service().is_some()
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SessionSkipRange {
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionQueueEntry {
    pub item_id: Option<String>,
    pub membership_id: Option<String>,
    pub source: SessionSource,
    pub backend: SessionBackend,
    pub availability: MusicItemAvailability,
    pub enabled: bool,
    pub weight: MusicWeight,
    pub snoozed_until: Option<i64>,
    pub snoozed_indefinitely: bool,
    pub bound: bool,
    pub phase_allowed: bool,
    pub skip_ranges: Vec<SessionSkipRange>,
    pub volume: Option<f64>,
    pub rate: Option<f64>,
}

/// Browser adapters report observed media state; they never decide queue progression.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionObservation {
    pub session_id: String,
    pub generation: u64,
    pub sequence: u64,
    pub source_identity: String,
    pub status: SessionStatus,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    pub error: Option<String>,
    /// An advertisement plays in the tab, so position and duration keep their last values.
    #[serde(default)]
    pub ad: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum SessionIntent {
    Play,
    Pause,
    Toggle,
    Stop,
    Next,
    Previous,
    Select {
        index: usize,
    },
    Seek {
        position_ms: u64,
    },
    SeekBy {
        delta_ms: i64,
    },
    Volume {
        volume: f64,
    },
    Muted {
        muted: bool,
    },
    Rate {
        rate: f64,
    },
    Order {
        order: PlaybackOrder,
    },
    Online {
        online: bool,
    },
    BrowserHost {
        available: bool,
    },
    TabPlayer {
        service: TabService,
        player: TabPlayer,
    },
    Observe {
        observation: SessionObservation,
    },
    Refresh,
    RetryContext,
    SuspendReview,
    RestoreReview {
        checkpoint_id: String,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionCommand {
    pub action_id: String,
    pub session_id: Option<String>,
    pub intent: SessionIntent,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum SessionQueueIntent {
    SavedPlaylist {
        playlist_id: String,
        explicit_item_id: Option<String>,
        avoid_item_id: Option<String>,
    },
    LibraryItems {
        item_ids: Vec<String>,
        selected_item_id: Option<String>,
        name: String,
    },
    ReviewItem {
        item_id: String,
    },
}

impl SessionQueueIntent {
    /// Returns whether a later launch can continue this queue. A Review preview belongs to the
    /// Review that opened it.
    pub fn is_resumable(&self) -> bool {
        !matches!(self, Self::ReviewItem { .. })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionStart {
    pub action_id: String,
    pub queue: SessionQueueIntent,
    pub autoplay: bool,
    pub resume: bool,
    pub order: PlaybackOrder,
    pub volume: f64,
    pub muted: bool,
    pub rate: f64,
}

/// A generation-tagged adapter effect is emitted only after its transition commits.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum SessionEffect {
    Load {
        session_id: String,
        generation: u64,
        source: Box<SessionSource>,
        backend: SessionBackend,
        position_ms: u64,
        autoplay: bool,
        volume: f64,
        muted: bool,
        rate: f64,
    },
    Play {
        generation: u64,
    },
    Pause {
        generation: u64,
    },
    Stop {
        generation: u64,
    },
    Seek {
        generation: u64,
        position_ms: u64,
    },
    Settings {
        generation: u64,
        volume: f64,
        muted: bool,
        rate: f64,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionProjection {
    #[serde(default)]
    pub soundscape_version: Option<i64>,
    pub session_id: String,
    pub revision: u64,
    pub generation: u64,
    pub queue_revision: u64,
    pub current_index: Option<usize>,
    pub current_source: Option<SessionSource>,
    pub backend: Option<SessionBackend>,
    pub status: SessionStatus,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    /// An advertisement plays in the browser tab instead of the selected source.
    #[serde(default)]
    pub ad: bool,
    /// What the browser tabs can do, which explains the entries that are passed over.
    #[serde(default = "TabPlayers::initial")]
    pub tab_players: TabPlayers,
    pub volume: f64,
    pub muted: bool,
    pub rate: f64,
    pub order: PlaybackOrder,
    pub repeat_mode: MusicRepeatMode,
    pub owner: SessionOwner,
    pub context: Option<SessionContext>,
    pub playlist_id: Option<String>,
    pub queue_name: String,
    pub can_previous: bool,
    pub can_next: bool,
    pub issue: Option<SessionIssue>,
    pub error: Option<String>,
    pub review_checkpoint_id: Option<String>,
    pub queue: Option<Vec<SessionQueueEntry>>,
}

/// Typed failure context from the private Android service channel.
#[cfg(any(target_os = "android", test))]
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AndroidInterruption {
    ServiceStopped,
    SourceAuthorityChanged,
    SourceResolutionTimeout,
}

#[cfg(any(target_os = "android", test))]
impl AndroidInterruption {
    /// Backend error context distinguishes source delivery from service termination.
    pub fn message(self) -> &'static str {
        match self {
            Self::ServiceStopped => "Android media service stopped",
            Self::SourceAuthorityChanged => "Android Music source authority changed before loading",
            Self::SourceResolutionTimeout => {
                "Android Music document resolution exceeded its deadline"
            }
        }
    }
}

/// Canonical assignment provenance; localized display strings belong to the frontend.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionContext {
    pub activation_key: String,
    pub event_id: String,
    pub event_title: String,
    pub phase: ganbaru_music::assignments::MusicActivityPhase,
    pub behavior: ganbaru_music::assignments::MusicAssignmentBehavior,
    pub assignment_source: String,
    pub playlist_id: Option<String>,
    pub state: String,
    pub issue: Option<String>,
}

/// Device-scoped state stores portable queue references; resolved paths remain runtime data.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionCheckpoint {
    pub session_id: String,
    pub revision: u64,
    pub generation: u64,
    pub queue: Option<SessionQueueIntent>,
    pub selected_entry_id: Option<String>,
    pub history: Vec<String>,
    pub recent_entry_ids: Vec<String>,
    pub remaining_shuffle: Vec<String>,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    pub order: PlaybackOrder,
    pub repeat_mode: MusicRepeatMode,
    pub volume: f64,
    pub muted: bool,
    pub rate: f64,
    pub random_state: u64,
}
