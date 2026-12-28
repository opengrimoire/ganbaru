//! What the Focus owner needs from the host around it, supplied by the composition root.

#[cfg(desktop)]
use super::native_runtime::FocusNativeContext;
#[cfg(target_os = "android")]
use super::native_runtime::{AcceptedNotification, FocusService, NotificationCopy};
use ganbaru_calendar::events::scope::DeviceDate;
use ganbaru_pomodoro::CommittedFocusEffect;
#[cfg(desktop)]
use ganbaru_pomodoro::FocusExecutionSnapshot;
#[cfg(desktop)]
use std::future::Future;
#[cfg(desktop)]
use std::pin::Pin;
use std::sync::Arc;

/// The answer of a consumer that finishes later.
#[cfg(desktop)]
pub(crate) type Delivery<'a> = Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>;

/// Desktop alerts are emitted only from an accepted native Focus presentation.
#[cfg(desktop)]
pub(crate) enum NativeFocusAlert {
    Ending {
        title: String,
        extend_label: Option<String>,
        remaining_ms: i64,
    },
    Paused {
        title: String,
        body: String,
        resume_label: String,
        dismiss_label: String,
    },
}

/// A sound of the Focus lifecycle.
#[cfg(desktop)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FocusSound {
    EventNotification,
    IdleAlert,
    FocusSessionFailedLongIdle,
    FocusEndingWarning,
    BreakStart,
    BreakFinished,
    EventFinished,
    PomodoroDayComplete,
    PomodoroWorkweekComplete,
}

/// How far the user can shorten or extend a break. `None` allows it without a limit.
#[cfg(desktop)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BreakLimits {
    /// Escape presses that end a break early.
    pub esc_presses: Option<u32>,
    /// Extensions of one break.
    pub extensions: Option<u32>,
}

/// What covers the screens for an accepted phase.
#[cfg(desktop)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FocusSurface {
    Break {
        ends_at_ms: u64,
        limits: BreakLimits,
    },
    /// The break ended and Focus waits for the user.
    ReturnWait {
        ended_at_ms: u64,
        limits: BreakLimits,
    },
    Idle {
        seconds: u32,
    },
    IdleFailed,
    Completion {
        kind: &'static str,
    },
}

/// One reading of the user's presence.
#[cfg(desktop)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Presence {
    /// Time since the last input, or `None` when the system does not report it.
    pub idle_ms: Option<u64>,
    pub webcam_in_use: bool,
}

/// The host around the Focus owner. The owner calls a consumer only after a commit, and retries a
/// failed delivery.
pub(crate) trait FocusSurroundings: Send + Sync {
    /// Where Calendar scope decisions read the device date.
    fn device_date(&self) -> Arc<dyn DeviceDate>;

    /// Hands Music the committed effect it follows.
    fn reconcile_music(&self, effect: CommittedFocusEffect) -> Result<(), String>;

    /// Whether the setting that lifts blocking during a pause applies in `mode`.
    #[cfg(target_os = "android")]
    fn pause_lifts_blocking(&self, mode: ganbaru_pomodoro::FocusMode) -> bool;

    /// Local time facts of `instants` from the device calendar.
    #[cfg(target_os = "android")]
    fn local_time_facts(
        &self,
        instants: &[i64],
    ) -> Result<Vec<ganbaru_pomodoro::adaptive::models::LocalTimeFact>, String>;

    /// Reports app foreground changes and notification actions to `service` from now on.
    #[cfg(target_os = "android")]
    fn attach_lifecycle(&self, service: &FocusService) -> Result<(), String>;

    /// Stores the localized notification text for phases that end without the app.
    #[cfg(target_os = "android")]
    fn configure_notification_copy(&self, copy: &NotificationCopy) -> Result<(), String>;

    /// The stored notification text.
    #[cfg(target_os = "android")]
    fn notification_copy(&self) -> Result<Option<NotificationCopy>, String>;

    /// Shows the reminder of a phase that ended, while `generation` and `revision` are current.
    #[cfg(target_os = "android")]
    fn complete_notification(
        &self,
        notification: &AcceptedNotification,
        generation: u64,
        revision: i64,
    ) -> Result<(), String>;

    /// Shows the accepted phase, while `generation` and `revision` are current.
    #[cfg(target_os = "android")]
    fn publish_notification(
        &self,
        notification: &AcceptedNotification,
        generation: u64,
        revision: i64,
    ) -> Result<(), String>;

    /// Removes the phase notification.
    #[cfg(target_os = "android")]
    fn cancel_notification(&self) -> Result<(), String>;

    /// Reads whether the user is at the device. Blocks on system calls.
    #[cfg(desktop)]
    fn read_presence(&self) -> Presence;

    /// Covers the screens for the accepted `scope`, a vault generation and revision. Blocks
    /// until the windows accept the change.
    #[cfg(desktop)]
    fn show_surface(
        &self,
        surface: FocusSurface,
        scope: (u64, i64),
        block_system_shortcuts: bool,
    ) -> Result<(), String>;

    /// Uncovers the screens. Blocks like [`Self::show_surface`].
    #[cfg(desktop)]
    fn close_surface(&self);

    #[cfg(desktop)]
    fn play_sound(&self, sound: FocusSound);

    /// Publishes the blocking rules of the committed effect.
    #[cfg(desktop)]
    fn publish_rules(&self, effect: CommittedFocusEffect, now_ms: i64) -> Delivery<'_>;

    /// Shows the accepted snapshot outside the app window.
    #[cfg(desktop)]
    fn show_status<'a>(
        &'a self,
        generation: u64,
        snapshot: &'a FocusExecutionSnapshot,
        now_ms: i64,
    ) -> Delivery<'a>;

    /// Shows an alert whose actions stay bound to `context`.
    #[cfg(desktop)]
    fn show_alert(
        &self,
        context: FocusNativeContext,
        alert: NativeFocusAlert,
    ) -> Result<(), String>;

    /// Plays a completion sound over attenuated Music while `scope`, a vault generation and
    /// revision, is current.
    #[cfg(desktop)]
    fn play_completion(&self, scope: (u64, i64), sound: FocusSound) -> Delivery<'_>;
}
