//! The background work of Chat, which a host starts once and stops at shutdown.

use super::context::AgentRuns;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::Instant;

/// The background loops of one Chat composition and the number of its running tasks.
pub(crate) struct BackgroundJobs {
    stop: watch::Sender<bool>,
    loops: Mutex<Vec<JoinHandle<()>>>,
    running: Arc<watch::Sender<usize>>,
}

impl Default for BackgroundJobs {
    fn default() -> Self {
        Self {
            stop: watch::Sender::new(false),
            loops: Mutex::default(),
            running: Arc::default(),
        }
    }
}

impl BackgroundJobs {
    /// A signal that fires when the host stops Chat.
    pub(crate) fn stop_signal(&self) -> StopSignal {
        StopSignal(self.stop.subscribe())
    }

    /// Counts a task until the returned value drops.
    pub(crate) fn count_task(&self) -> RunningTask {
        self.running.send_modify(|running| *running += 1);
        RunningTask(Arc::clone(&self.running))
    }

    /// Waits until no counted task runs.
    async fn idle(&self) {
        // The sender lives in `self`, so this can only end because the count is zero.
        let _ = self
            .running
            .subscribe()
            .wait_for(|running| *running == 0)
            .await;
    }
}

/// One running task, counted until it ends or is aborted.
pub(crate) struct RunningTask(Arc<watch::Sender<usize>>);

impl Drop for RunningTask {
    fn drop(&mut self) {
        self.0
            .send_modify(|running| *running = running.saturating_sub(1));
    }
}

/// Tells a background loop to end between two passes.
pub(crate) struct StopSignal(watch::Receiver<bool>);

impl StopSignal {
    /// Waits until the host stops Chat.
    pub(crate) async fn stopped(&mut self) {
        // A dropped sender means that nothing is left to serve either.
        let _ = self.0.wait_for(|stopped| *stopped).await;
    }
}

/// Starts the background loops of `runs`: access revocation, cleanup, usage summaries,
/// provider status, and scheduled messages. A second call does nothing. Scheduled messages wait
/// until the host starts their [timer](super::context::ChatStore::scheduled_dispatch).
pub fn start(runs: &AgentRuns) {
    let store = runs.store();
    let mut loops = store
        .background()
        .loops
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !loops.is_empty() {
        return;
    }
    loops.push(super::revocation::start_job_drain(runs));
    loops.push(super::cleanup_service::start(runs.providers()));
    loops.push(super::usage_summaries::start(store));
    loops.push(super::provider_status::start(store));
    loops.push(super::scheduled_dispatch::start(runs));
}

/// Ends the terminals and agents of `runs`, giving the agents `limit` to finish. Neither starts
/// again afterwards.
pub async fn stop_agents(runs: &AgentRuns, limit: Duration) {
    let workspaces = runs.workspaces();
    if let Err(error) = workspaces.terminals().shutdown_all() {
        eprintln!("Chat terminal shutdown failed with code {:?}", error.code);
    }
    if let Err(error) = runs
        .runtimes()
        .shutdown_and_wait(limit, workspaces.mutations())
        .await
    {
        eprintln!("Chat runtime shutdown failed with code {:?}", error.code);
    }
}

/// Stops everything `runs` started within `limit`, for a host that keeps its process. Returns
/// whether every task ended.
pub async fn stop(runs: &AgentRuns, limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    let jobs = runs.store().background();
    jobs.stop.send_replace(true);
    let dispatch = runs.store().scheduled_dispatch();
    // The deadline below bounds a pass that still runs.
    drop(tokio::time::timeout_at(deadline, dispatch.stop()).await);
    stop_agents(runs, limit).await;
    runs.internal_mcp().stop_all().await;
    runs.workspaces().observers().stop_active();
    runs.workspaces().browser().close_all();
    let loops = std::mem::take(
        &mut *jobs
            .loops
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    );
    for mut task in loops {
        match tokio::time::timeout_at(deadline, &mut task).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => eprintln!("A Chat background loop did not end cleanly: {error}"),
            Err(_) => task.abort(),
        }
    }
    tokio::time::timeout_at(deadline, jobs.idle()).await.is_ok()
}

#[cfg(test)]
mod tests {
    use super::BackgroundJobs;

    #[tokio::test]
    async fn a_stop_waits_for_running_and_aborted_tasks() {
        let jobs = BackgroundJobs::default();
        let (finish, finished) = tokio::sync::oneshot::channel::<()>();
        let counted = jobs.count_task();
        tokio::spawn(async move {
            let _counted = counted;
            let _ = finished.await;
        });
        let counted = jobs.count_task();
        let endless = tokio::spawn(async move {
            let _counted = counted;
            std::future::pending::<()>().await;
        });
        assert_eq!(*jobs.running.borrow(), 2);

        endless.abort();
        finish.send(()).expect("the task waits");
        tokio::time::timeout(std::time::Duration::from_secs(5), jobs.idle())
            .await
            .expect("both tasks are counted out");
        assert_eq!(*jobs.running.borrow(), 0);
    }

    #[test]
    fn a_start_runs_every_background_loop() {
        let source = include_str!("background.rs");
        for start in [
            "super::revocation::start_job_drain(runs)",
            "super::cleanup_service::start(runs.providers())",
            "super::usage_summaries::start(store)",
            "super::provider_status::start(store)",
            "super::scheduled_dispatch::start(runs)",
        ] {
            assert!(
                source.contains(&format!("loops.push({start});")),
                "{start} must start with Chat"
            );
        }
    }
}
