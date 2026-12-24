use super::*;
use crate::contracts::{ActivePhase, BlockingPhase, PhaseClock};
use ganbaru_sync_contracts::bounds::MAX_ROW_KEY_BYTES;
use sqlx::Row;

fn state(phase: BlockingPhase) -> DistractionsRuntimeState {
    DistractionsRuntimeState {
        authority: RuntimeAuthority::Active(ActivePhase {
            phase,
            clock: PhaseClock::Running {
                ends_at_ms: i64::MAX,
            },
            run_id: "run-1".to_string(),
            occurrence_id: None,
            total_ms: 1_500_000,
        }),
        updated_at: "2026-05-26T00:00:00.000Z".to_string(),
        valid_until_ms: 0,
    }
}

#[test]
fn usage_samples_reject_protected_desktop_apps() {
    let sample = DistractionsUsageSampleInput {
        id: Some("sample-1".to_string()),
        source_type: "desktop-app".to_string(),
        source_key: "Terminal".to_string(),
        display_name: Some("Terminal".to_string()),
        started_at_ms: 1_779_923_600_000,
        elapsed_seconds: 30,
        local_date: "2026-05-28".to_string(),
    };

    assert!(super::normalize_usage_sample(sample, "test").is_err());
}

#[test]
fn desktop_block_events_reject_protected_apps() {
    let event = super::DistractionsDesktopBlockEventInput {
        app_name: "Terminal".to_string(),
        process_name: Some("gnome-terminal".to_string()),
        process_id: Some(123),
    };

    assert!(super::normalize_desktop_block_event(event).is_err());
}

/// The block event tables in the vault's shape, without the vault's sync triggers.
async fn block_event_pool() -> sqlx::SqlitePool {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::raw_sql("PRAGMA foreign_keys=ON")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE pomodoro_runs (id TEXT PRIMARY KEY);
         CREATE TABLE pomodoro_segments (
           id TEXT PRIMARY KEY,
           run_id TEXT REFERENCES pomodoro_runs(id) ON DELETE CASCADE
         );
         CREATE TABLE distractions_block_events (
           id TEXT PRIMARY KEY CHECK (trim(id) <> ''),
           run_id TEXT REFERENCES pomodoro_runs(id) ON DELETE CASCADE,
           segment_id TEXT REFERENCES pomodoro_segments(id) ON DELETE SET NULL,
           occurred_at TEXT NOT NULL CHECK (trim(occurred_at) <> ''),
           source_type TEXT NOT NULL CHECK (source_type IN ('browser', 'desktop_app', 'mobile_app')),
           source_key TEXT NOT NULL CHECK (trim(source_key) <> '' AND instr(source_key, '://') = 0),
           display_name TEXT,
           phase TEXT CHECK (
             phase IS NULL OR
             phase IN ('focus', 'short_break', 'long_break', 'manual_pause', 'idle_pause', 'suspend_pause')
           ),
           decision TEXT NOT NULL CHECK (
             decision IN ('blocked', 'temporary_allowed', 'false_positive_reported', 'limit_exhausted')
           ),
           rule_id TEXT,
           category_id TEXT,
           created_at TEXT NOT NULL DEFAULT (datetime('now'))
         );
         CREATE TABLE distractions_block_event_rule_snapshots (
           block_event_id TEXT NOT NULL REFERENCES distractions_block_events(id) ON DELETE CASCADE,
           ordinal INTEGER NOT NULL DEFAULT 0 CHECK (ordinal = 0),
           rule_id TEXT,
           rule_kind TEXT,
           rule_label TEXT,
           environment_id TEXT,
           blocker_mode TEXT,
           PRIMARY KEY (block_event_id, ordinal)
         );",
    )
    .execute(&pool)
    .await
    .unwrap();
    pool
}

#[test]
fn records_desktop_block_event_to_sqlite_without_process_id() {
    crate::test_support::block_on(async {
        let pool = block_event_pool().await;
        sqlx::query("INSERT INTO pomodoro_runs (id) VALUES ('run-1')")
            .execute(&pool)
            .await
            .unwrap();
        let runtime = state(BlockingPhase::Focus);
        let event =
            super::normalize_desktop_block_event(super::DistractionsDesktopBlockEventInput {
                app_name: "Steam".to_string(),
                process_name: Some("steam".to_string()),
                process_id: Some(42),
            })
            .unwrap();

        super::insert_desktop_block_event(&pool, event, Some(&runtime), "2026-06-10T12:00:00.000Z")
            .await
            .unwrap();

        let row = sqlx::query(
            "SELECT run_id, source_type, source_key, display_name, phase, decision
                 FROM distractions_block_events",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        let source_key: String = row.try_get("source_key").unwrap();
        assert_eq!(row.try_get::<String, _>("run_id").unwrap(), "run-1");
        assert_eq!(
            row.try_get::<String, _>("source_type").unwrap(),
            "desktop_app"
        );
        assert_eq!(source_key, "steam");
        assert!(!source_key.contains("://"));
        assert_eq!(row.try_get::<String, _>("display_name").unwrap(), "Steam");
        assert_eq!(row.try_get::<String, _>("phase").unwrap(), "focus");
        assert_eq!(row.try_get::<String, _>("decision").unwrap(), "blocked");

        let snapshot = sqlx::query(
            "SELECT rule_kind, rule_label, blocker_mode
                 FROM distractions_block_event_rule_snapshots",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            snapshot.try_get::<String, _>("rule_kind").unwrap(),
            "desktop_app"
        );
        assert_eq!(
            snapshot.try_get::<String, _>("rule_label").unwrap(),
            "Steam"
        );
        assert_eq!(
            snapshot.try_get::<String, _>("blocker_mode").unwrap(),
            "blacklist"
        );
    });
}

#[test]
fn usage_samples_normalize_website_hosts() {
    let sample = DistractionsUsageSampleInput {
        id: Some("sample-1".to_string()),
        source_type: "website".to_string(),
        source_key: "YouTube.com.".to_string(),
        display_name: Some("YouTube".to_string()),
        started_at_ms: 1_779_923_600_000,
        elapsed_seconds: 30,
        local_date: "2026-05-28".to_string(),
    };

    let normalized = super::normalize_usage_sample(sample, "test").unwrap();
    assert_eq!(normalized.source_key, "youtube.com");
    assert_eq!(normalized.elapsed_seconds, 30);
}

#[test]
fn usage_sample_fallback_ids_are_stable_for_exactly_once_batch_retries() {
    let sample = DistractionsUsageSampleInput {
        id: None,
        source_type: "desktop-app".to_string(),
        source_key: "Steam".to_string(),
        display_name: Some("Steam".to_string()),
        started_at_ms: 1_720_000_000_000,
        elapsed_seconds: 5,
        local_date: "2026-07-11".to_string(),
    };
    let first = super::normalize_usage_sample(sample.clone(), "app").unwrap();
    let retry = super::normalize_usage_sample(sample, "app").unwrap();
    assert_eq!(first.id, retry.id);
}

#[test]
fn usage_sample_batch_rolls_back_when_a_late_insert_fails() {
    crate::test_support::block_on(async {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::raw_sql(
            "CREATE TABLE distractions_usage_samples (
                id TEXT PRIMARY KEY,
                source_type TEXT NOT NULL,
                source_key TEXT NOT NULL,
                display_name TEXT,
                started_at_ms INTEGER NOT NULL,
                elapsed_seconds INTEGER NOT NULL,
                local_date TEXT NOT NULL,
                created_at_ms INTEGER NOT NULL
            )",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::raw_sql(
            "CREATE TRIGGER reject_second_usage_sample
             BEFORE INSERT ON distractions_usage_samples
             WHEN NEW.id = 'second'
             BEGIN
               SELECT * FROM missing_table;
             END",
        )
        .execute(&pool)
        .await
        .unwrap();
        let sample = |id: &str, elapsed_seconds| {
            normalize_usage_sample(
                DistractionsUsageSampleInput {
                    id: Some(id.to_string()),
                    source_type: "website".to_string(),
                    source_key: "example.com".to_string(),
                    display_name: None,
                    started_at_ms: 1,
                    elapsed_seconds,
                    local_date: "2026-05-26".to_string(),
                },
                "test",
            )
            .unwrap()
        };

        let window = usage_date_window(chrono::NaiveDate::from_ymd_opt(2026, 5, 26).unwrap());
        let mut transaction = pool.begin().await.unwrap();
        assert!(
            totals::insert_own_samples(
                &mut transaction,
                &[sample("first", 10), sample("second", 20)],
                &window,
            )
            .await
            .is_err()
        );
        drop(transaction);
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM distractions_usage_samples")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0);
    });
}

#[test]
fn usage_samples_the_vault_refuses_are_reported_and_the_rest_are_stored() {
    crate::test_support::block_on(async {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::raw_sql(
            "CREATE TABLE distractions_usage_samples (
                id TEXT PRIMARY KEY,
                source_type TEXT NOT NULL,
                source_key TEXT NOT NULL,
                display_name TEXT,
                started_at_ms INTEGER NOT NULL,
                elapsed_seconds INTEGER NOT NULL CHECK (elapsed_seconds < 100),
                local_date TEXT NOT NULL,
                created_at_ms INTEGER NOT NULL
            );
            CREATE TRIGGER refuse_usage_sample BEFORE INSERT ON distractions_usage_samples
            WHEN NEW.id = 'triggered' BEGIN SELECT RAISE(ABORT, 'refused'); END;",
        )
        .execute(&pool)
        .await
        .unwrap();
        let sample = |id: &str, elapsed_seconds| DistractionsUsageSampleRow {
            id: id.to_string(),
            source_type: "website".to_string(),
            source_key: "example.com".to_string(),
            display_name: None,
            started_at_ms: 1,
            elapsed_seconds,
            local_date: "2026-05-26".to_string(),
            created_at_ms: 1,
        };
        let batch = [
            sample("first", 10),
            sample("checked", 200),
            sample("triggered", 5),
            sample("last", 20),
        ];

        let window = usage_date_window(chrono::NaiveDate::from_ymd_opt(2026, 5, 26).unwrap());
        let mut transaction = pool.begin().await.unwrap();
        let import = totals::insert_own_samples(&mut transaction, &batch, &window)
            .await
            .unwrap();
        // A retry stores nothing twice and refuses the same samples again.
        let retry = totals::insert_own_samples(&mut transaction, &batch, &window)
            .await
            .unwrap();
        transaction.commit().await.unwrap();

        assert_eq!(import, retry);
        assert_eq!(import.skipped, 0);
        assert_eq!(import.refused.len(), 2);
        assert!(
            import.refused[0].contains("checked"),
            "{:?}",
            import.refused
        );
        assert!(
            import.refused[1].contains("triggered"),
            "{:?}",
            import.refused
        );
        let stored: Vec<String> =
            sqlx::query_scalar("SELECT id FROM distractions_usage_samples ORDER BY id")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(stored, ["first", "last"]);
    });
}

#[test]
fn usage_date_window_keeps_retention_and_one_day_of_zone_lead() {
    let today = chrono::NaiveDate::from_ymd_opt(2026, 10, 20).unwrap();
    let window = usage_date_window(today);

    assert_eq!(window.earliest, "2025-09-15");
    assert_eq!(window.latest, "2026-10-21");
    assert!(window.contains("2026-10-20"));
    assert!(window.contains("2026-10-21"));
    assert!(window.contains("2025-09-15"));
    assert!(!window.contains("2026-10-22"));
    assert!(!window.contains("2025-09-14"));
    assert!(!window.contains("9999-12-31"));
    assert!(!window.contains("2026-10-20T00"));
}

fn spooled(id: &str, run_id: Option<&str>) -> super::SpooledBlockEvent {
    super::SpooledBlockEvent {
        id: id.to_string(),
        run_id: run_id.map(str::to_string),
        occurred_at: "2026-06-10T12:00:00.000Z".to_string(),
        source_type: "browser".to_string(),
        source_key: "youtube.com".to_string(),
        display_name: Some("youtube.com".to_string()),
        phase: run_id.map(|_| "focus".to_string()),
        decision: "blocked".to_string(),
        rule_id: Some("rule-1".to_string()),
        rule_kind: Some("domain".to_string()),
        rule_label: Some("YouTube".to_string()),
        blocker_mode: Some("blacklist".to_string()),
    }
}

#[test]
fn spooled_block_events_reject_values_the_vault_would_refuse() {
    assert!(super::validate_spooled_block_event(&spooled("block-1", Some("run-1"))).is_ok());
    let cases: [fn(&mut super::SpooledBlockEvent); 17] = [
        |event| event.id = " ".to_string(),
        |event| event.id = "x".repeat(MAX_ROW_KEY_BYTES + 1),
        |event| event.id = "block\0one".to_string(),
        |event| event.run_id = Some("run\0one".to_string()),
        |event| event.run_id = Some(" ".to_string()),
        |event| {
            event.occurred_at = format!(
                "2026-06-10T12:00:00.{}Z",
                "0".repeat(ganbaru_sync::manifest::MAX_TIMESTAMP_BYTES)
            )
        },
        |event| event.occurred_at = "yesterday".to_string(),
        |event| event.source_key = "you\0tube.com".to_string(),
        |event| event.display_name = Some("You\0Tube".to_string()),
        |event| event.rule_label = Some("Video\0".to_string()),
        |event| event.rule_id = Some("rule\0one".to_string()),
        |event| event.source_type = "website".to_string(),
        |event| event.source_key = "youtube.com/watch".to_string(),
        |event| event.source_key = "YouTube.com".to_string(),
        |event| event.decision = "ignored".to_string(),
        |event| event.rule_kind = Some("everything".to_string()),
        |event| event.display_name = Some("x".repeat(MAX_BLOCK_TEXT_CHARS + 1)),
    ];
    for change in cases {
        let mut event = spooled("block-1", None);
        change(&mut event);
        assert!(
            super::validate_spooled_block_event(&event).is_err(),
            "{event:?}"
        );
    }
}

#[test]
fn spooled_block_events_record_once_and_lose_a_missing_run() {
    crate::test_support::block_on(async {
        let pool = block_event_pool().await;
        sqlx::query("INSERT INTO pomodoro_runs (id) VALUES ('run-1')")
            .execute(&pool)
            .await
            .unwrap();
        let mut connection = pool.acquire().await.unwrap();
        let kept = spooled("block-1", Some("run-1"));
        let orphan = spooled("block-2", Some("run-gone"));
        for event in [&kept, &kept, &orphan] {
            super::record_spooled_block_event(&mut connection, event)
                .await
                .unwrap();
        }
        let mut changed = kept.clone();
        changed.rule_label = Some("Video".to_string());
        super::record_spooled_block_event(&mut connection, &changed)
            .await
            .unwrap();

        let rows: Vec<(String, Option<String>, String)> = sqlx::query_as(
            "SELECT id, run_id, created_at FROM distractions_block_events ORDER BY id",
        )
        .fetch_all(&mut *connection)
        .await
        .unwrap();
        assert_eq!(
            rows,
            vec![
                (
                    "block-1".to_string(),
                    Some("run-1".to_string()),
                    kept.occurred_at.clone()
                ),
                ("block-2".to_string(), None, orphan.occurred_at.clone()),
            ]
        );
        let labels: Vec<(String, i64, String, String)> = sqlx::query_as(
            "SELECT snapshot.block_event_id, snapshot.ordinal, snapshot.rule_label, event.rule_id
             FROM distractions_block_event_rule_snapshots AS snapshot
             JOIN distractions_block_events AS event ON event.id = snapshot.block_event_id
             WHERE snapshot.rule_id IS event.rule_id
             ORDER BY snapshot.block_event_id",
        )
        .fetch_all(&mut *connection)
        .await
        .unwrap();
        let label = |id: &str| {
            (
                id.to_string(),
                0,
                "YouTube".to_string(),
                "rule-1".to_string(),
            )
        };
        assert_eq!(labels, vec![label("block-1"), label("block-2")]);
    });
}
