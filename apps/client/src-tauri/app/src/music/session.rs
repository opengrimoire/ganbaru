//! One application-owned music session above desktop, Android, and browser adapters. Session
//! models, policy, persistence, and queue loading come from `ganbaru-music-library`.

mod backend;
pub(crate) mod runtime;
mod subscriptions;

use ganbaru_music_library::session::{models, persistence, policy, queue};

pub(crate) use runtime::{
    reconcile_committed_focus, resume_after_vault_replacement, setup, stop_for_vault_replacement,
};

#[cfg(desktop)]
pub(crate) use runtime::{calendar_changed, dispatch_control, release_window_subscription};

#[cfg(desktop)]
pub(crate) use models::{PlaybackOrder, SessionIntent, SessionProjection, SourceKind};
