//! Notices the desktop observation owner gives the person, delivered by the host around it.

use tauri::{AppHandle, Manager, Runtime};

/// A desktop app that Ganbaru closed.
pub(crate) struct ClosedAppNotice {
    pub app_name: String,
    /// The usage limit that was reached, or `None` when a desktop rule blocks the app.
    pub limit_name: Option<String>,
}

/// The registered delivery, as managed state.
struct Delivery(Box<dyn Fn(ClosedAppNotice) + Send + Sync>);

/// Registers the delivery. Runs during setup, before observation starts.
pub(crate) fn register<R: Runtime>(
    app: &AppHandle<R>,
    deliver: impl Fn(ClosedAppNotice) + Send + Sync + 'static,
) {
    app.manage(Delivery(Box::new(deliver)));
}

/// Tells the person that an app was closed.
pub(super) fn closed_app<R: Runtime>(app: &AppHandle<R>, notice: ClosedAppNotice) {
    match app.try_state::<Delivery>() {
        Some(delivery) => (delivery.0)(notice),
        None => eprintln!("a closed app has no notice delivery"),
    }
}
