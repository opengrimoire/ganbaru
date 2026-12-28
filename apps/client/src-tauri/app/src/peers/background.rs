//! The background loops of sync, contacts, and collaboration. Each one starts once, runs on the
//! runtime of the host, and ends when the host stops them.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::task::JoinHandle;
#[cfg(test)]
use tokio::time::Instant;

/// One background loop.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Job {
    /// Fetches contact requests and answers.
    RequestPolling,
    /// Polls the person mailbox and sends open acceptances again.
    #[cfg(desktop)]
    MailboxPass,
    /// Follows collaboration rows that sync applied.
    #[cfg_attr(desktop, allow(dead_code))]
    SyncChanges,
    /// Settles what this device still owes its coordinator.
    EnrollmentReconciliation,
}

/// The loops that one composition started.
pub(crate) struct BackgroundJobs {
    stop: watch::Sender<bool>,
    loops: Mutex<BTreeMap<Job, JoinHandle<()>>>,
}

impl Default for BackgroundJobs {
    fn default() -> Self {
        Self {
            stop: watch::Sender::new(false),
            loops: Mutex::default(),
        }
    }
}

impl BackgroundJobs {
    /// Starts `job` on `runtime` with the loop that `run` builds from a stop signal. A job that
    /// already started, or a start after the stop, does nothing.
    pub(crate) fn start<F>(&self, job: Job, runtime: &Handle, run: impl FnOnce(StopSignal) -> F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let mut loops = self.loops();
        if *self.stop.borrow() || loops.contains_key(&job) {
            return;
        }
        loops.insert(job, runtime.spawn(run(StopSignal(self.stop.subscribe()))));
    }

    /// Asks every loop to end between two passes and waits for them up to `limit`. A loop that
    /// is late is aborted. Returns whether every loop ended by itself.
    #[cfg(test)]
    pub(crate) async fn stop(&self, limit: Duration) -> bool {
        let deadline = Instant::now() + limit;
        let loops = {
            let mut loops = self.loops();
            self.stop.send_replace(true);
            std::mem::take(&mut *loops)
        };
        let mut ended = true;
        for (job, mut task) in loops {
            match tokio::time::timeout_at(deadline, &mut task).await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    eprintln!("the background loop {job:?} did not end cleanly: {error}");
                    ended = false;
                }
                Err(_) => {
                    task.abort();
                    ended = false;
                }
            }
        }
        ended
    }

    fn loops(&self) -> MutexGuard<'_, BTreeMap<Job, JoinHandle<()>>> {
        self.loops.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Tells a background loop to end between two passes.
pub(crate) struct StopSignal(watch::Receiver<bool>);

impl StopSignal {
    /// Waits until the host stops the loops.
    pub(crate) async fn stopped(&mut self) {
        // A dropped sender means that nothing is left to serve either.
        let _ = self.0.wait_for(|stopped| *stopped).await;
    }

    /// Rests for `duration` and returns whether the loop goes on.
    pub(crate) async fn rest(&mut self, duration: Duration) -> bool {
        tokio::select! {
            () = self.stopped() => false,
            () = tokio::time::sleep(duration) => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn a_job_starts_once_and_ends_at_its_rest() {
        let jobs = BackgroundJobs::default();
        let started = Arc::new(AtomicUsize::new(0));
        for _ in 0..2 {
            let started = Arc::clone(&started);
            jobs.start(
                Job::RequestPolling,
                &Handle::current(),
                |mut stop| async move {
                    started.fetch_add(1, Ordering::SeqCst);
                    while stop.rest(Duration::from_secs(3600)).await {}
                },
            );
        }
        tokio::task::yield_now().await;

        assert!(jobs.stop(Duration::from_secs(5)).await);
        assert_eq!(started.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_stop_aborts_a_late_loop_and_refuses_later_starts() {
        let jobs = BackgroundJobs::default();
        let held = Arc::new(());
        let in_loop = Arc::clone(&held);
        jobs.start(
            Job::EnrollmentReconciliation,
            &Handle::current(),
            |_| async move {
                let _in_loop = in_loop;
                std::future::pending::<()>().await;
            },
        );

        assert!(!jobs.stop(Duration::from_millis(20)).await);
        tokio::time::timeout(Duration::from_secs(5), async {
            while Arc::strong_count(&held) > 1 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the aborted loop is dropped");

        let late = Arc::clone(&held);
        jobs.start(Job::RequestPolling, &Handle::current(), |_| async move {
            let _late = late;
            std::future::pending::<()>().await;
        });
        assert_eq!(Arc::strong_count(&held), 1);
    }

    #[test]
    fn every_loop_of_the_peers_starts_as_a_job() {
        for (source, job) in [
            (
                include_str!("../contacts/requests.rs"),
                "Job::RequestPolling",
            ),
            (include_str!("../collaboration.rs"), "Job::MailboxPass"),
            (include_str!("../collaboration.rs"), "Job::SyncChanges"),
            (
                include_str!("../sync/lan/receiver.rs"),
                "Job::EnrollmentReconciliation",
            ),
        ] {
            assert!(source.contains(job), "{job} must start through the jobs");
        }
    }
}
