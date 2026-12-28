use super::helpers::{insert_event, insert_open_run, migrated_memory_pool};

#[test]
fn schema_accepts_current_pomodoro_preset_keys() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        insert_event(&pool).await;

        sqlx::query(
            "INSERT INTO calendar_event_pomodoro_configs
                (event_id, rhythm_kind, rhythm_source, preset_key, idle_timeout_minutes)
             VALUES ('event-1', 'count', 'preset', 'adaptive', 3)",
        )
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query(
            "UPDATE calendar_event_pomodoro_configs SET preset_key = 'balanced' WHERE event_id = 'event-1'",
        )
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO pomodoro_runs
                (id, event_id, original_event_id, event_date, planned_start, planned_end,
                 started_at, rhythm_kind, rhythm_source, preset_key, last_heartbeat, start_trigger)
             VALUES ('run-balanced', 'event-1', 'event-1', '2026-05-23',
                     '2026-05-23T09:00:00Z', '2026-05-23T10:00:00Z',
                     '2026-05-23T09:00:00Z', 'count', 'preset', 'balanced',
                     '2026-05-23T09:00:00Z', 'manual')",
        )
        .execute(&pool)
        .await
        .unwrap();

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

        sqlx::query(
            "INSERT INTO calendar_event_archive_pomodoro_configs
                (archive_event_id, rhythm_kind, rhythm_source, preset_key, idle_timeout_minutes)
             VALUES ('archive-1', 'count', 'preset', 'adaptive', 3)",
        )
        .execute(&pool)
        .await
        .unwrap();
    });
}

#[test]
fn schema_keeps_pomodoro_foreign_key_targets() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        let references = [
            (
                "calendar_event_pomodoro_config_count_rhythms",
                "calendar_events",
            ),
            (
                "calendar_event_pomodoro_config_sequence_steps",
                "calendar_events",
            ),
            ("pomodoro_run_count_rhythms", "pomodoro_runs"),
            ("pomodoro_run_sequence_steps", "pomodoro_runs"),
            ("pomodoro_segments", "pomodoro_runs"),
            ("pomodoro_run_events", "pomodoro_runs"),
            (
                "calendar_event_archive_pomodoro_config_count_rhythms",
                "calendar_event_archives",
            ),
            (
                "calendar_event_archive_pomodoro_config_sequence_steps",
                "calendar_event_archives",
            ),
            ("pomodoro_run_adaptive_snapshots", "pomodoro_runs"),
            ("pomodoro_adaptive_context_snapshots", "pomodoro_runs"),
            ("pomodoro_adaptive_decisions", "pomodoro_runs"),
            ("pomodoro_adaptive_planned_blocks", "pomodoro_runs"),
            ("pomodoro_adaptive_assignments", "pomodoro_runs"),
            ("distractions_block_events", "pomodoro_runs"),
        ];

        for (child_table, target_table) in references {
            let query = format!(
                "SELECT COUNT(*) AS count
                 FROM pragma_foreign_key_list('{child_table}')
                 WHERE \"table\" = '{target_table}'",
            );
            let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(query.as_str()))
                .fetch_one(&pool)
                .await
                .unwrap();
            assert!(count > 0, "{child_table} should reference {target_table}",);
        }
    });
}

#[test]
fn schema_allows_only_one_open_pomodoro_run() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        insert_event(&pool).await;

        insert_open_run(&pool, "run-1").await.unwrap();
        assert!(insert_open_run(&pool, "run-2").await.is_err());

        sqlx::query(
            "UPDATE pomodoro_runs
             SET ended_at = '2026-05-23T09:30:00Z', end_reason = 'stopped'
             WHERE id = 'run-1'",
        )
        .execute(&pool)
        .await
        .unwrap();

        insert_open_run(&pool, "run-2").await.unwrap();
    });
}

#[test]
fn schema_allows_only_one_active_pomodoro_segment() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        insert_event(&pool).await;
        insert_open_run(&pool, "run-1").await.unwrap();

        sqlx::query(
            "INSERT INTO pomodoro_segments
                (id, event_id, event_date, run_id, rhythm_position, phase,
                 planned_start, planned_end, actual_start, status)
             VALUES ('segment-1', 'event-1', '2026-05-23', 'run-1', 1, 'focus',
                     '2026-05-23T09:00:00Z', '2026-05-23T09:40:00Z',
                     '2026-05-23T09:00:00Z', 'active')",
        )
        .execute(&pool)
        .await
        .unwrap();

        let second_active = sqlx::query(
            "INSERT INTO pomodoro_segments
                (id, event_id, event_date, run_id, rhythm_position, phase,
                 planned_start, planned_end, actual_start, status)
             VALUES ('segment-2', 'event-1', '2026-05-23', 'run-1', 1, 'short_break',
                     '2026-05-23T09:40:00Z', '2026-05-23T09:45:00Z',
                     '2026-05-23T09:40:00Z', 'active')",
        )
        .execute(&pool)
        .await;

        assert!(second_active.is_err());
    });
}

const SEGMENT_END_REFUSAL: &str = "A Focus segment end must agree with its status";

/// Every status paired with each presence of an actual end and an end reason.
fn segment_end_cases() -> Vec<(
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
    bool,
)> {
    let mut cases = Vec::new();
    for status in ["active", "completed", "interrupted"] {
        for actual_end in [None, Some("2026-05-23T09:40:00Z")] {
            for end_reason in [None, Some("completed")] {
                let closed = status != "active";
                let agrees = actual_end.is_some() == closed && end_reason.is_some() == closed;
                cases.push((status, actual_end, end_reason, agrees));
            }
        }
    }
    cases
}

#[test]
fn schema_ties_a_pomodoro_segment_end_to_its_status_on_insert() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        insert_event(&pool).await;

        for (index, (status, actual_end, end_reason, agrees)) in
            segment_end_cases().into_iter().enumerate()
        {
            let run_id = format!("run-{index}");
            insert_open_run(&pool, &run_id).await.unwrap();
            let inserted = sqlx::query(
                "INSERT INTO pomodoro_segments
                    (id, event_id, event_date, run_id, rhythm_position, phase,
                     planned_start, planned_end, actual_start, actual_end, status, end_reason)
                 VALUES (?, 'event-1', '2026-05-23', ?, 1, 'focus',
                         '2026-05-23T09:00:00Z', '2026-05-23T09:40:00Z',
                         '2026-05-23T09:00:00Z', ?, ?, ?)",
            )
            .bind(format!("segment-{index}"))
            .bind(&run_id)
            .bind(actual_end)
            .bind(status)
            .bind(end_reason)
            .execute(&pool)
            .await;
            let case = format!("{status} {actual_end:?} {end_reason:?}");
            match inserted {
                Ok(_) => assert!(agrees, "{case} was accepted"),
                Err(error) => {
                    assert!(!agrees, "{case} was refused: {error}");
                    assert!(error.to_string().contains(SEGMENT_END_REFUSAL), "{error}");
                }
            }
            sqlx::query(
                "UPDATE pomodoro_runs
                 SET ended_at = '2026-05-23T09:40:00Z', end_reason = 'stopped'
                 WHERE id = ?",
            )
            .bind(&run_id)
            .execute(&pool)
            .await
            .unwrap();
        }
    });
}

#[test]
fn schema_ties_a_pomodoro_segment_end_to_its_status_on_update() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        insert_event(&pool).await;
        insert_open_run(&pool, "run-1").await.unwrap();
        sqlx::query(
            "INSERT INTO pomodoro_segments
                (id, event_id, event_date, run_id, rhythm_position, phase,
                 planned_start, planned_end, actual_start, status)
             VALUES ('segment-1', 'event-1', '2026-05-23', 'run-1', 1, 'focus',
                     '2026-05-23T09:00:00Z', '2026-05-23T09:40:00Z',
                     '2026-05-23T09:00:00Z', 'active')",
        )
        .execute(&pool)
        .await
        .unwrap();

        for (status, actual_end, end_reason, agrees) in segment_end_cases() {
            let updated = sqlx::query(
                "UPDATE pomodoro_segments SET status = ?, actual_end = ?, end_reason = ?
                 WHERE id = 'segment-1'",
            )
            .bind(status)
            .bind(actual_end)
            .bind(end_reason)
            .execute(&pool)
            .await;
            let case = format!("{status} {actual_end:?} {end_reason:?}");
            match updated {
                Ok(_) => assert!(agrees, "{case} was accepted"),
                Err(error) => {
                    assert!(!agrees, "{case} was refused: {error}");
                    assert!(error.to_string().contains(SEGMENT_END_REFUSAL), "{error}");
                }
            }
        }

        sqlx::query(
            "UPDATE pomodoro_segments SET status = 'active', actual_end = NULL, end_reason = NULL
             WHERE id = 'segment-1'",
        )
        .execute(&pool)
        .await
        .unwrap();
        let closing_without_a_reason = sqlx::query(
            "UPDATE pomodoro_segments SET status = 'completed', actual_end = '2026-05-23T09:40:00Z'
             WHERE id = 'segment-1'",
        )
        .execute(&pool)
        .await;
        assert!(closing_without_a_reason.is_err());
    });
}

#[test]
fn schema_accepts_only_recorded_pomodoro_pause_reasons() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        insert_event(&pool).await;
        insert_open_run(&pool, "run-1").await.unwrap();
        sqlx::query(
            "INSERT INTO pomodoro_segments
                (id, event_id, event_date, run_id, rhythm_position, phase,
                 planned_start, planned_end, actual_start, status)
             VALUES ('segment-1', 'event-1', '2026-05-23', 'run-1', 1, 'focus',
                     '2026-05-23T09:00:00Z', '2026-05-23T09:40:00Z',
                     '2026-05-23T09:00:00Z', 'active')",
        )
        .execute(&pool)
        .await
        .unwrap();

        let pause = |ordinal: i64, reason: &'static str| {
            sqlx::query(
                "INSERT INTO pomodoro_pauses (segment_id, ordinal, started_at, ended_at, reason)
                 VALUES ('segment-1', ?, '2026-05-23T09:05:00Z', '2026-05-23T09:06:00Z', ?)",
            )
            .bind(ordinal)
            .bind(reason)
        };
        for (ordinal, reason) in ["manual", "idle", "suspend"].into_iter().enumerate() {
            pause(ordinal as i64, reason).execute(&pool).await.unwrap();
        }
        assert!(pause(3, "break").execute(&pool).await.is_err());
        assert!(pause(3, "").execute(&pool).await.is_err());

        let renamed = sqlx::query(
            "UPDATE pomodoro_pauses SET reason = 'away' WHERE segment_id = 'segment-1' AND ordinal = 0",
        )
        .execute(&pool)
        .await;
        assert!(renamed.is_err());
    });
}

#[test]
fn schema_accepts_focus_failed_pomodoro_history() {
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
                     '2026-05-23T09:00:00Z', '2026-05-23T09:10:00Z',
                     'interrupted', 'focus_failed')",
        )
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO pomodoro_run_events
                (id, run_id, segment_id, event_type, occurred_at, phase, reason, duration_seconds)
             VALUES ('event-1', 'run-1', 'segment-1', 'focus_failed',
                     '2026-05-23T09:11:00Z', 'focus', 'long_idle', 60)",
        )
        .execute(&pool)
        .await
        .unwrap();
    });
}

#[test]
fn schema_creates_pomodoro_adaptive_tables() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        let adaptive_tables = [
            "pomodoro_adaptive_policies",
            "pomodoro_adaptive_policy_bounds",
            "pomodoro_adaptive_context_states",
            "pomodoro_adaptive_context_state_history",
            "pomodoro_adaptive_context_snapshots",
            "pomodoro_adaptive_context_snapshot_features",
            "pomodoro_adaptive_data_quality_flags",
            "pomodoro_adaptive_decisions",
            "pomodoro_adaptive_decision_values",
            "pomodoro_adaptive_decision_reasons",
            "pomodoro_adaptive_decision_state_scores",
            "pomodoro_run_adaptive_snapshots",
            "pomodoro_adaptive_planned_blocks",
            "pomodoro_adaptive_experiments",
            "pomodoro_adaptive_experiment_variants",
            "pomodoro_adaptive_assignments",
            "pomodoro_adaptive_outcomes",
            "distractions_block_events",
            "distractions_block_event_rule_snapshots",
        ];

        for table in adaptive_tables {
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
fn schema_control_request_is_whole_or_absent() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        sqlx::query(
            "INSERT INTO pomodoro_control_requests (device_id, updated_at_ms) VALUES ('phone', 1)",
        )
        .execute(&pool)
        .await
        .unwrap();
        let set = async |assignments: &str| {
            sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                "UPDATE pomodoro_control_requests SET {assignments}"
            )))
            .execute(&pool)
            .await
        };
        for partial in ["request_id = 'r'", "intent = 'pause'", "seconds = 60"] {
            assert!(set(partial).await.is_err(), "{partial}");
        }
        for intent in [
            "pause",
            "resume",
            "stop",
            "advance",
            "skip_break",
            "extend_break",
            "extend_focus",
        ] {
            set(&format!(
                "request_id = 'r', target_device_id = 'desktop', run_id = 'run',
                 intent = '{intent}', seen_updated_at_ms = 1"
            ))
            .await
            .unwrap();
        }
        for invalid in [
            "intent = 'start_scheduled'",
            "run_id = NULL",
            "request_id = NULL",
            "seen_updated_at_ms = NULL",
            "seconds = -1",
        ] {
            assert!(set(invalid).await.is_err(), "{invalid}");
        }
        set("seconds = 300").await.unwrap();
        set(
            "request_id = NULL, target_device_id = NULL, run_id = NULL, intent = NULL,
             seconds = NULL, seen_updated_at_ms = NULL",
        )
        .await
        .unwrap();
    });
}
