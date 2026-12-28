//! Calendar Save command adapter.

use ganbaru_calendar::events::commit::{CommitFailure, CommitReply, CommitRequest};

/// Enqueue Save with the owner that serializes Calendar and Focus publication.
#[tauri::command]
pub(crate) async fn calendar_commit_edit(
    app: tauri::AppHandle,
    request: CommitRequest,
) -> Result<CommitReply, CommitFailure> {
    request.validate()?;
    let reply = crate::pomodoro::handles::try_service(&app)
        .ok_or_else(|| CommitFailure::unknown("Native Focus owner is unavailable"))?
        .commit_calendar_edit(request)
        .await?;
    // An event that covers now should start its music without waiting for the Calendar poll.
    #[cfg(desktop)]
    if let Err(error) = crate::music::session::calendar_changed(&app) {
        eprintln!("Calendar Save: {error}");
    }
    Ok(reply)
}
