//! Pool access modes and per-connection hooks.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use sqlx::SqlitePool;

use super::{block_on, registry_test_directory};
use crate::{
    ConnectionHook, DatabaseAccessMode, DatabasePoolRegistry, MigratedHook, PendingMigrationsHook,
    connection_hook,
};

/// A hook that counts the connections it set up.
fn counting_hook(calls: Arc<Mutex<usize>>) -> ConnectionHook {
    connection_hook(move |_conn| {
        let calls = calls.clone();
        Box::pin(async move {
            *calls.lock().unwrap() += 1;
            Ok(())
        })
    })
}

/// A migrated vault database written from the shared template.
async fn seeded_vault(directory: &Path) -> PathBuf {
    let path = directory.join("ganbaru.sqlite");
    crate::test_support::write_migrated_database(&path)
        .await
        .unwrap();
    path
}

async fn insert(pool: &SqlitePool, table: &str) -> Result<(), String> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT OR REPLACE INTO {table} (key, value) VALUES ('x', 'x')"
    )))
    .execute(pool)
    .await
    .map(|_| ())
    .map_err(|error| error.to_string())
}

#[test]
fn read_write_pools_run_the_hook_on_every_connection_and_read_only_pools_never_do() {
    block_on(async {
        let directory = registry_test_directory("hook-read-write");
        let path = seeded_vault(&directory).await;
        let calls = Arc::new(Mutex::new(0));
        let registry = DatabasePoolRegistry::default();
        registry.set_connection_hook(Some(counting_hook(calls.clone())));

        let pool = registry.connect_path(&path).await.unwrap();
        insert(&pool, "notes_link_facts_state").await.unwrap();
        assert_eq!(*calls.lock().unwrap(), 1);
        // A recycled connection runs the hook again.
        pool.acquire().await.unwrap().close().await.unwrap();
        insert(&pool, "notes_link_facts_state").await.unwrap();
        assert_eq!(*calls.lock().unwrap(), 2);
        registry.close_all().await.unwrap();

        let reader = registry.connect_path_read_only(&path).await.unwrap();
        assert_eq!(
            registry.access(&path).await,
            Some(DatabaseAccessMode::ReadOnly)
        );
        assert!(insert(&reader, "notes_link_facts_state").await.is_err());
        assert_eq!(*calls.lock().unwrap(), 2);

        registry.close_all().await.unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    });
}

#[test]
fn the_vault_connection_is_never_recycled_for_its_age() {
    block_on(async {
        let directory = registry_test_directory("connection-age");
        let path = seeded_vault(&directory).await;
        let registry = DatabasePoolRegistry::default();
        for access in [DatabaseAccessMode::ReadWrite, DatabaseAccessMode::ReadOnly] {
            let pool = match access {
                DatabaseAccessMode::ReadWrite => registry.connect_path(&path).await.unwrap(),
                DatabaseAccessMode::ReadOnly => {
                    registry.connect_path_read_only(&path).await.unwrap()
                }
            };
            // sqlx measures ages with the monotonic system clock, which a test cannot advance.
            // Without either limit it starts no task that closes connections.
            let options = pool.options();
            assert_eq!(options.get_max_connections(), 1);
            assert_eq!(options.get_idle_timeout(), None);
            assert_eq!(options.get_max_lifetime(), None);
            assert!(!options.get_test_before_acquire());
            registry.close_all().await.unwrap();
        }
        std::fs::remove_dir_all(directory).unwrap();
    });
}

#[test]
fn a_failed_statement_surfaces_and_leaves_the_connection_usable() {
    block_on(async {
        let directory = registry_test_directory("connection-error");
        let path = seeded_vault(&directory).await;
        let registry = DatabasePoolRegistry::default();
        let pool = registry.connect_path(&path).await.unwrap();

        assert!(insert(&pool, "missing_table").await.is_err());
        insert(&pool, "notes_link_facts_state").await.unwrap();
        registry.close_all().await.unwrap();
        // A closed pool reports an error instead of running on a dead handle.
        assert!(insert(&pool, "notes_link_facts_state").await.is_err());
        std::fs::remove_dir_all(directory).unwrap();
    });
}

#[test]
fn an_open_pool_refuses_a_request_for_different_access() {
    block_on(async {
        let directory = registry_test_directory("access-change");
        let path = seeded_vault(&directory).await;
        let registry = DatabasePoolRegistry::default();

        registry.connect_path(&path).await.unwrap();
        assert!(registry.connect_path_read_only(&path).await.is_err());
        registry.close_all().await.unwrap();

        registry.connect_path_read_only(&path).await.unwrap();
        assert!(registry.connect_path(&path).await.is_err());
        assert_eq!(
            registry.access(&path).await,
            Some(DatabaseAccessMode::ReadOnly)
        );

        registry.close_all().await.unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    });
}

#[cfg(unix)]
#[test]
fn writable_pools_keep_the_database_and_its_journal_files_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let sidecar = |path: &Path, suffix: &str| {
        let mut file = path.as_os_str().to_owned();
        file.push(suffix);
        PathBuf::from(file)
    };
    block_on(async {
        let directory = registry_test_directory("private-files");
        let path = directory.join("ganbaru.sqlite");
        let registry = DatabasePoolRegistry::default();
        let pool = registry.connect_path(&path).await.unwrap();
        insert(&pool, "notes_link_facts_state").await.unwrap();
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(&sidecar(&path, "-wal")), 0o600);
        assert_eq!(mode(&sidecar(&path, "-shm")), 0o600);
        registry.close_all().await.unwrap();

        let shared = std::fs::Permissions::from_mode(0o644);
        std::fs::set_permissions(&path, shared.clone()).unwrap();
        let journal = sidecar(&path, "-journal");
        std::fs::write(&journal, b"").unwrap();
        std::fs::set_permissions(&journal, shared.clone()).unwrap();
        registry.connect_path_read_only(&path).await.unwrap();
        assert_eq!(mode(&path), 0o644);
        registry.close_all().await.unwrap();
        std::fs::remove_file(&journal).unwrap();

        std::fs::set_permissions(&path, shared).unwrap();
        registry.connect_path(&path).await.unwrap();
        assert_eq!(mode(&path), 0o600);
        registry.close_all().await.unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    });
}

#[test]
fn migrated_hook_runs_after_migrations_on_read_write_opens_only() {
    block_on(async {
        let directory = registry_test_directory("migrated-hook");
        let path = seeded_vault(&directory).await;
        let migrated = Arc::new(Mutex::new(Vec::new()));
        let registry = DatabasePoolRegistry::default();
        let recorded = migrated.clone();
        let hook: MigratedHook = Arc::new(move |pool: SqlitePool| {
            let recorded = recorded.clone();
            Box::pin(async move {
                let migrations: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
                    .fetch_one(&pool)
                    .await
                    .map_err(|error| error.to_string())?;
                recorded.lock().unwrap().push(migrations);
                Ok(())
            })
        });
        registry.set_migrated_hook(Some(hook));

        registry.connect_path_read_only(&path).await.unwrap();
        registry.close_all().await.unwrap();
        assert!(migrated.lock().unwrap().is_empty());
        registry.connect_path(&path).await.unwrap();
        registry.connect_path(&path).await.unwrap();
        registry.close_all().await.unwrap();
        registry.connect_path(&path).await.unwrap();
        let expected = crate::MIGRATOR.iter().count() as i64;
        assert_eq!(*migrated.lock().unwrap(), vec![expected, expected]);

        registry.close_all().await.unwrap();
        registry.set_migrated_hook(Some(Arc::new(|_| {
            Box::pin(async { Err("conversion failed".to_string()) })
        })));
        assert!(
            registry
                .connect_path(&path)
                .await
                .unwrap_err()
                .contains("conversion failed")
        );
        assert_eq!(registry.access(&path).await, None);
        std::fs::remove_dir_all(directory).unwrap();
    });
}

/// A vault database migrated through every embedded migration but the last.
async fn outdated_vault(directory: &Path) -> PathBuf {
    let path = directory.join("ganbaru.sqlite");
    let migrations: Vec<i64> = crate::up_migrations()
        .map(|migration| migration.version)
        .collect();
    let before_last = migrations[migrations.len() - 2];
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&path)
                .create_if_missing(true)
                .foreign_keys(true),
        )
        .await
        .unwrap();
    crate::MIGRATOR.run_to(before_last, &pool).await.unwrap();
    pool.close().await;
    path
}

/// A hook that records how many migrations each database it saw had applied.
fn recording_pending_hook(seen: Arc<Mutex<Vec<(i64, PathBuf)>>>) -> PendingMigrationsHook {
    Arc::new(move |pool: SqlitePool, path: PathBuf| {
        let seen = seen.clone();
        Box::pin(async move {
            let applied: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
                .fetch_one(&pool)
                .await
                .map_err(|error| error.to_string())?;
            seen.lock().unwrap().push((applied, path));
            Ok(())
        })
    })
}

#[test]
fn pending_migrations_hook_runs_before_migrations_on_an_outdated_database_only() {
    block_on(async {
        let total = crate::up_migrations().count() as i64;
        let directory = registry_test_directory("pending-hook");
        let outdated = outdated_vault(&directory).await;
        let seen = Arc::new(Mutex::new(Vec::new()));
        let registry = DatabasePoolRegistry::default();
        registry.set_pending_migrations_hook(Some(recording_pending_hook(seen.clone())));

        registry.connect_path(&outdated).await.unwrap();
        registry.close_all().await.unwrap();
        assert_eq!(*seen.lock().unwrap(), vec![(total - 1, outdated.clone())]);
        // The database is current now, so a later open runs no hook.
        registry.connect_path(&outdated).await.unwrap();
        registry.close_all().await.unwrap();
        // A new database starts empty, so it has nothing worth keeping.
        let fresh = directory.join("fresh.sqlite");
        registry.connect_path(&fresh).await.unwrap();
        registry.close_all().await.unwrap();
        assert_eq!(seen.lock().unwrap().len(), 1);
        std::fs::remove_dir_all(directory).unwrap();
    });
}

#[test]
fn a_failed_pending_migrations_hook_refuses_the_open_before_any_migration() {
    block_on(async {
        let total = crate::up_migrations().count() as i64;
        let directory = registry_test_directory("pending-hook-fails");
        let outdated = outdated_vault(&directory).await;
        let registry = DatabasePoolRegistry::default();
        registry.set_pending_migrations_hook(Some(Arc::new(|_, _| {
            Box::pin(async { Err("keep copy failed".to_string()) })
        })));

        let error = registry.connect_path(&outdated).await.unwrap_err();
        assert!(error.contains("keep copy failed"), "{error}");
        assert_eq!(registry.access(&outdated).await, None);
        registry.set_pending_migrations_hook(None);
        let seen = Arc::new(Mutex::new(Vec::new()));
        registry.set_pending_migrations_hook(Some(recording_pending_hook(seen.clone())));
        registry.connect_path(&outdated).await.unwrap();
        registry.close_all().await.unwrap();
        assert_eq!(*seen.lock().unwrap(), vec![(total - 1, outdated)]);
        std::fs::remove_dir_all(directory).unwrap();
    });
}

#[test]
fn a_database_from_a_newer_build_is_refused_as_newer() {
    block_on(async {
        let directory = registry_test_directory("newer-database");
        let path = seeded_vault(&directory).await;
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(&path))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
             SELECT MAX(version) + 1, 'later', 1, X'00', 0 FROM _sqlx_migrations",
        )
        .execute(&pool)
        .await
        .unwrap();
        pool.close().await;

        let registry = DatabasePoolRegistry::default();
        let error = registry.connect_path(&path).await.unwrap_err();
        assert_eq!(error, crate::NEWER_DATABASE_ERROR);
        let error = registry.connect_path_read_only(&path).await;
        assert!(error.is_ok(), "a read-only open checks no history");
        registry.close_all().await.unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    });
}

#[test]
fn a_taken_connection_and_a_held_lock_read_as_busy_and_a_missing_table_does_not() {
    block_on(async {
        let directory = registry_test_directory("busy");
        let path = directory.join("busy.sqlite");
        let options = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true)
            .busy_timeout(std::time::Duration::ZERO);
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .acquire_timeout(std::time::Duration::from_millis(20))
            .connect_with(options.clone())
            .await
            .unwrap();
        sqlx::query("CREATE TABLE t (x INTEGER)")
            .execute(&pool)
            .await
            .unwrap();

        let taken = pool.acquire().await.unwrap();
        let timed_out = sqlx::query("SELECT 1").execute(&pool).await.unwrap_err();
        assert!(crate::is_busy(&timed_out), "{timed_out}");
        drop(taken);

        let other = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .unwrap();
        let mut writer = other.acquire().await.unwrap();
        sqlx::query("BEGIN IMMEDIATE")
            .execute(&mut *writer)
            .await
            .unwrap();
        let locked = sqlx::query("INSERT INTO t VALUES (1)")
            .execute(&pool)
            .await
            .unwrap_err();
        assert!(crate::is_busy(&locked), "{locked}");
        sqlx::query("ROLLBACK").execute(&mut *writer).await.unwrap();
        drop(writer);

        let missing = sqlx::query("SELECT * FROM absent")
            .execute(&pool)
            .await
            .unwrap_err();
        assert!(!crate::is_busy(&missing), "{missing}");
        pool.close().await;
        other.close().await;
        std::fs::remove_dir_all(directory).unwrap();
    });
}
