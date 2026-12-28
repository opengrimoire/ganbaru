//! Shorthand that opens the vault of an app handle with its local person.

use sqlx::SqlitePool;
use tauri::{AppHandle, Runtime};

/// Opens the database `db_url` names after the person identity exists.
pub(crate) async fn connect_with_identity<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
) -> Result<SqlitePool, String> {
    crate::runtime::host(&app)?.person().connect(&db_url).await
}
