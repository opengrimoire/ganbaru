//! Database shorthands that resolve the vault of an app handle.

use crate::vault;
use tauri::{AppHandle, Manager, Runtime};

pub(crate) mod pools;
pub(crate) mod resolved_vault;

pub(crate) use pools::*;

/// Opens the database a command names, after checking it is the one this process selected.
/// The URL is an assertion from the webview, never a choice: a mismatch fails instead of
/// reaching another database.
pub async fn connect_sqlite<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
) -> Result<sqlx::SqlitePool, String> {
    let access = vault::access(&app)?;
    drop(app);
    access.open(access.authorize(&db_url)?).await
}

/// Opens the benchmark database for harness-only writes. It fails unless this process selected
/// the benchmark database, so benchmark fixtures never reach the vault.
#[cfg(desktop)]
pub(crate) async fn connect_benchmark_database<R: Runtime>(
    app: AppHandle<R>,
) -> Result<sqlx::SqlitePool, String> {
    connect_sqlite(app, DatabaseTarget::Benchmark.url()).await
}

/// Opens the active vault for Rust-owned work, whichever database the webviews use.
pub(crate) async fn connect_vault<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<sqlx::SqlitePool, String> {
    vault::access(app)?.connect().await
}

/// Closes the benchmark database, so its files can be deleted.
#[cfg(desktop)]
pub(crate) async fn close_benchmark_database<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let path = benchmark_file(vault::access(app)?.config_dir())?;
    app.state::<DatabaseState>().close_path(path).await
}

/// Closes every open database, so the vault files can be replaced.
#[cfg(any(desktop, target_os = "android"))]
pub async fn close_all_sqlite_pools<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    app.state::<DatabaseState>().close_all().await
}
