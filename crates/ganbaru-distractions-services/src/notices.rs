//! Notices the desktop observation owner gives the person, delivered by the host around it.

/// A desktop app that Ganbaru closed.
pub struct ClosedAppNotice {
    pub app_name: String,
    /// The usage limit that was reached, or `None` when a desktop rule blocks the app.
    pub limit_name: Option<String>,
}

/// Tells the person that an app was closed.
pub type ClosedAppDelivery = Box<dyn Fn(ClosedAppNotice) + Send + Sync>;
