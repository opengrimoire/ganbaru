//! Focus: completed runs on single Calendar events, each with its rhythm snapshot, alternating
//! focus and break segments that fill the event, manual pauses on a fifth of the focus
//! segments, and the run's lifecycle events.
//!
//! Runs land on single events spread evenly over the history, so their density per week does
//! not change with the profile. An event with a run gets the count rhythm Focus config it ran.

use super::Seed;
use super::calendar::local_date;
use super::rng::{SplitMix64, stamp};
use chrono::{DateTime, Duration, Utc};
use sqlx::{Sqlite, Transaction};

const FOCUS_MINUTES: i64 = 25;
const SHORT_BREAK_MINUTES: i64 = 5;
const LONG_BREAK_MINUTES: i64 = 15;
const LONG_BREAK_AFTER: i64 = 4;

/// Seeds the profile's Focus runs.
pub(super) async fn seed(seed: &Seed<'_>) -> Result<(), String> {
    let mut rng = seed.rng("focus");
    let events: Vec<(String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT id, start_time, end_time, title FROM calendar_events
         WHERE rrule IS NULL ORDER BY start_time, id",
    )
    .fetch_all(seed.pool)
    .await
    .map_err(|e| format!("read events for Focus: {e}"))?;
    if events.is_empty() {
        return Err("Focus runs need single Calendar events".into());
    }
    let runs = u64::from(seed.counts.focus_runs);
    let total = events.len() as u64;
    let mut tx = seed.pool.begin().await.map_err(|e| e.to_string())?;
    let mut configured = std::collections::BTreeSet::new();
    for index in 0..runs {
        let slot = usize::try_from(index * total / runs).unwrap_or(0);
        let (event_id, start, end, title) = &events[slot];
        if configured.insert(event_id.clone()) {
            insert_config(&mut tx, event_id).await?;
        }
        let start = parse(start)?;
        let end = parse(end)?;
        write_run(&mut tx, &mut rng, event_id, title.as_deref(), start, end).await?;
    }
    tx.commit().await.map_err(|e| e.to_string())
}

fn parse(value: &str) -> Result<DateTime<Utc>, String> {
    DateTime::parse_from_rfc3339(value)
        .map(|at| at.with_timezone(&Utc))
        .map_err(|e| format!("parse seeded event time {value}: {e}"))
}

/// The SQLite `datetime('now')` shape Focus rows take their creation time in.
fn created(at: DateTime<Utc>) -> String {
    at.format("%Y-%m-%d %H:%M:%S").to_string()
}

async fn insert_config(tx: &mut Transaction<'_, Sqlite>, event_id: &str) -> Result<(), String> {
    sqlx::query(
        "INSERT INTO calendar_event_pomodoro_configs
            (event_id, rhythm_kind, rhythm_source, preset_key, idle_timeout_minutes)
         VALUES (?, 'count', 'preset', 'balanced', 3)",
    )
    .bind(event_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("seed Focus config: {e}"))?;
    sqlx::query(
        "INSERT INTO calendar_event_pomodoro_config_count_rhythms
            (event_id, focus_duration_minutes, short_break_minutes, long_break_minutes,
             long_break_after_focus_count)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(event_id)
    .bind(FOCUS_MINUTES)
    .bind(SHORT_BREAK_MINUTES)
    .bind(LONG_BREAK_MINUTES)
    .bind(LONG_BREAK_AFTER)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(|e| format!("seed Focus count rhythm: {e}"))
}

/// One phase of a run, as planned from the event start.
struct Phase {
    position: i64,
    name: &'static str,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
}

/// The phases that fit between `start` and `end`, always at least one focus phase.
fn phases(start: DateTime<Utc>, end: DateTime<Utc>) -> Vec<Phase> {
    let mut phases = Vec::new();
    let mut at = start;
    let mut focus_count = 0;
    loop {
        let focus_end = at + Duration::minutes(FOCUS_MINUTES);
        if focus_end > end && !phases.is_empty() {
            break;
        }
        focus_count += 1;
        phases.push(Phase {
            position: focus_count,
            name: "focus",
            start: at,
            end: focus_end,
        });
        let (name, minutes) = if focus_count % LONG_BREAK_AFTER == 0 {
            ("long_break", LONG_BREAK_MINUTES)
        } else {
            ("short_break", SHORT_BREAK_MINUTES)
        };
        let break_end = focus_end + Duration::minutes(minutes);
        if break_end > end {
            break;
        }
        phases.push(Phase {
            position: focus_count,
            name,
            start: focus_end,
            end: break_end,
        });
        at = break_end;
    }
    phases
}

async fn write_run(
    tx: &mut Transaction<'_, Sqlite>,
    rng: &mut SplitMix64,
    event_id: &str,
    title: Option<&str>,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<(), String> {
    let run_id = rng.uuid();
    let event_date = local_date(start);
    let phases = phases(start, end);
    let ended = phases.last().map_or(end, |phase| phase.end);
    sqlx::query(
        "INSERT INTO pomodoro_runs
            (id, event_id, original_event_id, event_date, planned_start, planned_end,
             started_at, ended_at, end_reason, rhythm_kind, rhythm_source, preset_key,
             idle_timeout_minutes, last_heartbeat, event_title_snapshot, start_trigger,
             created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'completed', 'count', 'preset', 'balanced', 3, ?, ?,
                 'manual', ?)",
    )
    .bind(&run_id)
    .bind(event_id)
    .bind(event_id)
    .bind(&event_date)
    .bind(stamp(start))
    .bind(stamp(end))
    .bind(stamp(start))
    .bind(stamp(ended))
    .bind(stamp(ended))
    .bind(title)
    .bind(created(start))
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("seed Focus run: {e}"))?;
    sqlx::query(
        "INSERT INTO pomodoro_run_count_rhythms
            (run_id, focus_duration_minutes, short_break_minutes, long_break_minutes,
             long_break_after_focus_count)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&run_id)
    .bind(FOCUS_MINUTES)
    .bind(SHORT_BREAK_MINUTES)
    .bind(LONG_BREAK_MINUTES)
    .bind(LONG_BREAK_AFTER)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("seed Focus run rhythm: {e}"))?;
    run_event(tx, rng, &run_id, None, "start", start, None).await?;
    for phase in &phases {
        let segment_id = rng.uuid();
        sqlx::query(
            "INSERT INTO pomodoro_segments
                (id, event_id, event_date, run_id, rhythm_position, phase, planned_start,
                 planned_end, actual_start, actual_end, status, end_reason, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'completed', 'completed', ?)",
        )
        .bind(&segment_id)
        .bind(event_id)
        .bind(&event_date)
        .bind(&run_id)
        .bind(phase.position)
        .bind(phase.name)
        .bind(stamp(phase.start))
        .bind(stamp(phase.end))
        .bind(stamp(phase.start))
        .bind(stamp(phase.end))
        .bind(created(phase.start))
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("seed Focus segment: {e}"))?;
        let segment = Some(segment_id.as_str());
        run_event(
            tx,
            rng,
            &run_id,
            segment,
            "phase_start",
            phase.start,
            Some(phase.name),
        )
        .await?;
        if phase.name == "focus" && rng.chance(20) {
            let paused = phase.start + Duration::minutes(rng.range(2, 15));
            let resumed = paused + Duration::minutes(rng.range(1, 5));
            sqlx::query(
                "INSERT INTO pomodoro_pauses
                    (segment_id, ordinal, started_at, ended_at, reason, created_at)
                 VALUES (?, 0, ?, ?, 'manual', ?)",
            )
            .bind(&segment_id)
            .bind(stamp(paused))
            .bind(stamp(resumed))
            .bind(created(paused))
            .execute(&mut **tx)
            .await
            .map_err(|e| format!("seed Focus pause: {e}"))?;
            run_event(
                tx,
                rng,
                &run_id,
                segment,
                "pause_start",
                paused,
                Some(phase.name),
            )
            .await?;
            run_event(
                tx,
                rng,
                &run_id,
                segment,
                "pause_end",
                resumed,
                Some(phase.name),
            )
            .await?;
        }
        run_event(
            tx,
            rng,
            &run_id,
            segment,
            "phase_complete",
            phase.end,
            Some(phase.name),
        )
        .await?;
    }
    run_event(tx, rng, &run_id, None, "complete", ended, None).await
}

async fn run_event(
    tx: &mut Transaction<'_, Sqlite>,
    rng: &mut SplitMix64,
    run_id: &str,
    segment_id: Option<&str>,
    event_type: &str,
    at: DateTime<Utc>,
    phase: Option<&str>,
) -> Result<(), String> {
    sqlx::query(
        "INSERT INTO pomodoro_run_events
            (id, run_id, segment_id, event_type, occurred_at, phase, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(rng.hex(16))
    .bind(run_id)
    .bind(segment_id)
    .bind(event_type)
    .bind(stamp(at))
    .bind(phase)
    .bind(created(at))
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(|e| format!("seed Focus run event: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phases_alternate_focus_and_breaks_with_a_long_break_after_four() {
        let start = DateTime::parse_from_rfc3339("2026-01-05T15:00:00Z")
            .unwrap()
            .to_utc();
        let names: Vec<&str> = phases(start, start + Duration::minutes(180))
            .iter()
            .map(|phase| phase.name)
            .collect();
        assert_eq!(
            names,
            [
                "focus",
                "short_break",
                "focus",
                "short_break",
                "focus",
                "short_break",
                "focus",
                "long_break",
                "focus",
                "short_break"
            ]
        );
    }

    #[test]
    fn a_short_event_still_holds_one_focus_phase() {
        let start = DateTime::parse_from_rfc3339("2026-01-05T15:00:00Z")
            .unwrap()
            .to_utc();
        let phases = phases(start, start + Duration::minutes(10));
        assert_eq!(phases.len(), 1);
        assert_eq!(phases[0].name, "focus");
    }
}
