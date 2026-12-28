//! Tells the project history timer about committed Notes changes.

use super::project_history::NotesMutationResultDto;
use tauri::{AppHandle, Runtime};

/// Moves the timer to the checkpoint that the committed change in `result` made due, and hands
/// `result` back. The timer runs on desktop only.
#[cfg_attr(mobile, allow(unused_variables))]
pub(crate) fn follow<R: Runtime, T: serde::Serialize, E>(
    app: &AppHandle<R>,
    result: Result<NotesMutationResultDto<T>, E>,
) -> Result<NotesMutationResultDto<T>, E> {
    #[cfg(desktop)]
    if let Ok(change) = &result
        && let Some(deadline) = &change.next_history_checkpoint_at
        && let Some(host) = crate::runtime::try_host(app)
    {
        host.follow_notes_history(deadline);
    }
    result
}
