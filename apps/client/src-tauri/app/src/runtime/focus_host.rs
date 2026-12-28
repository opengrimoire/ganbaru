//! The app around the Focus owner: windows, sounds, notifications, and the domains that follow it.

#[cfg(desktop)]
use crate::pomodoro::overlay;
use ganbaru_calendar::events::scope::DeviceDate;
#[cfg(desktop)]
use ganbaru_focus_services::{
    CompletionSound, Delivery, FocusNativeContext, FocusSound, FocusSurface, NativeFocusAlert,
    Presence, SoundEnd,
};
use ganbaru_focus_services::{
    FocusClock, FocusHost, FocusNeighbors, FocusService, FocusSurroundings,
};
#[cfg(desktop)]
use ganbaru_music_player::app_sounds::{AppSound, AppSoundState};
use ganbaru_pomodoro::CommittedFocusEffect;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

/// The Android ongoing notification action that resumes a manual pause.
#[cfg(target_os = "android")]
const NOTIFICATION_RESUME_ACTION: &str = "resume";

/// Composes the Focus owner of this app and starts it.
pub(super) fn compose(app: &AppHandle) -> Result<(), String> {
    let (service, owner) = FocusService::new(FocusHost {
        vault: crate::vault::access(app)?,
        #[cfg(desktop)]
        preferences: crate::vault::preference_service(app)?,
        surroundings: Arc::new(AppSurroundings { app: app.clone() }),
        neighbors: Arc::new(AppNeighbors {
            app: app.clone(),
            #[cfg(desktop)]
            last_phase: std::sync::Mutex::default(),
        }),
        clock: FocusClock::default(),
    });
    app.manage(service.clone());
    #[cfg(target_os = "android")]
    install_callback_authority(service)?;
    owner.start();
    Ok(())
}

/// Lets Android notification callbacks of this process check that their phase is current.
#[cfg(target_os = "android")]
fn install_callback_authority(service: FocusService) -> Result<(), String> {
    use ganbaru_pomodoro::FocusPhaseReader;
    let mut nonce_bytes = [0_u8; size_of::<i64>()];
    rustls::crypto::ring::default_provider()
        .secure_random
        .fill(&mut nonce_bytes)
        .map_err(|error| format!("Generate native Android Focus process identity: {error:?}"))?;
    let process_nonce = (i64::from_le_bytes(nonce_bytes) & i64::MAX).max(1);
    ganbaru_mobile_notifications::set_focus_authority_checker(
        process_nonce,
        move |generation, revision| service.presentation_is_current(generation, revision),
    )
    .map_err(|error| format!("Install native Android Focus callback authority: {error}"))
}

struct AppSurroundings {
    app: AppHandle,
}

/// The domains of this app that follow Focus.
struct AppNeighbors {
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

#[cfg(desktop)]
fn app_sound(sound: FocusSound) -> AppSound {
    match sound {
        FocusSound::EventNotification => AppSound::EventNotification,
        FocusSound::IdleAlert => AppSound::IdleAlert,
        FocusSound::FocusSessionFailedLongIdle => AppSound::FocusSessionFailedLongIdle,
        FocusSound::FocusEndingWarning => AppSound::FocusEndingWarning,
        FocusSound::BreakStart => AppSound::BreakStart,
        FocusSound::BreakFinished => AppSound::BreakFinished,
        FocusSound::EventFinished => AppSound::EventFinished,
        FocusSound::PomodoroDayComplete => AppSound::PomodoroDayComplete,
        FocusSound::PomodoroWorkweekComplete => AppSound::PomodoroWorkweekComplete,
    }
}

impl FocusSurroundings for AppSurroundings {
    fn device_date(&self) -> Arc<dyn DeviceDate> {
        crate::calendar::device_date::source(&self.app)
    }

    #[cfg(target_os = "android")]
    fn local_time_facts(
        &self,
        instants: &[i64],
    ) -> Result<Vec<ganbaru_pomodoro::adaptive::models::LocalTimeFact>, String> {
        use ganbaru_mobile_notifications::MobileNotificationsExt;
        let facts = self
            .app
            .mobile_notifications()
            .device_local_time_facts(instants)?;
        Ok(facts
            .into_iter()
            .map(|fact| ganbaru_pomodoro::adaptive::models::LocalTimeFact {
                epoch_ms: fact.epoch_ms,
                date_key: fact.date_key,
                date_string: fact.date_string,
                hour: fact.hour,
            })
            .collect())
    }

    #[cfg(target_os = "android")]
    fn attach_lifecycle(&self, service: &FocusService) -> Result<(), String> {
        use ganbaru_mobile_notifications::{
            MobileNotificationsExt, NativeFocusLifecycle, NativeFocusNotificationAction,
        };
        let observer = service.clone();
        let lifecycle = tauri::ipc::Channel::new(move |body| {
            let observation: NativeFocusLifecycle = body.deserialize()?;
            observer.foreground_changed(
                observation.sequence,
                observation.foreground,
                observation.observed_at_ms,
            );
            Ok(())
        });
        let resumer = service.clone();
        let actions = tauri::ipc::Channel::new(move |body| {
            let action: NativeFocusNotificationAction = body.deserialize()?;
            if action.action == NOTIFICATION_RESUME_ACTION {
                resumer.notification_resume(action.run_id, action.phase_id);
            } else {
                eprintln!("Ignored unknown Android Focus notification action");
            }
            Ok(())
        });
        let notifications = self.app.mobile_notifications();
        notifications.attach_focus_lifecycle(lifecycle)?;
        notifications.attach_focus_actions(actions)
    }

    #[cfg(target_os = "android")]
    fn configure_notification_copy(
        &self,
        copy: &ganbaru_focus_services::NotificationCopy,
    ) -> Result<(), String> {
        use ganbaru_mobile_notifications::MobileNotificationsExt;
        self.app
            .mobile_notifications()
            .configure_focus_notification_copy(copy)
    }

    #[cfg(target_os = "android")]
    fn notification_copy(
        &self,
    ) -> Result<Option<ganbaru_focus_services::NotificationCopy>, String> {
        use ganbaru_mobile_notifications::MobileNotificationsExt;
        self.app.mobile_notifications().focus_notification_copy()
    }

    #[cfg(target_os = "android")]
    fn complete_notification(
        &self,
        notification: &ganbaru_focus_services::AcceptedNotification,
        generation: u64,
        revision: i64,
    ) -> Result<(), String> {
        use ganbaru_mobile_notifications::MobileNotificationsExt;
        self.app.mobile_notifications().complete_focus_notification(
            notification,
            generation,
            revision,
        )
    }

    #[cfg(target_os = "android")]
    fn publish_notification(
        &self,
        notification: &ganbaru_focus_services::AcceptedNotification,
        generation: u64,
        revision: i64,
    ) -> Result<(), String> {
        use ganbaru_mobile_notifications::MobileNotificationsExt;
        self.app.mobile_notifications().publish_focus_notification(
            notification,
            generation,
            revision,
        )
    }

    #[cfg(target_os = "android")]
    fn cancel_notification(&self) -> Result<(), String> {
        use ganbaru_mobile_notifications::MobileNotificationsExt;
        self.app.mobile_notifications().cancel_focus_notification()
    }

    #[cfg(desktop)]
    fn read_presence(&self) -> Presence {
        let status = ganbaru_focus_services::idle::focus_idle_status();
        Presence {
            idle_ms: status.idle_ms,
            webcam_in_use: status.webcam_in_use,
        }
    }

    #[cfg(desktop)]
    fn show_surface(
        &self,
        surface: FocusSurface,
        scope: (u64, i64),
        block_system_shortcuts: bool,
    ) -> Result<(), String> {
        let app = &self.app;
        let enter = |state: &str| {
            overlay::set_pomodoro_overlay_state(
                app.clone(),
                app.state::<overlay::PomodoroOverlayState>(),
                state.into(),
                scope,
            )
        };
        match surface {
            FocusSurface::Break { ends_at_ms, limits } => overlay::show_break_overlay(
                app.clone(),
                ends_at_ms,
                limits.esc_presses,
                limits.extensions,
                scope,
                block_system_shortcuts,
            ),
            FocusSurface::ReturnWait {
                ended_at_ms,
                limits,
            } => {
                overlay::show_break_overlay(
                    app.clone(),
                    ended_at_ms,
                    limits.esc_presses,
                    limits.extensions,
                    scope,
                    block_system_shortcuts,
                )?;
                enter("break_finished")
            }
            FocusSurface::Idle { seconds } => {
                overlay::show_idle_overlay(app.clone(), seconds, scope, block_system_shortcuts)
                    .map(|_| ())
            }
            FocusSurface::IdleFailed => {
                overlay::show_idle_overlay(app.clone(), 0, scope, block_system_shortcuts)?;
                enter("idle_failed")
            }
            FocusSurface::Completion { kind } => overlay::show_pomodoro_completion_overlay(
                app.clone(),
                kind.into(),
                scope,
                block_system_shortcuts,
            )
            .map(|_| ()),
        }
    }

    #[cfg(desktop)]
    fn close_surface(&self) {
        overlay::close_pomodoro_overlay(
            self.app.clone(),
            self.app.state::<overlay::PomodoroOverlayState>(),
        );
    }

    #[cfg(desktop)]
    fn play_sound(&self, sound: FocusSound) {
        self.app.state::<AppSoundState>().play(app_sound(sound));
    }

    #[cfg(desktop)]
    fn show_status<'a>(
        &'a self,
        generation: u64,
        snapshot: &'a ganbaru_pomodoro::FocusExecutionSnapshot,
        now_ms: i64,
    ) -> Delivery<'a> {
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
    fn play_completion_sound(
        &self,
        sound: FocusSound,
        scope: (u64, i64),
        expires_at: std::time::Instant,
    ) -> Result<SoundEnd, String> {
        let app = self.app.clone();
        self.app.state::<AppSoundState>().play_focus_completion(
            app_sound(sound),
            move || crate::pomodoro::handles::presentation_is_current(&app, scope.0, scope.1),
            expires_at,
        )
    }
}

impl FocusNeighbors for AppNeighbors {
    fn reconcile_music(&self, effect: CommittedFocusEffect) -> Result<(), String> {
        crate::music::handles::reconcile_committed_focus(&self.app, effect)
    }

    #[cfg(target_os = "android")]
    fn pause_lifts_blocking(&self, mode: ganbaru_pomodoro::FocusMode) -> bool {
        ganbaru_distractions_services::focus_pause::FocusPhaseHold::of(mode).pause_lifts_blocking()
    }

    #[cfg(desktop)]
    fn publish_rules(&self, effect: CommittedFocusEffect, now_ms: i64) -> Delivery<'_> {
        let captured = crate::distractions::handles::service(&self.app).map(|distractions| {
            (
                distractions.clone(),
                distractions.capture_publication_generation(),
            )
        });
        Box::pin(async move {
            let (distractions, generation) = captured?;
            tauri::async_runtime::spawn_blocking(move || {
                distractions.publish_committed_focus(&effect, generation, now_ms)
            })
            .await
            .map_err(|error| format!("Publish accepted Focus rules: {error}"))?
        })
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

    #[cfg(desktop)]
    fn play_completion(&self, scope: (u64, i64), sound: CompletionSound) -> Delivery<'_> {
        Box::pin(async move {
            crate::music::handles::service(&self.app)?
                .play_focus_completion(scope, sound)
                .await
        })
    }
}
