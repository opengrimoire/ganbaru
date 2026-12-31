use super::helpers::{insert_event, insert_open_run, migrated_memory_pool};
use super::music::table_rows;

#[test]
fn schema_creates_normalized_calendar_archive_tables() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        let archive_tables = [
            "calendar_event_archives",
            "calendar_event_archive_pomodoro_configs",
            "calendar_event_archive_pomodoro_config_count_rhythms",
            "calendar_event_archive_pomodoro_config_sequence_steps",
            "calendar_event_archive_notifications",
            "calendar_event_archive_exdates",
            "calendar_event_archive_rdates",
            "calendar_event_archive_categories",
            "calendar_event_archive_extended_properties",
            "calendar_event_archive_organizers",
            "calendar_event_archive_attendees",
            "calendar_event_archive_alarms",
            "calendar_event_archive_overrides",
            "calendar_event_archive_override_extended_properties",
            "calendar_event_archive_task_links",
            "calendar_event_archive_music_assignments",
            "calendar_event_archive_import_objects",
        ];
        for table in archive_tables {
            let exists: Option<i64> =
                sqlx::query_scalar("SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = ?")
                    .bind(table)
                    .fetch_optional(&pool)
                    .await
                    .unwrap();
            assert_eq!(exists, Some(1), "{table} should exist");
        }
    });
}

#[test]
fn archive_metadata_keeps_historical_reference_values_and_enforces_constraints() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        sqlx::query("INSERT INTO calendar_event_archives (id, source_event_id, archived_at, title, start_time, end_time, calendar_id, created_at, updated_at)
            VALUES ('older', 'removed-source', '2026-05-23T11:00:00Z', 'Historical event', '2026-05-23T09:00:00Z', '2026-05-23T10:00:00Z', 'local', '2026-05-23T08:00:00Z', '2026-05-23T08:00:00Z')")
            .execute(&pool).await.unwrap();
        let older: (String, Option<String>, Option<String>) = sqlx::query_as(
            "SELECT title, original_occurrence_id, recurrence_date FROM calendar_event_archives WHERE id='older'",
        ).fetch_one(&pool).await.unwrap();
        assert_eq!(older, ("Historical event".into(), None, None));
        // Historical identities survive without their former live task/library.
        sqlx::raw_sql("INSERT INTO calendar_event_archive_task_links VALUES ('older', 'removed-task', 'reference', '2026-05-23T08:00:00Z');
            INSERT INTO calendar_event_archive_music_assignments
                (archive_event_id, owner_kind, phase, behavior, playlist_id, provenance_kind, provenance_id, updated_at_ms, version, soundscape_behavior, soundscape_preset_id)
                VALUES ('older', 'event-override', 'short-break', 'play-automatically', 'removed-playlist', 'copied-project', 'removed-project', 9, 7, 'play-selected', 'removed-preset');")
            .execute(&pool).await.unwrap();
        let historical: (String, i64) = sqlx::query_as("SELECT playlist_id, version FROM calendar_event_archive_music_assignments WHERE archive_event_id='older'")
            .fetch_one(&pool).await.unwrap();
        assert_eq!(historical, ("removed-playlist".into(), 7));
        for sql in [
            "UPDATE calendar_event_archive_task_links SET link_kind='unknown'",
            "UPDATE calendar_event_archive_music_assignments SET version=0",
            "UPDATE calendar_event_archive_music_assignments SET phase='short_break'",
            "UPDATE calendar_event_archives SET recurrence_date='invalid'",
            "INSERT INTO calendar_event_archive_import_objects VALUES ('older', 'missing-object')",
        ] {
            assert!(sqlx::query(sql).execute(&pool).await.is_err(), "{sql}");
        }
        sqlx::query("DELETE FROM calendar_event_archives WHERE id='older'")
            .execute(&pool)
            .await
            .unwrap();
        let children: (i64, i64) = sqlx::query_as(
            "SELECT
            (SELECT COUNT(*) FROM calendar_event_archive_task_links),
            (SELECT COUNT(*) FROM calendar_event_archive_music_assignments)",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(children, (0, 0));
    });
}

#[test]
fn schema_rejects_invalid_calendar_values() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;

        assert!(
            sqlx::query(
                "INSERT INTO calendars (id, name, source, created_at, updated_at)
             VALUES ('bad-source', 'Bad', 'web', '2026-05-23T00:00:00Z', '2026-05-23T00:00:00Z')",
            )
            .execute(&pool)
            .await
            .is_err()
        );

        assert!(
            sqlx::query(
                "INSERT INTO calendar_events
                (id, title, start_time, end_time, timezone, calendar_id, all_day)
             VALUES ('bad-bool', 'Bad', '2026-05-23T09:00:00Z',
                     '2026-05-23T10:00:00Z', 'UTC', 'local', 2)",
            )
            .execute(&pool)
            .await
            .is_err()
        );

        assert!(
            sqlx::query(
                "INSERT INTO calendar_events
                (id, title, start_time, end_time, timezone, calendar_id, color)
             VALUES ('bad-color', 'Bad', '2026-05-23T09:00:00Z',
                     '2026-05-23T10:00:00Z', 'UTC', 'local', 32)",
            )
            .execute(&pool)
            .await
            .is_err()
        );

        assert!(
            sqlx::query(
                "INSERT INTO calendar_events
                (id, title, start_time, end_time, timezone, calendar_id, priority)
             VALUES ('bad-priority', 'Bad', '2026-05-23T09:00:00Z',
                     '2026-05-23T10:00:00Z', 'UTC', 'local', 10)",
            )
            .execute(&pool)
            .await
            .is_err()
        );

        assert!(
            sqlx::query(
                "INSERT INTO calendar_events
                (id, title, start_time, end_time, timezone, calendar_id, geo_lat)
             VALUES ('bad-geo', 'Bad', '2026-05-23T09:00:00Z',
                     '2026-05-23T10:00:00Z', 'UTC', 'local', 25.0)",
            )
            .execute(&pool)
            .await
            .is_err()
        );

        assert!(
            sqlx::query(
                "INSERT INTO calendar_events
                (id, title, start_time, end_time, timezone, calendar_id)
             VALUES ('bad-fk', 'Bad', '2026-05-23T09:00:00Z',
                     '2026-05-23T10:00:00Z', 'UTC', 'missing')",
            )
            .execute(&pool)
            .await
            .is_err()
        );
    });
}

#[test]
fn deleting_calendar_event_preserves_pomodoro_segments() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        insert_event(&pool).await;
        insert_open_run(&pool, "run-1").await.unwrap();

        sqlx::query(
            "INSERT INTO pomodoro_segments
                (id, event_id, event_date, run_id, rhythm_position, phase,
                 planned_start, planned_end, actual_start, actual_end, status, end_reason)
             VALUES ('segment-1', 'event-1', '2026-05-23', 'run-1', 1, 'focus',
                     '2026-05-23T09:00:00Z', '2026-05-23T09:40:00Z',
                     '2026-05-23T09:00:00Z', '2026-05-23T09:20:00Z',
                     'interrupted', 'stopped')",
        )
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query("DELETE FROM calendar_events WHERE id = 'event-1'")
            .execute(&pool)
            .await
            .unwrap();

        let segment_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM pomodoro_segments WHERE id = 'segment-1'")
                .fetch_one(&pool)
                .await
                .unwrap();
        let event_id: Option<String> =
            sqlx::query_scalar("SELECT event_id FROM pomodoro_segments WHERE id = 'segment-1'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(segment_count, 1);
        assert_eq!(event_id, None);
    });
}

#[test]
fn deleting_a_calendar_deletes_its_events_and_imported_objects() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        sqlx::raw_sql(
            "INSERT INTO calendars (id, name, source) VALUES ('imported', 'Imported', 'ics');
             INSERT INTO calendar_events (id, title, start_time, end_time, calendar_id)
             VALUES ('event-1', 'Plain', '2026-05-23T11:00:00Z', '2026-05-23T12:00:00Z', 'imported');
             INSERT INTO icalendar_objects
                (id, import_id, calendar_id, source_kind, source_name, source_fingerprint,
                 created_at, updated_at)
             VALUES ('object-1', 'import-1', 'imported', 'import-file', 'a.ics', 'fingerprint-a',
                     '2026-05-23T00:00:00Z', '2026-05-23T00:00:00Z');",
        )
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query("DELETE FROM calendars WHERE id = 'imported'")
            .execute(&pool)
            .await
            .unwrap();

        let remaining: i64 = sqlx::query_scalar(
            "SELECT (SELECT COUNT(*) FROM calendar_events)
                  + (SELECT COUNT(*) FROM icalendar_objects)",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(remaining, 0);
    });
}

const EVENT_GROUPS_VERSION: i64 = 20_261_226_230_500;

#[test]
fn event_group_migration_keeps_events_archives_and_music_assignments_uncaptured() {
    super::block_on(async {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::raw_sql("PRAGMA foreign_keys=ON")
            .execute(&pool)
            .await
            .unwrap();
        let up_to = |version: i64| {
            sqlx::migrate::Migrator::with_migrations(
                crate::up_migrations()
                    .filter(|migration| migration.version <= version)
                    .cloned()
                    .collect(),
            )
        };
        up_to(EVENT_GROUPS_VERSION - 1).run(&pool).await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO sync_spaces (space_id, vault_id, created_at_ms) VALUES (zeroblob(16), 'vault', 0);
             INSERT INTO projects (id, name) VALUES ('project', 'Project');",
        )
        .execute(&pool)
        .await
        .unwrap();
        insert_event(&pool).await;
        sqlx::raw_sql(
            "UPDATE calendar_events SET project_id = 'project' WHERE id = 'event-1';
             INSERT INTO music_context_assignments
                 (owner_kind, owner_id, phase, sync_key, behavior, playlist_id, provenance_kind,
                  updated_at_ms)
             VALUES ('project-default', 'project', 'focus', 'key', 'play-automatically', 'list',
                     'explicit', 7);",
        )
        .execute(&pool)
        .await
        .unwrap();
        let before = (
            table_rows(&pool, "music_context_").await,
            table_rows(&pool, "sync_").await,
        );

        up_to(EVENT_GROUPS_VERSION).run(&pool).await.unwrap();

        // Every device runs the migration itself, so none of it is captured as a change.
        let after = (
            table_rows(&pool, "music_context_").await,
            table_rows(&pool, "sync_").await,
        );
        assert_eq!(after, before);
        crate::run_migrations(&pool).await.unwrap();
        let event: (Option<String>, Option<String>) = sqlx::query_as(
            "SELECT project_id, project_group_id FROM calendar_events WHERE id = 'event-1'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(event, (Some("project".into()), None));

        // The rebuilt table admits the new owner kind, and removing a group only clears it.
        sqlx::raw_sql(
            "INSERT INTO music_context_assignments
                 (owner_kind, owner_id, phase, sync_key, behavior, provenance_kind, updated_at_ms)
             VALUES ('event-default', 'no-project', 'focus', 'other', 'pause-music', 'explicit', 8);
             INSERT INTO project_groups (id, name, order_key) VALUES ('group', 'Group', 'a0');
             UPDATE calendar_events SET project_id = NULL, project_group_id = 'group'
             WHERE id = 'event-1';
             DELETE FROM project_groups WHERE id = 'group';",
        )
        .execute(&pool)
        .await
        .unwrap();
        let group: Option<String> =
            sqlx::query_scalar("SELECT project_group_id FROM calendar_events WHERE id = 'event-1'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(group, None);
    });
}

#[test]
fn schema_bounds_the_music_output_device_of_events_and_archives() {
    super::block_on(async {
        let pool = super::helpers::migrated_memory_pool().await;
        insert_event(&pool).await;
        sqlx::query(
            "INSERT INTO calendar_event_archives
                (id, source_event_id, archived_at, title, start_time, end_time,
                 calendar_id, created_at, updated_at)
             VALUES ('archive-1', 'event-1', '2026-05-23T11:00:00Z', 'Focus block',
                     '2026-05-23T09:00:00Z', '2026-05-23T10:00:00Z',
                     'local', '2026-05-23T08:00:00Z', '2026-05-23T08:00:00Z')",
        )
        .execute(&pool)
        .await
        .unwrap();
        for table in ["calendar_events", "calendar_event_archives"] {
            let unset: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT music_output_device FROM {table}"
            )))
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(unset, None, "{table}");
            for (value, accepted) in [
                ("'mobile'", true),
                ("'desktop'", true),
                ("NULL", true),
                ("'watch'", false),
                ("''", false),
            ] {
                let written = sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                    "UPDATE {table} SET music_output_device = {value}"
                )))
                .execute(&pool)
                .await;
                assert_eq!(written.is_ok(), accepted, "{table} {value}");
            }
        }
    });
}
