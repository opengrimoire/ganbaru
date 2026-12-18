use crate::vault;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, OnceLock};
use tauri::{AppHandle, Manager, Runtime};
use tokio::sync::Notify;

use resolved_vault::ActiveVault;

pub(crate) mod resolved_vault;

pub use ganbaru_db::DatabasePoolRegistry as DatabaseState;

/// File name of the isolated benchmark database in the app config directory.
pub(crate) const BENCHMARK_SQLITE_FILE: &str = "benchmark.sqlite";

const ALLOWED_SQLITE_FILES: &[&str] = &[vault::APP_SQLITE_FILE, BENCHMARK_SQLITE_FILE];
static VAULT_CONNECTION_GATE: LazyLock<Arc<tokio::sync::RwLock<()>>> =
    LazyLock::new(|| Arc::new(tokio::sync::RwLock::new(())));

/// Signaled after every commit on a writable vault connection of the process registry.
static VAULT_COMMITS: LazyLock<Arc<Notify>> = LazyLock::new(Arc::default);

/// The pool registry of this process, which the Tauri app manages and a headless sync pass
/// shares, so the process never holds two pools on one vault database.
static VAULT_POOLS: LazyLock<DatabaseState> = LazyLock::new(|| {
    let registry = DatabaseState::default();
    registry.set_connection_hook(Some(ganbaru_sync_replica::access::vault_connection_hook(
        vault_commits().clone(),
    )));
    registry.set_migrated_hook(Some(Arc::new(|pool| Box::pin(settle_migrated_vault(pool)))));
    registry.set_pending_migrations_hook(Some(Arc::new(|pool, path| {
        Box::pin(vault::database_rollback::keep_before_upgrade(
            pool,
            path,
            vault::now_utc(),
        ))
    })));
    registry
});

/// Replaces the placeholder row keys the Music capture migration writes with their derived
/// keys, before any writer or sync start can capture a placeholder, and settles Music refreshes
/// a previous process left queued or running, before this process can start one.
async fn settle_migrated_vault(pool: sqlx::SqlitePool) -> Result<(), String> {
    let mut connection = pool
        .acquire()
        .await
        .map_err(|error| format!("acquire key conversion connection: {error}"))?;
    ganbaru_music_library::identity::rekey_pending(&mut connection)
        .await
        .map_err(|error| format!("convert music row keys: {error}"))?;
    drop(connection);
    settle_music_refreshes(&pool).await
}

/// Settles Music refreshes a previous process left queued or running. Local refreshes run
/// only on desktop.
#[cfg(desktop)]
async fn settle_music_refreshes(pool: &sqlx::SqlitePool) -> Result<(), String> {
    let settled_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| format!("read the clock to settle music refreshes: {error}"))?
        .as_millis();
    let settled_at = i64::try_from(settled_at)
        .map_err(|error| format!("read the clock to settle music refreshes: {error}"))?;
    ganbaru_music_library::local_refresh::settle_interrupted(pool, settled_at)
        .await
        .map_err(|error| format!("settle interrupted music refreshes: {error}"))
}

/// Local Music refreshes do not run on mobile, so there is nothing to settle.
#[cfg(mobile)]
async fn settle_music_refreshes(_pool: &sqlx::SqlitePool) -> Result<(), String> {
    Ok(())
}

/// The process pool registry. Its connection hook, which signals commits, and its
/// post-migration key conversion and refresh settling are in place before the first pool opens.
pub(crate) fn vault_pools() -> &'static DatabaseState {
    &VAULT_POOLS
}

/// Signaled after every commit on a writable connection of [`vault_pools`].
pub(crate) fn vault_commits() -> &'static Arc<Notify> {
    &VAULT_COMMITS
}

pub(crate) type VaultExclusiveGuard = tokio::sync::OwnedRwLockWriteGuard<()>;

/// Prevent new SQLite connections while an active vault is being replaced, and forget how the
/// active vault resolved, so the first connection afterwards runs every check.
pub(crate) async fn begin_vault_exclusive() -> VaultExclusiveGuard {
    let guard = VAULT_CONNECTION_GATE.clone().write_owned().await;
    resolved_vault::resolved_vault().invalidate();
    guard
}

fn resolve_sqlite_path<R: Runtime>(app: &AppHandle<R>, db_url: &str) -> Result<PathBuf, String> {
    let file_name = db_url
        .strip_prefix("sqlite:")
        .ok_or_else(|| format!("invalid db url '{db_url}', expected 'sqlite:<file>'"))?;

    if !ALLOWED_SQLITE_FILES.contains(&file_name) {
        return Err(format!("unsupported sqlite file '{file_name}'"));
    }

    let mut path = if file_name == vault::APP_SQLITE_FILE {
        vault::active_vault_path(app)?
    } else {
        let path = app
            .path()
            .app_config_dir()
            .map_err(|error| error.to_string())?;
        std::fs::create_dir_all(&path)
            .map_err(|error| format!("create app config dir: {error}"))?;
        path
    };
    path.push(file_name);
    Ok(path)
}

/// The database the app's webviews read and write in this process.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DatabaseTarget {
    /// The active vault's `ganbaru.sqlite`.
    Vault,
    /// The isolated benchmark database, used only by a benchmark run's relaunch.
    Benchmark,
}

/// Fixed by the first selection in this process and never changed afterwards, so a webview
/// cannot point commands at a different database than the one the process booted with.
static SELECTED_DATABASE: OnceLock<DatabaseTarget> = OnceLock::new();

impl DatabaseTarget {
    fn from_url(db_url: &str) -> Result<Self, String> {
        match db_url.strip_prefix("sqlite:") {
            Some(vault::APP_SQLITE_FILE) => Ok(Self::Vault),
            Some(BENCHMARK_SQLITE_FILE) => Ok(Self::Benchmark),
            Some(file_name) => Err(format!("unsupported sqlite file '{file_name}'")),
            None => Err(format!(
                "invalid db url '{db_url}', expected 'sqlite:<file>'"
            )),
        }
    }

    /// The connection string the webviews pass for this target.
    #[cfg(any(desktop, test))]
    pub(crate) fn url(self) -> String {
        match self {
            Self::Vault => format!("sqlite:{}", vault::APP_SQLITE_FILE),
            Self::Benchmark => format!("sqlite:{BENCHMARK_SQLITE_FILE}"),
        }
    }
}

/// Checks a database a command names against the process selection. The vault stays usable
/// until a benchmark is selected; the benchmark database is usable only once it is.
fn admit_database_target(
    selected: Option<DatabaseTarget>,
    requested: DatabaseTarget,
) -> Result<(), String> {
    match (selected, requested) {
        (Some(DatabaseTarget::Benchmark), DatabaseTarget::Benchmark)
        | (None | Some(DatabaseTarget::Vault), DatabaseTarget::Vault) => Ok(()),
        (Some(DatabaseTarget::Benchmark), DatabaseTarget::Vault) => {
            Err("The vault database is unavailable while a benchmark run is active".to_string())
        }
        (None | Some(DatabaseTarget::Vault), DatabaseTarget::Benchmark) => {
            Err("The benchmark database is available only during a benchmark run".to_string())
        }
    }
}

/// Selects this process's database once. A benchmark is selected only when it is requested
/// and `benchmark_pending` confirms a benchmark relaunch is waiting; a later call returns the
/// first selection unchanged.
#[cfg(desktop)]
pub(crate) fn select_database_target(
    benchmark_requested: bool,
    benchmark_pending: impl FnOnce() -> bool,
) -> DatabaseTarget {
    select_database_target_in(&SELECTED_DATABASE, benchmark_requested, benchmark_pending)
}

#[cfg(any(desktop, test))]
fn select_database_target_in(
    selected: &OnceLock<DatabaseTarget>,
    benchmark_requested: bool,
    benchmark_pending: impl FnOnce() -> bool,
) -> DatabaseTarget {
    *selected.get_or_init(|| {
        if benchmark_requested && benchmark_pending() {
            DatabaseTarget::Benchmark
        } else {
            DatabaseTarget::Vault
        }
    })
}

/// The database selected for this process, if one has been selected.
pub(crate) fn selected_database_target() -> Option<DatabaseTarget> {
    SELECTED_DATABASE.get().copied()
}

/// Opens the database a command names, after checking it is the one this process selected.
/// The URL is an assertion from the webview, never a choice: a mismatch fails instead of
/// reaching another database.
pub async fn connect_sqlite<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
) -> Result<sqlx::SqlitePool, String> {
    admit_database_target(
        selected_database_target(),
        DatabaseTarget::from_url(&db_url)?,
    )?;
    connect_database(app, db_url).await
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
    connect_active_vault(app).await.map(|active| active.pool)
}

/// Opens the active vault and names the vault its pool belongs to. The process vault lock is held
/// before a pool opens, so another Ganbaru process never shares the vault. Closing pools keeps the
/// lock, which only a vault switch, a replacement, or app exit releases.
pub(crate) async fn connect_active_vault<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<ActiveVault, String> {
    let config_dir = app
        .path()
        .app_config_dir()
        .map_err(|error| error.to_string())?;
    let registry = app.state::<DatabaseState>().inner().clone();
    let _connection_guard = VAULT_CONNECTION_GATE.read().await;
    resolved_vault::resolved_vault()
        .open(
            vault::vault_lock::process_vault_lock(),
            &registry,
            &config_dir,
        )
        .await
}

async fn connect_database<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
) -> Result<sqlx::SqlitePool, String> {
    if DatabaseTarget::from_url(&db_url)? == DatabaseTarget::Vault {
        return connect_vault(&app).await;
    }
    let _connection_guard = VAULT_CONNECTION_GATE.read().await;
    let path = resolve_sqlite_path(&app, &db_url)?;
    let registry = app.state::<DatabaseState>().inner().clone();
    drop(app);
    connect_read_write(&registry, path).await
}

/// Opens the vault database at `path` read-write. Before the first pool opens, an interrupted
/// reset or restore settles and a vault that held data but lost its database is refused; once the
/// first open migrated the database, the vault marker records that it holds data. A failed
/// record closes the pool, so the next open records it again.
async fn open_vault_read_write(
    registry: &DatabaseState,
    path: PathBuf,
) -> Result<sqlx::SqlitePool, String> {
    let opening = registry.access(&path).await.is_none();
    settle_vault_restore(registry, &path).await?;
    let pool = connect_read_write(registry, path.clone()).await?;
    if opening {
        let root = path
            .parent()
            .ok_or_else(|| "Ganbaru database has no vault folder".to_string())?;
        if let Err(error) = vault::record_vault_data(root, true) {
            return Err(match registry.close_path(&path).await {
                Ok(()) => error,
                Err(close) => format!("{error}; close the vault database: {close}"),
            });
        }
        #[cfg(mobile)]
        prune_receipts_in_background(&pool);
    }
    Ok(pool)
}

/// Prunes old command receipts once per vault open. Mobile has no hourly cleanup, and its process
/// rarely lives long enough to need one.
#[cfg(mobile)]
fn prune_receipts_in_background(pool: &sqlx::SqlitePool) {
    let pool = pool.clone();
    tauri::async_runtime::spawn(async move {
        let now = std::time::SystemTime::now();
        if let Err(error) = ganbaru_db::retention::prune_receipts(&pool, now).await {
            eprintln!("Receipt cleanup failed: {error}");
        }
    });
}

/// Opens `path` read-write in `registry`, converting placeholder keys on the first open.
async fn connect_read_write(
    registry: &DatabaseState,
    path: PathBuf,
) -> Result<sqlx::SqlitePool, String> {
    let opening = registry.access(&path).await.is_none();
    let pool = registry.connect_path(&path).await?;
    if opening {
        convert_sync_keys(&pool, &path).await?;
    }
    Ok(pool)
}

/// Runs the Projects, Calendar, Notes, and Chat conversion passes on a writable database the registry just opened, so placeholder
/// keys left by migrations are rewritten and Chat attachment files take their digest names before any command or sync
/// capture reads them. The passes are idempotent, so
/// a concurrent first open that runs them twice changes nothing the second time.
pub(crate) async fn convert_sync_keys(
    pool: &sqlx::SqlitePool,
    database_path: &Path,
) -> Result<(), String> {
    let vault_root = database_path
        .parent()
        .ok_or_else(|| format!("database {} has no folder", database_path.display()))?;
    ganbaru_projects::conversion::convert(pool, vault_root).await?;
    ganbaru_projects::conversion::assert_converted(pool).await?;
    ganbaru_calendar::conversion::convert(pool).await?;
    ganbaru_calendar::conversion::assert_converted(pool).await?;
    ganbaru_notes::sync_keys::convert(pool).await?;
    ganbaru_notes::sync_keys::assert_converted(pool).await?;
    ganbaru_chat::conversion::convert(pool).await?;
    ganbaru_chat::conversion::assert_converted(pool).await?;
    ganbaru_chat::attachment_files::convert(pool, vault_root).await?;
    ganbaru_chat::attachment_files::assert_converted(pool).await
}

/// Opens the active vault read-write for sync work.
pub(crate) async fn connect_active_vault_for_sync<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<sqlx::SqlitePool, String> {
    let config_dir = app
        .path()
        .app_config_dir()
        .map_err(|error| format!("find app config directory: {error}"))?;
    connect_vault_for_sync_in(app.state::<DatabaseState>().inner(), &config_dir).await
}

/// Opens the active vault of the app config directory `config_dir` read-write through
/// `registry`, as [`connect_active_vault_for_sync`] does for the app.
pub(crate) async fn connect_vault_for_sync_in(
    registry: &DatabaseState,
    config_dir: &Path,
) -> Result<sqlx::SqlitePool, String> {
    let _connection_guard = VAULT_CONNECTION_GATE.read().await;
    resolved_vault::resolved_vault()
        .open(
            vault::vault_lock::process_vault_lock(),
            registry,
            config_dir,
        )
        .await
        .map(|active| active.pool)
}

/// Settles an interrupted reset or rollback restore of the vault of `database_path` before its
/// first pool opens, so SQLite never creates an empty database where either moved the data out,
/// then refuses a vault whose marker records data while its database is missing or empty. A
/// reset or restore left pending refuses the open. An open pool means the vault already settled.
async fn settle_vault_restore(
    registry: &DatabaseState,
    database_path: &Path,
) -> Result<(), String> {
    if registry.access(database_path).await.is_some() {
        return Ok(());
    }
    let root = database_path
        .parent()
        .ok_or_else(|| "Ganbaru database has no vault folder".to_string())?;
    vault::database_rollback::recover_restore_or_refuse(root)?;
    vault::refuse_lost_database(root)
}

pub(crate) async fn close_all_sqlite_pools_for_restore<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<(), String> {
    app.state::<DatabaseState>().close_all().await
}

#[cfg(desktop)]
pub async fn close_sqlite_pool<R: Runtime>(app: &AppHandle<R>, db_url: &str) -> Result<(), String> {
    let path = resolve_sqlite_path(app, db_url)?;
    app.state::<DatabaseState>().close_path(path).await
}

#[cfg(desktop)]
pub async fn close_all_sqlite_pools<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    app.state::<DatabaseState>().close_all().await
}

#[cfg(test)]
mod tests {
    use super::{
        ALLOWED_SQLITE_FILES, DatabaseTarget, admit_database_target, select_database_target_in,
    };
    use std::sync::OnceLock;

    #[test]
    fn commands_reach_only_the_selected_database() {
        use DatabaseTarget::{Benchmark, Vault};
        assert!(admit_database_target(None, Vault).is_ok());
        assert!(admit_database_target(Some(Vault), Vault).is_ok());
        assert!(admit_database_target(Some(Benchmark), Benchmark).is_ok());
        assert!(admit_database_target(None, Benchmark).is_err());
        assert!(admit_database_target(Some(Vault), Benchmark).is_err());
        assert!(admit_database_target(Some(Benchmark), Vault).is_err());
    }

    #[test]
    fn database_urls_name_only_known_files() {
        assert_eq!(
            DatabaseTarget::from_url("sqlite:ganbaru.sqlite"),
            Ok(DatabaseTarget::Vault)
        );
        assert_eq!(
            DatabaseTarget::from_url("sqlite:benchmark.sqlite"),
            Ok(DatabaseTarget::Benchmark)
        );
        for url in [
            "sqlite:../ganbaru.sqlite",
            "sqlite:other.sqlite",
            "ganbaru.sqlite",
            "sqlite:",
        ] {
            assert!(DatabaseTarget::from_url(url).is_err(), "{url}");
        }
        for target in [DatabaseTarget::Vault, DatabaseTarget::Benchmark] {
            assert_eq!(DatabaseTarget::from_url(&target.url()), Ok(target));
        }
    }

    #[test]
    fn benchmark_is_selected_only_for_a_pending_relaunch() {
        let selected = OnceLock::new();
        assert_eq!(
            select_database_target_in(&selected, true, || false),
            DatabaseTarget::Vault
        );
        let selected = OnceLock::new();
        assert_eq!(
            select_database_target_in(&selected, false, || true),
            DatabaseTarget::Vault
        );
        let selected = OnceLock::new();
        assert_eq!(
            select_database_target_in(&selected, true, || true),
            DatabaseTarget::Benchmark
        );
    }

    #[test]
    fn the_first_database_selection_is_final() {
        let selected = OnceLock::new();
        assert_eq!(
            select_database_target_in(&selected, false, || true),
            DatabaseTarget::Vault
        );
        assert_eq!(
            select_database_target_in(&selected, true, || true),
            DatabaseTarget::Vault
        );
        let selected = OnceLock::new();
        assert_eq!(
            select_database_target_in(&selected, true, || true),
            DatabaseTarget::Benchmark
        );
        assert_eq!(
            select_database_target_in(&selected, false, || false),
            DatabaseTarget::Benchmark
        );
    }

    #[test]
    fn allowed_sqlite_files_are_plain_file_names() {
        for file_name in ALLOWED_SQLITE_FILES {
            assert!(!file_name.contains('/'));
            assert!(!file_name.contains('\\'));
            assert!(!file_name.contains(".."));
        }
    }
}
