//! One application-owned music session above desktop, Android, and browser adapters. Session
//! models, policy, persistence, and queue loading come from `ganbaru-music-library`.

pub mod backend;
pub mod runtime;
pub mod subscriptions;

pub use ganbaru_music_library::session::models;
use ganbaru_music_library::session::{persistence, policy, queue};

pub use ganbaru_music::assignments::MusicActivityPhase;
pub use runtime::{FollowedFocusPhase, FollowedFocusState, MusicHost, MusicService};

#[cfg(desktop)]
pub use models::{PlaybackOrder, SessionIntent, SessionProjection, SourceKind};
