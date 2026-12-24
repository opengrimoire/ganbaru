//! Reminders of a note: times, in Unix milliseconds, at which the note asks to be brought back.
//!
//! A reminder row is written once and never edited. Two devices may add the same time to one
//! note concurrently, so every read and removal treats the reminders of one note at one time as
//! a single reminder, and adding a time the note already has changes nothing.

use std::collections::HashMap;

use ganbaru_sync::domains::quick_notes::{MAX_REMINDER_MS, MAX_REMINDERS};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, QueryBuilder, Sqlite, SqlitePool};

use crate::{new_note_id, validate_id};

/// Most upcoming reminders one list returns, enough for every scheduler to plan ahead.
const MAX_UPCOMING: i64 = 512;
/// Characters of the note body an upcoming reminder carries for its notification.
const UPCOMING_PREVIEW_CHARS: usize = 200;

/// A reminder change: the note and the reminder time.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickNoteReminderChange {
    pub(crate) note_id: String,
    pub(crate) remind_at_ms: i64,
}

/// A reminder still to come, with what its notification shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickNoteUpcomingReminder {
    pub(crate) note_id: String,
    pub(crate) remind_at_ms: i64,
    title: String,
    /// The start of the note body.
    pub(crate) preview: String,
}

#[derive(Debug, FromRow)]
struct ReminderRow {
    note_id: String,
    remind_at_ms: i64,
}

#[derive(Debug, FromRow)]
struct UpcomingRow {
    note_id: String,
    remind_at_ms: i64,
    title: String,
    body_plain_text: String,
}

fn validate_time(remind_at_ms: i64) -> Result<(), String> {
    if (1..=MAX_REMINDER_MS).contains(&remind_at_ms) {
        Ok(())
    } else {
        Err("quick note reminder time is out of range".to_string())
    }
}

/// The distinct reminder times of each note, earliest first.
pub(crate) async fn load_reminders(
    pool: &SqlitePool,
    note_ids: &[String],
) -> Result<HashMap<String, Vec<i64>>, String> {
    if note_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut query = QueryBuilder::<Sqlite>::new(
        "SELECT DISTINCT note_id, remind_at_ms FROM quick_note_reminders WHERE note_id IN (",
    );
    {
        let mut separated = query.separated(", ");
        for id in note_ids {
            separated.push_bind(id);
        }
    }
    query.push(") ORDER BY note_id, remind_at_ms");
    let rows = query
        .build_query_as::<ReminderRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| format!("load quick note reminders: {error}"))?;
    let mut by_note: HashMap<String, Vec<i64>> = HashMap::new();
    for row in rows {
        by_note
            .entry(row.note_id)
            .or_default()
            .push(row.remind_at_ms);
    }
    Ok(by_note)
}

async fn note_reminders(pool: &SqlitePool, note_id: &str) -> Result<Vec<i64>, String> {
    Ok(load_reminders(pool, &[note_id.to_string()])
        .await?
        .remove(note_id)
        .unwrap_or_default())
}

/// Adds a reminder to a note outside the Trash and returns the note's reminder times.
pub async fn add_reminder_from_pool(
    pool: &SqlitePool,
    change: QuickNoteReminderChange,
) -> Result<Vec<i64>, String> {
    validate_id(&change.note_id)?;
    validate_time(change.remind_at_ms)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| format!("begin quick note reminder: {error}"))?;
    let trashed: Option<bool> =
        sqlx::query_scalar("SELECT trashed_at IS NOT NULL FROM quick_notes WHERE id = ?")
            .bind(&change.note_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|error| format!("read quick note for reminder: {error}"))?;
    match trashed {
        None => return Err("quick note not found".to_string()),
        Some(true) => return Err("quick notes in the Trash cannot have reminders".to_string()),
        Some(false) => {}
    }
    let times: Vec<i64> = sqlx::query_scalar(
        "SELECT DISTINCT remind_at_ms FROM quick_note_reminders WHERE note_id = ?",
    )
    .bind(&change.note_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|error| format!("read quick note reminders: {error}"))?;
    if !times.contains(&change.remind_at_ms) {
        if times.len() >= MAX_REMINDERS {
            return Err(format!(
                "a quick note cannot have more than {MAX_REMINDERS} reminders"
            ));
        }
        sqlx::query(
            "INSERT INTO quick_note_reminders (id, note_id, remind_at_ms) VALUES (?, ?, ?)",
        )
        .bind(new_note_id()?)
        .bind(&change.note_id)
        .bind(change.remind_at_ms)
        .execute(&mut *tx)
        .await
        .map_err(|error| format!("add quick note reminder: {error}"))?;
    }
    tx.commit()
        .await
        .map_err(|error| format!("commit quick note reminder: {error}"))?;
    note_reminders(pool, &change.note_id).await
}

/// Removes a note's reminder at one time and returns the note's remaining reminder times.
pub async fn remove_reminder_from_pool(
    pool: &SqlitePool,
    change: QuickNoteReminderChange,
) -> Result<Vec<i64>, String> {
    validate_id(&change.note_id)?;
    validate_time(change.remind_at_ms)?;
    sqlx::query("DELETE FROM quick_note_reminders WHERE note_id = ? AND remind_at_ms = ?")
        .bind(&change.note_id)
        .bind(change.remind_at_ms)
        .execute(pool)
        .await
        .map_err(|error| format!("remove quick note reminder: {error}"))?;
    note_reminders(pool, &change.note_id).await
}

/// Reminders at or after `from_ms` of notes outside the Trash, earliest first. Archived notes
/// keep their reminders, since archiving hides a note without dismissing what it asks for.
pub async fn list_upcoming_reminders_from_pool(
    pool: &SqlitePool,
    from_ms: i64,
) -> Result<Vec<QuickNoteUpcomingReminder>, String> {
    let rows = sqlx::query_as::<_, UpcomingRow>(
        "SELECT DISTINCT r.note_id, r.remind_at_ms, n.title, n.body_plain_text
         FROM quick_note_reminders r
         JOIN quick_notes n ON n.id = r.note_id
         WHERE r.remind_at_ms >= ? AND n.trashed_at IS NULL
         ORDER BY r.remind_at_ms, r.note_id
         LIMIT ?",
    )
    .bind(from_ms)
    .bind(MAX_UPCOMING)
    .fetch_all(pool)
    .await
    .map_err(|error| format!("list upcoming quick note reminders: {error}"))?;
    Ok(rows
        .into_iter()
        .map(|row| QuickNoteUpcomingReminder {
            note_id: row.note_id,
            remind_at_ms: row.remind_at_ms,
            title: row.title,
            preview: row
                .body_plain_text
                .chars()
                .take(UPCOMING_PREVIEW_CHARS)
                .collect(),
        })
        .collect())
}
