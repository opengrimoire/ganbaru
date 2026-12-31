//! What Focus and Music read from and tell to the other services of a host. A service that is not
//! composed takes nothing and reports nothing.

use crate::composed::Composed;
#[cfg(desktop)]
use ganbaru_distractions_services::state_files::last_extension_contact;
use ganbaru_focus_services::FocusNeighbors;
#[cfg(desktop)]
use ganbaru_focus_services::{CompletionSound, Delivery};
#[cfg(not(target_os = "ios"))]
use ganbaru_music_services::session::{FollowedFocusPhase, FollowedFocusState, MusicActivityPhase};
#[cfg(desktop)]
use ganbaru_music_services::surroundings::ExtensionContact;
#[cfg(not(target_os = "ios"))]
use ganbaru_music_services::surroundings::MusicNeighbors;
#[cfg(desktop)]
use ganbaru_pomodoro::FocusExecutionSnapshot;
use ganbaru_pomodoro::{
    CommittedFocusEffect, FocusPhaseActivity, FocusPhaseReader, FollowedFocusRun,
};
#[cfg(not(target_os = "ios"))]
use ganbaru_pomodoro::{FocusMode, FocusPhase};
use std::future::Future;
use std::pin::Pin;
#[cfg(desktop)]
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

/// How long the completion sound of a phase may wait to play without Music.
#[cfg(desktop)]
const UNATTENDED_SOUND_LIFETIME: std::time::Duration = std::time::Duration::from_secs(30);

/// The Focus phases of a host, before and after its Focus owner starts.
pub(crate) struct HostPhases(pub(crate) Composed);

impl FocusPhaseReader for HostPhases {
    fn activity(&self) -> Pin<Box<dyn Future<Output = Option<FocusPhaseActivity>> + Send + '_>> {
        Box::pin(async { self.0.focus()?.activity().await })
    }

    fn current_effect(&self, wall_ms: i64) -> Result<Option<CommittedFocusEffect>, String> {
        self.0
            .focus()
            .map_or(Ok(None), |focus| focus.current_effect(wall_ms))
    }

    fn effect_is_current(
        &self,
        effect: &CommittedFocusEffect,
        wall_ms: i64,
    ) -> Result<bool, String> {
        self.0
            .focus()
            .map_or(Ok(false), |focus| focus.effect_is_current(effect, wall_ms))
    }

    fn presentation_is_current(&self, generation: u64, revision: i64) -> bool {
        self.0
            .focus()
            .is_some_and(|focus| focus.presentation_is_current(generation, revision))
    }

    fn capture_music_delivery(&self) -> Option<(CommittedFocusEffect, Instant)> {
        self.0.focus()?.capture_music_delivery()
    }

    fn music_delivery_is_current(
        &self,
        candidate: &CommittedFocusEffect,
        expires_at: Instant,
    ) -> bool {
        self.0
            .focus()
            .is_some_and(|focus| focus.music_delivery_is_current(candidate, expires_at))
    }
}

/// The services beside Focus and Music.
pub(crate) struct HostNeighbors {
    services: Composed,
    /// The mode and phase that the last committed snapshot had.
    #[cfg(desktop)]
    last_phase: Mutex<Option<(FocusMode, Option<FocusPhase>)>>,
}

impl HostNeighbors {
    pub(crate) fn new(services: Composed) -> Self {
        Self {
            services,
            #[cfg(desktop)]
            last_phase: Mutex::default(),
        }
    }
}

#[cfg(not(target_os = "ios"))]
fn followed_phase(followed: &FollowedFocusRun) -> FollowedFocusPhase {
    FollowedFocusPhase {
        event_id: followed.event_id.clone(),
        phase: match followed.phase {
            FocusPhase::Focus => MusicActivityPhase::Focus,
            FocusPhase::ShortBreak => MusicActivityPhase::ShortBreak,
            FocusPhase::LongBreak => MusicActivityPhase::LongBreak,
        },
        state: match followed.mode {
            FocusMode::Running => FollowedFocusState::Running,
            FocusMode::ManualPause | FocusMode::IdlePause | FocusMode::Suspended => {
                FollowedFocusState::Paused
            }
            // The resolver follows no ended run, so what is left waits for the user.
            FocusMode::ReturnWait
            | FocusMode::Stopped
            | FocusMode::IdleFailed
            | FocusMode::Expired => FollowedFocusState::Waiting,
        },
    }
}

impl FocusNeighbors for HostNeighbors {
    #[cfg(not(target_os = "ios"))]
    fn reconcile_music(&self, effect: CommittedFocusEffect) -> Result<(), String> {
        self.services
            .music()
            .map_or(Ok(()), |music| music.reconcile_committed_focus(effect))
    }

    #[cfg(target_os = "ios")]
    fn reconcile_music(&self, _effect: CommittedFocusEffect) -> Result<(), String> {
        Ok(())
    }

    #[cfg(not(target_os = "ios"))]
    fn follow_music(&self, followed: Option<&FollowedFocusRun>) -> Result<(), String> {
        self.services.music().map_or(Ok(()), |music| {
            music.follow_focus_phase(followed.map(followed_phase))
        })
    }

    #[cfg(target_os = "ios")]
    fn follow_music(&self, _followed: Option<&FollowedFocusRun>) -> Result<(), String> {
        Ok(())
    }

    #[cfg(target_os = "android")]
    fn pause_lifts_blocking(&self, mode: ganbaru_pomodoro::FocusMode) -> bool {
        ganbaru_distractions_services::focus_pause::FocusPhaseHold::of(mode).pause_lifts_blocking()
    }

    #[cfg(desktop)]
    fn publish_rules(&self, effect: CommittedFocusEffect, now_ms: i64) -> Delivery<'_> {
        // A transition that starts after this moment makes the publication stale.
        let captured = self.services.distractions().map(|distractions| {
            (
                distractions.clone(),
                distractions.capture_publication_generation(),
            )
        });
        Box::pin(async move {
            let Some((distractions, generation)) = captured else {
                return Ok(());
            };
            tokio::task::spawn_blocking(move || {
                distractions.publish_committed_focus(&effect, generation, now_ms)
            })
            .await
            .map_err(|error| format!("Publish accepted Focus rules: {error}"))?
        })
    }

    /// Repeating Chat messages wait for a Focus phase to end, so a change of the phase in
    /// `snapshot` runs their timer again.
    #[cfg(desktop)]
    fn follow_phase(&self, snapshot: &FocusExecutionSnapshot) {
        let phase = (
            snapshot.mode.kind(),
            snapshot.segment.as_ref().map(|segment| segment.phase),
        );
        let previous = self
            .last_phase
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace(phase);
        if previous != Some(phase)
            && let Some(runs) = self.services.chat()
        {
            runs.store().scheduled_dispatch().wake();
        }
    }

    #[cfg(desktop)]
    fn play_completion(&self, scope: (u64, i64), sound: CompletionSound) -> Delivery<'_> {
        Box::pin(async move {
            match self.services.music() {
                Some(music) => music.play_focus_completion(scope, sound).await,
                None => sound(scope, Instant::now() + UNATTENDED_SOUND_LIFETIME).map(drop),
            }
        })
    }
}

#[cfg(not(target_os = "ios"))]
impl MusicNeighbors for HostNeighbors {
    fn library_changed(&self, table: &'static str) {
        if let Some(peers) = self.services.sync() {
            ganbaru_peers::sync::emit_applied(peers, &[table.to_string()]);
        }
    }

    #[cfg(desktop)]
    fn extension_contact(&self) -> Option<ExtensionContact> {
        let vault = self.services.music()?.vault();
        let contact = last_extension_contact(vault.config_dir())?;
        Some(ExtensionContact {
            at: contact.at,
            message_type: contact.message_type,
        })
    }
}

/// Marks the Calendar projection of Focus stale.
pub(crate) fn invalidate_calendar(services: &Composed) {
    if let Some(focus) = services.focus() {
        focus.invalidate_calendar();
    }
}
