//! What the Focus owner needs around it, supplied by the composition root: the platform it shows
//! itself on, and the domains that follow it.

#[cfg(desktop)]
use crate::runtime::FocusNativeContext;
#[cfg(target_os = "android")]
use crate::runtime::{AcceptedNotification, FocusService, NotificationCopy};
use ganbaru_calendar::events::scope::DeviceDate;
#[cfg(desktop)]
use ganbaru_pomodoro::FocusExecutionSnapshot;
use ganbaru_pomodoro::{CommittedFocusEffect, FollowedFocusRun};
#[cfg(desktop)]
use std::future::Future;
#[cfg(desktop)]
use std::pin::Pin;
use std::sync::Arc;
#[cfg(desktop)]
use std::time::Instant;
#[cfg(desktop)]
use tokio::sync::oneshot;

/// The answer of a consumer that finishes later.
#[cfg(desktop)]
pub type Delivery<'a> = Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>;

/// Tells when a queued sound ended.
#[cfg(desktop)]
pub type SoundEnd = oneshot::Receiver<Result<(), String>>;

/// Queues the completion sound of the phase of a scope, a vault generation and revision, until a
/// deadline.
#[cfg(desktop)]
pub type CompletionSound = Box<dyn FnOnce((u64, i64), Instant) -> Result<SoundEnd, String> + Send>;

/// Desktop alerts are emitted only from an accepted native Focus presentation.
#[cfg(desktop)]
pub enum NativeFocusAlert {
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
pub enum FocusSound {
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
pub struct BreakLimits {
    /// Escape presses that end a break early.
    pub esc_presses: Option<u32>,
    /// Extensions of one break.
    pub extensions: Option<u32>,
}

/// What covers the screens for an accepted phase.
#[cfg(desktop)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusSurface {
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
pub struct Presence {
    /// Time since the last input, or `None` when the system does not report it.
    pub idle_ms: Option<u64>,
    pub webcam_in_use: bool,
}

/// The domains that follow the Focus owner. The owner calls them only after a commit, and retries
/// a failed delivery.
pub trait FocusNeighbors: Send + Sync {
    /// Hands Music the committed effect it follows.
    fn reconcile_music(&self, effect: CommittedFocusEffect) -> Result<(), String>;

    /// Hands Music the run of another device that this device follows, or `None` when it follows
    /// none. An unchanged run repeats.
    fn follow_music(&self, followed: Option<&FollowedFocusRun>) -> Result<(), String>;

    /// Whether the setting that lifts blocking during a pause applies in `mode`.
    #[cfg(target_os = "android")]
    fn pause_lifts_blocking(&self, mode: ganbaru_pomodoro::FocusMode) -> bool;

    /// Publishes the blocking rules of the committed effect.
    #[cfg(desktop)]
    fn publish_rules(&self, effect: CommittedFocusEffect, now_ms: i64) -> Delivery<'_>;

    /// Takes the accepted snapshot before the platform shows it. An unchanged phase repeats.
    #[cfg(desktop)]
    fn follow_phase(&self, snapshot: &FocusExecutionSnapshot);

    /// Attenuates Music while the queued `sound` plays and `scope`, a vault generation and
    /// revision, is current.
    #[cfg(desktop)]
    fn play_completion(&self, scope: (u64, i64), sound: CompletionSound) -> Delivery<'_>;
}

/// The platform around the Focus owner. The owner shows only what it committed, and retries a
/// failed delivery.
pub trait FocusSurroundings: Send + Sync {
    /// Where Calendar scope decisions read the device date.
    fn device_date(&self) -> Arc<dyn DeviceDate>;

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

    /// Removes the phase notification. With `waits_for_return`, the run waits for the user after a
    /// finished phase, so the alert that offers the return stays.
    #[cfg(target_os = "android")]
    fn cancel_notification(&self, waits_for_return: bool) -> Result<(), String>;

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

    /// Queues a completion sound that plays only while `scope`, a vault generation and revision,
    /// is current and before `expires_at`.
    #[cfg(desktop)]
    fn play_completion_sound(
        &self,
        sound: FocusSound,
        scope: (u64, i64),
        expires_at: Instant,
    ) -> Result<SoundEnd, String>;
}
