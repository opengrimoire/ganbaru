//! Distractions: daily usage totals of the seeded device for every day of the profile, and a
//! block event with its rule snapshot during every second Focus run.

use super::rng::{SplitMix64, stamp};
use super::{Seed, names};
use chrono::{DateTime, Duration, Utc};
use ganbaru_distractions::usage::totals::{UsageBucket, usage_total_key};
use sqlx::{Sqlite, Transaction};

/// Sources with usage every day: type, key, and display name.
pub(super) const DAILY_SOURCES: [(&str, &str, &str); 6] = [
    ("website", "news.example.com", "News"),
    ("website", "video.example.com", "Video"),
    ("website", "social.example.com", "Social"),
    ("website", "docs.example.com", "Docs"),
    ("desktop-app", "org.example.Chat", "Chat app"),
    ("desktop-app", "org.example.Game", "Game"),
];

/// Hosts block events name.
const BLOCKED_HOSTS: [&str; 3] = [
    "news.example.com",
    "video.example.com",
    "social.example.com",
];

/// Seeds usage totals and block history.
pub(super) async fn seed(seed: &Seed<'_>) -> Result<(), String> {
    let mut rng = seed.rng("distractions");
    let mut tx = seed.pool.begin().await.map_err(|e| e.to_string())?;
    seed_totals(seed, &mut tx, &mut rng).await?;
    seed_block_events(&mut tx, &mut rng).await?;
    tx.commit().await.map_err(|e| e.to_string())
}

async fn seed_totals(
    seed: &Seed<'_>,
    tx: &mut Transaction<'_, Sqlite>,
    rng: &mut SplitMix64,
) -> Result<(), String> {
    let days = i64::from(seed.counts.distraction_days);
    for day in 0..days {
        let local_date = super::rng::date(seed.anchor() - Duration::days(days - day));
        for (source_type, source_key, display_name) in DAILY_SOURCES {
            let bucket = UsageBucket {
                source_type: source_type.to_string(),
                source_key: source_key.to_string(),
                local_date: local_date.clone(),
            };
            sqlx::query(
                "INSERT INTO distractions_usage_totals
                    (id, device_id, source_type, source_key, local_date, elapsed_seconds,
                     display_name)
                 VALUES (?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(usage_total_key(names::SEEDED_DEVICE_ID, &bucket)?)
            .bind(names::SEEDED_DEVICE_ID)
            .bind(source_type)
            .bind(source_key)
            .bind(&local_date)
            .bind(rng.range(30, 7_200))
            .bind(display_name)
            .execute(&mut **tx)
            .await
            .map_err(|e| format!("seed usage total: {e}"))?;
        }
    }
    Ok(())
}

async fn seed_block_events(
    tx: &mut Transaction<'_, Sqlite>,
    rng: &mut SplitMix64,
) -> Result<(), String> {
    let segments: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT r.id, s.id, s.actual_start FROM pomodoro_runs r
         JOIN pomodoro_segments s ON s.run_id = r.id AND s.rhythm_position = 1
              AND s.phase = 'focus'
         ORDER BY r.started_at, r.id",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| format!("read Focus runs for block events: {e}"))?;
    for (index, (run_id, segment_id, start)) in segments.iter().enumerate() {
        if index % 2 != 0 {
            continue;
        }
        let start: DateTime<Utc> = DateTime::parse_from_rfc3339(start)
            .map_err(|e| format!("parse segment start: {e}"))?
            .to_utc();
        let at = start + Duration::minutes(rng.range(1, 20));
        let host = *rng.pick(&BLOCKED_HOSTS);
        let id = format!("seeded-block-{}", rng.hex(16));
        sqlx::query(
            "INSERT INTO distractions_block_events
                (id, run_id, segment_id, occurred_at, source_type, source_key, display_name,
                 phase, decision, created_at)
             VALUES (?, ?, ?, ?, 'browser', ?, ?, 'focus', ?, ?)",
        )
        .bind(&id)
        .bind(run_id)
        .bind(segment_id)
        .bind(stamp(at))
        .bind(host)
        .bind(host)
        .bind(if rng.chance(10) {
            "temporary_allowed"
        } else {
            "blocked"
        })
        .bind(at.format("%Y-%m-%d %H:%M:%S").to_string())
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("seed block event: {e}"))?;
        sqlx::query(
            "INSERT INTO distractions_block_event_rule_snapshots
                (block_event_id, rule_kind, rule_label, blocker_mode)
             VALUES (?, 'domain', ?, 'blacklist')",
        )
        .bind(&id)
        .bind(host)
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("seed block event rule snapshot: {e}"))?;
    }
    Ok(())
}
