//! The timer of a job that sleeps until its next due time.
//!
//! A pass of the job reports when the next one is due, as a wall clock time, or that nothing is
//! due until a change. The timer never polls: it wakes at that time, at a change, or not at all.
//! It runs one pass at a time, and changes during a pass lead to one more pass.
//!
//! The timer keeps no vault and no connection. A job opens its pool in each pass, so a sleeping
//! timer never holds a vault open.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

/// How long a timer waits before it repeats a pass that failed.
pub const FAILED_PASS_RETRY: Duration = Duration::from_secs(60);

/// What one pass reports: the Unix milliseconds of the next due time, or `None` when nothing is
/// due until a change.
pub type PassResult = Result<Option<i64>, String>;

type WallClock = Arc<dyn Fn() -> i64 + Send + Sync>;

/// A handle to one timer. Clones share it.
///
/// [`run`](Self::run) drives the timer and belongs to one task. The other functions only change
/// what that task does next, and they are safe to call before it runs.
#[derive(Clone)]
pub struct JobTimer(Arc<Shared>);

struct Shared {
    /// Names the job in error output.
    name: &'static str,
    state: watch::Sender<TimerState>,
    wall_clock: WallClock,
}

struct TimerState {
    phase: Phase,
    next: NextPass,
    pass_running: bool,
    /// A vault transition holds the timer.
    vault_paused: bool,
    /// The app is in the background on a phone.
    in_background: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    NotStarted,
    Started,
    Stopped,
}

/// When the next pass runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NextPass {
    /// Not before a change asks for one.
    AfterChange,
    /// At these Unix milliseconds.
    At(i64),
    Now,
}

enum Step {
    End,
    Pass,
    Sleep(Option<Duration>),
}

impl TimerState {
    fn may_run(&self) -> bool {
        self.phase == Phase::Started && !self.vault_paused && !self.in_background
    }

    fn step(&self, now_ms: i64) -> Step {
        if self.phase == Phase::Stopped {
            return Step::End;
        }
        if !self.may_run() {
            return Step::Sleep(None);
        }
        match self.next {
            NextPass::AfterChange => Step::Sleep(None),
            NextPass::Now => Step::Pass,
            NextPass::At(due_ms) => match u64::try_from(due_ms.saturating_sub(now_ms)) {
                Ok(remaining @ 1..) => Step::Sleep(Some(Duration::from_millis(remaining))),
                _ => Step::Pass,
            },
        }
    }
}

/// Marks a pass as running until it ends, panics, or is aborted.
struct RunningPass<'a>(&'a watch::Sender<TimerState>);

impl Drop for RunningPass<'_> {
    fn drop(&mut self) {
        self.0.send_modify(|state| state.pass_running = false);
    }
}

impl JobTimer {
    /// Creates a timer that waits for [`start`](Self::start). `name` identifies the job in error
    /// output.
    pub fn new(name: &'static str) -> Self {
        Self::with_wall_clock(name, Arc::new(|| chrono::Utc::now().timestamp_millis()))
    }

    fn with_wall_clock(name: &'static str, wall_clock: WallClock) -> Self {
        Self(Arc::new(Shared {
            name,
            state: watch::Sender::new(TimerState {
                phase: Phase::NotStarted,
                next: NextPass::AfterChange,
                pass_running: false,
                vault_paused: false,
                in_background: false,
            }),
            wall_clock,
        }))
    }

    /// Runs `job` at its due times until [`stop`](Self::stop).
    pub async fn run<F, Pass>(self, mut job: F)
    where
        F: FnMut() -> Pass,
        Pass: Future<Output = PassResult>,
    {
        let state = &self.0.state;
        let mut changes = state.subscribe();
        loop {
            changes.mark_unchanged();
            let mut step = Step::End;
            state.send_if_modified(|state| {
                step = state.step((self.0.wall_clock)());
                let starts = matches!(step, Step::Pass);
                if starts {
                    state.next = NextPass::AfterChange;
                    state.pass_running = true;
                }
                starts
            });
            match step {
                Step::End => return,
                Step::Pass => {
                    let running = RunningPass(state);
                    let result = job().await;
                    self.plan_after(result);
                    drop(running);
                }
                // The sender lives in `self`, so waiting for a change cannot fail. The wall clock
                // decides again after a sleep, because it can move while the timer sleeps.
                Step::Sleep(None) => drop(changes.changed().await),
                Step::Sleep(Some(remaining)) => {
                    drop(tokio::time::timeout(remaining, changes.changed()).await);
                }
            }
        }
    }

    /// Plans the pass after one that ended. A change during the pass already planned a newer one.
    fn plan_after(&self, result: PassResult) {
        let next = match result {
            Ok(Some(due_ms)) => NextPass::At(due_ms),
            Ok(None) => NextPass::AfterChange,
            Err(error) => {
                eprintln!("{} failed: {error}", self.0.name);
                let retry_ms = i64::try_from(FAILED_PASS_RETRY.as_millis()).unwrap_or(i64::MAX);
                NextPass::At((self.0.wall_clock)().saturating_add(retry_ms))
            }
        };
        self.0.state.send_modify(|state| {
            if state.next == NextPass::AfterChange {
                state.next = next;
            }
        });
    }

    /// Starts the timer with a pass at once. A timer that already started runs one more pass, and
    /// a stopped timer stays stopped.
    pub fn start(&self) {
        self.0.state.send_modify(|state| {
            if state.phase != Phase::Stopped {
                state.phase = Phase::Started;
                state.next = NextPass::Now;
            }
        });
    }

    /// Asks for a pass now, because something changed that can move the due time. Does nothing
    /// before [`start`](Self::start), which runs a pass anyway.
    pub fn wake(&self) {
        self.plan(NextPass::Now);
    }

    /// Replaces the due time of the next pass, for a change that already knows it. A pass that was
    /// asked for with [`wake`](Self::wake) still runs first.
    pub fn schedule_at(&self, due_ms: i64) {
        self.plan(NextPass::At(due_ms));
    }

    fn plan(&self, next: NextPass) {
        self.0.state.send_if_modified(|state| {
            let changes = state.phase == Phase::Started && state.next != NextPass::Now;
            if changes {
                state.next = next;
            }
            changes
        });
    }

    /// Holds the timer for a vault transition and waits until no pass runs.
    pub async fn pause(&self) {
        self.0.state.send_modify(|state| state.vault_paused = true);
        self.idle().await;
    }

    /// Ends the hold of [`pause`](Self::pause) and asks for a pass, because the vault may be
    /// another one.
    pub fn resume(&self) {
        self.0.state.send_modify(|state| {
            state.vault_paused = false;
            if state.phase == Phase::Started {
                state.next = NextPass::Now;
            }
        });
    }

    /// Holds the timer while the app of a phone is in the background. A pass that runs finishes.
    pub fn enter_background(&self) {
        self.0.state.send_modify(|state| state.in_background = true);
    }

    /// Ends the hold of [`enter_background`](Self::enter_background). A pass runs at once when its
    /// due time passed or a change asked for one.
    pub fn enter_foreground(&self) {
        self.0
            .state
            .send_modify(|state| state.in_background = false);
    }

    /// Ends the timer for good and waits until no pass runs. Returns whether it had started.
    pub async fn stop(&self) -> bool {
        let mut started = false;
        self.0.state.send_modify(|state| {
            started = state.phase == Phase::Started;
            state.phase = Phase::Stopped;
        });
        self.idle().await;
        started
    }

    async fn idle(&self) {
        // The sender lives in `self`, so this can only end because no pass runs.
        drop(
            self.0
                .state
                .subscribe()
                .wait_for(|state| !state.pass_running)
                .await,
        );
    }
}

/// Reads an RFC 3339 due time as Unix milliseconds.
///
/// # Errors
///
/// Fails when `due_at` is not an RFC 3339 time.
pub fn due_time_ms(due_at: &str) -> Result<i64, String> {
    chrono::DateTime::parse_from_rfc3339(due_at)
        .map(|due| due.timestamp_millis())
        .map_err(|error| format!("read the due time {due_at:?}: {error}"))
}

#[cfg(test)]
mod tests;
