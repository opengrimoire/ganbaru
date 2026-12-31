//! The timers that run due work of the active vault: expired Quick notes trash on every platform,
//! and Chat scheduled messages and Notes project history on desktop.
//!
//! The timers wait for [`Host::start_timers`](crate::Host::start_timers), so a platform can show
//! its first content before they run.

#[cfg(desktop)]
use ganbaru_notes::project_history::schedule::notes_flush_due_project_history;
#[cfg(desktop)]
use ganbaru_people::identity::LocalPerson;
use ganbaru_vault::access::VaultAccess;
use ganbaru_vault::job_timer::{JobTimer, PassResult, due_time_ms};
use std::sync::Arc;

/// How long the end of the timers waits for running passes and the last Notes history flush.
#[cfg(desktop)]
const FINISH_LIMIT: std::time::Duration = std::time::Duration::from_secs(5);

/// Tells the interface that Quick notes changed without a window.
pub type QuickNotesChanged = Arc<dyn Fn() + Send + Sync>;

/// The timers of a host.
#[derive(Clone)]
pub(crate) struct JobTimers {
    trash_purge: JobTimer,
    #[cfg(desktop)]
    scheduled_dispatch: JobTimer,
    #[cfg(desktop)]
    notes_history: NotesHistory,
}

impl JobTimers {
    /// Creates the timers and runs them on the runtime of `vault`. `scheduled_dispatch` belongs to
    /// Chat, which runs it.
    pub(crate) fn new(
        vault: &VaultAccess,
        quick_notes_changed: QuickNotesChanged,
        #[cfg(desktop)] person: &LocalPerson,
        #[cfg(desktop)] scheduled_dispatch: JobTimer,
    ) -> Self {
        let trash_purge = JobTimer::new("Quick notes trash purge");
        let purged = vault.clone();
        vault.runtime().spawn(
            trash_purge
                .clone()
                .run(move || purge_trash(purged.clone(), Arc::clone(&quick_notes_changed))),
        );
        Self {
            trash_purge,
            #[cfg(desktop)]
            scheduled_dispatch,
            #[cfg(desktop)]
            notes_history: NotesHistory::new(vault, person),
        }
    }

    fn all(&self) -> Vec<&JobTimer> {
        vec![
            &self.trash_purge,
            #[cfg(desktop)]
            &self.notes_history.timer,
            #[cfg(desktop)]
            &self.scheduled_dispatch,
        ]
    }

    /// Starts every timer with a pass. Another call, as after a page reload, runs one more pass.
    pub(crate) fn start(&self) {
        for timer in self.all() {
            timer.start();
        }
    }

    /// Runs a pass of every timer now, for a return to the app after a time in which the machine
    /// may have slept or the clock may have moved.
    #[cfg(desktop)]
    pub(crate) fn wake(&self) {
        for timer in self.all() {
            timer.wake();
        }
    }

    /// Holds every timer for a vault transition and waits until no pass runs.
    pub(crate) async fn pause(&self) {
        for timer in self.all() {
            timer.pause().await;
        }
    }

    /// Lets every timer run again with a pass for the vault that is active now.
    pub(crate) fn resume(&self) {
        for timer in self.all() {
            timer.resume();
        }
    }

    /// Holds every timer while the app is in the background.
    #[cfg(target_os = "android")]
    pub(crate) fn enter_background(&self) {
        for timer in self.all() {
            timer.enter_background();
        }
    }

    /// Ends the hold of [`enter_background`](Self::enter_background). Work that became due in the
    /// meantime runs now.
    #[cfg(target_os = "android")]
    pub(crate) fn enter_foreground(&self) {
        for timer in self.all() {
            timer.enter_foreground();
        }
    }

    /// Runs a pass after a change of the Quick notes trash, which can move the next expiry.
    pub(crate) fn trash_changed(&self) {
        self.trash_purge.wake();
    }

    /// Runs a pass when sync applied a change of notes.
    pub(crate) fn on_sync_changes(&self, tables: &[String]) {
        if tables.iter().any(|table| table == "quick_notes") {
            self.trash_changed();
        }
    }

    /// Moves the project history timer to a checkpoint that became due at `deadline`.
    #[cfg(desktop)]
    pub(crate) fn follow_notes_history(&self, deadline: &str) {
        match due_time_ms(deadline) {
            Ok(due_ms) => self.notes_history.timer.schedule_at(due_ms),
            Err(error) => {
                eprintln!("Notes project history deadline is unreadable: {error}");
                self.notes_history.timer.wake();
            }
        }
    }

    /// Ends every timer and writes the Notes history that is due. Returns whether all of it ended
    /// in time.
    #[cfg(desktop)]
    pub(crate) async fn finish(&self) -> bool {
        let finished = tokio::time::timeout(FINISH_LIMIT, async {
            self.scheduled_dispatch.stop().await;
            self.trash_purge.stop().await;
            self.notes_history.finish().await
        })
        .await;
        match finished {
            Ok(Ok(())) => true,
            Ok(Err(error)) => {
                eprintln!("Notes project history exit flush failed: {error}");
                false
            }
            Err(_) => {
                eprintln!("Timed work did not finish before the exit");
                false
            }
        }
    }

    /// Ends every timer.
    #[cfg(mobile)]
    pub(crate) async fn finish(&self) -> bool {
        self.trash_purge.stop().await;
        true
    }
}

/// Deletes expired trash. The next pass is due when the oldest trashed note reaches its retention.
async fn purge_trash(vault: VaultAccess, changed: QuickNotesChanged) -> PassResult {
    if vault.vault_path().is_err() {
        return Ok(None);
    }
    let pool = vault.connect().await?;
    let purge = ganbaru_quick_notes::purge_expired_trash(&pool).await?;
    if purge.purged > 0 {
        changed();
    }
    purge.next_purge_at.as_deref().map(due_time_ms).transpose()
}

/// Creates project history checkpoints and maintains history when they are due.
#[cfg(desktop)]
#[derive(Clone)]
struct NotesHistory {
    timer: JobTimer,
    vault: VaultAccess,
    person: LocalPerson,
}

#[cfg(desktop)]
impl NotesHistory {
    fn new(vault: &VaultAccess, person: &LocalPerson) -> Self {
        let history = Self {
            timer: JobTimer::new("Notes project history"),
            vault: vault.clone(),
            person: person.clone(),
        };
        let flushed = history.clone();
        vault.runtime().spawn(history.timer.clone().run(move || {
            let history = flushed.clone();
            async move { history.flush().await }
        }));
        history
    }

    /// Ends the timer and writes what is due one last time, if the timer ever started.
    async fn finish(&self) -> Result<(), String> {
        if self.timer.stop().await {
            self.flush().await?;
        }
        Ok(())
    }

    async fn flush(&self) -> PassResult {
        if self.vault.vault_path().is_err() {
            return Ok(None);
        }
        let db_url = format!("sqlite:{}", ganbaru_vault::APP_SQLITE_FILE);
        let pool = self.person.connect(&db_url).await?;
        let schedule = notes_flush_due_project_history(&pool).await?;
        let maintenance = due_time_ms(&schedule.next_maintenance_at)?;
        let checkpoint = schedule
            .next_checkpoint_at
            .as_deref()
            .map(due_time_ms)
            .transpose()?;
        Ok(Some(
            checkpoint.map_or(maintenance, |due_ms| due_ms.min(maintenance)),
        ))
    }
}
