//! What the Music library services share: the database a command names, and blocking file work.

use ganbaru_music_library::{MusicLibraryError, MusicLibraryResult};
use ganbaru_vault::access::VaultAccess;
use sqlx::SqlitePool;

pub(crate) fn connection_error(error: String) -> MusicLibraryError {
    MusicLibraryError::runtime("open music library", error)
}

/// Opens the database that a caller names, after checking that this process selected it.
pub(crate) async fn connect(vault: &VaultAccess, db_url: &str) -> MusicLibraryResult<SqlitePool> {
    let database = vault.authorize(db_url).map_err(connection_error)?;
    vault.open(database).await.map_err(connection_error)
}

/// Runs a library operation that opens, decodes, or walks local files on a blocking thread, so a slow or stalled path never holds an async runtime worker.
#[cfg(not(target_os = "ios"))]
pub(crate) async fn run_file_work<T, F>(vault: &VaultAccess, operation: F) -> MusicLibraryResult<T>
where
    T: Send + 'static,
    F: std::future::Future<Output = MusicLibraryResult<T>> + Send + 'static,
{
    let runtime = vault.runtime().clone();
    vault
        .runtime()
        .spawn_blocking(move || runtime.block_on(operation))
        .await
        .map_err(|error| MusicLibraryError::runtime("run music file work", error))?
}
