use super::*;
use sha2::{Digest, Sha256};
use std::time::Instant;

/// Environment variable naming the profile the root script builds.
const PROFILE_VARIABLE: &str = "GANBARU_SEED_PROFILE";
/// Environment variable naming the folder the root script writes.
const PATH_VARIABLE: &str = "GANBARU_SEED_PATH";

/// A plain connection to a seeded file, as a reader outside the vault pool opens it.
async fn open(path: &Path) -> SqlitePool {
    SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(path)
                .foreign_keys(true),
        )
        .await
        .unwrap()
}

/// The schema invariant gate: the current schema, no dangling foreign key, an intact file.
async fn assert_schema_invariants(pool: &SqlitePool) {
    ganbaru_db::validate_current_schema(pool).await.unwrap();
    let dangling = sqlx::query("PRAGMA foreign_key_check")
        .fetch_all(pool)
        .await
        .unwrap();
    assert!(
        dangling.is_empty(),
        "{} dangling foreign keys",
        dangling.len()
    );
    let integrity: String = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(integrity, "ok");
}

/// Asserts the row counts the profile promises.
fn assert_profile_counts(report: &SeedReport, profile: SeedProfile) {
    let mut mismatches = Vec::new();
    for (table, expected) in expected_counts(profile) {
        let actual = report.rows(table);
        if actual != expected {
            mismatches.push(format!("{table}: expected {expected}, found {actual}"));
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

/// Exact row counts per table for `profile`, from its counts and add-on fixtures.
fn expected_counts(profile: SeedProfile) -> Vec<(&'static str, i64)> {
    let counts = profile.counts();
    let add_ons = profile.add_ons();
    let quick_notes = i64::from(counts.quick_notes);
    let projects = i64::from(counts.projects);
    let series = i64::from(counts.calendar_series);
    let focus_runs = i64::from(counts.focus_runs);
    let databases = i64::from(add_ons.databases);
    let database_rows = databases * i64::from(add_ons.database_rows);
    let large_pages = i64::from(add_ons.large_pages);
    let notes_pages = i64::from(counts.notes_pages) + large_pages + databases + database_rows;
    let receipt_days = i64::from(counts.receipt_days);
    let daily = super::receipts::DAILY;
    // A transfer lands on the first day and every few days after it.
    let transfer_every = i64::from(super::receipts::MUSIC_TRANSFER_EVERY_DAYS);
    let threads = i64::from(counts.agent_threads);
    let turns = threads * i64::from(counts.timeline_rows_per_thread() / super::chat::ROWS_PER_TURN);
    vec![
        ("quick_notes", quick_notes),
        ("quick_note_images", (quick_notes + 4) / 5),
        ("quick_note_tags", 6),
        ("contacts_local_identity", 1),
        // Ordinary projects, the two add-ons, and the dense Music fixture's project.
        ("projects", projects + 3),
        (
            "project_tasks",
            i64::from(counts.tasks)
                + i64::from(add_ons.large_project_tasks)
                + i64::from(add_ons.completed_project_tasks),
        ),
        ("project_sections", 4 * projects + 8 + 4),
        ("project_custom_fields", 4 * (projects + 2)),
        // Single events, series, and the two events the dense Music fixture assigns playlists.
        (
            "calendar_events",
            i64::from(counts.calendar_single_events) + series + 2,
        ),
        ("calendar_event_exdates", 3 * series),
        ("calendar_event_rdates", 2 * series),
        ("calendar_event_overrides", 2 * series),
        ("pomodoro_runs", focus_runs),
        ("pomodoro_run_count_rhythms", focus_runs),
        (
            "distractions_usage_totals",
            super::distractions::DAILY_SOURCES.len() as i64 * i64::from(counts.distraction_days),
        ),
        ("distractions_block_events", (focus_runs + 1) / 2),
        (
            "distractions_block_event_rule_snapshots",
            (focus_runs + 1) / 2,
        ),
        // Ordinary pages, large pages, database host pages, and database row pages.
        ("notes_pages", notes_pages),
        // Ordinary blocks, large page blocks, database blocks, and each row's first block.
        (
            "notes_blocks",
            i64::from(counts.notes_blocks)
                + large_pages * i64::from(add_ons.large_page_blocks)
                + databases
                + database_rows,
        ),
        (
            "notes_page_history_snapshots",
            i64::from(counts.notes_history_snapshots),
        ),
        ("notes_databases", databases),
        ("notes_data_sources", databases),
        // A default channel in every seeded project and the large channel.
        ("chat_channels", projects + 2 + 1),
        (
            "chat_communication_messages",
            i64::from(counts.chat_messages) + i64::from(add_ons.large_channel_messages),
        ),
        ("chat_threads", threads),
        ("chat_events", i64::from(counts.provider_events)),
        ("chat_turns", turns),
        (
            "chat_messages",
            turns * i64::from(super::chat::MESSAGES_PER_TURN),
        ),
        (
            "chat_activities",
            turns * i64::from(super::chat::ACTIVITIES_PER_TURN),
        ),
        ("chat_plans", turns),
        (
            "calendar_edit_receipts",
            receipt_days * i64::from(daily.calendar_edits),
        ),
        (
            "notes_edit_receipts",
            receipt_days * i64::from(daily.notes_edits),
        ),
        (
            "music_session_receipts",
            receipt_days * i64::from(daily.music_session_actions),
        ),
        (
            "music_transfer_receipts",
            (receipt_days + transfer_every - 1) / transfer_every,
        ),
        (
            "pomodoro_execution_receipts",
            receipt_days * i64::from(daily.focus_commands),
        ),
        (
            "project_task_bulk_receipts",
            receipt_days * i64::from(daily.task_bulk_edits),
        ),
        (
            "project_reorder_receipts",
            receipt_days * i64::from(daily.task_reorders),
        ),
        (
            "project_dependency_cascade_receipts",
            receipt_days * i64::from(daily.dependency_cascades),
        ),
        (
            "notes_undo_state",
            super::receipts::undo_pages(counts.receipt_days, notes_pages as usize) as i64,
        ),
    ]
}

/// A digest of every row of every table, in a fixed order, to compare two builds.
async fn content_digest(pool: &SqlitePool) -> BTreeMap<String, String> {
    let mut rows = row_texts(pool).await;
    rows.sort();
    let mut hashers: BTreeMap<String, Sha256> = BTreeMap::new();
    for (table, text) in rows {
        let hasher = hashers.entry(table).or_default();
        hasher.update(text.as_bytes());
        hasher.update(b"\n");
    }
    hashers
        .into_iter()
        .map(|(table, hasher)| (table, format!("{:x}", hasher.finalize())))
        .collect()
}

#[tokio::test]
async fn tiny_builds_with_the_profile_counts_and_a_valid_schema() {
    let seeded = seeded_database(SeedOptions::standalone(SeedProfile::Tiny))
        .await
        .unwrap();
    assert_profile_counts(&seeded.report, SeedProfile::Tiny);
    let pool = open(&seeded.path).await;
    assert_schema_invariants(&pool).await;
    let journal: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(journal, "delete");
    pool.close().await;
}

#[tokio::test]
async fn project_history_starts_with_a_baseline_and_stays_before_the_anchor() {
    let options = SeedOptions::standalone(SeedProfile::Tiny);
    let seeded = seeded_database(options).await.unwrap();
    let pool = open(&seeded.path).await;
    let versions: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT project_id, reason, created_time FROM notes_project_history_versions
         ORDER BY project_id, created_time, id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(!versions.is_empty(), "no project history versions");
    let anchor = rng::stamp(rng::anchor_instant(options.anchor));
    let mut previous_project = None;
    for (project_id, reason, created_time) in &versions {
        assert!(created_time <= &anchor, "{created_time} is after {anchor}");
        if previous_project != Some(project_id) {
            assert_eq!(reason, "baseline", "first version of {project_id}");
        } else {
            assert_ne!(reason, "baseline", "second baseline of {project_id}");
        }
        previous_project = Some(project_id);
    }
    let unreferenced: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM notes_project_history_versions version
         WHERE NOT EXISTS (
             SELECT 1 FROM notes_project_history_bundle_references reference
             WHERE reference.version_id = version.id
         )",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(unreferenced, 0, "versions without bundle references");
    pool.close().await;
}

#[tokio::test]
async fn the_same_options_build_the_same_rows() {
    let options = SeedOptions::standalone(SeedProfile::Tiny);
    let first = seeded_database(options).await.unwrap();
    let second = seeded_database(options).await.unwrap();
    let (first_pool, second_pool) = (open(&first.path).await, open(&second.path).await);
    let (left, right) = (
        content_digest(&first_pool).await,
        content_digest(&second_pool).await,
    );
    let differing: Vec<&String> = left
        .iter()
        .filter(|(table, digest)| right.get(*table) != Some(digest))
        .map(|(table, _)| table)
        .collect();
    assert!(
        differing.is_empty(),
        "tables differ between builds: {differing:?}"
    );

    let other = seeded_database(SeedOptions {
        seed: options.seed + 1,
        ..options
    })
    .await
    .unwrap();
    let other_pool = open(&other.path).await;
    assert_ne!(
        left.get("quick_notes"),
        content_digest(&other_pool).await.get("quick_notes")
    );
    for pool in [first_pool, second_pool, other_pool] {
        pool.close().await;
    }
}

#[tokio::test]
async fn no_row_carries_the_build_date() {
    let options = SeedOptions {
        anchor: NaiveDate::from_ymd_opt(2001, 6, 15).unwrap(),
        ..SeedOptions::standalone(SeedProfile::Tiny)
    };
    let seeded = seeded_database(options).await.unwrap();
    let pool = open(&seeded.path).await;
    assert_no_build_date(&pool).await;
    pool.close().await;
}

/// The full-size builders write rows the tiny build has too few of to reach, such as receipts
/// across a year, so `y1` is built once more, uncached, on an anchor far in the past.
#[tokio::test]
#[ignore = "builds the y1 vault uncached, minutes"]
async fn y1_rows_never_carry_the_build_date() {
    let options = SeedOptions {
        anchor: NaiveDate::from_ymd_opt(2001, 6, 15).unwrap(),
        ..SeedOptions::standalone(SeedProfile::Y1)
    };
    let folder = unique_temp_dir("seeded-y1-build-date").unwrap();
    let path = folder.join(DATABASE_FILE);
    let built = build_seeded_database(&path, None, options).await;
    let checked = async {
        built?;
        let pool = open(&path).await;
        assert_no_build_date(&pool).await;
        pool.close().await;
        Ok::<_, String>(())
    }
    .await;
    std::fs::remove_dir_all(&folder).unwrap();
    checked.unwrap();
}

/// Fails when a row holds today's date, which only the wall clock can have written. The match
/// runs in SQL so a full-size profile is never loaded into memory.
async fn assert_no_build_date(pool: &SqlitePool) {
    let today = chrono::Utc::now().date_naive();
    let needles = [
        today.format("%Y-%m-%d").to_string(),
        today.format("%Y%m%d").to_string(),
    ];
    let report = table_counts(pool).await.unwrap();
    let mut leaking = Vec::new();
    // SQLx records when each migration ran; that bookkeeping is not seeded data.
    for table in report.tables.keys().filter(|t| *t != "_sqlx_migrations") {
        let row = row_text_expression(pool, table).await;
        let found: Vec<Option<String>> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT {row} FROM \"{table}\" WHERE instr({row}, ?1) > 0 OR instr({row}, ?2) > 0
             LIMIT 5"
        )))
        .bind(&needles[0])
        .bind(&needles[1])
        .fetch_all(pool)
        .await
        .unwrap();
        leaking.extend(
            found
                .into_iter()
                .map(|text| format!("{table}: {}", text.unwrap_or_default())),
        );
    }
    assert!(
        leaking.is_empty(),
        "rows carry the build date: {leaking:#?}"
    );
}

/// The SQL expression that renders a row of `table` as one quoted text line.
async fn row_text_expression(pool: &SqlitePool, table: &str) -> String {
    let columns: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT name FROM pragma_table_info('{table}') ORDER BY cid"
    )))
    .fetch_all(pool)
    .await
    .unwrap();
    let quoted: Vec<String> = columns.iter().map(|c| format!("quote(\"{c}\")")).collect();
    format!("({})", quoted.join(" || ',' || "))
}

/// Every row of every table as one quoted text line, with its table name.
async fn row_texts(pool: &SqlitePool) -> Vec<(String, String)> {
    let report = table_counts(pool).await.unwrap();
    let mut texts = Vec::new();
    for table in report.tables.keys() {
        let row = row_text_expression(pool, table).await;
        let rows: Vec<Option<String>> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT {row} FROM \"{table}\""
        )))
        .fetch_all(pool)
        .await
        .unwrap();
        texts.extend(
            rows.into_iter()
                .map(|text| (table.clone(), text.unwrap_or_default())),
        );
    }
    texts
}

#[tokio::test]
async fn private_copies_are_independent() {
    let first = seeded_database(SeedOptions::standalone(SeedProfile::Tiny))
        .await
        .unwrap();
    let second = seeded_database(SeedOptions::standalone(SeedProfile::Tiny))
        .await
        .unwrap();
    assert_ne!(first.path, second.path);
    assert!(
        first.device_dir.is_none(),
        "a standalone copy has no device folder"
    );
    let pool = open(&first.path).await;
    sqlx::query("DELETE FROM quick_note_images")
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;
    let other = table_counts_at(&second.path).await.unwrap();
    assert_eq!(
        other.rows("quick_note_images"),
        second.report.rows("quick_note_images")
    );
    let root = first.root.clone();
    drop(first);
    assert!(!root.exists());
}

#[tokio::test]
async fn a_seeded_vault_opens_through_the_real_open_path() {
    let seeded = seeded_database(SeedOptions::standalone(SeedProfile::Tiny))
        .await
        .unwrap();
    let scratch = unique_temp_dir("seeded-open").unwrap();
    let config = scratch.join("config");
    let database = crate::vault::activate_test_vault(
        &config,
        &scratch.join("vault"),
        SEEDED_VAULT_ID,
        "device-a",
    )
    .unwrap();
    std::fs::remove_file(&database).unwrap();
    std::fs::copy(&seeded.path, &database).unwrap();

    let registry = crate::db::DatabaseState::default();
    let opened = crate::db::connect_vault_for_sync_in(&registry, &config).await;
    let checked = match &opened {
        Ok(pool) => {
            assert_schema_invariants(pool).await;
            let participants = local_participants(pool).await;
            table_counts(pool)
                .await
                .map(|counts| (counts, participants))
        }
        Err(error) => Err(error.clone()),
    };
    registry.close_all().await.unwrap();
    let _ = std::fs::remove_dir_all(&scratch);
    let (after_open, participants) = checked.unwrap();
    assert_profile_counts(&after_open, SeedProfile::Tiny);
    let expected = person_participant_id(SeedOptions::standalone(SeedProfile::Tiny)).unwrap();
    assert_eq!(participants, Ok(vec![expected]));
}

/// The ids of the local user's Chat participants, after checking that the Chat crate resolves
/// the local participant to the same one.
async fn local_participants(pool: &SqlitePool) -> Result<Vec<String>, String> {
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM chat_participants WHERE participant_kind = 'local_user' ORDER BY id",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())?;
    let resolved = ganbaru_chat::local_participant::local_participant_id(pool)
        .await
        .map_err(|error| error.message)?;
    if ids != [resolved.clone()] {
        return Err(format!(
            "the Chat crate resolves {resolved}, the table holds {ids:?}"
        ));
    }
    Ok(ids)
}

#[tokio::test]
async fn a_vault_folder_is_written_only_into_a_missing_or_empty_folder() {
    let scratch = unique_temp_dir("seeded-folder").unwrap();
    let options = SeedOptions::standalone(SeedProfile::Tiny);

    let occupied = scratch.join("occupied");
    std::fs::create_dir(&occupied).unwrap();
    std::fs::write(occupied.join("notes.txt"), "keep").unwrap();
    let refused = write_seeded_vault_folder(&occupied, options)
        .await
        .unwrap_err();
    assert!(refused.contains("not empty"), "{refused}");
    assert_eq!(
        std::fs::read_to_string(occupied.join("notes.txt")).unwrap(),
        "keep"
    );

    let folder = scratch.join("vault");
    let report = write_seeded_vault_folder(&folder, options).await.unwrap();
    assert_profile_counts(&report, SeedProfile::Tiny);
    let marker =
        std::fs::read(folder.join(ganbaru_sync_replica::backup::VAULT_MANIFEST_FILE)).unwrap();
    let manifest = ganbaru_sync_replica::backup::parse_vault_manifest(&marker).unwrap();
    assert_eq!(manifest.vault_id, SEEDED_VAULT_ID);
    assert!(manifest.has_data);
    let mut entries: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    entries.sort();
    assert_eq!(entries, [DATABASE_FILE, "vault.json"]);

    let again = write_seeded_vault_folder(&folder, options)
        .await
        .unwrap_err();
    assert!(again.contains("already holds a vault"), "{again}");
    assert!(
        write_seeded_vault_folder(
            &scratch.join("paired"),
            SeedOptions::paired(SeedProfile::Tiny)
        )
        .await
        .is_err()
    );
    std::fs::remove_dir_all(&scratch).unwrap();
}

#[test]
fn y4_is_four_times_y1_in_every_growing_dimension() {
    assert_eq!(SeedProfile::Y4.counts(), SeedCounts::Y1.times(4));
    assert_eq!(SeedProfile::Y4.add_ons(), SeedProfile::Y1.add_ons());
    assert_eq!(
        SeedProfile::Y4.counts().timeline_rows_per_thread(),
        SeedProfile::Y1.counts().timeline_rows_per_thread()
    );
    for name in ["tiny", "y1", "y4"] {
        assert_eq!(SeedProfile::parse(name).unwrap().name(), name);
    }
    assert!(SeedProfile::parse("y2").is_err());
}

#[test]
fn cache_keys_change_with_every_input_and_share_a_slot_prefix() {
    let base = SeedOptions::standalone(SeedProfile::Y1);
    let variants = [
        SeedOptions { seed: 1, ..base },
        SeedOptions {
            anchor: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
            ..base
        },
        SeedOptions::paired(SeedProfile::Y1),
        SeedOptions::standalone(SeedProfile::Y4),
    ];
    for variant in variants {
        assert_ne!(variant.cache_key(), base.cache_key());
    }
    assert!(
        base.cache_key()
            .starts_with(&format!("{}-", base.cache_prefix()))
    );
    assert!(base.cache_key().contains(&migration_set_hash()));
}

#[test]
fn stale_cache_entries_are_removed_and_the_current_one_kept() {
    let cache = unique_temp_dir("seeded-cache").unwrap();
    for name in [
        "y1-standalone-old",
        "y1-standalone-current",
        "y4-standalone-old",
        "y1-paired-old",
    ] {
        std::fs::create_dir(cache.join(name)).unwrap();
    }
    remove_stale_entries(&cache, "y1-standalone", "y1-standalone-current").unwrap();
    let mut left: Vec<String> = std::fs::read_dir(&cache)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(
        left,
        [
            "y1-paired-old",
            "y1-standalone-current",
            "y4-standalone-old"
        ]
    );
    std::fs::remove_dir_all(&cache).unwrap();
}

/// Builds a cached profile, prints its build time and size, and checks it like `tiny`.
async fn check_cached_profile(options: SeedOptions) {
    let started = Instant::now();
    let seeded = seeded_database(options).await.unwrap();
    let bytes = std::fs::metadata(&seeded.path).unwrap().len();
    println!(
        "seeded {} {}: {:.1} s (cache hit or build), {} MiB, peak RSS {}",
        options.profile.name(),
        options.shape.name(),
        started.elapsed().as_secs_f64(),
        bytes / (1024 * 1024),
        peak_resident_memory()
    );
    assert_profile_counts(&seeded.report, options.profile);
    let pool = open(&seeded.path).await;
    // The default anchor sits near the build date, so seeded due dates and future events share
    // it; `no_row_carries_the_build_date` runs the same builders on an anchor far in the past.
    assert_schema_invariants(&pool).await;
    pool.close().await;
}

/// The process's peak resident memory as Linux reports it, or `unknown` elsewhere.
fn peak_resident_memory() -> String {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            status
                .lines()
                .find_map(|line| line.strip_prefix("VmHWM:").map(|v| v.trim().to_string()))
        })
        .unwrap_or_else(|| "unknown".to_string())
}

#[tokio::test]
#[ignore = "builds the y1 vault, minutes on a cold cache"]
async fn y1_builds_with_the_profile_counts_and_a_valid_schema() {
    check_cached_profile(SeedOptions::standalone(SeedProfile::Y1)).await;
}

#[tokio::test]
#[ignore = "builds the y4 vault, minutes on a cold cache"]
async fn y4_builds_with_the_profile_counts_and_a_valid_schema() {
    check_cached_profile(SeedOptions::standalone(SeedProfile::Y4)).await;
}

/// The root script's entry: writes the vault folder the environment names. Run through
/// `pnpm -w run seed:vault -- <profile> <path>`.
#[tokio::test]
#[ignore = "driven by the seed:vault root script"]
async fn write_seeded_vault_folder_from_the_environment() {
    let profile = std::env::var(PROFILE_VARIABLE).unwrap_or_default();
    let path = std::env::var_os(PATH_VARIABLE)
        .map(PathBuf::from)
        .unwrap_or_default();
    assert!(
        path.is_absolute(),
        "{PATH_VARIABLE} must name an absolute folder"
    );
    let options = SeedOptions::standalone(SeedProfile::parse(&profile).unwrap());
    let started = Instant::now();
    let report = write_seeded_vault_folder(&path, options).await.unwrap();
    let bytes = std::fs::metadata(path.join(DATABASE_FILE)).unwrap().len();
    assert_profile_counts(&report, options.profile);
    let summary = serde_json::json!({
        "profile": options.profile.name(),
        "path": path,
        "seconds": started.elapsed().as_secs_f64(),
        "databaseBytes": bytes,
        "tables": report.tables,
    });
    println!("SEEDED_VAULT_REPORT {summary}");
}
