//! A Focus owner that runs without surfaces, sounds, or alerts.

use ganbaru_calendar::events::scope::{DeviceDate, SystemDeviceDate};
use ganbaru_focus_services::{
    Delivery, FocusClock, FocusNativeContext, FocusSound, FocusSurface, FocusSurroundings,
    NativeFocusAlert, Presence, SoundEnd,
};
use ganbaru_host::FocusPlatform;
use ganbaru_pomodoro::FocusExecutionSnapshot;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::oneshot;

/// The Focus platform of this app.
pub fn platform() -> FocusPlatform {
    FocusPlatform {
        surroundings: Arc::new(QuietSurroundings),
        clock: FocusClock::default(),
    }
}

/// Accepts every delivery without showing it. The device date is the real one, because Calendar
/// edits depend on it.
struct QuietSurroundings;

impl FocusSurroundings for QuietSurroundings {
    fn device_date(&self) -> Arc<dyn DeviceDate> {
        Arc::new(SystemDeviceDate)
    }

    fn read_presence(&self) -> Presence {
        Presence {
            idle_ms: None,
            webcam_in_use: false,
        }
    }

    fn show_surface(
        &self,
        _surface: FocusSurface,
        _scope: (u64, i64),
        _block_system_shortcuts: bool,
    ) -> Result<(), String> {
        Ok(())
    }

    fn close_surface(&self) {}

    fn play_sound(&self, _sound: FocusSound) {}

    fn show_status<'a>(
        &'a self,
        _generation: u64,
        _snapshot: &'a FocusExecutionSnapshot,
        _now_ms: i64,
    ) -> Delivery<'a> {
        Box::pin(std::future::ready(Ok(())))
    }

    fn show_alert(
        &self,
        _context: FocusNativeContext,
        _alert: NativeFocusAlert,
    ) -> Result<(), String> {
        Ok(())
    }

    fn play_completion_sound(
        &self,
        _sound: FocusSound,
        _scope: (u64, i64),
        _expires_at: Instant,
    ) -> Result<SoundEnd, String> {
        let (ended, end) = oneshot::channel();
        // The receiver is returned below, so this send reaches it.
        let _ = ended.send(Ok(()));
        Ok(end)
    }
}
