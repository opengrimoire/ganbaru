//! The cache of built `y1` and `y4` vaults under `<target>/seeded-vaults/`.
//!
//! An entry is one folder named by [`SeedOptions::cache_key`]: the database, and for a paired build
//! its device folder. Every database carries its own migration history, which is the record of the
//! migration set an entry was built with.
//!
//! An entry that matches on everything but the migration set is upgraded instead of seeded again
//! when its history is a prefix of the embedded migrations: the new entry is a copy with the missing
//! migrations applied, which is what an existing install holds after an update. A history with a
//! changed or missing migration is never upgraded, and neither is an entry of another seeder
//! version, anchor, or seed.
//!
//! The upgrade runs no `ANALYZE` and no `PRAGMA optimize`, like the builders.

use super::{
    DATABASE_FILE, DEVICE_DIR, SeedOptions, SeedShape, build_seeded_database, copy_tree,
    finish_seeding_pool, normalize_capture_stamps, pair_seeded_database, seeding_pool,
    sync_history, unique_temp_dir_in,
};
use sha2::{Digest, Sha256};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::path::{Path, PathBuf};

/// The cache folder for `options`, built when missing. One build runs at a time per process; a
/// build in another process lands through a rename, so a reader never sees a partial entry.
pub(super) async fn cached_entry(options: SeedOptions) -> Result<PathBuf, String> {
    static BUILDS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _building = BUILDS.lock().await;
    let cache = cache_dir()?;
    std::fs::create_dir_all(&cache).map_err(|e| format!("create {}: {e}", cache.display()))?;
    if let Some(entry) = current_entry(&cache, options).await? {
        return Ok(entry);
    }
    let standalone = SeedOptions {
        shape: SeedShape::Standalone,
        ..options
    };
    let rows = match current_entry(&cache, standalone).await? {
        Some(entry) => entry,
        None => {
            let staging = staging_folder(&cache, standalone)?;
            let built = build_seeded_database(&staging.join(DATABASE_FILE), None, standalone).await;
            store_entry(&cache, &staging, standalone, built.map(|_| ()))?
        }
    };
    if options.shape == SeedShape::Standalone {
        return Ok(rows);
    }
    // The paired history starts from the same rows, so it starts from the standalone entry.
    let staging = staging_folder(&cache, options)?;
    let built = pair_seeded_database(&rows.join(DATABASE_FILE), &staging, options).await;
    store_entry(&cache, &staging, options, built)
}

/// The entry of `options` in `cache`, upgraded from an entry of an older migration set when there
/// is one, or `None` when it has to be built. Stale entries of its slot are removed last, so a
/// failed upgrade keeps its source.
pub(super) async fn current_entry(
    cache: &Path,
    options: SeedOptions,
) -> Result<Option<PathBuf>, String> {
    let entry = cache.join(options.cache_key());
    let others = other_entries(cache, options).await?;
    if !entry.join(DATABASE_FILE).is_file() {
        let source = others
            .iter()
            .filter_map(|other| match other.history {
                // The longest history needs the fewest migrations.
                History::Older(applied) => Some((applied, &other.path)),
                History::Newer | History::Unrelated => None,
            })
            .max();
        if let Some((_, source)) = source {
            let staging = staging_folder(cache, options)?;
            let upgraded = upgrade_entry(source, &staging, options).await;
            store_entry(cache, &staging, options, upgraded)?;
        }
    }
    for other in others {
        if other.history != History::Newer {
            remove_entry(&other.path)?;
        }
    }
    Ok(entry.join(DATABASE_FILE).is_file().then_some(entry))
}

/// An entry in the slot of some options, under another key than theirs.
struct OtherEntry {
    path: PathBuf,
    history: History,
}

/// How the migrations an entry was built with relate to the embedded ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum History {
    /// The first migrations of the embedded set, this many of them.
    Older(usize),
    /// Every embedded migration and more: a later build wrote the entry and still reads it.
    Newer,
    /// Another seeder version, anchor, or seed, or a migration that changed or disappeared.
    Unrelated,
}

/// Lists the entries of the slot of `options` in `cache`, apart from the current one.
async fn other_entries(cache: &Path, options: SeedOptions) -> Result<Vec<OtherEntry>, String> {
    let key = options.cache_key();
    let current = format!("{}-", options.build_key());
    let slot = options.cache_prefix();
    let entries = std::fs::read_dir(cache).map_err(|e| format!("read {}: {e}", cache.display()))?;
    let mut others = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("read {}: {e}", cache.display()))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == key || !name.starts_with(&format!("{slot}-")) {
            continue;
        }
        let path = entry.path();
        let history = if name.starts_with(&current) {
            entry_history(&path, options).await
        } else {
            History::Unrelated
        };
        others.push(OtherEntry { path, history });
    }
    Ok(others)
}

/// Compares the migration history of every database of `entry` with the embedded migrations. An
/// entry whose databases disagree, or that lacks one, is unrelated.
async fn entry_history(entry: &Path, options: SeedOptions) -> History {
    let mut common = None;
    for database in databases(entry, options) {
        let history = database_history(&database).await;
        if *common.get_or_insert(history) != history {
            return History::Unrelated;
        }
    }
    common.unwrap_or(History::Unrelated)
}

/// Reads the history of one cached database without writing to it or its folder.
async fn database_history(database: &Path) -> History {
    let options = SqliteConnectOptions::new()
        .filename(database)
        .read_only(true)
        .immutable(true);
    let Ok(pool) = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
    else {
        return History::Unrelated;
    };
    let applied = ganbaru_db::validate_schema_catalog(&pool).await;
    pool.close().await;
    match applied {
        Ok(applied) if applied > 0 => History::Older(applied),
        Err(error) if error == ganbaru_db::NEWER_DATABASE_ERROR => History::Newer,
        Ok(_) | Err(_) => History::Unrelated,
    }
}

/// The database files an entry of `options` holds.
fn databases(entry: &Path, options: SeedOptions) -> Vec<PathBuf> {
    let mut databases = vec![entry.join(DATABASE_FILE)];
    if options.shape == SeedShape::Paired {
        databases.push(
            entry
                .join(DEVICE_DIR)
                .join(sync_history::HUB_DIR)
                .join(DATABASE_FILE),
        );
    }
    databases
}

/// Copies the entry at `source` into `folder` and applies the missing migrations to its databases.
async fn upgrade_entry(source: &Path, folder: &Path, options: SeedOptions) -> Result<(), String> {
    copy_tree(source, folder)?;
    for database in databases(folder, options) {
        let pool = seeding_pool(&database).await?;
        let migrated = async {
            ganbaru_db::run_migrations(&pool).await?;
            ganbaru_db::validate_current_schema(&pool).await?;
            // A migration that writes synced rows captures them with the current time.
            normalize_capture_stamps(&pool, options).await
        }
        .await;
        let finished = finish_seeding_pool(&pool).await;
        pool.close().await;
        migrated.map_err(|e| format!("upgrade seeded vault {}: {e}", source.display()))?;
        finished?;
    }
    Ok(())
}

/// A new folder in `cache` to build `options` in.
fn staging_folder(cache: &Path, options: SeedOptions) -> Result<PathBuf, String> {
    unique_temp_dir_in(cache, &format!(".building-{}", options.cache_key()))
}

/// Moves the `built` folder `staging` into its place in `cache`, or removes it when the build
/// failed or another process stored the entry first.
fn store_entry(
    cache: &Path,
    staging: &Path,
    options: SeedOptions,
    built: Result<(), String>,
) -> Result<PathBuf, String> {
    let entry = cache.join(options.cache_key());
    if let Err(error) = built {
        let _ = std::fs::remove_dir_all(staging);
        return Err(error);
    }
    match std::fs::rename(staging, &entry) {
        Ok(()) => Ok(entry),
        Err(_) if entry.join(DATABASE_FILE).is_file() => {
            let _ = std::fs::remove_dir_all(staging);
            Ok(entry)
        }
        Err(error) => Err(format!("store seeded vault {}: {error}", entry.display())),
    }
}

/// Deletes the stale entry at `path`. Another process may delete it at the same time.
fn remove_entry(path: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(format!(
            "remove stale seeded vault {}: {error}",
            path.display()
        )),
        Ok(()) | Err(_) => Ok(()),
    }
}

/// `<target>/seeded-vaults`: the Cargo target directory from `CARGO_TARGET_DIR`, or the one
/// that holds the running test binary (`<target>/<profile>/deps/<binary>`). A test binary copied
/// elsewhere needs the variable to find the same cache.
fn cache_dir() -> Result<PathBuf, String> {
    if let Some(target) = std::env::var_os("CARGO_TARGET_DIR") {
        return Ok(PathBuf::from(target).join("seeded-vaults"));
    }
    let exe = std::env::current_exe().map_err(|e| format!("locate test binary: {e}"))?;
    exe.ancestors()
        .nth(3)
        .map(|target| target.join("seeded-vaults"))
        .ok_or_else(|| format!("no target directory above {}", exe.display()))
}

/// A short hash of the embedded migration set, the last part of every cache key.
pub(super) fn migration_set_hash() -> String {
    let digest = Sha256::digest(ganbaru_db::migration_set_identity_material());
    digest[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_profile_counts, assert_schema_invariants, open};
    use super::super::{
        SeedProfile, copy_file, default_anchor, seed_all, table_counts, unique_temp_dir,
    };
    use super::*;

    /// A file planted in an entry. An upgrade copies it, and a build never writes it.
    const ORIGIN_FILE: &str = "origin";

    fn tiny() -> SeedOptions {
        SeedOptions::standalone(SeedProfile::Tiny)
    }

    /// An entry folder of `options` whose migration set has the hash `set`.
    fn entry_folder(cache: &Path, options: SeedOptions, set: &str) -> PathBuf {
        let folder = cache.join(format!("{}-{set}", options.build_key()));
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join(ORIGIN_FILE), set).unwrap();
        folder
    }

    fn entry_names(cache: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(cache)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    async fn execute(database: &Path, statement: &'static str) {
        let pool = open(database).await;
        sqlx::raw_sql(statement).execute(&pool).await.unwrap();
        pool.close().await;
    }

    #[test]
    fn keys_change_with_every_input_and_share_a_slot_prefix() {
        let base = SeedOptions::standalone(SeedProfile::Y1);
        let variants = [
            SeedOptions { seed: 1, ..base },
            SeedOptions {
                anchor: default_anchor() - chrono::Days::new(1),
                ..base
            },
            SeedOptions::paired(SeedProfile::Y1),
            SeedOptions::standalone(SeedProfile::Y4),
        ];
        for variant in variants {
            assert_ne!(variant.build_key(), base.build_key());
        }
        assert!(
            base.build_key()
                .starts_with(&format!("{}-", base.cache_prefix()))
        );
        assert_eq!(
            base.cache_key(),
            format!("{}-{}", base.build_key(), migration_set_hash())
        );
    }

    #[tokio::test]
    async fn an_entry_with_a_usable_history_is_migrated_instead_of_seeded() {
        let cache = unique_temp_dir("seeded-cache").unwrap();
        let older = entry_folder(&cache, tiny(), "older");
        let database = older.join(DATABASE_FILE);
        ganbaru_db::test_support::write_migrated_database(&database)
            .await
            .unwrap();
        let pool = seeding_pool(&database).await.unwrap();
        seed_all(&pool, None, tiny()).await.unwrap();
        finish_seeding_pool(&pool).await.unwrap();
        pool.close().await;

        let entry = current_entry(&cache, tiny()).await.unwrap().unwrap();

        assert_eq!(entry_names(&cache), [tiny().cache_key()]);
        assert_eq!(
            std::fs::read_to_string(entry.join(ORIGIN_FILE)).unwrap(),
            "older"
        );
        let pool = open(&entry.join(DATABASE_FILE)).await;
        assert_schema_invariants(&pool).await;
        assert_profile_counts(&table_counts(&pool).await.unwrap(), tiny());
        let statistics: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_schema WHERE name LIKE 'sqlite_stat%'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(statistics, 0);
        let journal: String = sqlx::query_scalar("PRAGMA journal_mode")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(journal, "delete");
        pool.close().await;
        // The stored entry is current, so the next request reads it as it is.
        assert_eq!(current_entry(&cache, tiny()).await.unwrap(), Some(entry));
        std::fs::remove_dir_all(&cache).unwrap();
    }

    #[tokio::test]
    async fn a_paired_entry_is_migrated_on_both_devices_or_not_at_all() {
        let options = SeedOptions::paired(SeedProfile::Tiny);
        let cache = unique_temp_dir("seeded-cache").unwrap();
        let older = entry_folder(&cache, options, "older");
        let files = databases(&older, options);
        assert_eq!(files.len(), 2);
        std::fs::create_dir_all(files[1].parent().unwrap()).unwrap();
        for file in &files {
            ganbaru_db::test_support::write_migrated_database(file)
                .await
                .unwrap();
        }
        let entry = current_entry(&cache, options).await.unwrap().unwrap();
        for file in databases(&entry, options) {
            let pool = open(&file).await;
            assert_schema_invariants(&pool).await;
            pool.close().await;
        }

        std::fs::remove_dir_all(&entry).unwrap();
        let incomplete = entry_folder(&cache, options, "incomplete");
        ganbaru_db::test_support::write_migrated_database(incomplete.join(DATABASE_FILE))
            .await
            .unwrap();
        assert_eq!(current_entry(&cache, options).await.unwrap(), None);
        assert!(entry_names(&cache).is_empty());
        std::fs::remove_dir_all(&cache).unwrap();
    }

    #[tokio::test]
    async fn entries_with_another_history_or_build_are_removed_and_built_again() {
        let cache = unique_temp_dir("seeded-cache").unwrap();
        let template = cache.join("template.sqlite");
        ganbaru_db::test_support::write_migrated_database(&template)
            .await
            .unwrap();

        let changed = entry_folder(&cache, tiny(), "changed").join(DATABASE_FILE);
        copy_file(&template, &changed).unwrap();
        execute(
            &changed,
            "UPDATE _sqlx_migrations SET checksum = x'00'
             WHERE version = (SELECT MAX(version) FROM _sqlx_migrations)",
        )
        .await;
        let missing = entry_folder(&cache, tiny(), "missing").join(DATABASE_FILE);
        copy_file(&template, &missing).unwrap();
        execute(
            &missing,
            "DELETE FROM _sqlx_migrations
             WHERE version = (SELECT MIN(version) FROM _sqlx_migrations)",
        )
        .await;
        std::fs::write(
            entry_folder(&cache, tiny(), "empty").join(DATABASE_FILE),
            [],
        )
        .unwrap();
        entry_folder(&cache, tiny(), "without-a-database");
        // The same history under another seeder version and another seed.
        let other_seeder = cache.join("tiny-standalone-v0-20261130-0000000000000001-older");
        std::fs::create_dir(&other_seeder).unwrap();
        copy_file(&template, &other_seeder.join(DATABASE_FILE)).unwrap();
        let other_seed = SeedOptions { seed: 1, ..tiny() };
        let other_seed = entry_folder(&cache, other_seed, "older").join(DATABASE_FILE);
        copy_file(&template, &other_seed).unwrap();
        // Other slots keep their entries.
        let other_slot = SeedOptions::standalone(SeedProfile::Y1);
        entry_folder(&cache, other_slot, "older");

        assert_eq!(current_entry(&cache, tiny()).await.unwrap(), None);
        assert_eq!(
            entry_names(&cache),
            [
                "template.sqlite".to_string(),
                format!("{}-older", other_slot.build_key())
            ]
        );
        std::fs::remove_dir_all(&cache).unwrap();
    }

    #[tokio::test]
    async fn an_entry_a_later_build_wrote_is_kept() {
        let cache = unique_temp_dir("seeded-cache").unwrap();
        let newer = entry_folder(&cache, tiny(), "newer").join(DATABASE_FILE);
        ganbaru_db::test_support::write_migrated_database(&newer)
            .await
            .unwrap();
        execute(
            &newer,
            "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
             VALUES (99990101000000, 'later', 1, x'00', 0)",
        )
        .await;
        assert_eq!(current_entry(&cache, tiny()).await.unwrap(), None);
        assert_eq!(
            entry_names(&cache),
            [format!("{}-newer", tiny().build_key())]
        );
        std::fs::remove_dir_all(&cache).unwrap();
    }
}
