//! Creates project history checkpoints and maintains history when they are due. The timer runs on
//! desktop only.

use super::project_history::NotesMutationResultDto;
use ganbaru_vault::job_timer::{JobTimer, due_time_ms};
use tauri::{AppHandle, Manager, Runtime};

struct ProjectHistoryTimer(JobTimer);

/// The timer of this app, or `None` where setup did not register it.
pub(crate) fn timer<R: Runtime>(app: &AppHandle<R>) -> Option<JobTimer> {
    app.try_state::<ProjectHistoryTimer>()
        .map(|timer| timer.0.clone())
}

/// Moves the timer to the checkpoint that the committed change in `result` made due, and hands
/// `result` back.
pub(crate) fn follow<R: Runtime, T: serde::Serialize, E>(
    app: &AppHandle<R>,
    result: Result<NotesMutationResultDto<T>, E>,
) -> Result<NotesMutationResultDto<T>, E> {
    if let Ok(change) = &result
        && let Some(deadline) = &change.next_history_checkpoint_at
        && let Some(timer) = timer(app)
    {
        match due_time_ms(deadline) {
            Ok(due_ms) => timer.schedule_at(due_ms),
            Err(error) => {
                eprintln!("Notes project history deadline is unreadable: {error}");
                timer.wake();
            }
        }
    }
    result
}

#[cfg(desktop)]
mod desktop {
    use super::{ProjectHistoryTimer, timer};
    use ganbaru_notes::project_history::schedule::notes_flush_due_project_history;
    use ganbaru_vault::job_timer::{JobTimer, PassResult, due_time_ms};
    use tauri::{AppHandle, Manager, Runtime};

    /// Registers the timer, which waits for its start.
    pub(crate) fn register<R: Runtime>(app: &AppHandle<R>) {
        let timer = JobTimer::new("Notes project history");
        app.manage(ProjectHistoryTimer(timer.clone()));
        let app = app.clone();
        tauri::async_runtime::spawn(timer.run(move || {
            let app = app.clone();
            async move { flush(&app).await }
        }));
    }

    /// Ends the timer and writes what is due one last time, if the timer ever started.
    pub(crate) async fn finish<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
        let Some(timer) = timer(app) else {
            return Ok(());
        };
        if timer.stop().await {
            flush(app).await?;
        }
        Ok(())
    }

    async fn flush<R: Runtime>(app: &AppHandle<R>) -> PassResult {
        if crate::vault::access(app)?.vault_path().is_err() {
            return Ok(None);
        }
        let db_url = format!("sqlite:{}", ganbaru_vault::APP_SQLITE_FILE);
        let pool = crate::notes::connect_notes(app.clone(), db_url).await?;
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

#[cfg(desktop)]
pub(crate) use desktop::{finish, register};
