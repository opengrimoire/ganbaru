//! The parts of the application shell and the operating system that peers services reach.

#[cfg(target_os = "android")]
use ganbaru_mobile_sync::MobileSyncExt;
#[cfg(any(mobile, test))]
use ganbaru_peers::host::HostAnswer;
use ganbaru_peers::host::PeersPlatform;
#[cfg(target_os = "android")]
use ganbaru_peers::host::{BackgroundRestrictions, BackgroundSync};
#[cfg(any(mobile, test))]
use std::path::Path;
use tauri::{AppHandle, Manager};

pub(in crate::runtime) struct AppPlatform(pub(in crate::runtime) AppHandle);

impl PeersPlatform for AppPlatform {
    fn reload_views(&self) -> Result<(), String> {
        self.0
            .get_webview_window("main")
            .ok_or_else(|| "main application window is unavailable".to_string())?
            .eval("window.location.reload()")
            .map_err(|error| format!("reload application after vault activation: {error}"))
    }

    #[cfg(any(mobile, test))]
    fn mark_notices_seen<'a>(&'a self, config_dir: &'a Path) -> HostAnswer<'a, Result<(), String>> {
        Box::pin(ganbaru_host::phone_notices::mark_seen(config_dir))
    }

    #[cfg(any(mobile, test))]
    fn take_phone_notices(&self) -> Result<bool, String> {
        #[cfg(target_os = "android")]
        if let Some(plugin) = self.0.mobile_sync() {
            return plugin.take_phone_notices();
        }
        Ok(false)
    }

    #[cfg(target_os = "android")]
    fn background_restrictions(&self) -> Result<BackgroundRestrictions, String> {
        let status = self
            .0
            .mobile_sync()
            .ok_or_else(|| "the background sync plugin is not registered".to_string())?
            .connectivity_status()?;
        Ok(BackgroundRestrictions {
            background: status.background_restricted,
            standby: status.standby_restricted,
        })
    }

    #[cfg(target_os = "android")]
    fn configure_background_sync(&self, state: BackgroundSync<'_>) -> Result<(), String> {
        self.0
            .mobile_sync()
            .ok_or_else(|| "the background sync plugin is not registered".to_string())?
            .configure(state.enrolled, state.pending, state.relay, state.config_dir)
    }
}
