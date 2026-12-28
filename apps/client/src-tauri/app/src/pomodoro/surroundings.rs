//! What the Focus owner needs from the host around it, supplied by the composition root.

#[cfg(desktop)]
use super::FocusNativeContext;
use ganbaru_calendar::events::scope::DeviceDate;
use ganbaru_pomodoro::CommittedFocusEffect;
#[cfg(desktop)]
use ganbaru_pomodoro::FocusExecutionSnapshot;
#[cfg(desktop)]
use std::future::Future;
#[cfg(desktop)]
use std::pin::Pin;
use std::sync::Arc;
use tauri::{AppHandle, Manager, Runtime};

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
    fn play_completion(
        &self,
        scope: (u64, i64),
        sound: crate::sound_effects::AppSound,
    ) -> Delivery<'_>;
}

/// The registered host, as managed state.
struct Registered(Arc<dyn FocusSurroundings>);

/// Registers the host. Runs during setup, before the Focus owner starts.
pub(crate) fn register<R: Runtime>(app: &AppHandle<R>, host: Arc<dyn FocusSurroundings>) {
    app.manage(Registered(host));
}

/// The registered host. The owner cannot deliver a phase without one.
pub(super) fn of<R: Runtime>(app: &AppHandle<R>) -> Result<Arc<dyn FocusSurroundings>, String> {
    app.try_state::<Registered>()
        .map(|registered| Arc::clone(&registered.0))
        .ok_or_else(|| "Native Focus has no host to deliver to".to_string())
}
