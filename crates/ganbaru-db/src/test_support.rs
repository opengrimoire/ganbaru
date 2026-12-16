//! Test fixtures that copy a migrated template instead of applying the schema per test.
//!
//! Most tests across the workspace open their own database. Applying the schema costs a
//! noticeable fraction of a second in a debug build, while loading a copy of a serialized
//! database costs a small fraction of that, so each test process applies the schema once and
//! copies the result.

use crate::MIGRATOR;
use sqlx::sqlite::SqliteOwnedBuf;
use sqlx::{Connection, SqliteConnection, SqlitePool};
use std::path::Path;
use tokio::sync::OnceCell;

pub mod plan_guard;

/// Serialized in-memory database with every embedded migration applied.
static MIGRATED_TEMPLATE: OnceCell<Vec<u8>> = OnceCell::const_new();

/// Returns the process-wide template, building it on first use.
///
/// The template is built on a standalone connection, which spawns no tasks on the caller's
/// runtime, so tests on separate per-test runtimes can share it. Building records the reference
/// catalog that schema validation compares against. Concurrent callers wait for one build.
async fn migrated_template() -> Result<&'static [u8], String> {
    MIGRATED_TEMPLATE
        .get_or_try_init(build_migrated_template)
        .await
        .map(Vec::as_slice)
}

async fn build_migrated_template() -> Result<Vec<u8>, String> {
    let mut conn = SqliteConnection::connect("sqlite::memory:")
        .await
        .map_err(|error| format!("connect template database: {error}"))?;
    MIGRATOR
        .run(&mut conn)
        .await
        .map_err(|error| format!("run template database migrations: {error}"))?;
    crate::remember_reference_catalog(&mut conn).await?;
    let bytes = conn
        .serialize(None)
        .await
        .map_err(|error| format!("serialize template database: {error}"))?
        .to_vec();
    conn.close()
        .await
        .map_err(|error| format!("close template database: {error}"))?;
    Ok(bytes)
}

/// Replaces the database of a single-connection in-memory pool with a copy of the migrated
/// template.
///
/// The result matches running [`crate::run_migrations`] on an empty database, including the
/// SQLx migration history. Connection settings such as `PRAGMA foreign_keys` are kept, so call
/// this after connecting and setting pragmas, in place of running the migrations.
///
/// # Errors
///
/// Returns an error when the pool may open more than one connection or holds a file-backed
/// database, since another connection would not see the copy and a file would be overwritten.
pub async fn apply_migrated_template(pool: &SqlitePool) -> Result<(), String> {
    if pool.options().get_max_connections() != 1 {
        return Err("migrated template requires a pool with one connection".to_string());
    }
    let template = migrated_template().await?;
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| format!("acquire template target: {error}"))?;
    let main_file: String =
        sqlx::query_scalar("SELECT file FROM pragma_database_list WHERE name = 'main'")
            .fetch_one(&mut *conn)
            .await
            .map_err(|error| format!("read template target location: {error}"))?;
    if !main_file.is_empty() {
        return Err("migrated template requires an in-memory database".to_string());
    }
    let buffer = SqliteOwnedBuf::try_from(template)
        .map_err(|error| format!("copy template database: {error}"))?;
    conn.deserialize(None, buffer, false)
        .await
        .map_err(|error| format!("load template database: {error}"))
}

/// Public key of the local person that test vaults use, as base64url text.
pub const TEST_LOCAL_PERSON_PUBLIC_KEY: &str = "BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc";

/// The Chat participant id derived from [`TEST_LOCAL_PERSON_PUBLIC_KEY`].
pub const TEST_LOCAL_PARTICIPANT_ID: &str = "person:S7Bvjk46dxXSAdVz0KpCN2LlXavWGiwC";

/// Gives a migrated test vault the local person: the identity row and the Chat participant that
/// Chat creates for it, under [`TEST_LOCAL_PARTICIPANT_ID`]. Running it again changes nothing.
///
/// # Errors
///
/// Returns an error when either row cannot be written.
pub async fn seed_test_local_person(pool: &SqlitePool) -> Result<(), String> {
    sqlx::query(
        "INSERT OR IGNORE INTO contacts_local_identity (singleton, public_key, created_at)
         VALUES (1, ?, '2026-10-23T08:00:00.000Z')",
    )
    .bind(TEST_LOCAL_PERSON_PUBLIC_KEY)
    .execute(pool)
    .await
    .map_err(|error| format!("seed test person identity: {error}"))?;
    sqlx::query(
        "INSERT OR IGNORE INTO chat_participants
            (id, participant_kind, display_name, avatar_schema_version, avatar_data, revision,
             archived_at, created_at, updated_at)
         VALUES (?, 'local_user', 'You', 1, '{\"kind\":\"initials\"}', 1, NULL,
                 '2026-10-23T08:00:00.000Z', '2026-10-23T08:00:00.000Z')",
    )
    .bind(TEST_LOCAL_PARTICIPANT_ID)
    .execute(pool)
    .await
    .map_err(|error| format!("seed test local participant: {error}"))?;
    Ok(())
}

/// SQL that creates an ungrouped project in the shape the app gives a new one, without priorities.
///
/// The project `id` gets the section `section-{id}`, the statuses `status-{id}-todo` and `status-{id}-done`, the four
/// default views, its managed working folder `working-folder:{id}`, and that folder's Chat execution environment.
/// Neither `id` nor `name` may hold a quote.
pub fn test_project_sql(id: &str, name: &str) -> String {
    let at = "'2026-10-23T08:00:00.000Z'";
    let folder = format!("working-folder:{id}");
    let folder_key = name.to_lowercase();
    format!(
        "INSERT INTO projects (id, name, created_at, updated_at)
         VALUES ('{id}', '{name}', {at}, {at});
         INSERT INTO collab_placements (id, group_id, order_key, created_at, updated_at)
         VALUES ('{id}', NULL, 'c000', {at}, {at});
         INSERT INTO project_sections (id, project_id, name, order_key, created_at, updated_at)
         VALUES ('section-{id}', '{id}', 'General', 'c000', {at}, {at});
         INSERT INTO project_statuses
            (id, project_id, name, category, terminal, order_key, created_at, updated_at)
         VALUES ('status-{id}-todo', '{id}', 'To do', 'not_started', 0, 'c000', {at}, {at}),
                ('status-{id}-done', '{id}', 'Done', 'done', 1, 'c001', {at}, {at});
         INSERT INTO project_views (id, project_id, view_type, order_key, created_at, updated_at)
         VALUES ('view-{id}-dashboard', '{id}', 'dashboard', 'c000', {at}, {at}),
                ('view-{id}-list', '{id}', 'list', 'c001', {at}, {at}),
                ('view-{id}-notes', '{id}', 'notes', 'c002', {at}, {at}),
                ('view-{id}-chat', '{id}', 'chat', 'c003', {at}, {at});
         INSERT INTO project_working_folders
            (id, project_id, display_name, kind, managed_relative_path, sort_order, created_at,
             updated_at)
         VALUES ('{folder}', '{id}', '{name}', 'managed', 'projects/{name}', 0, {at}, {at});
         INSERT INTO project_managed_folder_locations (working_folder_id, folder_name, folder_key)
         VALUES ('{folder}', '{name}', '{folder_key}');
         INSERT INTO project_primary_working_folders
            (project_id, working_folder_id, revision, created_at, updated_at)
         VALUES ('{id}', '{folder}', 1, {at}, {at});
         INSERT INTO chat_execution_environments
            (id, working_folder_id, kind, display_name, lifecycle_state, created_at, updated_at)
         VALUES ('current-folder:{folder}', '{folder}', 'current_folder', '{name}',
                 'available', {at}, {at});"
    )
}

/// Creates the project of [`test_project_sql`].
///
/// # Errors
///
/// Returns an error when a row cannot be written, for example because the project exists.
pub async fn insert_test_project(pool: &SqlitePool, id: &str, name: &str) -> Result<(), String> {
    sqlx::raw_sql(sqlx::AssertSqlSafe(test_project_sql(id, name)))
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(|error| format!("insert test project {id}: {error}"))
}

/// Writes a copy of the migrated template to the database file at `path`, so opening it
/// through [`crate::DatabasePoolRegistry`] validates the schema and applies no migrations.
///
/// The file is created when missing. An existing empty file, such as the one a new vault
/// skeleton holds, is filled in place and keeps its permissions. The file uses the rollback
/// journal until a connection switches it to WAL, as a registry pool does on open.
///
/// # Errors
///
/// Returns an error when a non-empty file already exists at `path` or the file cannot be
/// written.
pub async fn write_migrated_database(path: impl AsRef<Path>) -> Result<(), String> {
    write_new_database(path.as_ref(), migrated_template().await?)
}

/// Writes a database holding the embedded migrations through `version` to `path`, as an install that
/// stopped updating there has it. The file rules of [`write_migrated_database`] apply.
///
/// # Errors
///
/// Returns an error when no embedded migration has `version`, when a non-empty file already exists at
/// `path`, or when the file cannot be written.
pub async fn write_database_migrated_to(
    path: impl AsRef<Path>,
    version: i64,
) -> Result<(), String> {
    if !MIGRATOR.version_exists(version) {
        return Err(format!("no embedded migration has version {version}"));
    }
    let mut conn = SqliteConnection::connect("sqlite::memory:")
        .await
        .map_err(|error| format!("connect older database: {error}"))?;
    MIGRATOR
        .run_to(version, &mut conn)
        .await
        .map_err(|error| format!("run older database migrations: {error}"))?;
    let bytes = conn
        .serialize(None)
        .await
        .map_err(|error| format!("serialize older database: {error}"))?
        .to_vec();
    conn.close()
        .await
        .map_err(|error| format!("close older database: {error}"))?;
    write_new_database(path.as_ref(), &bytes)
}

/// Writes `bytes` to `path`, which must be missing or an empty file.
fn write_new_database(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|error| format!("open migrated database {}: {error}", path.display()))?;
    let length = file
        .metadata()
        .map_err(|error| format!("inspect migrated database {}: {error}", path.display()))?
        .len();
    if length != 0 {
        return Err(format!(
            "refusing to overwrite the non-empty database {}",
            path.display()
        ));
    }
    std::io::Write::write_all(&mut file, bytes)
        .map_err(|error| format!("write migrated database {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::{apply_migrated_template, write_database_migrated_to, write_migrated_database};
    use crate::{MIGRATOR, validate_current_schema, validate_schema_catalog};
    use sqlx::SqlitePool;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("create template test runtime")
            .block_on(future)
    }

    async fn template_pool() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        apply_migrated_template(&pool).await.unwrap();
        pool
    }

    async fn event_count(pool: &SqlitePool) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM calendar_events")
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[test]
    fn template_copy_has_the_complete_migration_history() {
        block_on(async {
            let pool = template_pool().await;
            validate_current_schema(&pool).await.unwrap();
        });
    }

    #[test]
    fn template_copy_enforces_foreign_keys() {
        block_on(async {
            let pool = template_pool().await;
            let enabled: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(enabled, 1);
            let orphan = sqlx::query(
                "INSERT INTO pomodoro_runs
                    (id, event_id, original_event_id, event_date, planned_start, planned_end,
                     started_at, rhythm_kind, rhythm_source, preset_key, last_heartbeat,
                     start_trigger)
                 VALUES ('run-1', 'missing-event', 'missing-event', '2026-05-23',
                         '2026-05-23T09:00:00Z', '2026-05-23T10:00:00Z',
                         '2026-05-23T09:00:00Z', 'count', 'preset', 'adaptive',
                         '2026-05-23T09:00:00Z', 'manual')",
            )
            .execute(&pool)
            .await
            .unwrap_err();
            assert!(
                orphan.to_string().contains("FOREIGN KEY constraint failed"),
                "{orphan}"
            );
        });
    }

    #[test]
    fn template_copies_are_independent() {
        block_on(async {
            let first = template_pool().await;
            let second = template_pool().await;
            sqlx::query(
                "INSERT INTO calendar_events (id, title, start_time, end_time)
                 VALUES ('event-1', 'Focus block', '2026-05-23T09:00:00Z',
                         '2026-05-23T10:00:00Z')",
            )
            .execute(&first)
            .await
            .unwrap();
            assert_eq!(event_count(&first).await, 1);
            assert_eq!(event_count(&second).await, 0);
            assert_eq!(event_count(&template_pool().await).await, 0);
        });
    }

    #[test]
    fn template_refuses_pools_it_cannot_fully_replace() {
        block_on(async {
            let shared = SqlitePoolOptions::new()
                .max_connections(2)
                .connect("sqlite::memory:")
                .await
                .unwrap();
            assert!(apply_migrated_template(&shared).await.is_err());

            let directory = std::env::temp_dir().join(format!(
                "ganbaru-db-template-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir(&directory).unwrap();
            let file = SqlitePoolOptions::new()
                .max_connections(1)
                .connect_with(
                    SqliteConnectOptions::new()
                        .filename(directory.join("vault.sqlite"))
                        .create_if_missing(true),
                )
                .await
                .unwrap();
            let refused = apply_migrated_template(&file).await;
            file.close().await;
            std::fs::remove_dir_all(&directory).unwrap();
            assert!(refused.is_err());
        });
    }

    #[test]
    fn written_database_opens_through_the_registry_without_migrating() {
        block_on(async {
            let directory = std::env::temp_dir().join(format!(
                "ganbaru-db-written-template-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir(&directory).unwrap();
            let path = directory.join("ganbaru.sqlite");
            write_migrated_database(&path).await.unwrap();
            assert!(write_migrated_database(&path).await.is_err());

            let registry = crate::DatabasePoolRegistry::default();
            let pool = registry.connect_path(&path).await.unwrap();
            validate_current_schema(&pool).await.unwrap();
            let mode: String = sqlx::query_scalar("PRAGMA journal_mode")
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(mode, "wal");
            registry.close_all().await.unwrap();
            std::fs::remove_dir_all(&directory).unwrap();
        });
    }

    #[test]
    fn an_older_database_stops_at_its_version_and_migrates_to_the_current_schema() {
        block_on(async {
            let directory = std::env::temp_dir().join(format!(
                "ganbaru-db-older-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir(&directory).unwrap();
            let path = directory.join("ganbaru.sqlite");
            let versions: Vec<i64> = MIGRATOR.iter().map(|migration| migration.version).collect();
            let older = versions.len() - 2;
            assert!(write_database_migrated_to(&path, 1).await.is_err());
            write_database_migrated_to(&path, versions[older - 1])
                .await
                .unwrap();

            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect_with(SqliteConnectOptions::new().filename(&path))
                .await
                .unwrap();
            assert_eq!(validate_schema_catalog(&pool).await.unwrap(), older);
            crate::run_migrations(&pool).await.unwrap();
            validate_current_schema(&pool).await.unwrap();
            pool.close().await;
            std::fs::remove_dir_all(&directory).unwrap();
        });
    }
}
