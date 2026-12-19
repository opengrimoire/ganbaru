use sqlx::{
    Row, SqliteConnection, SqlitePool,
    pool::PoolConnectionMetadata,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};
use std::{
    collections::{BTreeSet, HashMap},
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{Arc, LazyLock},
    time::Duration,
};
use tokio::sync::Mutex;

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// The migration chain a registry applies to the databases it opens.
#[derive(Clone, Copy)]
struct MigrationChain(&'static sqlx::migrate::Migrator);

impl Default for MigrationChain {
    fn default() -> Self {
        Self(&MIGRATOR)
    }
}
const WRITE_CONTENTION_TIMEOUT: Duration = Duration::from_secs(5);

/// Whether `error` means the database was busy for the whole wait: the pool's only connection
/// stayed taken past its acquire timeout, or another connection held a lock past the busy
/// timeout. The vault itself is fine, so the same read can succeed later.
pub fn is_busy(error: &sqlx::Error) -> bool {
    match error {
        sqlx::Error::PoolTimedOut => true,
        sqlx::Error::Database(database) => database
            .code()
            .and_then(|code| code.parse::<i32>().ok())
            // The low byte is the primary result code: SQLITE_BUSY or SQLITE_LOCKED.
            .is_some_and(|code| matches!(code & 0xff, 5 | 6)),
        _ => false,
    }
}

/// Native access mode applied when opening a vault database pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DatabaseAccessMode {
    /// Reads only, through a read-only connection.
    ReadOnly,
    /// Full write access with migrations applied at open.
    ReadWrite,
}

/// Future returned by a [`ConnectionHook`].
pub type ConnectionHookFuture<'c> = Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'c>>;

/// Setup that runs on every new writable connection.
///
/// Pools may recycle their connection, so per-connection state such as commit hooks belongs
/// here instead of in a one-time initialization.
pub type ConnectionHook =
    Arc<dyn for<'c> Fn(&'c mut SqliteConnection) -> ConnectionHookFuture<'c> + Send + Sync>;

/// Wraps a hook function, fixing the higher-ranked signature that closures cannot infer.
pub fn connection_hook<F>(hook: F) -> ConnectionHook
where
    F: for<'c> Fn(&'c mut SqliteConnection) -> ConnectionHookFuture<'c> + Send + Sync + 'static,
{
    Arc::new(hook)
}

/// Future returned by a [`MigratedHook`].
pub type MigratedHookFuture = Pin<Box<dyn Future<Output = Result<(), String>> + Send>>;

/// Settling work that runs on every read-write pool after its migrations, before the pool is
/// returned to any writer.
///
/// Work that SQL migrations cannot express, such as settling state a previous process left
/// behind, belongs here. The hook runs on every read-write open, so it must be idempotent and
/// cheap when there is nothing to settle. An error refuses the open.
pub type MigratedHook = Arc<dyn Fn(SqlitePool) -> MigratedHookFuture + Send + Sync>;

/// Setup that runs on a read-write open of an existing database whose migration history is a
/// strict prefix of the embedded chain, after its catalog validated and before any pending
/// migration runs. It receives the pool and the database path.
///
/// Keeping a copy of the database before it moves to a schema older builds cannot read belongs
/// here. An error refuses the open, so no migration runs without the setup.
pub type PendingMigrationsHook =
    Arc<dyn Fn(SqlitePool, PathBuf) -> MigratedHookFuture + Send + Sync>;

/// Error of a database whose migration history holds migrations this build does not embed
/// after every one it does, so a newer build wrote it.
pub const NEWER_DATABASE_ERROR: &str = "the database was written by a newer version of Ganbaru";

struct RegisteredPool {
    access: DatabaseAccessMode,
    pool: SqlitePool,
}

/// Shared registry for SQLite pools keyed by their authorized filesystem path.
///
/// Opening, initialization, and closing are serialized so concurrent first reads
/// cannot create competing pools or run the migration chain more than once.
#[derive(Clone, Default)]
pub struct DatabasePoolRegistry {
    pools: Arc<Mutex<HashMap<PathBuf, RegisteredPool>>>,
    hook: Arc<std::sync::RwLock<Option<ConnectionHook>>>,
    migrated_hook: Arc<std::sync::RwLock<Option<MigratedHook>>>,
    pending_hook: Arc<std::sync::RwLock<Option<PendingMigrationsHook>>>,
    chain: MigrationChain,
}

impl DatabasePoolRegistry {
    /// A registry that applies `chain` in place of the embedded migrations, so a test can open a
    /// database of the embedded chain as an outdated one.
    #[cfg(test)]
    fn with_chain(chain: &'static sqlx::migrate::Migrator) -> Self {
        Self {
            chain: MigrationChain(chain),
            ..Self::default()
        }
    }

    /// Sets the hook that later read-write opens of a database with pending migrations run
    /// before those migrations.
    pub fn set_pending_migrations_hook(&self, hook: Option<PendingMigrationsHook>) {
        let mut slot = self
            .pending_hook
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *slot = hook;
    }

    fn pending_migrations_hook(&self) -> Option<PendingMigrationsHook> {
        self.pending_hook
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Sets the hook that later read-write opens run after their migrations.
    pub fn set_migrated_hook(&self, hook: Option<MigratedHook>) {
        let mut slot = self
            .migrated_hook
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *slot = hook;
    }

    fn migrated_hook(&self) -> Option<MigratedHook> {
        self.migrated_hook
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Sets the hook that later writable connections run. Open pools keep their connections
    /// until they are closed.
    pub fn set_connection_hook(&self, hook: Option<ConnectionHook>) {
        let mut slot = self
            .hook
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *slot = hook;
    }

    fn connection_hook(&self) -> Option<ConnectionHook> {
        self.hook
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Connects to an authorized SQLite path or returns its existing pool.
    pub async fn connect_path(&self, path: impl AsRef<Path>) -> Result<SqlitePool, String> {
        self.connect_path_with_access(path, DatabaseAccessMode::ReadWrite)
            .await
            .map(|(pool, _)| pool)
    }

    /// Connects to an existing authorized SQLite path without write access.
    pub async fn connect_path_read_only(
        &self,
        path: impl AsRef<Path>,
    ) -> Result<SqlitePool, String> {
        self.connect_path_with_access(path, DatabaseAccessMode::ReadOnly)
            .await
            .map(|(pool, _)| pool)
    }

    /// Access mode of the open pool for a path.
    pub async fn access(&self, path: impl AsRef<Path>) -> Option<DatabaseAccessMode> {
        self.pools
            .lock()
            .await
            .get(path.as_ref())
            .map(|registered| registered.access)
    }

    /// The pool open with write access on a path, without opening one.
    pub async fn open_pool(&self, path: impl AsRef<Path>) -> Option<SqlitePool> {
        self.pools
            .lock()
            .await
            .get(path.as_ref())
            .filter(|registered| {
                registered.access == DatabaseAccessMode::ReadWrite && !registered.pool.is_closed()
            })
            .map(|registered| registered.pool.clone())
    }

    async fn connect_path_with_access(
        &self,
        path: impl AsRef<Path>,
        access: DatabaseAccessMode,
    ) -> Result<(SqlitePool, DatabaseAccessMode), String> {
        let path = path.as_ref().to_path_buf();
        let mut pools = self.pools.lock().await;
        if let Some(registered) = pools.get(&path) {
            if registered.access != access {
                return Err("database access changed; close the existing pool first".to_string());
            }
            return Ok((registered.pool.clone(), registered.access));
        }

        let pool = self.open(&path, access).await?;
        pools.insert(
            path,
            RegisteredPool {
                access,
                pool: pool.clone(),
            },
        );
        Ok((pool, access))
    }

    async fn open(&self, path: &Path, access: DatabaseAccessMode) -> Result<SqlitePool, String> {
        if access == DatabaseAccessMode::ReadWrite {
            refuse_orphaned_journal(path)?;
            restrict_database_files(path);
        }
        let mut options = hardened_options(
            SqliteConnectOptions::new()
                .filename(path)
                .foreign_keys(true)
                .busy_timeout(WRITE_CONTENTION_TIMEOUT),
        );
        options = match access {
            DatabaseAccessMode::ReadOnly => options.read_only(true),
            DatabaseAccessMode::ReadWrite => options
                .create_if_missing(true)
                .journal_mode(SqliteJournalMode::Wal)
                .synchronous(SqliteSynchronous::Full),
        };
        // The one connection is a file handle, not a network peer: it does not go stale, and
        // replacing it drops the page cache and reparses the schema. Releasing it still tests it,
        // so a connection that broke closes and the next acquire opens another.
        let mut pool_options = SqlitePoolOptions::new()
            .max_connections(1)
            .idle_timeout(None)
            .max_lifetime(None)
            .test_before_acquire(false);
        if access == DatabaseAccessMode::ReadWrite
            && let Some(hook) = self.connection_hook()
        {
            pool_options = pool_options.after_connect(
                move |conn: &mut SqliteConnection, _: PoolConnectionMetadata| {
                    let hook = hook.clone();
                    Box::pin(async move {
                        hook(conn)
                            .await
                            .map_err(|error| sqlx::Error::Configuration(error.into()))
                    })
                },
            );
        }
        let pool = pool_options
            .connect_with(options)
            .await
            .map_err(|error| format!("connect: {error}"))?;
        let initialization = async {
            match access {
                DatabaseAccessMode::ReadWrite => {
                    // An opened or imported vault folder can come from another device, so its
                    // catalog is checked before migration writes can reach its triggers.
                    let chain = self.chain.0;
                    let applied = validate_chain_catalog(chain, &pool).await?;
                    if applied > 0
                        && applied < up_migrations_of(chain).count()
                        && let Some(hook) = self.pending_migrations_hook()
                    {
                        hook(pool.clone(), path.to_path_buf()).await?;
                    }
                    run_chain(chain, &pool).await?;
                    if let Some(hook) = self.migrated_hook() {
                        hook(pool.clone()).await?;
                    }
                    sqlx::raw_sql("PRAGMA optimize")
                        .execute(&pool)
                        .await
                        .map_err(|error| format!("pragma optimize: {error}"))?;
                }
                DatabaseAccessMode::ReadOnly => {
                    sqlx::raw_sql("PRAGMA query_only = ON")
                        .execute(&pool)
                        .await
                        .map_err(|error| format!("enable query-only database access: {error}"))?;
                }
            }
            Ok::<(), String>(())
        }
        .await;
        if let Err(error) = initialization {
            return Err(match close_pool(&pool).await {
                Ok(()) => error,
                Err(close) => format!("{error}; {close}"),
            });
        }
        Ok(pool)
    }

    /// Closes and removes the pool registered for a filesystem path.
    pub async fn close_path(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let path = path.as_ref();
        let mut pools = self.pools.lock().await;
        let pool = pools.remove(path);
        if let Some(registered) = pool {
            close_pool(&registered.pool)
                .await
                .map_err(|error| format!("{error}: {}", path.display()))?;
        }
        Ok(())
    }

    /// Closes every pool currently held by the registry. Every pool is closed even when one
    /// fails, and the first failure is returned.
    pub async fn close_all(&self) -> Result<(), String> {
        let mut pools = self.pools.lock().await;
        let mut result = Ok(());
        for (path, registered) in std::mem::take(&mut *pools) {
            if let Err(error) = close_pool(&registered.pool).await
                && result.is_ok()
            {
                result = Err(format!("{error}: {}", path.display()));
            }
        }
        result
    }
}

/// Close passes allowed after the first one before a pool counts as still open.
const CLOSE_DRAIN_PASSES: usize = 2;

/// Closes a pool and returns once none of its connections holds the database open.
///
/// sqlx `Pool::close` can return while a connection that began returning to the pool before
/// the close sits idle. That connection would close later on its worker thread and checkpoint
/// the WAL after callers had already copied, moved, or replaced the database file. After a
/// completed close no connection can be checked out, so another pass closes the idle ones.
pub async fn close_pool(pool: &SqlitePool) -> Result<(), String> {
    pool.close().await;
    let mut passes = 0;
    while pool.size() > 0 {
        if passes == CLOSE_DRAIN_PASSES {
            return Err(format!(
                "close database pool: {} connections remain open",
                pool.size()
            ));
        }
        pool.close().await;
        passes += 1;
    }
    Ok(())
}

/// Applies the embedded Ganbaru migration chain to a SQLite pool.
///
/// A migration that rebuilds a referenced table turns foreign keys off for its own connection
/// and back on when it completes. The chain fails unless they are on afterwards, so a pool never
/// continues without enforcement.
pub async fn run_migrations(pool: &SqlitePool) -> Result<(), String> {
    run_chain(&MIGRATOR, pool).await
}

async fn run_chain(chain: &sqlx::migrate::Migrator, pool: &SqlitePool) -> Result<(), String> {
    chain
        .run(pool)
        .await
        .map_err(|error| format!("run database migrations: {error}"))?;
    let enforced: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
        .fetch_one(pool)
        .await
        .map_err(|error| format!("read foreign key enforcement: {error}"))?;
    if enforced != 1 {
        return Err("database migrations left foreign keys disabled".to_string());
    }
    Ok(())
}

/// Returns deterministic bytes identifying the complete embedded up-migration set.
///
/// Callers can hash this bounded material when negotiating database compatibility
/// without exposing migration contents over an external protocol.
pub fn migration_set_identity_material() -> Vec<u8> {
    let mut identity = Vec::new();
    for migration in MIGRATOR
        .iter()
        .filter(|migration| !migration.migration_type.is_down_migration())
    {
        identity.extend_from_slice(&migration.version.to_be_bytes());
        identity.extend_from_slice(&(migration.checksum.len() as u64).to_be_bytes());
        identity.extend_from_slice(migration.checksum.as_ref());
    }
    identity
}

/// Validates that a database has the complete embedded migration history and exactly the schema
/// that history produces.
pub async fn validate_current_schema(pool: &SqlitePool) -> Result<(), String> {
    let applied = validate_schema_catalog(pool).await?;
    if applied != up_migrations().count() {
        return Err("database schema does not match the current migration set".to_string());
    }
    Ok(())
}

/// Tables SQLite creates for query planner statistics. They hold no application data and appear
/// after `PRAGMA optimize`, so their presence never makes a catalog differ.
const SQLITE_STATISTICS_TABLES: [&str; 2] = ["sqlite_stat1", "sqlite_stat4"];

/// One `sqlite_schema` row as (type, name, table name, SQL text).
type SchemaObject = (String, String, String, Option<String>);
type SchemaCatalog = BTreeSet<SchemaObject>;

/// A migration chain, by its address, and the version of the last applied migration.
type ReferenceKey = (usize, i64);

fn reference_key(chain: &'static sqlx::migrate::Migrator, version: i64) -> ReferenceKey {
    (std::ptr::from_ref(chain).addr(), version)
}

/// Reference catalogs of the chains this process validated against.
static REFERENCE_CATALOGS: LazyLock<Mutex<HashMap<ReferenceKey, Arc<SchemaCatalog>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn up_migrations() -> impl Iterator<Item = &'static sqlx::migrate::Migration> {
    up_migrations_of(&MIGRATOR)
}

fn up_migrations_of(
    chain: &'static sqlx::migrate::Migrator,
) -> impl Iterator<Item = &'static sqlx::migrate::Migration> {
    chain
        .iter()
        .filter(|migration| !migration.migration_type.is_down_migration())
}

/// Validates an untrusted database catalog before any application query or integrity check.
///
/// The applied migration history must be a successful prefix of the embedded migration set,
/// `_sqlx_migrations` must be a table, and every table, index, trigger, and view must equal the
/// catalog that prefix produces on an empty database. Extra objects, such as a trigger that runs
/// attacker SQL on application writes or a tampered FTS5 shadow table, are rejected. An empty
/// database passes with no applied migrations.
///
/// Returns the number of applied migrations.
pub async fn validate_schema_catalog(pool: &SqlitePool) -> Result<usize, String> {
    validate_chain_catalog(&MIGRATOR, pool).await
}

/// Validates a catalog as [`validate_schema_catalog`] does, against `chain`.
async fn validate_chain_catalog(
    chain: &'static sqlx::migrate::Migrator,
    pool: &SqlitePool,
) -> Result<usize, String> {
    let catalog = read_schema_catalog(pool).await?;
    if catalog.is_empty() {
        return Ok(0);
    }
    let history = catalog
        .iter()
        .filter(|(_, name, _, _)| name == MIGRATIONS_TABLE)
        .collect::<Vec<_>>();
    if history.len() != 1 || history[0].0 != "table" {
        return Err("database migration history is not a table".to_string());
    }
    let applied = validate_migration_prefix(chain, pool).await?;
    let Some(last) = applied.last() else {
        return Err("database has a schema without migration history".to_string());
    };
    if catalog != *reference_catalog(chain, *last).await? {
        return Err("database schema differs from its migration history".to_string());
    }
    Ok(applied.len())
}

const MIGRATIONS_TABLE: &str = "_sqlx_migrations";

async fn read_schema_catalog<'e>(
    executor: impl sqlx::SqliteExecutor<'e>,
) -> Result<SchemaCatalog, String> {
    let rows = sqlx::query("SELECT type, name, tbl_name, sql FROM main.sqlite_schema")
        .fetch_all(executor)
        .await
        .map_err(|error| format!("read database schema: {error}"))?;
    let mut catalog = SchemaCatalog::new();
    for row in rows {
        let object: SchemaObject = (
            row.try_get("type")
                .map_err(|error| format!("read schema object type: {error}"))?,
            row.try_get("name")
                .map_err(|error| format!("read schema object name: {error}"))?,
            row.try_get("tbl_name")
                .map_err(|error| format!("read schema object table: {error}"))?,
            row.try_get("sql")
                .map_err(|error| format!("read schema object SQL: {error}"))?,
        );
        if object.0 == "table" && SQLITE_STATISTICS_TABLES.contains(&object.1.as_str()) {
            continue;
        }
        catalog.insert(object);
    }
    Ok(catalog)
}

/// Returns the applied migration versions after checking that they are a successful prefix of
/// the embedded migration set with matching checksums.
async fn validate_migration_prefix(
    chain: &'static sqlx::migrate::Migrator,
    pool: &SqlitePool,
) -> Result<Vec<i64>, String> {
    let rows =
        sqlx::query("SELECT version, checksum, success FROM _sqlx_migrations ORDER BY version ASC")
            .fetch_all(pool)
            .await
            .map_err(|error| format!("read database migration history: {error}"))?;
    let expected = up_migrations_of(chain).collect::<Vec<_>>();
    let mut versions = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let Some(migration) = expected.get(index) else {
            // Every embedded migration matched, so the rest came from a newer build.
            return Err(NEWER_DATABASE_ERROR.to_string());
        };
        let version: i64 = row
            .try_get("version")
            .map_err(|error| format!("read migration version: {error}"))?;
        let checksum: Vec<u8> = row
            .try_get("checksum")
            .map_err(|error| format!("read migration checksum: {error}"))?;
        let success: bool = row
            .try_get("success")
            .map_err(|error| format!("read migration status: {error}"))?;
        if version != migration.version || checksum != migration.checksum.as_ref() || !success {
            return Err("database migration history is incompatible".to_string());
        }
        versions.push(version);
    }
    Ok(versions)
}

/// Returns the version of the last embedded up migration.
fn latest_migration_version() -> Option<i64> {
    up_migrations().last().map(|migration| migration.version)
}

/// Returns the cached catalog of an empty database that `chain` migrated through `version`, or
/// computes it.
///
/// The catalog for the complete embedded chain comes from the committed snapshot when it was
/// built from exactly that chain; any other version runs the migrations on an empty database.
async fn reference_catalog(
    chain: &'static sqlx::migrate::Migrator,
    version: i64,
) -> Result<Arc<SchemaCatalog>, String> {
    let key = reference_key(chain, version);
    let mut catalogs = REFERENCE_CATALOGS.lock().await;
    if let Some(catalog) = catalogs.get(&key) {
        return Ok(catalog.clone());
    }
    let committed = (std::ptr::eq(chain, &MIGRATOR) && latest_migration_version() == Some(version))
        .then(schema_snapshot::committed_catalog)
        .flatten();
    let catalog = Arc::new(match committed {
        Some(catalog) => catalog,
        None => build_reference_catalog(chain, version).await?,
    });
    catalogs.insert(key, catalog.clone());
    Ok(catalog)
}

/// Runs the migrations of `chain` through `version` on an empty in-memory database and reads its
/// catalog.
async fn build_reference_catalog(
    chain: &sqlx::migrate::Migrator,
    version: i64,
) -> Result<SchemaCatalog, String> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(hardened_options(
            SqliteConnectOptions::new().in_memory(true),
        ))
        .await
        .map_err(|error| format!("open reference schema: {error}"))?;
    let built = async {
        chain
            .run_to(version, &pool)
            .await
            .map_err(|error| format!("build reference schema: {error}"))?;
        read_schema_catalog(&pool).await
    }
    .await;
    pool.close().await;
    built
}

/// Records the reference catalog of a database that every embedded migration built from empty,
/// so test fixtures that already built the schema do not build it again for validation.
#[cfg(any(test, feature = "test-support"))]
async fn remember_reference_catalog(conn: &mut SqliteConnection) -> Result<(), String> {
    let version = latest_migration_version().ok_or_else(|| "no embedded migrations".to_string())?;
    let catalog = Arc::new(read_schema_catalog(conn).await?);
    REFERENCE_CATALOGS
        .lock()
        .await
        .entry(reference_key(&MIGRATOR, version))
        .or_insert(catalog);
    Ok(())
}

/// Suffixes of the files SQLite keeps beside a database, which it creates with the
/// database file's permissions.
const DATABASE_FILE_SUFFIXES: [&str; 4] = ["", "-wal", "-shm", "-journal"];

/// Suffixes of the journal files that can hold committed pages the database file lacks.
const COMMITTED_JOURNAL_SUFFIXES: [&str; 2] = ["-wal", "-journal"];

/// Refuses a writable open that would create a database beside a journal it does not own.
///
/// A database moved away without its write-ahead log or rollback journal leaves committed pages
/// behind, and creating an empty database there would hide them behind a blank vault. Only the
/// shared-memory file, which SQLite rebuilds from the log, may remain beside a missing database.
fn refuse_orphaned_journal(path: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => return Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("inspect database file: {error}")),
    }
    for suffix in COMMITTED_JOURNAL_SUFFIXES {
        let mut journal = path.as_os_str().to_owned();
        journal.push(suffix);
        match std::fs::symlink_metadata(PathBuf::from(journal)) {
            Ok(_) => {
                return Err(format!(
                    "database file is missing beside its {suffix} journal; it was not recreated so its committed pages stay recoverable"
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("inspect database {suffix} journal: {error}")),
        }
    }
    Ok(())
}

/// Keeps a writable vault database and its journal files private to the current user.
///
/// A missing database is created owner-only so its journal files inherit that mode, and an
/// existing one loses group and other access. A vault on a file system without Unix
/// permissions, such as a FAT or exFAT drive, refuses the change; the vault still opens there
/// because its location is the user's choice, and the refusal is reported on standard error.
fn restrict_database_files(path: &Path) {
    match ganbaru_atomic_files::create_private_file(path) {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        // The connection reports any other creation failure with its open error.
        Err(_) => return,
    }
    for suffix in DATABASE_FILE_SUFFIXES {
        let mut file = path.as_os_str().to_owned();
        file.push(suffix);
        let file = PathBuf::from(file);
        match ganbaru_atomic_files::restrict_to_owner(&file) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => eprintln!(
                "could not make '{}' private to the current user: {error}",
                file.display()
            ),
        }
    }
}

/// Connection settings that limit what SQL stored in an untrusted schema can do: schema
/// functions and virtual tables must be innocuous, and page cells are bounds-checked as they are
/// read. Defensive mode is the bundled SQLite default through `SQLITE_DEFAULT_DEFENSIVE`.
fn hardened_options(options: SqliteConnectOptions) -> SqliteConnectOptions {
    options
        .pragma("trusted_schema", "OFF")
        .pragma("cell_size_check", "ON")
}

pub mod retention;
mod schema_snapshot;

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;

#[doc(hidden)]
pub mod __private {
    pub use sqlx;
}

/// Implements `sqlx::FromRow` by reading fields with their Rust names.
#[macro_export]
macro_rules! impl_sqlite_from_row {
    ($type:ty { $($field:ident),+ $(,)? }) => {
        impl<'r> $crate::__private::sqlx::FromRow<'r, $crate::__private::sqlx::sqlite::SqliteRow>
            for $type
        {
            fn from_row(
                row: &'r $crate::__private::sqlx::sqlite::SqliteRow,
            ) -> Result<Self, $crate::__private::sqlx::Error> {
                use $crate::__private::sqlx::Row as _;
                Ok(Self {
                    $($field: row.try_get(stringify!($field))?,)+
                })
            }
        }
    };
}

#[cfg(test)]
mod tests;
