//! What the domains tell each other through the composition root, so none names another.

use crate::chat::sync::RevocationWake;
#[cfg(desktop)]
use crate::music::surroundings::{self as music_surroundings, MusicSurroundings};
use crate::pomodoro::surroundings::{self as focus_surroundings, FocusSurroundings};
#[cfg(desktop)]
use crate::pomodoro::{
    FocusNativeContext,
    surroundings::{Delivery, NativeFocusAlert},
};
use crate::projects::authority_changes::{self, AuthorityChanges};
use ganbaru_calendar::events::scope::DeviceDate;
use ganbaru_pomodoro::CommittedFocusEffect;
use sqlx::SqlitePool;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tauri::AppHandle;
#[cfg(desktop)]
use tauri::Manager;

/// Registers every listener. Runs during setup, before commands.
pub(super) fn register(app: &AppHandle) {
    authority_changes::register(app, Arc::new(ChatAuthority(app.clone())));
    focus_surroundings::register(app, Arc::new(FocusHost::new(app.clone())));
    #[cfg(desktop)]
    {
        music_surroundings::register(app, Arc::new(MusicHost(app.clone())));
        let notified = app.clone();
        crate::distractions::notices::register(app, move |notice| {
            deliver_closed_app(&notified, notice);
        });
    }
}

/// Shows the notice of an app that the distraction blocker closed.
#[cfg(desktop)]
fn deliver_closed_app(app: &AppHandle, notice: crate::distractions::notices::ClosedAppNotice) {
    use crate::notifications::desktop::{
        show_distractions_desktop_block_notification, show_distractions_desktop_limit_notification,
    };
    let sounds = app.state::<crate::sound_effects::AppSoundState>();
    match notice.limit_name {
        Some(limit) => {
            show_distractions_desktop_limit_notification(
                app.clone(),
                notice.app_name,
                limit,
                sounds,
            );
        }
        None => {
            show_distractions_desktop_block_notification(app.clone(), notice.app_name, sounds);
        }
    }
}

/// The app around the Focus owner.
struct FocusHost {
    app: AppHandle,
    /// The mode and phase that the last committed status had.
    #[cfg(desktop)]
    last_phase: std::sync::Mutex<Option<FocusPhaseKey>>,
}

/// What tells Focus phases and their pauses apart.
#[cfg(desktop)]
type FocusPhaseKey = (
    ganbaru_pomodoro::FocusMode,
    Option<ganbaru_pomodoro::FocusPhase>,
);

impl FocusHost {
    fn new(app: AppHandle) -> Self {
        Self {
            app,
            #[cfg(desktop)]
            last_phase: std::sync::Mutex::default(),
        }
    }

    /// Repeating Chat messages wait for a Focus phase to end, so a change of the phase in
    /// `snapshot` runs their timer again.
    #[cfg(desktop)]
    fn follow_phase(&self, snapshot: &ganbaru_pomodoro::FocusExecutionSnapshot) {
        let phase = (
            snapshot.mode.kind(),
            snapshot.segment.as_ref().map(|segment| segment.phase),
        );
        let previous = self
            .last_phase
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .replace(phase);
        if previous != Some(phase)
            && let Some(store) = crate::chat::handles::try_store(&self.app)
        {
            store.scheduled_dispatch().wake();
        }
    }
}

impl FocusSurroundings for FocusHost {
    fn device_date(&self) -> Arc<dyn DeviceDate> {
        crate::calendar::device_date::source(&self.app)
    }

    fn reconcile_music(&self, effect: CommittedFocusEffect) -> Result<(), String> {
        crate::music::session::reconcile_committed_focus(&self.app, effect)
    }

    #[cfg(target_os = "android")]
    fn pause_lifts_blocking(&self, mode: ganbaru_pomodoro::FocusMode) -> bool {
        crate::distractions::focus_pause::FocusPhaseHold::of(mode).pause_lifts_blocking()
    }

    #[cfg(desktop)]
    fn publish_rules(&self, effect: CommittedFocusEffect, now_ms: i64) -> Delivery<'_> {
        use crate::distractions::{runtime::capture_publication_generation, state_files};
        let generation = capture_publication_generation(&self.app);
        let app = self.app.clone();
        Box::pin(async move {
            tauri::async_runtime::spawn_blocking(move || {
                state_files::publish_committed_focus(&app, &effect, generation, now_ms)
            })
            .await
            .map_err(|error| format!("Publish accepted Focus rules: {error}"))?
        })
    }

    #[cfg(desktop)]
    fn show_status<'a>(
        &'a self,
        generation: u64,
        snapshot: &'a ganbaru_pomodoro::FocusExecutionSnapshot,
        now_ms: i64,
    ) -> Delivery<'a> {
        self.follow_phase(snapshot);
        Box::pin(crate::tray::reconcile_committed_focus(
            &self.app, generation, snapshot, now_ms,
        ))
    }

    #[cfg(desktop)]
    fn show_alert(
        &self,
        context: FocusNativeContext,
        alert: NativeFocusAlert,
    ) -> Result<(), String> {
        crate::notifications::desktop::show_native_focus_alert(self.app.clone(), context, alert)
    }

    #[cfg(desktop)]
    fn play_completion(
        &self,
        scope: (u64, i64),
        sound: crate::sound_effects::AppSound,
    ) -> Delivery<'_> {
        Box::pin(crate::music::session::runtime::play_focus_completion(
            &self.app, scope, sound,
        ))
    }
}

/// The app around the Music owner.
#[cfg(desktop)]
struct MusicHost(AppHandle);

#[cfg(desktop)]
impl MusicSurroundings for MusicHost {
    fn library_changed(&self, table: &'static str) {
        if let Some(peers) = crate::peers::handles::try_sync(&self.0) {
            crate::sync::emit_applied(peers, &[table.to_string()]);
        }
    }

    fn show_session(
        &self,
        session: &crate::music::session::SessionProjection,
    ) -> Result<(), String> {
        crate::tray::publish_music_session(&self.0, session)
    }

    #[cfg(target_os = "linux")]
    fn raise_window(&self) {
        crate::app_windows::raise_app_window(&self.0);
    }

    fn extension_contact(&self) -> Option<music_surroundings::ExtensionContact> {
        let contact = crate::distractions::state_files::last_extension_contact(&self.0)?;
        Some(music_surroundings::ExtensionContact {
            at: contact.at,
            message_type: contact.message_type,
        })
    }
}

/// Ends the live authority of Chat runs after project changes.
struct ChatAuthority(AppHandle);

impl AuthorityChanges for ChatAuthority {
    fn scope_changed(&self) {
        if let Some(store) = crate::chat::handles::try_store(&self.0) {
            crate::chat::authority_epoch::bump_authority_epoch(store);
        }
    }

    fn authorizations_removed(&self) {
        if let Some(store) = crate::chat::handles::try_store(&self.0) {
            store.wake_revocation_drain();
        }
    }

    fn memberships_removed<'a>(
        &'a self,
        pool: &'a SqlitePool,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            let runs = crate::chat::handles::try_runs(&self.0)
                .ok_or("Chat is still starting; retry in a moment")?;
            crate::chat::organization::access::revoke_after_membership_removal(runs, pool)
                .await
                .map_err(|error| error.message)
        })
    }
}
