mod access;
mod calendar;
mod chat;
mod chat_local_tables;
mod chat_timeline;
mod chat_work;
mod contacts;
mod core;
mod distractions;
mod helpers;
mod music;
mod notes;
mod notes_comments;
mod notes_databases;
mod notes_indexes;
mod pomodoro;
mod preferences;
mod project_fk_actions;
mod projects;
mod query_plans;
mod quick_notes;
mod retention;
mod schema_catalog;
mod sync;
mod sync_spaces;
mod themes;

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("database test runtime should initialize")
        .block_on(future)
}

#[test]
fn migration_set_identity_is_stable_and_nonempty() {
    let first = crate::migration_set_identity_material();
    assert!(!first.is_empty());
    assert_eq!(first, crate::migration_set_identity_material());
}

fn registry_test_directory(name: &str) -> std::path::PathBuf {
    let directory = std::env::temp_dir().join(format!(
        "ganbaru-db-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    directory
}

#[test]
fn pool_registry_concurrent_startup_returns_one_initialized_pool() {
    block_on(async {
        let directory = registry_test_directory("concurrent");
        let path = directory.join("ganbaru.sqlite");
        let registry = crate::DatabasePoolRegistry::default();
        let mut requests = tokio::task::JoinSet::new();
        for _ in 0..8 {
            let registry = registry.clone();
            let path = path.clone();
            requests.spawn(async move { registry.connect_path(path).await });
        }
        let mut pools = Vec::new();
        while let Some(result) = requests.join_next().await {
            let pool = result.unwrap().unwrap();
            crate::validate_current_schema(&pool).await.unwrap();
            pools.push(pool);
        }
        pools[0].close().await;
        assert!(pools.iter().all(sqlx::SqlitePool::is_closed));
        registry.close_all().await.unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    });
}

#[test]
fn pool_registry_close_waits_for_an_in_progress_open() {
    block_on(async {
        let directory = registry_test_directory("close-opening");
        let path = directory.join("ganbaru.sqlite");
        let registry = crate::DatabasePoolRegistry::default();
        // Poll open first so close must also retire a pool whose initialization is pending.
        let (opened, closed) = tokio::join!(
            biased;
            registry.connect_path(&path),
            registry.close_path(&path),
        );
        closed.unwrap();
        assert!(opened.unwrap().is_closed());
        let reopened = registry.connect_path(&path).await.unwrap();
        assert!(!reopened.is_closed());
        crate::validate_current_schema(&reopened).await.unwrap();
        registry.close_all().await.unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    });
}

#[test]
fn pool_registry_close_releases_a_connection_returned_during_close() {
    block_on(async {
        let directory = registry_test_directory("close-returning");
        let path = directory.join("ganbaru.sqlite");
        crate::test_support::write_migrated_database(&path)
            .await
            .unwrap();
        let registry = crate::DatabasePoolRegistry::default();
        let pool = registry.connect_path(&path).await.unwrap();
        drop(pool.acquire().await.unwrap());
        // Let the returning connection pass the pool's open check before close begins.
        tokio::task::yield_now().await;
        registry.close_path(&path).await.unwrap();
        assert_eq!(pool.size(), 0, "close must not leave a connection open");
        for suffix in ["-wal", "-shm"] {
            let sidecar = directory.join(format!("ganbaru.sqlite{suffix}"));
            assert!(!sidecar.exists(), "{} must be released", sidecar.display());
        }
        std::fs::remove_dir_all(directory).unwrap();
    });
}

#[test]
fn pool_registry_failed_initialization_can_be_retried() {
    block_on(async {
        let directory = registry_test_directory("retry-opening");
        let path = directory.join("ganbaru.sqlite");
        let options = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true);
        let seed = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .unwrap();
        // A schema without migration history fails initialization after connection succeeds.
        sqlx::query("CREATE TABLE projects (unexpected TEXT)")
            .execute(&seed)
            .await
            .unwrap();
        let registry = crate::DatabasePoolRegistry::default();
        assert!(
            registry
                .connect_path(&path)
                .await
                .unwrap_err()
                .contains("migration history")
        );
        sqlx::query("DROP TABLE projects")
            .execute(&seed)
            .await
            .unwrap();
        seed.close().await;
        let pool = registry.connect_path(&path).await.unwrap();
        crate::validate_current_schema(&pool).await.unwrap();
        registry.close_all().await.unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    });
}

#[test]
fn pool_registry_reuses_and_closes_authorized_path() {
    block_on(async {
        let directory = std::env::temp_dir().join(format!(
            "ganbaru-db-registry-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("ganbaru.sqlite");
        crate::test_support::write_migrated_database(&path)
            .await
            .unwrap();
        let registry = crate::DatabasePoolRegistry::default();

        let first = registry.connect_path(&path).await.unwrap();
        for (pragma, expected) in [
            ("synchronous", 2_i64),
            ("foreign_keys", 1),
            ("busy_timeout", 5_000),
        ] {
            let value: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("PRAGMA {pragma}")))
                .fetch_one(&first)
                .await
                .unwrap();
            assert_eq!(
                value, expected,
                "authoritative connection must configure {pragma}"
            );
        }
        let mode: String = sqlx::query_scalar("PRAGMA journal_mode")
            .fetch_one(&first)
            .await
            .unwrap();
        assert_eq!(mode, "wal");
        // Evict the connection to verify that pool replacement retains the durable options.
        first.acquire().await.unwrap().close().await.unwrap();
        let synchronous: i64 = sqlx::query_scalar("PRAGMA synchronous")
            .fetch_one(&first)
            .await
            .unwrap();
        assert_eq!(synchronous, 2);
        sqlx::query("CREATE TABLE registry_test (value TEXT NOT NULL)")
            .execute(&first)
            .await
            .unwrap();
        let second = registry.connect_path(&path).await.unwrap();
        let table_exists: i64 = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name = 'registry_test')",
        )
        .fetch_one(&second)
        .await
        .unwrap();
        assert_eq!(table_exists, 1);

        registry.close_path(&path).await.unwrap();
        assert!(first.is_closed());
        assert!(second.is_closed());
        registry.close_all().await.unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    });
}

#[test]
fn read_only_pool_rejects_writes_and_mode_reuse() {
    block_on(async {
        let directory = std::env::temp_dir().join(format!(
            "ganbaru-db-read-only-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("ganbaru.sqlite");
        crate::test_support::write_migrated_database(&path)
            .await
            .unwrap();
        let registry = crate::DatabasePoolRegistry::default();
        let writable = registry.connect_path(&path).await.unwrap();
        sqlx::query("CREATE TABLE access_test (value TEXT NOT NULL)")
            .execute(&writable)
            .await
            .unwrap();
        registry.close_all().await.unwrap();

        let read_only = registry.connect_path_read_only(&path).await.unwrap();
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM access_test")
            .fetch_one(&read_only)
            .await
            .unwrap();
        assert_eq!(count, 0);
        assert!(
            sqlx::query("INSERT INTO access_test (value) VALUES ('blocked')")
                .execute(&read_only)
                .await
                .is_err()
        );
        assert!(registry.connect_path(&path).await.is_err());

        registry.close_all().await.unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    });
}

#[test]
fn current_schema_validation_rejects_changed_migration_history() {
    block_on(async {
        let directory = std::env::temp_dir().join(format!(
            "ganbaru-db-schema-validation-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("ganbaru.sqlite");
        crate::test_support::write_migrated_database(&path)
            .await
            .unwrap();
        let registry = crate::DatabasePoolRegistry::default();
        let pool = registry.connect_path(&path).await.unwrap();
        crate::validate_current_schema(&pool).await.unwrap();

        sqlx::query(
            "UPDATE _sqlx_migrations SET checksum = X'00'
             WHERE version = (SELECT MAX(version) FROM _sqlx_migrations)",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert!(
            crate::validate_current_schema(&pool)
                .await
                .unwrap_err()
                .contains("incompatible")
        );

        registry.close_all().await.unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    });
}

#[test]
fn pool_registry_refuses_to_create_a_database_beside_its_orphaned_journal() {
    block_on(async {
        for journal in ["-wal", "-journal"] {
            let directory = registry_test_directory("orphaned-journal");
            let path = directory.join("ganbaru.sqlite");
            let orphan = directory.join(format!("ganbaru.sqlite{journal}"));
            std::fs::write(&orphan, b"committed pages").unwrap();
            let registry = crate::DatabasePoolRegistry::default();
            let error = registry.connect_path(&path).await.unwrap_err();
            assert!(error.contains("journal"), "{journal}: {error}");
            assert!(
                !path.exists(),
                "{journal}: no empty database may be created"
            );
            assert_eq!(std::fs::read(&orphan).unwrap(), b"committed pages");
            assert!(registry.access(&path).await.is_none());
            std::fs::remove_dir_all(directory).unwrap();
        }
    });
}

#[test]
fn pool_registry_creates_a_missing_database_beside_a_leftover_shared_memory_file() {
    block_on(async {
        let directory = registry_test_directory("leftover-shm");
        let path = directory.join("ganbaru.sqlite");
        std::fs::write(directory.join("ganbaru.sqlite-shm"), b"").unwrap();
        let registry = crate::DatabasePoolRegistry::default();
        let pool = registry.connect_path(&path).await.unwrap();
        crate::validate_current_schema(&pool).await.unwrap();
        registry.close_all().await.unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    });
}
