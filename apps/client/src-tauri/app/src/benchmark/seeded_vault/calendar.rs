//! Calendar: single events spread evenly over the history, and recurring series with
//! overrides, rdates, exdates, and reminders on 30 percent of them.
//!
//! Every series ends after a bounded number of occurrences and series start evenly over the
//! history, so a week near the anchor holds as many occurrences in `y4` as in `y1`.

use super::Seed;
use super::rng::{SplitMix64, date, instant, plus_minutes, stamp};
use chrono::{DateTime, Datelike, Duration, Utc};
use sqlx::{Sqlite, Transaction};

/// The seeded user's home zone. It keeps one UTC offset all year, so local dates and week
/// density do not shift with daylight saving time.
pub(super) const HOME_ZONE: &str = "America/Mexico_City";
/// The home zone's offset from UTC, in hours.
const HOME_OFFSET_HOURS: i64 = 6;

/// Occurrences a weekly series holds before it ends.
const SERIES_OCCURRENCES: i64 = 24;

/// Seeds the profile's Calendar events.
pub(super) async fn seed(seed: &Seed<'_>) -> Result<(), String> {
    let mut rng = seed.rng("calendar");
    let projects: Vec<String> = sqlx::query_scalar("SELECT id FROM projects ORDER BY id")
        .fetch_all(seed.pool)
        .await
        .map_err(|e| format!("read projects for Calendar: {e}"))?;
    let mut tx = seed.pool.begin().await.map_err(|e| e.to_string())?;
    let singles = u64::from(seed.counts.calendar_single_events);
    for index in 0..singles {
        let day = seed.at_fraction(index, singles).date_naive();
        let start = local_time(day, rng.range(8, 17), 15 * rng.range(0, 3));
        let end = start + Duration::minutes(15 * rng.range(2, 8));
        let project = (rng.chance(30) && !projects.is_empty()).then(|| rng.pick(&projects).clone());
        let id = rng.uuid();
        insert_event(&mut tx, &mut rng, &id, start, end, None, project.as_deref()).await?;
        if rng.chance(10) {
            insert_reminder(&mut tx, &mut rng, &id, 0).await?;
        }
    }
    let series = u64::from(seed.counts.calendar_series);
    for index in 0..series {
        seed_series(seed, &mut tx, &mut rng, index, series).await?;
    }
    tx.commit().await.map_err(|e| e.to_string())
}

/// One weekly series on Mondays and Wednesdays, starting on the Monday of its slot in the
/// history, with two overrides, two rdates, three exdates, and reminders on 30 percent.
async fn seed_series(
    seed: &Seed<'_>,
    tx: &mut Transaction<'_, Sqlite>,
    rng: &mut SplitMix64,
    index: u64,
    total: u64,
) -> Result<(), String> {
    let slot = seed.at_fraction(index, total).date_naive();
    let monday = slot - Duration::days(i64::from(slot.weekday().num_days_from_monday()));
    let start = local_time(monday, rng.range(8, 16), 0);
    let end = start + Duration::minutes(45);
    let id = rng.uuid();
    let rrule = format!("FREQ=WEEKLY;BYDAY=MO,WE;COUNT={SERIES_OCCURRENCES}");
    insert_event(tx, rng, &id, start, end, Some(&rrule), None).await?;
    let occurrence = |k: i64| start + Duration::days(7 * (k / 2) + 2 * (k % 2));
    for k in [3, 7, 11] {
        sqlx::query(
            "INSERT INTO calendar_event_exdates (event_id, occurrence_date, id) VALUES (?, ?, ?)",
        )
        .bind(&id)
        .bind(date(occurrence(k)))
        .bind(rng.hex(16))
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("seed Calendar exdate: {e}"))?;
    }
    for week in [2, 4] {
        // A Friday occurrence added to the weekly pattern.
        sqlx::query(
            "INSERT INTO calendar_event_rdates (event_id, occurrence_start, id) VALUES (?, ?, ?)",
        )
        .bind(&id)
        .bind(instant(start + Duration::days(7 * week + 4)))
        .bind(rng.hex(16))
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("seed Calendar rdate: {e}"))?;
    }
    for (k, moved, title) in [(5, 60, None), (9, 0, Some(rng.sentence(2, 4)))] {
        let original = occurrence(k);
        // Planned two days ahead, and never after the anchor, the last day of the history.
        let created = stamp((original - Duration::days(2)).min(seed.anchor()));
        sqlx::query(
            "INSERT INTO calendar_event_overrides
                (parent_event_id, recurrence_id, id, title, start_time, end_time, created_at,
                 updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(instant(original))
        .bind(rng.hex(16))
        .bind(title)
        .bind(instant(plus_minutes(original, moved)))
        .bind(instant(plus_minutes(original, moved + 45)))
        .bind(&created)
        .bind(&created)
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("seed Calendar override: {e}"))?;
    }
    if index % 10 < 3 {
        insert_reminder(tx, rng, &id, 0).await?;
        insert_reminder(tx, rng, &id, 1).await?;
    }
    Ok(())
}

async fn insert_event(
    tx: &mut Transaction<'_, Sqlite>,
    rng: &mut SplitMix64,
    id: &str,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    rrule: Option<&str>,
    project: Option<&str>,
) -> Result<(), String> {
    let created = stamp(start - Duration::days(rng.range(1, 14)));
    sqlx::query(
        "INSERT INTO calendar_events
            (id, title, start_time, end_time, timezone, calendar_id, project_id, color,
             description, rrule, location, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, 'local', ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(rng.sentence(1, 4))
    .bind(instant(start))
    .bind(instant(end))
    .bind(HOME_ZONE)
    .bind(project)
    .bind(
        rng.chance(50)
            .then(|| i64::try_from(rng.below(12)).unwrap_or(0)),
    )
    .bind(if rng.chance(30) {
        rng.sentence(5, 20)
    } else {
        String::new()
    })
    .bind(rrule)
    .bind(if rng.chance(15) {
        rng.sentence(1, 3)
    } else {
        String::new()
    })
    .bind(&created)
    .bind(&created)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(|e| format!("seed Calendar event: {e}"))
}

async fn insert_reminder(
    tx: &mut Transaction<'_, Sqlite>,
    rng: &mut SplitMix64,
    event_id: &str,
    sort_order: i64,
) -> Result<(), String> {
    sqlx::query(
        "INSERT INTO calendar_event_notifications (event_id, id, offset_minutes, sort_order)
         VALUES (?, ?, ?, ?)",
    )
    .bind(event_id)
    .bind(rng.hex(16))
    .bind(*rng.pick(&[5_i64, 10, 15, 30, 60]) * (sort_order + 1))
    .bind(sort_order)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(|e| format!("seed Calendar reminder: {e}"))
}

/// The home-zone date of `at`, as `YYYY-MM-DD`.
pub(super) fn local_date(at: DateTime<Utc>) -> String {
    date(at - Duration::hours(HOME_OFFSET_HOURS))
}

/// The UTC instant of `hour:minute` home-zone time on `day`.
pub(super) fn local_time(day: chrono::NaiveDate, hour: i64, minute: i64) -> DateTime<Utc> {
    super::rng::anchor_instant(day) + Duration::minutes((hour + HOME_OFFSET_HOURS) * 60 + minute)
}
