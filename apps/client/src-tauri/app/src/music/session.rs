//! One application-owned music session above desktop, Android, and browser adapters. Session
//! models, policy, persistence, and queue loading come from `ganbaru-music-library`.

pub(crate) mod backend;
pub(crate) mod runtime;
pub(crate) mod subscriptions;

pub(crate) use ganbaru_music_library::session::models;
use ganbaru_music_library::session::{persistence, policy, queue};

pub(crate) use runtime::{MusicHost, MusicService};

#[cfg(desktop)]
pub(crate) use models::{PlaybackOrder, SessionIntent, SessionProjection, SourceKind};
