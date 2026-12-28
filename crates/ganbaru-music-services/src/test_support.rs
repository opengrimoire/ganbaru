//! A Music owner for tests: a player that records what it is told, in silent surroundings.

use crate::session::backend::{BackendFuture, DeliveryAuthority, Failure, PlaybackBackend};
use crate::session::models::{SessionEffect, SessionObservation, SessionProjection};
use crate::session::{MusicHost, MusicService};
use crate::soundscape::Soundscape;
use crate::surroundings::{ExtensionContact, MusicNeighbors, MusicSurroundings};
use ganbaru_pomodoro::SharedFocusPhases;
use ganbaru_vault::access::VaultAccess;
use ganbaru_vault::preferences::{Preferences, PreferencesState};
use std::sync::{Arc, Mutex};

/// A player without an audio device. It accepts every effect that is still authorized and reports
/// nothing back.
#[derive(Clone, Default)]
pub struct RecordingPlayback(Arc<Mutex<Vec<SessionEffect>>>);

impl RecordingPlayback {
    /// The effects that reached the player until now.
    pub fn effects(&self) -> Vec<SessionEffect> {
        self.0.lock().expect("recorded Music effects").clone()
    }
}

impl PlaybackBackend for RecordingPlayback {
    fn apply(
        &self,
        effect: SessionEffect,
        authority: DeliveryAuthority,
    ) -> BackendFuture<'_, Result<(), Failure>> {
        if authority() {
            self.0.lock().expect("recorded Music effects").push(effect);
        }
        Box::pin(std::future::ready(Ok(())))
    }

    fn observe(
        &self,
        _session_id: &str,
        _generation: u64,
        _sequence: u64,
    ) -> BackendFuture<'_, Result<Option<SessionObservation>, String>> {
        Box::pin(std::future::ready(Ok(None)))
    }
}

/// Surroundings without windows, tray, or media controls, and no neighbor.
pub struct SilentSurroundings;

impl MusicSurroundings for SilentSurroundings {
    fn show_media_controls(&self, _session: &SessionProjection) -> Result<(), String> {
        Ok(())
    }

    fn show_session(&self, _session: &SessionProjection) -> Result<(), String> {
        Ok(())
    }
}

impl MusicNeighbors for SilentSurroundings {
    fn library_changed(&self, _table: &'static str) {}

    fn extension_contact(&self) -> Option<ExtensionContact> {
        None
    }
}

/// Starts a Music owner on `vault` that follows the Focus phases of `phases` and plays through
/// `playback`.
pub fn start(
    vault: VaultAccess,
    phases: SharedFocusPhases,
    playback: &RecordingPlayback,
) -> MusicService {
    MusicService::start(MusicHost {
        preferences: Preferences::new(vault.clone(), Arc::new(PreferencesState::default())),
        soundscape: Soundscape::new(vault.clone()),
        vault,
        phases,
        backend: Arc::new(playback.clone()),
        primary_window: "main".to_owned(),
        surroundings: Arc::new(SilentSurroundings),
        neighbors: Arc::new(SilentSurroundings),
    })
}

#[cfg(test)]
mod tests;
