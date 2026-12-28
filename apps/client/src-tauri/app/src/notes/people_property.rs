//! The command that lists who the People cells of a Notes database may name.

use super::{connect_notes, people};
use ganbaru_notes::data_sources::people_property::{NotesPeopleCandidates, people_candidates};
use tauri::{AppHandle, Runtime};

/// Lists who the People cells of data source `data_source_id` may name.
#[tauri::command]
pub async fn notes_people_candidates<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    data_source_id: String,
) -> Result<NotesPeopleCandidates, String> {
    let pool = connect_notes(app.clone(), db_url).await?;
    people_candidates(&pool, data_source_id.trim(), |space| {
        people::for_space(&app, &pool, space)
    })
    .await
}
