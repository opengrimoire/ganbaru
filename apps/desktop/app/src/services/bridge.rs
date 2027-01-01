//! Work that runs on the service runtime while the interface keeps drawing.

use gpui_kit::{App, AppContext, Task};
use std::fmt::{Display, Formatter};
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::Instant;

/// How long the exit waits for running writes.
pub const WRITE_LIMIT: Duration = Duration::from_secs(5);

/// Why a service call has no result.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WorkError<E> {
    /// The service answered with an error.
    Failed(E),
    /// The app is closing and accepts no new write.
    Closing,
    /// The work ended without an answer, because it panicked or the runtime stopped.
    Stopped,
}

impl<E: Display> Display for WorkError<E> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Failed(error) => error.fmt(formatter),
            Self::Closing => formatter.write_str("the app is closing"),
            Self::Stopped => formatter.write_str("the work stopped without an answer"),
        }
    }
}

/// The way from the interface thread to the service runtime.
#[derive(Clone)]
pub struct Bridge {
    runtime: Handle,
    writes: Arc<RunningWrites>,
}

impl Bridge {
    pub fn new(runtime: Handle) -> Self {
        Self {
            runtime,
            writes: Arc::default(),
        }
    }

    /// Runs a read. Dropping the returned task aborts it.
    pub fn read<T, E>(
        &self,
        cx: &App,
        work: impl Future<Output = Result<T, E>> + Send + 'static,
    ) -> Task<Result<T, WorkError<E>>>
    where
        T: Send + 'static,
        E: Send + 'static,
    {
        let read = AbortOnDrop(self.runtime.spawn(work));
        cx.background_spawn(async move {
            match read.await {
                Some(Ok(value)) => Ok(value),
                Some(Err(error)) => Err(WorkError::Failed(error)),
                None => Err(WorkError::Stopped),
            }
        })
    }

    /// Runs a write to its end, also when the returned task is dropped. The exit waits for it.
    ///
    /// The owner of the document or list keeps the task, not the view that started the write.
    pub fn write<T, E>(
        &self,
        cx: &App,
        work: impl Future<Output = Result<T, E>> + Send + 'static,
    ) -> Task<Result<T, WorkError<E>>>
    where
        T: Send + 'static,
        E: Send + 'static,
    {
        let Some(running) = self.writes.begin() else {
            return Task::ready(Err(WorkError::Closing));
        };
        let write = self.runtime.spawn(async move {
            let _running = running;
            work.await
        });
        cx.background_spawn(async move {
            match write.await {
                Ok(Ok(value)) => Ok(value),
                Ok(Err(error)) => Err(WorkError::Failed(error)),
                Err(_) => Err(WorkError::Stopped),
            }
        })
    }

    /// Refuses every new write and waits for the running ones, at most [`WRITE_LIMIT`] after the
    /// first call. Returns whether all of them ended.
    pub fn finish_writes(&self) -> impl Future<Output = bool> + Send + use<> {
        let deadline = self.writes.close();
        let writes = Arc::clone(&self.writes);
        // The timer of the service runtime also runs while no window draws.
        let finished = self.runtime.spawn(async move {
            tokio::time::timeout_at(deadline, writes.finished())
                .await
                .is_ok()
        });
        async move { finished.await.unwrap_or(false) }
    }
}

/// A spawned task that ends when its reader goes away.
struct AbortOnDrop<T>(JoinHandle<T>);

impl<T> Future for AbortOnDrop<T> {
    type Output = Option<T>;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.0).poll(context).map(Result::ok)
    }
}

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[derive(Clone, Copy, Default)]
struct WriteCount {
    running: usize,
    closed: bool,
}

/// How many writes of the interface run, and whether another one may start.
#[derive(Default)]
struct RunningWrites {
    count: watch::Sender<WriteCount>,
    /// When the exit stops waiting, from the moment it starts to wait.
    deadline: OnceLock<Instant>,
}

impl RunningWrites {
    fn begin(self: &Arc<Self>) -> Option<RunningWrite> {
        self.count
            .send_if_modified(|count| {
                if !count.closed {
                    count.running += 1;
                }
                !count.closed
            })
            .then(|| RunningWrite(Arc::clone(self)))
    }

    /// Refuses every write from now on, and returns when the exit stops waiting for the others.
    fn close(&self) -> Instant {
        self.count.send_modify(|count| count.closed = true);
        *self.deadline.get_or_init(|| Instant::now() + WRITE_LIMIT)
    }

    /// Waits until no write runs.
    async fn finished(&self) {
        // The sender lives in `self`, so the channel stays open while this waits.
        let _ = self
            .count
            .subscribe()
            .wait_for(|count| count.running == 0)
            .await;
    }
}

struct RunningWrite(Arc<RunningWrites>);

impl Drop for RunningWrite {
    fn drop(&mut self) {
        self.0.count.send_modify(|count| count.running -= 1);
    }
}
