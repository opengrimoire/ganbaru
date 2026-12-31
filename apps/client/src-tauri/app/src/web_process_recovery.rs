//! Reloads an app webview whose web process ended.
//!
//! WebKitGTK renders each page in a web process of its own. When that process ends, for example
//! on a crash inside the system media stack, the webview keeps its last frame or turns blank and
//! takes no input, while the native services of the app continue. Reloading the webview starts
//! a new web process, and the page reads the state of those services again. Chat preview
//! webviews show pages of other origins and are left to their owner.
//!
//! WebView2 and WKWebView report a lost process through other interfaces, which this plugin
//! does not watch.

use std::collections::VecDeque;
use std::time::{Duration, Instant};
use tauri::Runtime;
use tauri::plugin::{Builder, TauriPlugin};

/// Plugin name registered with the Tauri builder.
pub const PLUGIN_NAME: &str = "app-web-process-recovery";

/// Reloads that one webview gets within [`RELOAD_WINDOW`]. A page that ends its web process
/// again right after each reload would otherwise reload without end.
const RELOAD_LIMIT: usize = 3;

/// Span over which [`RELOAD_LIMIT`] counts the reloads of one webview.
const RELOAD_WINDOW: Duration = Duration::from_secs(60);

/// Times of the recent reloads of one webview.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
#[derive(Debug, Default)]
struct ReloadBudget {
    recent: VecDeque<Instant>,
}

#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
impl ReloadBudget {
    /// Whether a reload at `now` stays within the limit. An admitted reload is counted.
    fn admit(&mut self, now: Instant) -> bool {
        while let Some(oldest) = self.recent.front() {
            if now.saturating_duration_since(*oldest) < RELOAD_WINDOW {
                break;
            }
            self.recent.pop_front();
        }
        if self.recent.len() >= RELOAD_LIMIT {
            return false;
        }
        self.recent.push_back(now);
        true
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::ReloadBudget;
    use crate::navigation_guard;
    use gtk::glib;
    use std::cell::RefCell;
    use std::time::Instant;
    use tauri::{Runtime, Webview};
    use webkit2gtk::{WebProcessTerminationReason, WebViewExt};

    /// Whether the web process ended without the app asking for it.
    fn ended_unexpectedly(reason: WebProcessTerminationReason) -> bool {
        matches!(
            reason,
            WebProcessTerminationReason::Crashed | WebProcessTerminationReason::ExceededMemoryLimit
        )
    }

    /// Reloads `view` each time its web process ends unexpectedly, within the reload budget.
    fn reload_after_web_process_end(view: &webkit2gtk::WebView, label: String) {
        let budget = RefCell::new(ReloadBudget::default());
        view.connect_web_process_terminated(move |view, reason| {
            if !ended_unexpectedly(reason) {
                return;
            }
            if !budget.borrow_mut().admit(Instant::now()) {
                eprintln!(
                    "[web-process-recovery] webview {label} lost its web process again ({reason:?}); it is not reloaded"
                );
                return;
            }
            eprintln!(
                "[web-process-recovery] reloading webview {label} after its web process ended ({reason:?})"
            );
            let view = view.clone();
            // The reload starts from the main loop, outside the signal that reports the lost process.
            glib::idle_add_local_once(move || view.reload());
        });
    }

    /// Watches the web process of an app webview.
    pub(super) fn watch<R: Runtime>(webview: Webview<R>) {
        let label = webview.label().to_owned();
        if navigation_guard::is_exempt(&label) {
            return;
        }
        let watched = label.clone();
        if let Err(error) = webview
            .with_webview(move |platform| reload_after_web_process_end(&platform.inner(), watched))
        {
            eprintln!("[web-process-recovery] webview {label} is not watched: {error}");
        }
    }
}

/// Builds the plugin that reloads app webviews after their web process ended.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    let builder = Builder::new(PLUGIN_NAME);
    #[cfg(target_os = "linux")]
    let builder = builder.on_webview_ready(linux::watch);
    builder.build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_lost_process_is_reloaded() {
        let mut budget = ReloadBudget::default();
        assert!(budget.admit(Instant::now()));
    }

    #[test]
    fn repeated_losses_within_the_window_stop_the_reloads() {
        let start = Instant::now();
        let mut budget = ReloadBudget::default();
        for step in 0..RELOAD_LIMIT {
            let now = start + Duration::from_secs(u64::try_from(step).expect("small step"));
            assert!(budget.admit(now), "reload {step} is within the limit");
        }
        assert!(!budget.admit(start + Duration::from_secs(10)));
        // A refused reload is not counted, so the budget returns when the admitted ones age out.
        assert!(!budget.admit(start + RELOAD_WINDOW - Duration::from_millis(1)));
        assert!(budget.admit(start + RELOAD_WINDOW));
    }

    #[test]
    fn losses_spread_over_time_are_always_reloaded() {
        let start = Instant::now();
        let mut budget = ReloadBudget::default();
        for step in 0..10_u32 {
            assert!(budget.admit(start + RELOAD_WINDOW * step));
        }
    }

    #[test]
    fn a_clock_that_reports_an_earlier_time_does_not_panic() {
        let start = Instant::now();
        let mut budget = ReloadBudget::default();
        assert!(budget.admit(start + Duration::from_secs(5)));
        assert!(budget.admit(start));
    }
}
