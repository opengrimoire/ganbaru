//! What this app gives Focus: windows, sounds, and notifications.

#[cfg(desktop)]
use crate::pomodoro::overlay;
use ganbaru_calendar::events::scope::DeviceDate;
#[cfg(desktop)]
use ganbaru_focus_services::{
    Delivery, FocusNativeContext, FocusSound, FocusSurface, NativeFocusAlert, Presence, SoundEnd,
};
use ganbaru_focus_services::{FocusClock, FocusSurroundings};
use ganbaru_host::FocusPlatform;
#[cfg(desktop)]
use ganbaru_music_player::app_sounds::{AppSound, AppSoundState};
use std::sync::Arc;
use tauri::AppHandle;
#[cfg(desktop)]
use tauri::Manager;

#[cfg(target_os = "android")]
use ganbaru_focus_services::FocusService;

/// The Android ongoing notification action that resumes a manual pause.
#[cfg(target_os = "android")]
const NOTIFICATION_RESUME_ACTION: &str = "resume";

/// The Android alert action that returns from a finished break to focus.
#[cfg(target_os = "android")]
const NOTIFICATION_RETURN_ACTION: &str = "return";

/// The surfaces of this app that show Focus.
pub(super) fn platform(app: &AppHandle) -> FocusPlatform {
    FocusPlatform {
        surroundings: Arc::new(AppSurroundings { app: app.clone() }),
        clock: FocusClock::default(),
        #[cfg(target_os = "android")]
        before_start: Box::new(|service| install_callback_authority(service.clone())),
    }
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
            match action.action.as_str() {
                NOTIFICATION_RESUME_ACTION => {
                    resumer.notification_resume(action.run_id, action.phase_id);
                }
                NOTIFICATION_RETURN_ACTION => resumer.notification_return(action.run_id),
                _ => eprintln!("Ignored unknown Android Focus notification action"),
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
    fn cancel_notification(&self, waits_for_return: bool) -> Result<(), String> {
        use ganbaru_mobile_notifications::MobileNotificationsExt;
        self.app
            .mobile_notifications()
            .cancel_focus_notification(waits_for_return)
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
                if !overlay::continue_pomodoro_overlay(app, scope)? {
                    overlay::show_break_overlay(
                        app.clone(),
                        ended_at_ms,
                        limits.esc_presses,
                        limits.extensions,
                        scope,
                        block_system_shortcuts,
                    )?;
                }
                enter("break_finished")
            }
            FocusSurface::Idle { seconds } => {
                overlay::show_idle_overlay(app.clone(), seconds, scope, block_system_shortcuts)
                    .map(|_| ())
            }
            FocusSurface::IdleFailed => {
                if !overlay::continue_pomodoro_overlay(app, scope)? {
                    overlay::show_idle_overlay(app.clone(), 0, scope, block_system_shortcuts)?;
                }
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
