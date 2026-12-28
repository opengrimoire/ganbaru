//! Bounded window presentation streams. They carry compact invalidations,
//! while snapshots remain in the serialized native owner.
//!
//! A stream lives as long as what native code can see of its window: it ends when the window
//! closes, when a send on it fails, when the window unsubscribes, or when the window
//! subscribes again, because each page holds one Focus client and a reloaded page replaces it.
//! Windows need no timer to keep a stream alive.

use std::collections::BTreeMap;

use serde::Serialize;

use super::{FocusErrorCode, FocusExecutionError, FocusProjection, error};

const MAX_SUBSCRIPTIONS: usize = 8;

/// Delivers notices to one window. An error ends the stream.
pub(crate) type NoticeSink = Box<dyn Fn(FocusNotice) -> Result<(), String> + Send + Sync>;

/// Small enough for direct channel delivery without cached snapshot bodies.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FocusNotice {
    vault_generation: u64,
    revision: Option<i64>,
    available: bool,
    has_error: bool,
}

impl From<&FocusProjection> for FocusNotice {
    fn from(projection: &FocusProjection) -> Self {
        Self {
            vault_generation: projection.vault_generation,
            revision: projection
                .snapshot
                .as_ref()
                .map(|snapshot| snapshot.revision),
            available: projection.vault_id.is_some() && projection.snapshot.is_some(),
            has_error: projection.error.is_some(),
        }
    }
}

struct Subscription<T> {
    window_label: String,
    transport: T,
    last: Option<FocusNotice>,
}

pub(super) struct Subscriptions<T> {
    entries: BTreeMap<String, Subscription<T>>,
}

impl<T> Default for Subscriptions<T> {
    fn default() -> Self {
        Self {
            entries: BTreeMap::new(),
        }
    }
}

impl<T> Subscriptions<T> {
    /// Bind a stream to `window_label`, replacing any earlier stream of the same window.
    pub fn subscribe(
        &mut self,
        id: String,
        window_label: String,
        transport: T,
    ) -> Result<(), FocusExecutionError> {
        if id.is_empty() || id.len() > 128 || window_label.is_empty() || window_label.len() > 128 {
            return Err(error(
                FocusErrorCode::InvalidIntent,
                "Invalid Focus subscription identity",
            ));
        }
        if self
            .entries
            .get(&id)
            .is_some_and(|existing| existing.window_label != window_label)
        {
            return Err(error(
                FocusErrorCode::InvalidIntent,
                "Focus subscription belongs to another window",
            ));
        }
        self.release_window(&window_label);
        if self.entries.len() >= MAX_SUBSCRIPTIONS {
            return Err(error(
                FocusErrorCode::Busy,
                "Focus presentation subscription limit reached",
            ));
        }
        self.entries.insert(
            id,
            Subscription {
                window_label,
                transport,
                last: None,
            },
        );
        Ok(())
    }

    /// Confirm that a window's stream still exists, so a window that lost it subscribes again.
    pub fn renew(&self, id: &str, window_label: &str) -> Result<(), FocusExecutionError> {
        self.entries
            .get(id)
            .filter(|subscription| subscription.window_label == window_label)
            .map(|_| ())
            .ok_or_else(|| {
                error(
                    FocusErrorCode::Unavailable,
                    "Focus subscription ended or belongs to another window",
                )
            })
    }

    /// End every stream of a window that closed or reloaded.
    pub fn release_window(&mut self, window_label: &str) {
        self.entries
            .retain(|_, subscription| subscription.window_label != window_label);
    }

    pub fn unsubscribe(&mut self, id: &str, window_label: &str) {
        if self
            .entries
            .get(id)
            .is_some_and(|subscription| subscription.window_label == window_label)
        {
            self.entries.remove(id);
        }
    }
}

impl Subscriptions<NoticeSink> {
    pub fn publish(&mut self, projection: &FocusProjection) {
        let notice = FocusNotice::from(projection);
        self.entries.retain(|_, subscription| {
            if subscription.last.as_ref() == Some(&notice) {
                return true;
            }
            match (subscription.transport)(notice.clone()) {
                Ok(()) => {
                    subscription.last = Some(notice.clone());
                    true
                }
                Err(error) => {
                    eprintln!("Publish native Focus notice: {error}");
                    false
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_streams_bind_to_native_windows_and_end_with_them_without_renewal() {
        let mut streams = Subscriptions::<()>::default();
        for index in 0..MAX_SUBSCRIPTIONS {
            streams
                .subscribe(format!("stream-{index}"), format!("window-{index}"), ())
                .unwrap();
        }
        assert_eq!(
            streams
                .subscribe("overflow".into(), "another-window".into(), ())
                .unwrap_err()
                .code,
            FocusErrorCode::Busy
        );
        assert!(streams.renew("stream-0", "window-1").is_err());
        assert!(
            streams
                .subscribe("stream-0".into(), "window-1".into(), ())
                .is_err()
        );
        streams.unsubscribe("stream-0", "window-1");
        assert_eq!(streams.entries.len(), MAX_SUBSCRIPTIONS);
        streams.renew("stream-0", "window-0").unwrap();

        // A reloaded page subscribes again and replaces its window's earlier stream.
        streams
            .subscribe("reloaded".into(), "window-0".into(), ())
            .unwrap();
        assert_eq!(streams.entries.len(), MAX_SUBSCRIPTIONS);
        assert!(streams.renew("stream-0", "window-0").is_err());
        streams.renew("reloaded", "window-0").unwrap();

        // A closed window leaves no stream behind, and the page of a window that lost its
        // stream learns it from the renewal and subscribes again.
        streams.release_window("window-0");
        assert_eq!(streams.entries.len(), MAX_SUBSCRIPTIONS - 1);
        assert!(streams.renew("reloaded", "window-0").is_err());
        streams
            .subscribe("replacement".into(), "window-0".into(), ())
            .unwrap();
        streams.renew("replacement", "window-0").unwrap();
    }

    #[test]
    fn focus_notices_revoke_old_generations_without_carrying_execution_or_error_bodies() {
        let projection = FocusProjection {
            vault_id: Some("vault".into()),
            vault_generation: 3,
            snapshot: None,
            error: Some("diagnostic".repeat(1000)),
        };
        let notice = FocusNotice::from(&projection);
        assert!(!notice.available);
        assert!(notice.has_error);
        assert_eq!(notice.vault_generation, 3);
        let encoded = serde_json::to_vec(&notice).unwrap();
        assert!(encoded.len() < 256);
        assert!(!String::from_utf8(encoded).unwrap().contains("diagnostic"));
    }
}
