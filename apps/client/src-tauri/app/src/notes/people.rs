//! The people index of Notes views, read from the active vault of the app.

use ganbaru_notes::people::NotesPeopleIndex;
use ganbaru_sync_contracts::SpaceId;
use sqlx::SqlitePool;
use tauri::{AppHandle, Runtime};

/// Reads the people index for views of `page_id`, see [`ganbaru_people::notes::index_of_page`].
pub(crate) async fn for_page<R: Runtime>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
    page_id: &str,
) -> Result<NotesPeopleIndex, String> {
    ganbaru_people::notes::index_of_page(pool, &crate::vault::preference_service(app)?, page_id)
        .await
}

/// Reads the people index for views of a row living in `space`, or in a personal row when
/// `space` is `None`.
pub(crate) async fn for_space<R: Runtime>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
    space: Option<SpaceId>,
) -> Result<NotesPeopleIndex, String> {
    ganbaru_people::notes::index_of_space(pool, &crate::vault::preference_service(app)?, space)
        .await
}
