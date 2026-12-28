use super::*;
use sha2::{Digest, Sha256};
use std::time::Instant;

/// Environment variable naming the profile the root script builds.
const PROFILE_VARIABLE: &str = "GANBARU_SEED_PROFILE";
/// Environment variable naming the folder the root script writes.
const PATH_VARIABLE: &str = "GANBARU_SEED_PATH";

/// A plain connection to a seeded file, as a reader outside the vault pool opens it.
pub(super) async fn open(path: &Path) -> SqlitePool {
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
pub(super) async fn assert_schema_invariants(pool: &SqlitePool) {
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
pub(super) fn assert_profile_counts(report: &SeedReport, options: SeedOptions) {
    let mut mismatches = Vec::new();
    for (table, expected) in expected_counts(options) {
        let actual = report.rows(table);
        if actual != expected {
            mismatches.push(format!("{table}: expected {expected}, found {actual}"));
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

/// Exact row counts per table for a build of `options`, from its profile's counts and add-on
/// fixtures.
fn expected_counts(options: SeedOptions) -> Vec<(&'static str, i64)> {
    let counts = options.profile.counts();
    let add_ons = options.profile.add_ons();
    // The dense Music fixture brings a project and two events of its own.
    let music = i64::from(options.dense_music());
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
    let channels = projects + 3;
    // The ordinary channels and the large one hold messages, and with them the agent.
    let busy_channels = projects + 1;
    let never_opened = (0..counts.projects as usize)
        .filter(|index| super::chat_readers::never_opened(*index))
        .count() as i64;
    let turns = threads * i64::from(counts.timeline_rows_per_thread() / super::chat::ROWS_PER_TURN);
    vec![
        ("quick_notes", quick_notes),
        ("quick_note_images", (quick_notes + 4) / 5),
        ("quick_note_tags", 6),
        ("contacts_local_identity", 1),
        // Ordinary projects, the two add-ons, and the dense Music fixture's project.
        ("projects", projects + 2 + music),
        (
            "project_tasks",
            i64::from(counts.tasks)
                + i64::from(add_ons.large_project_tasks)
                + i64::from(add_ons.completed_project_tasks),
        ),
        // Four in each ordinary project and the completed one, eight in the large one, and none in
        // the dense Music fixture's project.
        ("project_sections", 4 * (projects + 1) + 8),
        ("project_custom_fields", 4 * (projects + 2)),
        // Single events, series, and the two events the dense Music fixture assigns playlists.
        (
            "calendar_events",
            i64::from(counts.calendar_single_events) + series + 2 * music,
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
        ("chat_channels", channels),
        // The local person and the answering agent.
        ("chat_participants", 2),
        ("chat_agents", 1),
        ("project_agents", busy_channels),
        ("chat_agent_channel_memberships", busy_channels),
        ("chat_conversation_memberships", channels + busy_channels),
        (
            "chat_conversation_read_cursors",
            busy_channels - never_opened,
        ),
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
pub(super) async fn content_digest(pool: &SqlitePool) -> BTreeMap<String, String> {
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
    assert_profile_counts(&seeded.report, SeedOptions::standalone(SeedProfile::Tiny));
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
    let differing = differing_tables(&left, &right);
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
        let row = row_text_expression(pool, table, &[]).await;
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
async fn row_text_expression(pool: &SqlitePool, table: &str, left_out: &[&str]) -> String {
    let columns: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT name FROM pragma_table_info('{table}') ORDER BY cid"
    )))
    .fetch_all(pool)
    .await
    .unwrap();
    let quoted: Vec<String> = columns
        .iter()
        .filter(|c| !left_out.contains(&c.as_str()))
        .map(|c| format!("quote(\"{c}\")"))
        .collect();
    format!("({})", quoted.join(" || ',' || "))
}

/// Every row of every table as one quoted text line, with its table name.
async fn row_texts(pool: &SqlitePool) -> Vec<(String, String)> {
    let report = table_counts(pool).await.unwrap();
    let mut texts = Vec::new();
    for table in report.tables.keys() {
        let row = row_text_expression(pool, table, &[]).await;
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
    check_real_open_path(SeedOptions::standalone(SeedProfile::Tiny)).await;
}

#[tokio::test]
#[ignore = "opens the y1 vault, minutes on a cold cache"]
async fn a_y1_vault_opens_through_the_real_open_path() {
    check_real_open_path(SeedOptions::standalone(SeedProfile::Y1)).await;
}

/// Opens the database of `options` as an active vault opens, then checks its schema, its counts,
/// and its local participant.
async fn check_real_open_path(options: SeedOptions) {
    let seeded = seeded_database(options).await.unwrap();
    let scratch = unique_temp_dir("seeded-open").unwrap();
    let config = scratch.join("config");
    let database = ganbaru_vault::test_support::activate_test_vault(
        &config,
        &scratch.join("vault"),
        SEEDED_VAULT_ID,
        "device-a",
    )
    .unwrap();
    std::fs::remove_file(&database).unwrap();
    std::fs::copy(&seeded.path, &database).unwrap();

    let registry = ganbaru_vault::db::DatabaseState::default();
    let opened = ganbaru_vault::db::connect_vault_in(&registry, &config).await;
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
    assert_profile_counts(&after_open, options);
    let expected = person_participant_id(options).unwrap();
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
    assert_profile_counts(&report, SeedOptions::standalone(SeedProfile::Tiny));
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
    let never_opened = |profile: SeedProfile| {
        (0..profile.counts().projects as usize)
            .filter(|index| super::chat_readers::never_opened(*index))
            .count()
    };
    assert_eq!(never_opened(SeedProfile::Y1), 2);
    assert_eq!(never_opened(SeedProfile::Y4), 8);
}

#[tokio::test]
async fn an_agent_answers_in_threads_and_the_person_reads_most_channels() {
    let options = SeedOptions::standalone(SeedProfile::Tiny);
    let seeded = seeded_database(options).await.unwrap();
    let pool = open(&seeded.path).await;
    let agent = super::chat_readers::agent_id().unwrap();
    let person = person_participant_id(options).unwrap();

    let (roots, replies, mislabeled): (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE item.reply_thread_id IS NULL),
                count(*) FILTER (WHERE item.reply_thread_id IS NOT NULL),
                count(*) FILTER (WHERE message.author_label_snapshot IS NOT participant.display_name)
         FROM chat_communication_messages message
         JOIN chat_conversation_items item ON item.id = message.item_id
         JOIN chat_participants participant ON participant.id = message.author_participant_id
         WHERE participant.id = ?",
    )
    .bind(&agent)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((roots, mislabeled), (0, 0));
    assert!(replies > 0, "the agent wrote no reply");
    let persons: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM chat_communication_messages message
         JOIN chat_conversation_items item ON item.id = message.item_id
         WHERE item.reply_thread_id IS NOT NULL AND message.author_participant_id = ?",
    )
    .bind(&person)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(persons > 0, "the person wrote no reply");

    // Every message has one search row, under the name of its author.
    let (messages, searchable): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM chat_communication_messages),
                (SELECT count(*) FROM chat_communication_search_fts search
                 JOIN chat_communication_messages message
                   ON message.item_id = search.message_item_id
                 JOIN chat_participants author ON author.id = message.author_participant_id
                 WHERE search.author_display_name = author.display_name)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(messages, searchable);
    let found: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM chat_communication_search_fts
         WHERE chat_communication_search_fts MATCH 'author_display_name: sol'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(found, replies);

    // What the channel list shows: replies wait in the channel the person never opened.
    let channels = ganbaru_chat_services::channels::read_channels_for_plan_guard(&pool, None)
        .await
        .unwrap();
    let unread: BTreeMap<String, u64> = channels
        .iter()
        .filter(|channel| channel.message_count > 0)
        .map(|channel| {
            assert_eq!(
                channel.unread_count, 0,
                "every root message is the person's"
            );
            (channel.project_id.to_string(), channel.unread_reply_count)
        })
        .collect();
    assert_eq!(unread.len(), 3);
    let cursors: Vec<String> = sqlx::query_scalar(
        "SELECT channel.project_id FROM chat_conversation_read_cursors cursor
         JOIN chat_channels channel ON channel.conversation_id = cursor.conversation_id
         WHERE cursor.participant_id = ? ORDER BY channel.project_id",
    )
    .bind(&person)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(cursors, ["seeded-project-000", names::LARGE_PROJECT_ID]);
    assert!(unread["seeded-project-001"] > 0, "{unread:?}");

    // Each cursor rests on an item of its own channel or thread that existed when it was read.
    let misplaced: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM chat_conversation_read_cursors cursor
                 LEFT JOIN chat_conversation_items item ON item.id = cursor.last_read_item_id
                   AND item.conversation_id = cursor.conversation_id
                   AND item.reply_thread_id IS NULL
                   AND item.order_key = cursor.last_read_order_key
                   AND item.created_at <= cursor.updated_at
                 WHERE item.id IS NULL)
              + (SELECT count(*) FROM chat_reply_thread_read_cursors cursor
                 LEFT JOIN chat_conversation_items item ON item.id = cursor.last_read_item_id
                   AND item.reply_thread_id = cursor.reply_thread_id
                   AND item.order_key = cursor.last_read_order_key
                   AND item.created_at <= cursor.updated_at
                 WHERE item.id IS NULL)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(misplaced, 0);
    let late: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM chat_conversation_read_cursors WHERE updated_at > ?1)
              + (SELECT count(*) FROM chat_reply_thread_read_cursors WHERE updated_at > ?1)",
    )
    .bind(rng::stamp(
        rng::anchor_instant(options.anchor) - chrono::Duration::days(2),
    ))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(late, 0);
    pool.close().await;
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
    assert_profile_counts(&seeded.report, options);
    let pool = open(&seeded.path).await;
    // The default anchor sits near the build date, so seeded due dates and future events share
    // it; `no_row_carries_the_build_date` runs the same builders on an anchor far in the past.
    assert_schema_invariants(&pool).await;
    pool.close().await;
}

/// The process's peak resident memory as Linux reports it, or `unknown` elsewhere.
pub(super) fn peak_resident_memory() -> String {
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

/// The sync counts both devices of a paired build hold: operations and authorization records.
async fn sync_counts(pool: &SqlitePool) -> (i64, i64) {
    let operations: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sync_ops")
        .fetch_one(pool)
        .await
        .unwrap();
    let records: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM sync_auth_envelopes WHERE role = 'record'")
            .fetch_one(pool)
            .await
            .unwrap();
    (operations, records)
}

/// Builds a paired profile, prints its build time and size, and checks both devices: the
/// profile's domain counts on the member, its sync counts on both, and the schema invariants.
async fn check_paired_profile(options: SeedOptions) -> SeededDatabase {
    let started = Instant::now();
    let seeded = seeded_database(options).await.unwrap();
    let hub_path = hub_database(&seeded);
    println!(
        "seeded {} {}: {:.1} s (cache hit or build), member {} MiB, anchor {} MiB, peak RSS {}",
        options.profile.name(),
        options.shape.name(),
        started.elapsed().as_secs_f64(),
        std::fs::metadata(&seeded.path).unwrap().len() / (1024 * 1024),
        std::fs::metadata(&hub_path).unwrap().len() / (1024 * 1024),
        peak_resident_memory()
    );
    assert_profile_counts(&seeded.report, options);
    let counts = options.profile.counts();
    let expected = (
        i64::from(counts.sync_ops),
        i64::from(counts.sync_auth_records),
    );
    for path in [&seeded.path, &hub_path] {
        let pool = open(path).await;
        assert_eq!(sync_counts(&pool).await, expected, "{}", path.display());
        assert_schema_invariants(&pool).await;
        pool.close().await;
    }
    seeded
}

/// The anchor's database of a paired build.
fn hub_database(seeded: &SeededDatabase) -> PathBuf {
    seeded
        .device_dir
        .as_ref()
        .expect("a paired build has a device folder")
        .join(sync_history::HUB_DIR)
        .join(DATABASE_FILE)
}

#[tokio::test]
async fn tiny_paired_reaches_the_sync_counts_on_both_devices() {
    let options = SeedOptions::paired(SeedProfile::Tiny);
    let seeded = check_paired_profile(options).await;
    let rows_dir = unique_temp_dir("seeded-rows").unwrap();
    let rows_path = rows_dir.join(DATABASE_FILE);
    build_seeded_database(&rows_path, None, options)
        .await
        .unwrap();
    let rows = replicated_rows(&rows_path).await;
    let member = replicated_rows(&seeded.path).await;
    let hub = replicated_rows(&hub_database(&seeded)).await;
    assert_eq!(differing_tables(&member, &hub), Vec::<&str>::new());
    // The history edits Quick notes and nothing else.
    assert_eq!(differing_tables(&rows, &member), ["quick_notes"]);
    std::fs::remove_dir_all(&rows_dir).unwrap();
}

/// The digests of the replicated columns of every table that replicates, read from the database
/// at `path`. Columns each replica keeps for itself, such as local revisions, are left out.
pub(super) async fn replicated_rows(path: &Path) -> BTreeMap<String, String> {
    let pool = open(path).await;
    let engine = ganbaru_sync::Engine::vault();
    let mut digests = BTreeMap::new();
    for table in engine.manifest().tables {
        let kept_per_replica: Vec<&str> = table
            .local_columns
            .iter()
            .map(|column| column.name)
            .chain(table.hook_columns.iter().copied())
            .collect();
        let row = row_text_expression(&pool, table.name, &kept_per_replica).await;
        let mut rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT {row} FROM \"{}\"",
            table.name
        )))
        .fetch_all(&pool)
        .await
        .unwrap();
        rows.sort();
        let digest = Sha256::digest(rows.join("\n").as_bytes());
        digests.insert(table.name.to_string(), format!("{digest:x}"));
    }
    pool.close().await;
    digests
}

/// The tables whose digests differ between two builds.
pub(super) fn differing_tables<'a>(
    left: &'a BTreeMap<String, String>,
    right: &'a BTreeMap<String, String>,
) -> Vec<&'a str> {
    left.keys()
        .chain(right.keys())
        .filter(|table| left.get(*table) != right.get(*table))
        .map(String::as_str)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

#[tokio::test]
#[ignore = "builds the paired tiny vaults twice, a minute or more"]
async fn paired_builds_hold_the_same_rows_apart_from_sync_state() {
    let options = SeedOptions::paired(SeedProfile::Tiny);
    let first = seeded_database(options).await.unwrap();
    let second = seeded_database(options).await.unwrap();
    for (left, right) in [
        (first.path.clone(), second.path.clone()),
        (hub_database(&first), hub_database(&second)),
    ] {
        let (left_pool, right_pool) = (open(&left).await, open(&right).await);
        let mut left = content_digest(&left_pool).await;
        let mut right = content_digest(&right_pool).await;
        left_pool.close().await;
        right_pool.close().await;
        // Sync tables carry writer ids and nonces the engine draws at random.
        left.retain(|table, _| !table.starts_with("sync_"));
        right.retain(|table, _| !table.starts_with("sync_"));
        assert_eq!(differing_tables(&left, &right), Vec::<&str>::new());
    }
}

#[test]
fn seeded_device_ids_derive_from_their_certificate_fingerprints() {
    for (id, fingerprint) in [
        (names::SEEDED_DEVICE_ID, names::SEEDED_TLS_FINGERPRINT),
        (
            sync_history::HUB_DEVICE_ID,
            sync_history::HUB_TLS_FINGERPRINT,
        ),
    ] {
        assert_eq!(
            ganbaru_sync_contracts::device_id_for_fingerprint(&fingerprint).unwrap(),
            id
        );
    }
}

#[test]
fn the_seeded_device_key_round_trips_through_its_stored_encoding() {
    let seed = [7_u8; 32];
    let document = sync_history::device_key_pkcs8(&seed).unwrap();
    let stored = ganbaru_sync_contracts::DeviceKeyPair::from_pkcs8(&document).unwrap();
    let derived = ganbaru_sync_contracts::DeviceKeyPair::from_seed(&seed).unwrap();
    assert_eq!(stored.public_key(), derived.public_key());
    let other = sync_history::device_key_pkcs8(&[8_u8; 32]).unwrap();
    assert_ne!(document, other);
}

#[tokio::test]
#[ignore = "builds the paired y1 vaults on demand, more than an hour"]
async fn y1_paired_reaches_the_sync_counts_on_both_devices() {
    check_paired_profile(SeedOptions::paired(SeedProfile::Y1)).await;
}

#[tokio::test]
#[ignore = "builds the paired y4 vaults on demand, many hours"]
async fn y4_paired_reaches_the_sync_counts_on_both_devices() {
    check_paired_profile(SeedOptions::paired(SeedProfile::Y4)).await;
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
    assert_profile_counts(&report, options);
    let summary = serde_json::json!({
        "profile": options.profile.name(),
        "path": path,
        "seconds": started.elapsed().as_secs_f64(),
        "databaseBytes": bytes,
        "tables": report.tables,
    });
    println!("SEEDED_VAULT_REPORT {summary}");
}

#[test]
fn progress_estimates_the_time_left_from_the_average_rate() {
    let elapsed = std::time::Duration::from_secs(30);
    assert_eq!(
        progress_text("batch", 10, 40, elapsed),
        "batch 10 of 40, 30 s so far, about 90 s left"
    );
    assert_eq!(
        progress_text("batch", 0, 40, elapsed),
        "batch 0 of 40, 30 s so far, unknown time left"
    );
    assert_eq!(
        progress_text("batch", 41, 40, elapsed),
        "batch 41 of 40, 30 s so far, about 0 s left"
    );
}
