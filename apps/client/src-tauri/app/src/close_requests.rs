//! Close requests that the desktop shell sends to app windows.
//!
//! The desktop shell asks a window to close for its own controls, such as Quit in a dock or
//! Alt+F4. The page of the window saves its pending edits first, so native code cannot close the
//! window at once. Two things can go wrong with a page that answers alone:
//!
//! - A page whose web process ended, or whose script is stuck, never answers. The window would
//!   refuse every request and only a kill would end the app.
//! - A dock asks every window at once. Pages that each see another window on screen would each
//!   close only their own window, and the app would stay running without one.
//!
//! [`CloseRequests`] therefore owns every request. A page acknowledges a request when its handler
//! starts and completes it when its edits are saved. A request that stays unacknowledged for
//! [`ACKNOWLEDGE_LIMIT`] is abandoned, and native code answers it. A request gets its verdict when
//! no other request on screen is still open: the app quits when every window on screen was asked,
//! and each window closes alone otherwise.

use crate::app_windows::{HOST_WINDOW_LABEL, is_app_window};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tokio::sync::Notify;

/// Longest wait for a page to acknowledge a close request.
const ACKNOWLEDGE_LIMIT: Duration = Duration::from_secs(5);

/// What happens to a window whose close request is settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum CloseVerdict {
    /// Another window stays on screen, so this one closes alone.
    Dismiss,
    /// Every window on screen was asked to close, so the app quits.
    Quit,
}

/// Where the close request of one window stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// The page has not acknowledged the request. The token names the wait that may abandon it.
    Unanswered(u64),
    /// The page saves its pending edits.
    Answered,
    /// The page saved its edits and waits for the verdict.
    Ready,
    /// The page did not answer in time, so native code closes the window.
    Abandoned,
    /// The verdict waits to be taken.
    Decided(CloseVerdict),
}

impl Phase {
    /// Whether the request waits for its verdict.
    fn awaits_verdict(self) -> bool {
        matches!(self, Self::Ready | Self::Abandoned)
    }

    /// Whether nothing is left to do before the verdict.
    fn is_settled(self) -> bool {
        self.awaits_verdict() || matches!(self, Self::Decided(_))
    }
}

/// What a waiting party finds when it looks for its verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Taken {
    Verdict(CloseVerdict),
    Pending,
    /// The request ended without a verdict: its window left the screen or the page declined.
    Gone,
}

/// The open close requests, by window label.
#[derive(Default)]
struct Requests {
    next_token: u64,
    phases: HashMap<String, Phase>,
}

impl Requests {
    /// Records a request for `label` and returns the token of its acknowledgement wait.
    ///
    /// Returns `None` while an earlier request of the window is still unanswered or settled, so a
    /// repeated request does not extend the wait. A request whose page acknowledged it and then
    /// went silent starts again, because that page may have died while it saved.
    fn request(&mut self, label: &str) -> Option<u64> {
        if !matches!(self.phases.get(label), None | Some(Phase::Answered)) {
            return None;
        }
        let token = self.next_token;
        self.next_token = self.next_token.wrapping_add(1);
        self.phases
            .insert(label.to_owned(), Phase::Unanswered(token));
        Some(token)
    }

    /// Records that the page of `label` started to answer.
    fn acknowledge(&mut self, label: &str) {
        if let Some(phase @ Phase::Unanswered(_)) = self.phases.get_mut(label) {
            *phase = Phase::Answered;
        }
    }

    /// Records that the page of `label` saved its edits.
    fn complete(&mut self, label: &str) {
        if let Some(phase @ (Phase::Unanswered(_) | Phase::Answered)) = self.phases.get_mut(label) {
            *phase = Phase::Ready;
        }
    }

    /// Abandons the request that `token` names and reports whether it was still unanswered. The
    /// wait of an earlier request cannot abandon a later one.
    fn abandon(&mut self, label: &str, token: u64) -> bool {
        match self.phases.get_mut(label) {
            Some(phase) if *phase == Phase::Unanswered(token) => {
                *phase = Phase::Abandoned;
                true
            }
            _ => false,
        }
    }

    /// Ends the request of `label` without a verdict.
    fn forget(&mut self, label: &str) {
        self.phases.remove(label);
    }

    /// Gives a verdict to every request that waits for one, when it can be known.
    ///
    /// `visible` lists the app windows on screen. A window on screen without a request stays, so
    /// the waiting windows close alone. When every window on screen has a settled request, the
    /// app quits. A request that is still unanswered or being saved holds the verdict back.
    fn decide(&mut self, visible: &[String]) {
        self.phases
            .retain(|label, phase| visible.contains(label) || !phase.awaits_verdict());
        let verdict = if visible.iter().any(|label| !self.phases.contains_key(label)) {
            CloseVerdict::Dismiss
        } else if visible.iter().all(|label| {
            self.phases
                .get(label)
                .is_some_and(|phase| phase.is_settled())
        }) {
            CloseVerdict::Quit
        } else {
            return;
        };
        for phase in self.phases.values_mut() {
            if phase.awaits_verdict() {
                *phase = Phase::Decided(verdict);
            }
        }
    }

    /// Takes the verdict of `label` when it is decided.
    fn take_verdict(&mut self, label: &str) -> Taken {
        match self.phases.get(label) {
            None => Taken::Gone,
            Some(Phase::Decided(verdict)) => {
                let verdict = *verdict;
                self.phases.remove(label);
                Taken::Verdict(verdict)
            }
            Some(_) => Taken::Pending,
        }
    }
}

/// Managed owner of the close requests of the desktop shell.
#[derive(Default)]
pub(crate) struct CloseRequests {
    requests: Mutex<Requests>,
    /// Wakes the parties that wait for a verdict after every change.
    changed: Notify,
}

impl CloseRequests {
    fn lock(&self) -> MutexGuard<'_, Requests> {
        self.requests.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Lists the app windows on screen, without `excluded`.
fn visible_app_windows(app: &AppHandle, excluded: Option<&str>) -> Vec<String> {
    app.webview_windows()
        .into_iter()
        .filter(|(label, window)| {
            Some(label.as_str()) != excluded
                && is_app_window(label)
                && window.is_visible().unwrap_or(false)
        })
        .map(|(label, _)| label)
        .collect()
}

/// Applies `change`, decides the verdicts it allows, and wakes the waiting parties.
///
/// The windows on screen are read before the lock is taken, because the read can wait for the
/// main thread and the main thread takes the lock for every close request.
fn update<T>(
    app: &AppHandle,
    excluded: Option<&str>,
    change: impl FnOnce(&mut Requests) -> T,
) -> T {
    let visible = visible_app_windows(app, excluded);
    let state = app.state::<CloseRequests>();
    let result = {
        let mut requests = state.lock();
        let result = change(&mut requests);
        requests.decide(&visible);
        result
    };
    state.changed.notify_waiters();
    result
}

/// Waits for the verdict of `label`. Returns `None` when its request ends without one.
async fn await_verdict(app: &AppHandle, label: &str) -> Option<CloseVerdict> {
    let state = app.state::<CloseRequests>();
    loop {
        let changed = state.changed.notified();
        tokio::pin!(changed);
        // Registered before the look, so a change between the look and the wait is not missed.
        changed.as_mut().enable();
        let taken = state.lock().take_verdict(label);
        match taken {
            Taken::Verdict(verdict) => return Some(verdict),
            Taken::Gone => return None,
            Taken::Pending => {}
        }
        changed.await;
    }
}

/// Applies the verdict of a request that its page abandoned.
fn close_abandoned(app: &AppHandle, label: &str, verdict: CloseVerdict) {
    match verdict {
        CloseVerdict::Quit => {
            eprintln!("[close-requests] window {label} did not answer a close request; quitting");
            crate::runtime::quit_app(app);
        }
        CloseVerdict::Dismiss => {
            let Some(window) = app.get_webview_window(label) else {
                return;
            };
            eprintln!("[close-requests] window {label} did not answer a close request; closing it");
            // The host window hides so the app-wide work of its page can come back with it.
            let dismissed = if label == HOST_WINDOW_LABEL {
                window.hide()
            } else {
                window.destroy()
            };
            if let Err(error) = dismissed {
                eprintln!("[close-requests] failed to close window {label}: {error}");
            }
        }
    }
}

/// Records a close request of the desktop shell for the window `label`.
///
/// Windows whose close has no page behind it are not recorded.
pub(crate) fn watch(app: &AppHandle, label: &str) {
    if !is_app_window(label) {
        return;
    }
    let Some(token) = update(app, None, |requests| requests.request(label)) else {
        return;
    };
    let app = app.clone();
    let label = label.to_owned();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(ACKNOWLEDGE_LIMIT).await;
        if !update(&app, None, |requests| requests.abandon(&label, token)) {
            return;
        }
        if let Some(verdict) = await_verdict(&app, &label).await {
            close_abandoned(&app, &label, verdict);
        }
    });
}

/// Ends the request of a window that was destroyed.
pub(crate) fn window_destroyed(app: &AppHandle, label: &str) {
    if is_app_window(label) {
        update(app, Some(label), |requests| requests.forget(label));
    }
}

/// Tells native code that the page of the calling window answers its close request.
#[tauri::command]
pub(crate) fn acknowledge_close_request(app: AppHandle, window: tauri::WebviewWindow) {
    update(&app, None, |requests| requests.acknowledge(window.label()));
}

/// Tells native code that the page of the calling window keeps it open.
#[tauri::command]
pub(crate) fn decline_close_request(app: AppHandle, window: tauri::WebviewWindow) {
    update(&app, None, |requests| requests.forget(window.label()));
}

/// Tells native code that the page of the calling window saved its pending edits, and waits for
/// the verdict. Returns `None` when the window has no open request.
#[tauri::command]
pub(crate) async fn complete_close_request(
    app: AppHandle,
    window: tauri::WebviewWindow,
) -> Option<CloseVerdict> {
    let label = window.label().to_owned();
    update(&app, None, |requests| requests.complete(&label));
    await_verdict(&app, &label).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    /// A request of `label` whose page saved its edits.
    fn ready(requests: &mut Requests, label: &str) {
        requests.request(label).expect("the request is recorded");
        requests.acknowledge(label);
        requests.complete(label);
    }

    #[test]
    fn the_only_window_quits_the_app_once_its_page_saved() {
        let mut requests = Requests::default();
        let visible = labels(&["main"]);
        requests.request("main").expect("the request is recorded");
        requests.decide(&visible);
        assert_eq!(requests.take_verdict("main"), Taken::Pending);
        requests.acknowledge("main");
        requests.decide(&visible);
        assert_eq!(requests.take_verdict("main"), Taken::Pending);
        requests.complete("main");
        requests.decide(&visible);
        assert_eq!(
            requests.take_verdict("main"),
            Taken::Verdict(CloseVerdict::Quit)
        );
        assert_eq!(requests.take_verdict("main"), Taken::Gone);
    }

    #[test]
    fn a_window_closes_alone_while_another_one_was_not_asked() {
        let mut requests = Requests::default();
        ready(&mut requests, "view-a");
        requests.decide(&labels(&["main", "view-a"]));
        assert_eq!(
            requests.take_verdict("view-a"),
            Taken::Verdict(CloseVerdict::Dismiss)
        );
    }

    #[test]
    fn windows_asked_together_quit_only_when_all_of_them_saved() {
        let mut requests = Requests::default();
        let visible = labels(&["main", "view-a"]);
        ready(&mut requests, "main");
        requests.request("view-a").expect("the request is recorded");
        requests.decide(&visible);
        assert_eq!(requests.take_verdict("main"), Taken::Pending);
        requests.acknowledge("view-a");
        requests.complete("view-a");
        requests.decide(&visible);
        // Both keep the verdict, so the first to take it does not turn the other into a lone close.
        assert_eq!(
            requests.take_verdict("view-a"),
            Taken::Verdict(CloseVerdict::Quit)
        );
        requests.decide(&visible);
        assert_eq!(
            requests.take_verdict("main"),
            Taken::Verdict(CloseVerdict::Quit)
        );
    }

    #[test]
    fn an_abandoned_request_quits_like_a_saved_one() {
        let mut requests = Requests::default();
        let visible = labels(&["main", "view-a"]);
        ready(&mut requests, "view-a");
        let token = requests.request("main").expect("the request is recorded");
        requests.decide(&visible);
        assert_eq!(requests.take_verdict("view-a"), Taken::Pending);
        assert!(requests.abandon("main", token));
        requests.decide(&visible);
        assert_eq!(
            requests.take_verdict("main"),
            Taken::Verdict(CloseVerdict::Quit)
        );
        assert_eq!(
            requests.take_verdict("view-a"),
            Taken::Verdict(CloseVerdict::Quit)
        );
    }

    #[test]
    fn an_acknowledged_request_is_not_abandoned() {
        let mut requests = Requests::default();
        let token = requests.request("main").expect("the request is recorded");
        requests.acknowledge("main");
        assert!(!requests.abandon("main", token));
        requests.decide(&labels(&["main"]));
        assert_eq!(requests.take_verdict("main"), Taken::Pending);
    }

    #[test]
    fn a_repeated_request_does_not_extend_the_wait() {
        let mut requests = Requests::default();
        let token = requests.request("main").expect("the request is recorded");
        assert_eq!(requests.request("main"), None);
        assert!(requests.abandon("main", token));
        assert_eq!(requests.request("main"), None);
    }

    #[test]
    fn a_page_that_went_silent_while_saving_is_asked_again() {
        let mut requests = Requests::default();
        let first = requests.request("main").expect("the request is recorded");
        requests.acknowledge("main");
        let second = requests.request("main").expect("the request starts again");
        assert_ne!(first, second);
        assert!(!requests.abandon("main", first));
        assert!(requests.abandon("main", second));
        requests.decide(&labels(&["main"]));
        assert_eq!(
            requests.take_verdict("main"),
            Taken::Verdict(CloseVerdict::Quit)
        );
    }

    #[test]
    fn a_page_that_declines_lets_the_other_windows_close_alone() {
        let mut requests = Requests::default();
        let visible = labels(&["main", "view-a"]);
        ready(&mut requests, "view-a");
        requests.request("main").expect("the request is recorded");
        requests.acknowledge("main");
        requests.decide(&visible);
        assert_eq!(requests.take_verdict("view-a"), Taken::Pending);
        requests.forget("main");
        requests.decide(&visible);
        assert_eq!(
            requests.take_verdict("view-a"),
            Taken::Verdict(CloseVerdict::Dismiss)
        );
        assert_eq!(requests.take_verdict("main"), Taken::Gone);
    }

    #[test]
    fn a_window_that_left_the_screen_gets_no_verdict() {
        let mut requests = Requests::default();
        ready(&mut requests, "view-a");
        requests.decide(&labels(&["main"]));
        assert_eq!(requests.take_verdict("view-a"), Taken::Gone);
    }

    #[test]
    fn a_page_without_a_request_gets_no_verdict() {
        let mut requests = Requests::default();
        requests.acknowledge("main");
        requests.complete("main");
        requests.decide(&labels(&["main"]));
        assert_eq!(requests.take_verdict("main"), Taken::Gone);
    }

    #[test]
    fn verdicts_use_the_names_the_page_reads() {
        assert_eq!(
            serde_json::to_value(CloseVerdict::Dismiss).expect("serializes"),
            "dismiss"
        );
        assert_eq!(
            serde_json::to_value(CloseVerdict::Quit).expect("serializes"),
            "quit"
        );
    }
}
