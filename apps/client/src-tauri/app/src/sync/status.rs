//! The subscription channels that carry the sync status and applied tables to the frontend.
//! Channels work in every shell, including Android, which keeps the global event module out of
//! its bundle. The status itself is [`ganbaru_sync_replica::service::status`].

pub(crate) use ganbaru_sync_replica::service::status::*;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, Runtime};

/// A notice on a sync subscription channel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum SyncNotice {
    /// The status changed.
    Status { status: Box<SyncStatusView> },
    /// Replicated changes rewrote rows of these tables, for frontend invalidation.
    Applied { tables: Vec<String> },
    /// Collaboration state changed. Android sends it in place of the collaboration event, which
    /// its bundle cannot hear.
    #[cfg(mobile)]
    Collaboration,
}

struct Subscriber {
    id: String,
    channel: Channel<SyncNotice>,
}

/// Notice channels by WebView label. Each WebView keeps its latest subscription, so a reload
/// replaces the channel of the previous page.
#[derive(Default)]
pub(crate) struct SyncSubscribers(Mutex<BTreeMap<String, Subscriber>>);

impl SyncSubscribers {
    pub(crate) fn subscribe(
        &self,
        webview: String,
        id: String,
        channel: Channel<SyncNotice>,
    ) -> Result<(), String> {
        self.lock()?.insert(webview, Subscriber { id, channel });
        Ok(())
    }

    /// Removes the subscription of `webview` when `id` is still its current one.
    pub(crate) fn unsubscribe(&self, webview: &str, id: &str) -> Result<(), String> {
        let mut subscribers = self.lock()?;
        if subscribers
            .get(webview)
            .is_some_and(|subscriber| subscriber.id == id)
        {
            subscribers.remove(webview);
        }
        Ok(())
    }

    /// Sends `notice` to every open WebView, dropping subscriptions of closed ones and
    /// channels that fail.
    fn notify<R: Runtime>(&self, app: &AppHandle<R>, notice: &SyncNotice) {
        let Ok(mut subscribers) = self.lock() else {
            eprintln!("sync subscribers are unavailable");
            return;
        };
        subscribers.retain(|webview, subscriber| {
            webview_is_open(app, webview)
                && match subscriber.channel.send(notice.clone()) {
                    Ok(()) => true,
                    Err(error) => {
                        eprintln!("send sync notice to {webview}: {error}");
                        false
                    }
                }
        });
    }

    fn lock(&self) -> Result<MutexGuard<'_, BTreeMap<String, Subscriber>>, String> {
        self.0
            .lock()
            .map_err(|_| "sync subscribers are unavailable".to_string())
    }
}

/// Whether the WebView labeled `label` is still open, including child WebViews of a window.
#[cfg(desktop)]
fn webview_is_open<R: Runtime>(app: &AppHandle<R>, label: &str) -> bool {
    app.get_webview(label).is_some()
}

/// Whether the WebView labeled `label` is still open. Mobile builds have no child WebViews, so
/// every WebView belongs to a webview window.
#[cfg(mobile)]
fn webview_is_open<R: Runtime>(app: &AppHandle<R>, label: &str) -> bool {
    app.get_webview_window(label).is_some()
}

fn notify<R: Runtime>(app: &AppHandle<R>, notice: &SyncNotice) {
    if let Some(subscribers) = app.try_state::<SyncSubscribers>() {
        subscribers.notify(app, notice);
    }
}

pub(crate) fn emit_status<R: Runtime>(app: &AppHandle<R>, view: &SyncStatusView) {
    notify(
        app,
        &SyncNotice::Status {
            status: Box::new(view.clone()),
        },
    );
}

pub(crate) fn emit_applied<R: Runtime>(app: &AppHandle<R>, tables: Vec<String>) {
    if tables.is_empty() {
        return;
    }
    notify(app, &SyncNotice::Applied { tables });
}

/// Tells subscribed WebViews that collaboration state changed.
#[cfg(mobile)]
pub(crate) fn emit_collaboration<R: Runtime>(app: &AppHandle<R>) {
    notify(app, &SyncNotice::Collaboration);
}
