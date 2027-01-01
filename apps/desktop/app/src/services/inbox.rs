//! Notices of service threads, merged until the interface takes them.

use gpui_kit::{App, Task};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::sync::Notify;

/// The shortest time between two deliveries: one frame of a 60 Hz display.
const DELIVERY_INTERVAL: Duration = Duration::from_millis(16);

/// A batch that grows until the interface thread takes it.
#[derive(Default)]
pub struct Inbox<T> {
    pending: Mutex<Option<T>>,
    arrived: Notify,
}

impl<T: Default + Send + 'static> Inbox<T> {
    /// Merges one notice into the batch. It never waits for the interface.
    pub fn push(&self, merge: impl FnOnce(&mut T)) {
        merge(
            self.pending
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get_or_insert_default(),
        );
        self.arrived.notify_one();
    }

    fn take(&self) -> Option<T> {
        self.pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    async fn next(&self) -> T {
        loop {
            if let Some(batch) = self.take() {
                return batch;
            }
            self.arrived.notified().await;
        }
    }

    /// Hands every batch to `receive` on the interface thread, at most one for each frame, for as
    /// long as the returned task lives.
    pub fn deliver(
        self: Arc<Self>,
        cx: &App,
        mut receive: impl FnMut(T, &mut App) + 'static,
    ) -> Task<()> {
        cx.spawn(async move |cx| {
            loop {
                let batch = self.next().await;
                cx.update(|cx| receive(batch, cx));
                cx.background_executor().timer(DELIVERY_INTERVAL).await;
            }
        })
    }
}
