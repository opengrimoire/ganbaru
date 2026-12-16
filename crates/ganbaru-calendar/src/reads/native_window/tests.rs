use super::*;

#[test]
fn native_window_selects_civil_labels_across_render_dates_and_filters_exact_instants() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        sqlx::raw_sql("INSERT INTO calendar_events(id, title, start_time, end_time, timezone, calendar_id)
            VALUES ('east', 'East', '2024-07-01 00:15', '2024-07-01 00:45', 'Pacific/Kiritimati', 'native-calendar'),
                   ('west', 'West', '2024-06-29 23:00', '2024-06-29 23:30', 'America/Adak', 'native-calendar'),
                   ('outside', 'Outside', '2024-06-30 12:00', '2024-06-30 12:30', 'Pacific/Kiritimati', 'native-calendar');")
            .execute(&pool).await.unwrap();
        let window = Window::new(
            "2024-06-30",
            "2024-06-30",
            &civil_time::zone("UTC").unwrap(),
        )
        .unwrap();
        let result = snapshot(&pool, &window, false).await;
        assert!(result.diagnostics.is_empty());
        assert_eq!(result.occurrences.len(), 2);
        for (id, date, start, end) in [
            (
                "east",
                "2024-07-01",
                "2024-06-30T10:15:00.000Z",
                "2024-06-30T10:45:00.000Z",
            ),
            (
                "west",
                "2024-06-29",
                "2024-06-30T08:00:00.000Z",
                "2024-06-30T08:30:00.000Z",
            ),
        ] {
            let row = result.occurrences.iter().find(|row| row.id == id).unwrap();
            assert_eq!(row.recurrence_date, date);
            assert_eq!(row.start_time, start);
            assert_eq!(row.end_time, end);
        }
    });
}

#[test]
fn native_window_keeps_civil_gap_and_legacy_home_labels_for_every_consumer() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        sqlx::raw_sql("INSERT INTO calendar_events(id, title, start_time, end_time, timezone, calendar_id)
            VALUES ('gap', 'Explicit gap', '2024-03-10T02:00:00', '2024-03-10T02:30:00', 'America/New_York', 'native-calendar'),
                   ('civil', 'Legacy civil', '2024-03-10 00:15', '2024-03-10 00:45', 'America/New_York', 'native-calendar');
            INSERT INTO calendar_event_pomodoro_configs(event_id, rhythm_kind, rhythm_source)
                SELECT id, 'count', 'custom' FROM calendar_events WHERE id IN ('gap', 'civil');
            INSERT INTO calendar_event_pomodoro_config_count_rhythms(event_id, focus_duration_minutes, short_break_minutes, long_break_minutes, long_break_after_focus_count)
                SELECT id, 25, 5, 15, 4 FROM calendar_events WHERE id IN ('gap', 'civil');
            INSERT INTO calendar_event_notifications(id, event_id, offset_minutes)
                VALUES ('gap-notice', 'gap', 10), ('civil-notice', 'civil', 10);")
            .execute(&pool).await.unwrap();
        let window = Window::new(
            "2024-03-10",
            "2024-03-10",
            &civil_time::zone("America/New_York").unwrap(),
        )
        .unwrap();
        for purpose in [
            WindowPurpose::Render,
            WindowPurpose::Focus,
            WindowPurpose::Notifications,
        ] {
            let mut tx = pool.begin().await.unwrap();
            let source = read(&mut tx, &window, purpose, false).await.unwrap();
            tx.commit().await.unwrap();
            let result = source.expand(&window).unwrap();
            assert!(result.diagnostics.is_empty());
            for (id, start, end) in [
                (
                    "gap",
                    "2024-03-10T07:00:00.000Z",
                    "2024-03-10T07:30:00.000Z",
                ),
                (
                    "civil",
                    "2024-03-10T05:15:00.000Z",
                    "2024-03-10T05:45:00.000Z",
                ),
            ] {
                let row = result
                    .occurrences
                    .iter()
                    .find(|row| row.id == id)
                    .unwrap_or_else(|| panic!("Native window lost home-zone occurrence {id}"));
                assert_eq!(row.start_time, start);
                assert_eq!(row.end_time, end);
            }
        }
    });
}

async fn pool() -> SqlitePool {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    ganbaru_db::test_support::apply_migrated_template(&pool)
        .await
        .unwrap();
    sqlx::raw_sql("INSERT INTO calendars(id, name, source) VALUES('native-calendar', 'Native', 'local');
        INSERT INTO calendar_events(id, title, start_time, end_time, timezone, calendar_id, rrule)
        VALUES('series', 'Home-zone series', '2024-03-09T14:00:00Z', '2024-03-09T15:00:00Z', 'America/New_York', 'native-calendar', 'FREQ=DAILY;COUNT=3');")
        .execute(&pool).await.unwrap();
    pool
}

/// Count cached statements once the SQLite worker has finished the previous command.
///
/// The worker sends a query's rows before it publishes the new cache size, so a
/// ping round trip orders the read after that update.
async fn cached_statements(connection: &mut sqlx::SqliteConnection) -> usize {
    use sqlx::Connection;
    connection.ping().await.unwrap();
    connection.cached_statements_size()
}

#[test]
fn empty_native_windows_do_not_prepare_child_queries_and_preserve_requested_totals() {
    use sqlx::Connection;
    crate::test_support::block_on(async {
        let pool = pool().await;
        let window = window("2024-03-09", "2024-03-15");
        let mut tx = pool.begin().await.unwrap();
        tx.clear_cached_statements().await.unwrap();
        // The fixture has a Calendar event, but no Focus configuration.
        let source = read(&mut tx, &window, WindowPurpose::Focus, false)
            .await
            .unwrap();
        assert!(source.events.is_empty());
        assert_eq!(source.total_event_count, None);
        assert_eq!(cached_statements(&mut tx).await, 1);
        let source = read(&mut tx, &window, WindowPurpose::Focus, true)
            .await
            .unwrap();
        assert_eq!(source.total_event_count, Some(1));
        assert_eq!(cached_statements(&mut tx).await, 2);
        let result = source.expand(&window).unwrap();
        assert!(result.occurrences.is_empty());
        assert!(result.overrides.is_empty());
        assert!(result.attendees.is_empty());
        tx.rollback().await.unwrap();
        pool.close().await;
    });
}

fn window(start: &str, end: &str) -> Window {
    Window::new(start, end, &civil_time::zone("UTC").unwrap()).unwrap()
}

async fn snapshot(
    pool: &SqlitePool,
    window: &Window,
    scheduler_only: bool,
) -> NativeCalendarWindow {
    let mut tx = pool.begin().await.unwrap();
    let purpose = if scheduler_only {
        WindowPurpose::Focus
    } else {
        WindowPurpose::Render
    };
    let source = read(&mut tx, window, purpose, true).await.unwrap();
    tx.commit().await.unwrap();
    source.expand(window).unwrap()
}

#[test]
fn native_notification_window_filters_before_expansion_and_retains_reminder_offsets() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        sqlx::raw_sql("INSERT INTO calendar_events(id, title, start_time, end_time, timezone, calendar_id, rrule)
            VALUES('silent-series', 'No reminders', '2024-03-09T14:00:00Z', '2024-03-09T15:00:00Z', 'UTC', 'native-calendar', 'FREQ=DAILY');
            INSERT INTO calendar_event_notifications(id, event_id, offset_minutes) VALUES('notice', 'series', 10);
            INSERT INTO calendar_event_attendees(id, event_id, email, role, status) VALUES('guest', 'series', 'guest@example.test', 'req-participant', 'accepted');")
            .execute(&pool).await.unwrap();
        let window = window("2024-03-09", "2024-03-15");
        let mut tx = pool.begin().await.unwrap();
        let source = read(&mut tx, &window, WindowPurpose::Notifications, false)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let result = source.expand(&window).unwrap();
        assert_eq!(result.events.len(), 1);
        assert_eq!(result.events[0].id, "series");
        assert_eq!(result.events[0].notifications.as_deref(), Some("[10]"));
        assert_eq!(result.occurrences.len(), 3);
        assert_eq!(result.occurrences[1].start_time, "2024-03-10T13:00:00.000Z");
        assert!(result.attendees.is_empty());
    });
}

#[test]
fn native_window_expands_canonical_home_zone_with_all_children_in_one_snapshot() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        sqlx::raw_sql("INSERT INTO calendar_event_exdates(id, event_id, occurrence_date) VALUES('excluded', 'series', '2024-03-10');
            INSERT INTO calendar_event_rdates(id, event_id, occurrence_start) VALUES('added', 'series', '2024-03-20T13:00:00Z');
            INSERT INTO calendar_event_notifications(id, event_id, offset_minutes) VALUES('notice', 'series', 10);
            INSERT INTO calendar_event_attendees(id, event_id, email, role, status) VALUES('guest', 'series', 'guest@example.test', 'req-participant', 'accepted');")
            .execute(&pool).await.unwrap();
        let result = snapshot(&pool, &window("2024-03-09", "2024-03-20"), false).await;
        assert!(result.diagnostics.is_empty());
        assert_eq!(result.events.len(), 1);
        assert_eq!(result.attendees.len(), 1);
        assert_eq!(result.events[0].notifications.as_deref(), Some("[10]"));
        assert_eq!(result.total_event_count, Some(1));
        assert_eq!(
            result
                .occurrences
                .iter()
                .map(|value| value.id.as_str())
                .collect::<Vec<_>>(),
            ["series", "series::2024-03-11", "series::2024-03-20"]
        );
        assert_eq!(result.occurrences[1].start_time, "2024-03-11T13:00:00.000Z");
    });
}

#[test]
fn native_window_applies_off_window_override_without_losing_recurrence_provenance() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        sqlx::query("INSERT INTO calendar_event_overrides(id, parent_event_id, recurrence_id, title, start_time, end_time)
            VALUES('moved', 'series', '2024-03-10T13:00:00Z', 'Moved', '2024-03-20T13:00:00Z', '2024-03-20T14:00:00Z')")
            .execute(&pool).await.unwrap();
        let result = snapshot(&pool, &window("2024-03-20", "2024-03-20"), false).await;
        assert_eq!(result.occurrences.len(), 1);
        assert_eq!(result.occurrences[0].id, "series::2024-03-10");
        assert_eq!(result.occurrences[0].recurrence_date, "2024-03-10");
        assert_eq!(result.occurrences[0].override_id.as_deref(), Some("moved"));
        assert_eq!(result.overrides[0].title.as_deref(), Some("Moved"));
    });
}

#[test]
fn native_window_releases_sqlite_before_expansion_and_keeps_its_committed_snapshot() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        let window = window("2024-03-09", "2024-03-15");
        let mut tx = pool.begin().await.unwrap();
        let source = read(&mut tx, &window, WindowPurpose::Render, false)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        sqlx::query("UPDATE calendar_events SET title='Later edit', rrule='FREQ=DAILY;COUNT=5' WHERE id='series'")
            .execute(&pool).await.unwrap();
        let before = source.expand(&window).unwrap();
        assert_eq!(before.events[0].title, "Home-zone series");
        assert_eq!(before.occurrences.len(), 3);
        let after = snapshot(&pool, &window, false).await;
        assert_eq!(after.events[0].title, "Later edit");
        assert_eq!(after.occurrences.len(), 5);
    });
}

#[test]
fn native_window_reports_preservation_only_rules_without_silently_reinterpreting_them() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        sqlx::query("UPDATE calendar_events SET rrule='FREQ=DAILY;BYHOUR=9,15' WHERE id='series'")
            .execute(&pool)
            .await
            .unwrap();
        let result = snapshot(&pool, &window("2024-03-09", "2024-03-15"), false).await;
        assert_eq!(
            result.events[0].rrule.as_deref(),
            Some("FREQ=DAILY;BYHOUR=9,15")
        );
        assert!(result.occurrences.is_empty());
        assert_eq!(result.diagnostics.len(), 1);
        assert_eq!(result.diagnostics[0].event_id, "series");
        assert!(result.diagnostics[0].message.contains("BYHOUR"));
    });
}

#[test]
fn native_window_counts_excess_templates_and_rejects_bad_windows() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        sqlx::query("WITH RECURSIVE n(value) AS (VALUES(1) UNION ALL SELECT value+1 FROM n WHERE value<10000)
            INSERT INTO calendar_events(id, title, start_time, end_time, timezone, calendar_id, rrule)
            SELECT 'extra-' || value, 'Extra', '2024-03-09T09:00:00Z', '2024-03-09T10:00:00Z', 'UTC', 'native-calendar', 'FREQ=DAILY' FROM n")
            .execute(&pool).await.unwrap();
        let mut tx = pool.begin().await.unwrap();
        let source = read(
            &mut tx,
            &window("2024-03-09", "2024-03-09"),
            WindowPurpose::Render,
            false,
        )
        .await
        .unwrap();
        assert_eq!(source.events.len(), 10_000);
        assert_eq!(source.omitted_template_count, 1);
        assert!(
            Window::new(
                "2024-03-10",
                "2024-03-09",
                &civil_time::zone("UTC").unwrap()
            )
            .is_err()
        );
        assert!(
            Window::new(
                "1900-01-01",
                "2026-01-01",
                &civil_time::zone("UTC").unwrap()
            )
            .is_err()
        );
    });
}

/// Largest JSON document the frontend parser accepts as a Calendar window.
const FRONTEND_JSON_BYTES: usize = 64 * 1024 * 1024;

/// One honest timed event that every read purpose selects, before any flood row starts.
const HONEST_EVENT_SQL: &str = "INSERT INTO calendar_events(id, title, start_time, end_time, timezone, calendar_id)
    VALUES('honest', 'Honest', '2024-03-09T08:00:00Z', '2024-03-09T09:00:00Z', 'UTC', 'native-calendar');";

/// Make every event visible to the Focus and notification purposes.
const SELECT_FOR_EVERY_PURPOSE_SQL: &str = "
    INSERT OR IGNORE INTO calendar_event_pomodoro_configs(event_id, rhythm_kind, rhythm_source)
        SELECT id, 'count', 'custom' FROM calendar_events;
    INSERT OR IGNORE INTO calendar_event_pomodoro_config_count_rhythms(event_id, focus_duration_minutes, short_break_minutes, long_break_minutes, long_break_after_focus_count)
        SELECT id, 25, 5, 15, 4 FROM calendar_events;
    INSERT INTO calendar_event_notifications(id, event_id, offset_minutes)
        SELECT 'notice-' || id, id, 10 FROM calendar_events;";

/// Assert what the frontend parser would reject outright in a window.
fn assert_frontend_accepts(result: &NativeCalendarWindow, label: &str) {
    let mut ids = std::collections::BTreeSet::new();
    assert!(
        result.occurrences.iter().all(|row| ids.insert(&row.id)),
        "{label} window repeats an occurrence id"
    );
    assert!(
        result.occurrences.len() <= 10_000,
        "{label} window has {} occurrences",
        result.occurrences.len()
    );
    assert!(result.events.len() <= 10_000);
    let bytes = serde_json::to_vec(result).unwrap().len();
    assert!(
        bytes <= FRONTEND_JSON_BYTES,
        "{label} window is {bytes} bytes"
    );
}

#[test]
fn template_flood_keeps_honest_events_in_the_window() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        sqlx::raw_sql(HONEST_EVENT_SQL)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::raw_sql("
            WITH RECURSIVE n(value) AS (VALUES(1) UNION ALL SELECT value+1 FROM n WHERE value<10001)
            INSERT INTO calendar_events(id, title, start_time, end_time, timezone, calendar_id, rrule)
            SELECT 'flood-' || value, 'Flood', '2024-03-09T15:00:00Z', '2024-03-09T15:30:00Z', 'UTC', 'native-calendar', 'FREQ=DAILY' FROM n;
            WITH RECURSIVE n(value) AS (VALUES(1) UNION ALL SELECT value+1 FROM n WHERE value<300)
            INSERT INTO calendar_events(id, title, start_time, end_time, timezone, calendar_id)
            SELECT 'long-title-' || value, replace(hex(zeroblob(262144)), '00', 'x'), '2024-03-09T16:00:00Z', '2024-03-09T16:30:00Z', 'UTC', 'native-calendar' FROM n;
            WITH RECURSIVE n(value) AS (VALUES(1) UNION ALL SELECT value+1 FROM n WHERE value<4)
            INSERT INTO calendar_events(id, title, start_time, end_time, timezone, calendar_id, rrule)
            SELECT 'long-rule-' || value, 'Long rule', '2024-03-09T16:00:00Z', '2024-03-09T16:30:00Z', 'UTC', 'native-calendar',
                   'FREQ=DAILY;X-PAD=' || replace(hex(zeroblob(9000)), '00', 'A') FROM n;
            INSERT INTO calendar_events(id, title, start_time, end_time, timezone, calendar_id, rrule)
            VALUES('owned', 'Owned rows', '2024-03-09T16:00:00Z', '2024-03-09T16:30:00Z', 'UTC', 'native-calendar', 'FREQ=DAILY');
            WITH RECURSIVE n(value) AS (VALUES(1) UNION ALL SELECT value+1 FROM n WHERE value<100001)
            INSERT INTO calendar_event_exdates(id, event_id, occurrence_date)
            SELECT 'owned-' || value, 'owned', printf('1900-01-01-%d', value) FROM n;
            WITH RECURSIVE n(value) AS (VALUES(1) UNION ALL SELECT value+1 FROM n WHERE value<300)
            INSERT INTO calendar_events(id, title, start_time, end_time, timezone, calendar_id)
            SELECT 'control-' || value, replace(hex(zeroblob(1024)), '00', char(1)), '2024-03-09T17:00:00Z', '2024-03-09T17:30:00Z', 'UTC', 'native-calendar' FROM n;
            INSERT INTO calendar_events(id, title, start_time, end_time, timezone, calendar_id)
            VALUES('huge-idle', 'Huge idle', '2024-03-09T18:00:00Z', '2024-03-09T18:30:00Z', 'UTC', 'native-calendar'),
                  ('series::2024-03-10', 'Id collision', '2024-03-10T13:00:00Z', '2024-03-10T14:00:00Z', 'UTC', 'native-calendar');
            INSERT INTO calendar_event_pomodoro_configs(event_id, rhythm_kind, rhythm_source, idle_timeout_minutes)
            VALUES('huge-idle', 'sequence', 'custom', 9007199254740992);")
            .execute(&pool).await.unwrap();
        sqlx::raw_sql(SELECT_FOR_EVERY_PURPOSE_SQL)
            .execute(&pool)
            .await
            .unwrap();
        let window = window("2024-03-09", "2024-03-11");
        for (label, purpose) in [
            ("render", WindowPurpose::Render),
            ("focus", WindowPurpose::Focus),
            ("notifications", WindowPurpose::Notifications),
        ] {
            let mut tx = pool.begin().await.unwrap();
            let source = read(&mut tx, &window, purpose, false).await;
            tx.commit().await.unwrap();
            assert!(
                source.is_ok(),
                "{label} read failed: {:?}",
                source
                    .err()
                    .map(|error| error.chars().take(200).collect::<String>())
            );
            let result = source.ok().unwrap().expand(&window);
            assert!(result.is_ok(), "{label} expansion failed");
            let result = result.ok().unwrap();
            assert_frontend_accepts(&result, label);
            assert!(
                result.omitted_template_count > 0,
                "{label} hid the omission"
            );
            assert!(
                result.occurrences.iter().any(|row| row.id == "honest"),
                "{label} lost the honest event"
            );
            assert!(
                result.occurrences.iter().any(|row| row.id == "series"),
                "{label} lost the honest series"
            );
            for rejected in ["long-rule-1", "owned", "huge-idle"] {
                assert!(
                    result.events.iter().all(|event| event.id != rejected),
                    "{label} admitted {rejected}"
                );
            }
            assert!(
                result
                    .diagnostics
                    .iter()
                    .any(|row| row.event_id.starts_with("series")),
                "{label} did not report the identity collision"
            );
            assert!(
                result
                    .events
                    .iter()
                    .all(|event| event.title.chars().count() <= 1_024)
            );
        }
    });
}

#[test]
fn native_window_reports_each_value_it_shortens() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        sqlx::raw_sql("
            INSERT INTO calendar_events(id, title, location, start_time, end_time, timezone, calendar_id)
            VALUES
              ('long-title', replace(hex(zeroblob(1025)), '00', 'x'), 'Room',
               '2024-03-09T15:00:00Z', '2024-03-09T15:30:00Z', 'UTC', 'native-calendar'),
              ('long-location', 'Short', replace(hex(zeroblob(2000)), '00', 'y'),
               '2024-03-09T15:00:00Z', '2024-03-09T15:30:00Z', 'UTC', 'native-calendar'),
              ('exact-wide', replace(hex(zeroblob(1024)), '00', char(128512)),
               replace(hex(zeroblob(1024)), '00', 'z'),
               '2024-03-09T15:00:00Z', '2024-03-09T15:30:00Z', 'UTC', 'native-calendar');")
            .execute(&pool)
            .await
            .unwrap();
        let result = snapshot(&pool, &window("2024-03-09", "2024-03-15"), false).await;
        let exact = result
            .events
            .iter()
            .find(|event| event.id == "exact-wide")
            .unwrap();
        assert_eq!(exact.title.chars().count(), 1_024);
        let mut shortened = result.shortened_text;
        shortened.sort_by(|left, right| left.event_id.cmp(&right.event_id));
        assert_eq!(
            shortened,
            vec![
                ShortenedWindowText {
                    event_id: "long-location".into(),
                    title: false,
                    location: true,
                },
                ShortenedWindowText {
                    event_id: "long-title".into(),
                    title: true,
                    location: false,
                },
            ]
        );
    });
}

#[test]
fn expansion_omits_templates_past_the_frontend_text_charge() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        sqlx::raw_sql("
            WITH RECURSIVE n(value) AS (VALUES(1) UNION ALL SELECT value+1 FROM n WHERE value<10000)
            INSERT INTO calendar_events(id, title, location, start_time, end_time, timezone, calendar_id)
            SELECT printf('%.120d', value), replace(hex(zeroblob(1024)), '00', 'x'), replace(hex(zeroblob(1024)), '00', 'y'),
                   '2024-03-09T15:00:00Z', '2024-03-09T15:30:00Z', 'UTC', 'native-calendar' FROM n")
            .execute(&pool).await.unwrap();
        let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM calendar_events ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
        let ids = serde_json::to_string(&ids).unwrap();
        let mut connection = pool.acquire().await.unwrap();
        let events: Vec<DbCalendarEventRow> =
            read_rows(&mut connection, &ids, &admitted_events_sql())
                .await
                .unwrap();
        drop(connection);
        let serialized = serde_json::to_vec(&events).unwrap().len();
        assert!(serialized < FRONTEND_JSON_BYTES);
        let result = WindowSource::from_prepared(events, Vec::new(), Vec::new())
            .expand(&window("2024-03-09", "2024-03-09"));
        let result = result.ok().unwrap();
        assert!(result.omitted_template_count > 0);
        assert!(!result.events.is_empty());
        let charged = text_units(&serde_json::to_value(&result).unwrap()) * 3;
        assert!(charged <= FRONTEND_JSON_BYTES, "charged {charged} bytes");
    });
}

#[test]
fn control_character_flood_stays_inside_the_serialized_limit() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        sqlx::raw_sql(HONEST_EVENT_SQL)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::raw_sql("
            WITH RECURSIVE n(value) AS (VALUES(1) UNION ALL SELECT value+1 FROM n WHERE value<9000)
            INSERT INTO calendar_events(id, title, location, start_time, end_time, timezone, calendar_id)
            SELECT 'control-' || value, replace(hex(zeroblob(1024)), '00', char(1)), replace(hex(zeroblob(1024)), '00', char(1)),
                   '2024-03-09T17:00:00Z', '2024-03-09T17:30:00Z', 'UTC', 'native-calendar' FROM n;")
            .execute(&pool).await.unwrap();
        let window = window("2024-03-09", "2024-03-09");
        let mut tx = pool.begin().await.unwrap();
        let source = read(&mut tx, &window, WindowPurpose::Render, false)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let result = source.expand(&window);
        assert!(result.is_ok(), "the flood failed the window");
        let result = result.ok().unwrap();
        assert_frontend_accepts(&result, "render");
        assert!(result.omitted_template_count > 0);
        assert!(result.occurrences.iter().any(|row| row.id == "honest"));
        let kept: std::collections::BTreeSet<_> = result
            .events
            .iter()
            .map(|event| event.id.as_str())
            .collect();
        assert!(
            result
                .occurrences
                .iter()
                .all(|row| kept.contains(row.template_id.as_str()))
        );
    });
}

#[test]
fn native_window_isolates_faulty_templates_and_still_returns_healthy_events() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        sqlx::raw_sql("INSERT INTO calendar_events(id, title, start_time, end_time, timezone, calendar_id, rrule)
            VALUES ('costly', 'Never matches', '1700-01-01T09:00:00Z', '1700-01-01T10:00:00Z', 'UTC', 'native-calendar', 'FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=30;COUNT=2'),
                   ('bad-override', 'Bad override', '2024-03-10T09:00:00Z', '2024-03-10T10:00:00Z', 'UTC', 'native-calendar', 'FREQ=DAILY;COUNT=3');
            INSERT INTO calendar_event_overrides(id, parent_event_id, recurrence_id, start_time, end_time)
            VALUES ('inverted', 'bad-override', '2024-03-11T09:00:00Z', '2024-03-11T10:00:00Z', '2024-03-11T09:00:00Z');")
            .execute(&pool).await.unwrap();
        let result = snapshot(&pool, &window("2024-03-09", "2024-03-15"), false).await;

        let healthy = result
            .occurrences
            .iter()
            .filter(|occurrence| occurrence.template_id == "series")
            .count();
        assert_eq!(healthy, 3);
        assert_eq!(result.occurrences.len(), 3);
        let mut failed = result
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.event_id.as_str())
            .collect::<Vec<_>>();
        failed.sort_unstable();
        assert_eq!(failed, ["bad-override", "costly"]);
        let costly = result
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.event_id == "costly")
            .unwrap();
        assert!(costly.message.contains("per-event"), "{}", costly.message);
    });
}

#[test]
fn native_render_window_flags_events_whose_resolved_music_plays() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        sqlx::raw_sql("INSERT INTO calendar_events(id, title, start_time, end_time, timezone, calendar_id)
            VALUES('quiet', 'Quiet', '2024-03-09T16:00:00Z', '2024-03-09T17:00:00Z', 'UTC', 'native-calendar');
            INSERT INTO music_playlists(id, name, order_key, created_at_ms, updated_at_ms) VALUES('native-playlist', 'Focus', 'a0', 1, 1);
            INSERT INTO music_context_assignments(owner_kind, owner_id, phase, behavior, playlist_id, provenance_kind, updated_at_ms, sync_key)
            VALUES('event-snapshot', 'series', 'focus', 'play-automatically', 'native-playlist', 'copied-project', 1, lower(hex(randomblob(16)))),
                  ('event-snapshot', 'quiet', 'focus', 'play-automatically', 'native-playlist', 'copied-project', 1, lower(hex(randomblob(16)))),
                  ('event-override', 'quiet', 'focus', 'pause-music', NULL, 'explicit', 1, lower(hex(randomblob(16))));")
            .execute(&pool).await.unwrap();
        let window = window("2024-03-09", "2024-03-09");
        let flags = |result: &NativeCalendarWindow, id: &str| {
            let event = result.events.iter().find(|event| event.id == id).unwrap();
            (event.has_music_playlist, event.has_soundscape)
        };
        let rendered = snapshot(&pool, &window, false).await;
        assert_eq!(flags(&rendered, "series"), (1, 0));
        assert_eq!(flags(&rendered, "quiet"), (0, 0));
        let mut tx = pool.begin().await.unwrap();
        let notifications = read(&mut tx, &window, WindowPurpose::Notifications, false)
            .await
            .unwrap()
            .expand(&window)
            .unwrap();
        tx.rollback().await.unwrap();
        assert!(
            notifications
                .events
                .iter()
                .all(|event| event.has_music_playlist == 0)
        );
    });
}

#[test]
fn recurring_window_sends_each_template_once_and_refers_to_it_by_position() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        sqlx::raw_sql("
            WITH RECURSIVE n(value) AS (VALUES(1) UNION ALL SELECT value+1 FROM n WHERE value<30)
            INSERT INTO calendar_events(id, title, start_time, end_time, timezone, calendar_id, rrule)
            SELECT printf('6f1c2b7e-40d3-4c55-9a10-%012d', value), 'Daily series', '2024-03-01T15:00:00Z', '2024-03-01T15:30:00Z',
                   'UTC', 'native-calendar', 'FREQ=DAILY' FROM n;
            INSERT INTO calendar_event_overrides(id, parent_event_id, recurrence_id, title)
            VALUES('renamed', 'series', '2024-03-10T13:00:00Z', 'Renamed');")
            .execute(&pool).await.unwrap();
        let result = snapshot(&pool, &window("2024-03-09", "2024-03-15"), false).await;
        let value = serde_json::to_value(&result).unwrap();
        let rows = value["occurrences"].as_array().unwrap();
        assert_eq!(rows.len(), result.occurrences.len());
        for (row, occurrence) in rows.iter().zip(&result.occurrences) {
            let template =
                value["events"][usize::try_from(row[0].as_u64().unwrap()).unwrap()]["id"]
                    .as_str()
                    .unwrap();
            let date = row[2].as_str().unwrap();
            let id = if row[1] == 1 {
                template.to_owned()
            } else {
                format!("{template}::{date}")
            };
            assert_eq!(template, occurrence.template_id);
            assert_eq!(id, occurrence.id);
            assert_eq!(date, occurrence.recurrence_date);
            assert_eq!(row[3], occurrence.start_time);
            assert_eq!(row[4], occurrence.end_time);
            let override_id = row[5]
                .as_u64()
                .map(|index| &value["overrides"][usize::try_from(index).unwrap()]["id"]);
            assert_eq!(
                override_id.and_then(serde_json::Value::as_str),
                occurrence.override_id.as_deref()
            );
        }
        // What the same occurrences cost as records that repeat their template's identity.
        let repeated: Vec<_> = result
            .occurrences
            .iter()
            .map(|row| {
                serde_json::json!({
                    "template_id": row.template_id, "id": row.id,
                    "recurring_parent_id": row.recurring_parent_id,
                    "recurrence_date": row.recurrence_date, "start_time": row.start_time,
                    "end_time": row.end_time, "override_id": row.override_id,
                })
            })
            .collect();
        let repeated = serde_json::to_vec(&repeated).unwrap().len();
        let sent = serde_json::to_vec(rows).unwrap().len();
        println!(
            "{} occurrences: {repeated} bytes repeated, {sent} bytes sent",
            rows.len()
        );
        assert!(sent * 3 < repeated, "{sent} of {repeated} bytes");
    });
}

#[test]
fn window_refuses_to_send_an_occurrence_the_frontend_would_misidentify() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        let window = window("2024-03-09", "2024-03-15");
        for corrupt in [
            (|row: &mut NativeOccurrence| row.id = "other".into()) as fn(&mut NativeOccurrence),
            |row| row.template_id = "other".into(),
            |row| row.recurring_parent_id = Some("other".into()),
            |row| row.override_id = Some("other".into()),
        ] {
            let mut result = snapshot(&pool, &window, false).await;
            assert!(serde_json::to_value(&result).is_ok());
            corrupt(&mut result.occurrences[1]);
            assert!(serde_json::to_value(&result).is_err());
        }
    });
}

/// The template selection before it read through indexes, kept to prove the indexed form selects
/// the same templates.
const UNINDEXED_SELECTED_SOURCE_SQL: &str = r#"
    FROM calendar_events ce
    LEFT JOIN calendar_event_pomodoro_configs pc ON pc.event_id = ce.id
    LEFT JOIN calendar_event_pomodoro_config_count_rhythms pcc ON pcc.event_id = ce.id
    WHERE (json_extract(?1, '$.purpose') <> 'focus' OR pc.event_id IS NOT NULL)
    AND (json_extract(?1, '$.purpose') <> 'music' OR
         (pc.event_id IS NULL AND ce.all_day = 0 AND ce.status <> 'cancelled'))
    AND (json_extract(?1, '$.purpose') <> 'notifications' OR EXISTS (
      SELECT 1 FROM calendar_event_notifications n WHERE n.event_id = ce.id
    )) AND (
      (ce.rrule IS NOT NULL AND ce.rrule <> '')
      OR EXISTS (SELECT 1 FROM calendar_event_rdates r WHERE r.event_id = ce.id)
      OR EXISTS (SELECT 1 FROM calendar_event_overrides o WHERE o.parent_event_id = ce.id)
      OR (ce.all_day = 1 AND substr(ce.end_time, 1, 10) >= json_extract(?1, '$.start_date')
          AND substr(ce.start_time, 1, 10) <= json_extract(?1, '$.end_date'))
      OR (ce.all_day <> 1
          AND julianday(ce.end_time) >= julianday(json_extract(?1, '$.start_utc'))
              + json_extract(?1, '$.minimum_home_offset_days')
          AND julianday(ce.start_time) < julianday(json_extract(?1, '$.end_exclusive_utc'))
              + json_extract(?1, '$.maximum_home_offset_days'))
    )
"#;

async fn selected_ids(pool: &SqlitePool, source: &str, selection: &str) -> Vec<String> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT ce.id {source} ORDER BY ce.id"
    )))
    .bind(selection)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[test]
fn indexed_selection_matches_the_unindexed_one_on_zone_and_all_day_edges() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        sqlx::raw_sql("INSERT INTO calendar_events(id, title, start_time, end_time, timezone, calendar_id, all_day, rrule, status)
            VALUES ('utc-inside', '', '2024-06-12T10:00:00Z', '2024-06-12T11:00:00Z', 'UTC', 'native-calendar', 0, NULL, 'confirmed'),
                   ('offset-edge', '', '2024-06-10T23:30:00-11:00', '2024-06-11T00:30:00-11:00', 'Pacific/Pago_Pago', 'native-calendar', 0, '', 'confirmed'),
                   ('label-east', '', '2024-06-17 00:15', '2024-06-17 00:45', 'Pacific/Kiritimati', 'native-calendar', 0, NULL, 'confirmed'),
                   ('label-west', '', '2024-06-09 23:00', '2024-06-09 23:30', 'America/Adak', 'native-calendar', 0, NULL, 'confirmed'),
                   ('long-span', '', '2024-01-01T00:00:00Z', '2024-12-31T00:00:00Z', 'UTC', 'native-calendar', 0, NULL, 'cancelled'),
                   ('far-past', '', '2023-01-01T09:00:00Z', '2023-01-01T10:00:00Z', 'UTC', 'native-calendar', 0, NULL, 'confirmed'),
                   ('far-future', '', '2025-06-12T09:00:00Z', '2025-06-12T10:00:00Z', 'UTC', 'native-calendar', 0, NULL, 'confirmed'),
                   ('ends-at-start', '', '2024-06-09T22:00:00Z', '2024-06-10T00:00:00Z', 'UTC', 'native-calendar', 0, NULL, 'confirmed'),
                   ('day-inside', '', '2024-06-12', '2024-06-13', 'UTC', 'native-calendar', 1, NULL, 'confirmed'),
                   ('day-before', '', '2024-06-08', '2024-06-09', 'UTC', 'native-calendar', 1, NULL, 'confirmed'),
                   ('day-ends-on-start', '', '2024-06-09', '2024-06-10', 'UTC', 'native-calendar', 1, NULL, 'confirmed'),
                   ('day-starts-on-end', '', '2024-06-16', '2024-06-17', 'UTC', 'native-calendar', 1, NULL, 'confirmed'),
                   ('day-span', '', '2024-05-01', '2024-07-01', 'UTC', 'native-calendar', 1, NULL, 'confirmed'),
                   ('day-after', '', '2024-06-18', '2024-06-19', 'UTC', 'native-calendar', 1, NULL, 'confirmed'),
                   ('ruled-far', '', '2020-01-01T09:00:00Z', '2020-01-01T10:00:00Z', 'UTC', 'native-calendar', 0, 'FREQ=WEEKLY', 'confirmed'),
                   ('rdate-only', '', '2020-01-01T09:00:00Z', '2020-01-01T10:00:00Z', 'UTC', 'native-calendar', 0, NULL, 'confirmed'),
                   ('override-only', '', '2020-01-01', '2020-01-02', 'UTC', 'native-calendar', 1, '', 'confirmed'),
                   ('focus-inside', '', '2024-06-13T09:00:00Z', '2024-06-13T10:00:00Z', 'UTC', 'native-calendar', 0, NULL, 'confirmed'),
                   ('noticed-inside', '', '2024-06-14T09:00:00Z', '2024-06-14T10:00:00Z', 'UTC', 'native-calendar', 0, NULL, 'confirmed');
            INSERT INTO calendar_event_rdates(event_id, occurrence_start, id) VALUES ('rdate-only', '2024-06-12T09:00:00Z', 'rdate-1');
            INSERT INTO calendar_event_overrides(parent_event_id, recurrence_id, id, start_time, end_time)
                VALUES ('override-only', '2020-01-01', 'override-1', '2024-06-12', '2024-06-13');
            INSERT INTO calendar_event_pomodoro_configs(event_id, rhythm_kind, rhythm_source)
                VALUES ('focus-inside', 'count', 'custom'), ('ruled-far', 'count', 'custom');
            INSERT INTO calendar_event_notifications(id, event_id, offset_minutes)
                VALUES ('notice-1', 'noticed-inside', 10), ('notice-2', 'day-inside', 0);")
            .execute(&pool).await.unwrap();
        let mut selected_total = 0;
        for (start, end) in [
            ("2024-06-10", "2024-06-16"),
            ("2024-06-01", "2024-06-30"),
            ("2019-12-31", "2020-01-01"),
        ] {
            let window = window(start, end);
            for purpose in [
                WindowPurpose::Render,
                WindowPurpose::Focus,
                WindowPurpose::Notifications,
                WindowPurpose::Music,
            ] {
                let selection = selection(&window, purpose).unwrap();
                let indexed = selected_ids(&pool, SELECTED_SOURCE_SQL, &selection).await;
                let unindexed =
                    selected_ids(&pool, UNINDEXED_SELECTED_SOURCE_SQL, &selection).await;
                assert_eq!(indexed, unindexed, "{start}..{end} {selection}");
                selected_total += indexed.len();
            }
        }
        // The fixtures exercise selection: windows select most templates, not none.
        assert!(selected_total > 30, "{selected_total}");
        pool.close().await;
    });
}

#[test]
fn window_selection_reaches_events_only_through_indexes() {
    use ganbaru_db::test_support::plan_guard;
    crate::test_support::block_on(async {
        let pool = pool().await;
        plan_guard::clear_statistics(&pool).await.unwrap();
        let sql = admission_sql();
        let plan = plan_guard::explain(&pool, &sql).await.unwrap();
        let scans: Vec<String> =
            plan_guard::growing_scans(&sql, &[], &plan, plan_guard::GROWING_TABLES)
                .into_iter()
                .map(|scan| scan.detail)
                .collect();
        // Recurring templates, recurrence dates, and overrides are always selected; each of
        // these reads only an index whose size follows recurrence, not every event.
        assert_eq!(
            scans,
            [
                "SCAN calendar_events USING INDEX idx_calendar_events_recurring",
                "SCAN calendar_event_rdates USING COVERING INDEX sqlite_autoindex_calendar_event_rdates_1",
                "SCAN calendar_event_overrides USING COVERING INDEX sqlite_autoindex_calendar_event_overrides_1",
            ],
            "{plan:#?}"
        );
        pool.close().await;
    });
}

/// The deliveries the Android scheduler builds from a window, as `buildNativeCalendarNotifications` does before
/// its cap: `(fire time, occurrence id)` for each distinct offset of each occurrence that is not cancelled.
fn scheduler_deliveries(result: &NativeCalendarWindow, now_ms: i64) -> Vec<(i64, String)> {
    let mut deliveries = Vec::new();
    for occurrence in &result.occurrences {
        let event = result
            .events
            .iter()
            .find(|event| event.id == occurrence.template_id)
            .unwrap();
        let status = occurrence
            .override_id
            .as_deref()
            .and_then(|id| result.overrides.iter().find(|row| row.id == id))
            .and_then(|row| row.status.as_deref())
            .unwrap_or(&event.status);
        let Some(text) = event.notifications.as_deref() else {
            continue;
        };
        if status == "cancelled" {
            continue;
        }
        let offsets: BTreeSet<i64> = serde_json::from_str::<Vec<i64>>(text)
            .unwrap()
            .into_iter()
            .filter(|minutes| *minutes >= 0)
            .collect();
        // The test window renders in UTC, so an all-day start is midnight UTC of its date.
        let start_ms = DateTime::parse_from_rfc3339(&occurrence.start_time)
            .unwrap()
            .timestamp_millis();
        for minutes in offsets {
            let deadline = start_ms - minutes * 60_000;
            if deadline < now_ms - NOTIFICATION_CATCH_UP_MS {
                continue;
            }
            deliveries.push((
                deadline.max(now_ms + NOTIFICATION_MIN_FUTURE_MS),
                occurrence.id.clone(),
            ));
        }
    }
    deliveries.sort();
    deliveries
}

#[test]
fn notification_window_keeps_every_occurrence_of_the_earliest_deliveries_on_recurring_heavy_data() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        sqlx::raw_sql("DELETE FROM calendar_events;
            INSERT INTO calendar_events(id, title, start_time, end_time, timezone, calendar_id, all_day, rrule, status) VALUES
              ('standup', 'Standup', '2025-06-02T09:00:00Z', '2025-06-02T09:15:00Z', 'UTC', 'native-calendar', 0, 'FREQ=DAILY', 'confirmed'),
              ('lunch', 'Lunch', '2025-06-02T12:00:00Z', '2025-06-02T13:00:00Z', 'Europe/Madrid', 'native-calendar', 0, 'FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR', 'confirmed'),
              ('review', 'Review', '2025-06-06T16:00:00Z', '2025-06-06T17:00:00Z', 'UTC', 'native-calendar', 0, 'FREQ=WEEKLY', 'confirmed'),
              ('journal', 'Journal', '2025-06-01', '2025-06-02', 'UTC', 'native-calendar', 1, 'FREQ=DAILY', 'confirmed'),
              ('ended', 'Ended', '2025-01-01T08:00:00Z', '2025-01-01T09:00:00Z', 'UTC', 'native-calendar', 0, 'FREQ=DAILY;UNTIL=20260301T000000Z', 'confirmed'),
              ('called-off', 'Called off', '2026-02-01T10:00:00Z', '2026-02-01T11:00:00Z', 'UTC', 'native-calendar', 0, 'FREQ=DAILY', 'cancelled'),
              ('far-reminder', 'Trip', '2026-11-20T08:00:00Z', '2026-11-20T09:00:00Z', 'UTC', 'native-calendar', 0, NULL, 'confirmed'),
              ('late-single', 'Dentist', '2026-09-01T08:00:00Z', '2026-09-01T09:00:00Z', 'UTC', 'native-calendar', 0, NULL, 'confirmed');
            INSERT INTO calendar_event_notifications(id, event_id, offset_minutes) VALUES
              ('a', 'standup', 10), ('b', 'standup', 0), ('c', 'standup', 10), ('d', 'lunch', 30), ('e', 'lunch', 1440),
              ('f', 'review', 10080), ('g', 'review', -5), ('h', 'journal', 0), ('i', 'journal', 600), ('j', 'ended', 5),
              ('k', 'called-off', 0), ('l', 'far-reminder', 432000), ('m', 'late-single', 15);
            INSERT INTO calendar_event_overrides(id, parent_event_id, recurrence_id, status) VALUES
              ('skip', 'standup', '2026-01-08T09:00:00Z', 'cancelled'),
              ('back', 'called-off', '2026-02-03T10:00:00Z', 'confirmed');")
            .execute(&pool)
            .await
            .unwrap();
        let window = window("2026-01-04", "2027-01-05");
        let read_window = async || {
            let mut tx = pool.begin().await.unwrap();
            let source = read(&mut tx, &window, WindowPurpose::Notifications, false)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            source.expand(&window).unwrap()
        };
        for now in [
            "2026-01-05T08:59:59.000Z",
            "2026-01-07T23:30:00.000Z",
            "2026-06-15T12:00:00.000Z",
        ] {
            let now_ms = DateTime::parse_from_rfc3339(now)
                .unwrap()
                .timestamp_millis();
            let whole = read_window().await;
            let mut trimmed = read_window().await;
            trimmed.keep_earliest_deliveries(now_ms);

            let expected = scheduler_deliveries(&whole, now_ms);
            assert!(expected.len() > NOTIFICATION_DELIVERY_CAP, "{now}");
            let cap_fire = expected[NOTIFICATION_DELIVERY_CAP - 1].0;
            let needed: BTreeSet<&str> = expected
                .iter()
                .filter(|(fire, _)| *fire <= cap_fire)
                .map(|(_, id)| id.as_str())
                .collect();
            let kept: BTreeSet<&str> = trimmed
                .occurrences
                .iter()
                .map(|row| row.id.as_str())
                .collect();
            assert!(
                needed.is_subset(&kept),
                "{now}: {:?}",
                needed.difference(&kept).collect::<Vec<_>>()
            );
            // Every delivery the scheduler could keep is kept, with the same fire time, so its earliest deliveries
            // are the ones the whole window gives.
            let kept_deliveries = scheduler_deliveries(&trimmed, now_ms);
            assert_eq!(
                kept_deliveries
                    .iter()
                    .filter(|(fire, _)| *fire <= cap_fire)
                    .collect::<Vec<_>>(),
                expected
                    .iter()
                    .filter(|(fire, _)| *fire <= cap_fire)
                    .collect::<Vec<_>>(),
                "{now}"
            );
            assert!(
                trimmed.occurrences.len() <= NOTIFICATION_DELIVERY_CAP + 8,
                "{now}: kept {} of {}",
                trimmed.occurrences.len(),
                whole.occurrences.len()
            );
            assert!(trimmed.overrides.iter().all(|row| {
                kept.iter()
                    .any(|id| id.starts_with(row.parent_event_id.as_str()))
            }));
        }
    });
}

#[test]
fn notification_window_keeps_everything_when_fewer_deliveries_than_the_cap_are_certain() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        sqlx::raw_sql("INSERT INTO calendar_event_notifications(id, event_id, offset_minutes) VALUES('notice', 'series', 10);")
            .execute(&pool)
            .await
            .unwrap();
        let window = window("2024-03-09", "2024-03-15");
        let mut tx = pool.begin().await.unwrap();
        let source = read(&mut tx, &window, WindowPurpose::Notifications, false)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let mut result = source.expand(&window).unwrap();
        let before = result.occurrences.len();
        result.keep_earliest_deliveries(
            DateTime::parse_from_rfc3339("2024-03-01T00:00:00Z")
                .unwrap()
                .timestamp_millis(),
        );
        assert_eq!(result.occurrences.len(), before);
        assert_eq!(result.events.len(), 1);
    });
}
