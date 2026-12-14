//! Device-local receipts and Notes undo state, at the growth a vault reaches today: none of
//! these tables is pruned, so every day of the profile leaves its rows behind.
//!
//! Receipts go in through bulk SQL with bound timestamps, because the write paths that keep them
//! stamp the wall clock. Undo state holds the editor's serialized stack for each page edited in
//! the profile, with snapshots of real seeded blocks.

use super::rng::{SplitMix64, millis, stamp};
use super::{Seed, names};
use chrono::{DateTime, Duration, Utc};
use serde_json::{Value, json};
use sqlx::{Sqlite, Transaction};

/// Receipts one heavy day leaves in each table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DailyReceipts {
    pub calendar_edits: u32,
    pub notes_edits: u32,
    pub music_session_actions: u32,
    pub focus_commands: u32,
    pub task_bulk_edits: u32,
    pub task_reorders: u32,
    pub dependency_cascades: u32,
}

/// The day the profiles assume.
pub(super) const DAILY: DailyReceipts = DailyReceipts {
    calendar_edits: 8,
    notes_edits: 40,
    music_session_actions: 20,
    focus_commands: 30,
    task_bulk_edits: 2,
    task_reorders: 6,
    dependency_cascades: 1,
};

/// Days between two Music library transfers.
pub(super) const MUSIC_TRANSFER_EVERY_DAYS: u32 = 7;
/// Pages whose undo state one day leaves behind.
pub(super) const UNDO_PAGES_PER_DAY: u32 = 3;
/// Entries in each saved undo stack.
const UNDO_ENTRIES: usize = 8;
/// Version of the editor's serialized undo state.
const UNDO_SCHEMA_VERSION: u32 = 1;
/// Undo entry kinds the editor records most.
const UNDO_KINDS: [&str; 4] = ["typing", "formatting", "paste", "move"];

/// Seeds every receipt table and the undo state.
pub(super) async fn seed(seed: &Seed<'_>) -> Result<(), String> {
    let mut rng = seed.rng("receipts");
    let pages = seeded_page_ids(seed).await?;
    let projects = seeded_project_ids(seed).await?;
    if pages.is_empty() || projects.is_empty() {
        return Err("receipts need seeded Notes pages and projects".to_string());
    }
    let days = i64::from(seed.counts.receipt_days);
    let mut tx = seed.pool.begin().await.map_err(|e| e.to_string())?;
    let mut focus_revision = 0_i64;
    for day in 0..days {
        let day_start = seed.anchor() - Duration::days(days - day);
        let context = DayContext {
            day,
            start: day_start,
            pages: &pages,
            projects: &projects,
        };
        seed_calendar(&mut tx, &mut rng, &context).await?;
        seed_notes(&mut tx, &mut rng, &context).await?;
        seed_music(&mut tx, &mut rng, &context).await?;
        seed_focus(&mut tx, &mut rng, &context, &mut focus_revision).await?;
        seed_projects(&mut tx, &mut rng, &context).await?;
    }
    tx.commit().await.map_err(|e| e.to_string())?;
    seed_undo_state(seed, &pages).await
}

/// Pages that receive edits, oldest first.
async fn seeded_page_ids(seed: &Seed<'_>) -> Result<Vec<String>, String> {
    sqlx::query_scalar(
        "SELECT id FROM notes_pages WHERE in_trash = 0 AND archived = 0
         ORDER BY created_time, id",
    )
    .fetch_all(seed.pool)
    .await
    .map_err(|e| format!("read seeded Notes pages: {e}"))
}

async fn seeded_project_ids(seed: &Seed<'_>) -> Result<Vec<String>, String> {
    sqlx::query_scalar("SELECT id FROM projects WHERE id LIKE ?1 || '%' ORDER BY id")
        .bind(names::PROJECT_ID_PREFIX)
        .fetch_all(seed.pool)
        .await
        .map_err(|e| format!("read seeded projects: {e}"))
}

/// One day of receipts.
struct DayContext<'a> {
    day: i64,
    start: DateTime<Utc>,
    pages: &'a [String],
    projects: &'a [String],
}

impl DayContext<'_> {
    /// The time of the `index`th of `count` receipts of the day, spread over working hours.
    fn at(&self, index: u32, count: u32) -> DateTime<Utc> {
        let minutes = 8 * 60 + i64::from(index) * 10 * 60 / i64::from(count.max(1));
        self.start + Duration::minutes(minutes)
    }

    fn id(&self, kind: &str, index: u32) -> String {
        format!("seeded-{kind}-{:05}-{index:03}", self.day)
    }
}

async fn seed_calendar(
    tx: &mut Transaction<'_, Sqlite>,
    rng: &mut SplitMix64,
    context: &DayContext<'_>,
) -> Result<(), String> {
    for index in 0..DAILY.calendar_edits {
        let result = json!({ "kind": "applied", "changedOccurrences": rng.range(1, 4) });
        sqlx::query(
            "INSERT INTO calendar_edit_receipts
                (command_id, intent_hash, result_json, created_at_ms)
             VALUES (?, ?, ?, ?)",
        )
        .bind(context.id("calendar-edit", index))
        .bind(rng.hex(32))
        .bind(result.to_string())
        .bind(millis(context.at(index, DAILY.calendar_edits)))
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("seed a Calendar edit receipt: {e}"))?;
    }
    Ok(())
}

async fn seed_notes(
    tx: &mut Transaction<'_, Sqlite>,
    rng: &mut SplitMix64,
    context: &DayContext<'_>,
) -> Result<(), String> {
    for index in 0..DAILY.notes_edits {
        let page_id = rng.pick(context.pages);
        let result = json!({ "pageId": page_id, "editRevision": rng.hex(8) });
        sqlx::query(
            "INSERT INTO notes_edit_receipts
                (operation_id, page_id, request_hash, result_json, created_at)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(context.id("notes-edit", index))
        .bind(page_id)
        .bind(rng.hex(32))
        .bind(result.to_string())
        .bind(stamp(context.at(index, DAILY.notes_edits)))
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("seed a Notes edit receipt: {e}"))?;
    }
    Ok(())
}

async fn seed_music(
    tx: &mut Transaction<'_, Sqlite>,
    rng: &mut SplitMix64,
    context: &DayContext<'_>,
) -> Result<(), String> {
    for index in 0..DAILY.music_session_actions {
        let result = json!({ "revision": context.day * 100 + i64::from(index) });
        sqlx::query(
            "INSERT INTO music_session_receipts
                (device_id, action_id, request_hash, result_json, committed_at_ms)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(names::SEEDED_DEVICE_ID)
        .bind(context.id("music-action", index))
        .bind(rng.hex(32))
        .bind(result.to_string())
        .bind(millis(context.at(index, DAILY.music_session_actions)))
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("seed a Music session receipt: {e}"))?;
    }
    if context.day % i64::from(MUSIC_TRANSFER_EVERY_DAYS) == 0 {
        let result = json!({ "imported": rng.range(1, 40), "skipped": 0 });
        sqlx::query(
            "INSERT INTO music_transfer_receipts
                (action_id, request_hash, result_json, committed_at_ms)
             VALUES (?, ?, ?, ?)",
        )
        .bind(context.id("music-transfer", 0))
        .bind(rng.hex(32))
        .bind(result.to_string())
        .bind(millis(context.at(0, 1)))
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("seed a Music transfer receipt: {e}"))?;
    }
    Ok(())
}

async fn seed_focus(
    tx: &mut Transaction<'_, Sqlite>,
    rng: &mut SplitMix64,
    context: &DayContext<'_>,
    revision: &mut i64,
) -> Result<(), String> {
    const COMMANDS: [&str; 4] = ["start", "pause", "resume", "advance"];
    for index in 0..DAILY.focus_commands {
        *revision += 1;
        let command = *rng.pick(&COMMANDS);
        let request = json!({ "command": command, "expectedRevision": *revision - 1 });
        let result = json!({ "revision": *revision, "phase": "focus" });
        sqlx::query(
            "INSERT INTO pomodoro_execution_receipts
                (command_id, request_json, result_json, revision, committed_at_ms)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(context.id("focus-command", index))
        .bind(request.to_string())
        .bind(result.to_string())
        .bind(*revision)
        .bind(millis(context.at(index, DAILY.focus_commands)))
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("seed a Focus execution receipt: {e}"))?;
    }
    Ok(())
}

async fn seed_projects(
    tx: &mut Transaction<'_, Sqlite>,
    rng: &mut SplitMix64,
    context: &DayContext<'_>,
) -> Result<(), String> {
    let tables = [
        (
            "project_task_bulk_receipts",
            "task-bulk",
            DAILY.task_bulk_edits,
        ),
        (
            "project_reorder_receipts",
            "task-reorder",
            DAILY.task_reorders,
        ),
        (
            "project_dependency_cascade_receipts",
            "dependency-cascade",
            DAILY.dependency_cascades,
        ),
    ];
    for (table, kind, count) in tables {
        for index in 0..count {
            let project_id = rng.pick(context.projects);
            let request = json!({ "projectId": project_id, "taskCount": rng.range(1, 12) });
            let response = json!({ "changed": rng.range(1, 12) });
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "INSERT INTO {table}
                    (operation_id, project_id, request_json, response_json, created_at)
                 VALUES (?, ?, ?, ?, ?)"
            )))
            .bind(context.id(kind, index))
            .bind(project_id)
            .bind(request.to_string())
            .bind(response.to_string())
            .bind(stamp(context.at(index, count)))
            .execute(&mut **tx)
            .await
            .map_err(|e| format!("seed a {table} row: {e}"))?;
        }
    }
    Ok(())
}

/// Pages with saved undo state: as many as the days leave behind, at most every page.
pub(super) fn undo_pages(receipt_days: u32, pages: usize) -> usize {
    (receipt_days as usize * UNDO_PAGES_PER_DAY as usize).min(pages)
}

/// Saves an undo stack for the most recently created pages, each built from the page's own
/// first blocks as the editor snapshots them.
async fn seed_undo_state(seed: &Seed<'_>, pages: &[String]) -> Result<(), String> {
    let count = undo_pages(seed.counts.receipt_days, pages.len());
    let edited = &pages[pages.len() - count..];
    let days = i64::from(seed.counts.receipt_days);
    // The pool holds one connection, so the block reads finish before the write opens.
    let mut rows = Vec::with_capacity(count);
    for (index, page_id) in edited.iter().enumerate() {
        let block_ids: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM notes_blocks WHERE page_id = ? AND in_trash = 0
             ORDER BY order_key, id LIMIT 2",
        )
        .bind(page_id)
        .fetch_all(seed.pool)
        .await
        .map_err(|e| format!("read blocks for undo state: {e}"))?;
        let mut blocks = Vec::with_capacity(block_ids.len());
        for block_id in &block_ids {
            let block = ganbaru_notes::reads::get_block(seed.pool, block_id, false).await?;
            blocks.push(serde_json::to_value(block).map_err(|e| e.to_string())?);
        }
        let day = i64::try_from(index).unwrap_or(0) * days / i64::try_from(count).unwrap_or(1);
        let at = seed.anchor() - Duration::days(days - day) + Duration::hours(12);
        rows.push((page_id, undo_payload(page_id, &blocks, millis(at)), at));
    }
    let mut tx = seed.pool.begin().await.map_err(|e| e.to_string())?;
    for (page_id, payload, at) in rows {
        sqlx::query(
            "INSERT INTO notes_undo_state (page_id, state_payload, updated_at) VALUES (?, ?, ?)",
        )
        .bind(page_id)
        .bind(payload)
        .bind(stamp(at))
        .execute(&mut *tx)
        .await
        .map_err(|e| format!("seed Notes undo state: {e}"))?;
    }
    tx.commit().await.map_err(|e| e.to_string())
}

/// The editor's serialized undo state: [`UNDO_ENTRIES`] entries whose before and after
/// snapshots hold `blocks`, ending at `updated_ms`.
fn undo_payload(page_id: &str, blocks: &[Value], updated_ms: i64) -> String {
    let ids: Vec<&str> = blocks
        .iter()
        .filter_map(|block| block.get("id").and_then(Value::as_str))
        .collect();
    let snapshot = json!({
        "pageId": page_id,
        "blocks": blocks,
        "childIdsByParentId": { page_id: ids },
        "focusBlockId": ids.first(),
        "focusSelection": null,
    });
    let entries: Vec<Value> = (0..UNDO_ENTRIES)
        .map(|index| {
            let at = updated_ms - i64::try_from(UNDO_ENTRIES - index).unwrap_or(0) * 5_000;
            json!({
                "id": format!("undo-{page_id}-{index}"),
                "kind": UNDO_KINDS[index % UNDO_KINDS.len()],
                "groupKey": null,
                "before": snapshot,
                "after": snapshot,
                "createdAt": at,
                "updatedAt": at,
            })
        })
        .collect();
    json!({ "schema_version": UNDO_SCHEMA_VERSION, "undo": entries, "redo": [] }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_pages_never_exceed_the_pages_there_are() {
        assert_eq!(undo_pages(3, 100), 9);
        assert_eq!(undo_pages(365, 10), 10);
        assert_eq!(undo_pages(0, 10), 0);
    }

    #[test]
    fn undo_payload_is_the_editor_shape_and_fits_the_storage_limit() {
        let block = json!({ "object": "block", "id": "block-1", "type": "paragraph" });
        let payload = undo_payload("page-1", &[block], 1_000_000);
        assert!(payload.len() <= 512 * 1024);
        let value: Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(value["schema_version"], 1);
        let undo = value["undo"].as_array().unwrap();
        assert_eq!(undo.len(), UNDO_ENTRIES);
        assert!(
            undo.windows(2)
                .all(|pair| pair[0]["updatedAt"].as_i64() < pair[1]["updatedAt"].as_i64())
        );
        assert_eq!(
            undo[0]["before"]["childIdsByParentId"]["page-1"][0],
            "block-1"
        );
    }
}
