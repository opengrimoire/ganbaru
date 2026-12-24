use crate::validation::require_uuid;
use serde_json::Value;
use sqlx::SqlitePool;

const MAX_UNDO_STATE_BYTES: usize = 512 * 1024;

/// Bytes of undo state the vault keeps across all pages. A four-year heavy-use vault holds about
/// 155 MB, so a normal user never reaches it; beyond it the least recently edited pages lose
/// their undo state first.
pub const UNDO_STATE_BUDGET_BYTES: i64 = 256 * 1024 * 1024;

fn validate_undo_state_json(state_json: &str) -> Result<(), String> {
    if state_json.trim().is_empty() {
        return Err("notes undo state must not be empty".to_string());
    }
    if state_json.len() > MAX_UNDO_STATE_BYTES {
        return Err("notes undo state is too large".to_string());
    }
    serde_json::from_str::<Value>(state_json)
        .map(|_| ())
        .map_err(|e| format!("parse notes undo state: {e}"))
}

async fn require_active_page(pool: &SqlitePool, page_id: &str) -> Result<(), String> {
    let exists: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM notes_pages WHERE id = ? AND in_trash = 0 AND archived = 0",
    )
    .bind(page_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| format!("check notes undo state page: {e}"))?;
    if exists.is_none() {
        return Err("notes page not found".to_string());
    }
    Ok(())
}

pub async fn load_undo_state(pool: &SqlitePool, page_id: &str) -> Result<Option<String>, String> {
    let page_id = page_id.trim();
    require_uuid(page_id, "page_id")?;
    require_active_page(pool, page_id).await?;
    sqlx::query_scalar("SELECT state_payload FROM notes_undo_state WHERE page_id = ?")
        .bind(page_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| format!("load notes undo state: {e}"))
}

/// Saves the undo state of `page_id`, then evicts the least recently edited pages beyond
/// [`UNDO_STATE_BUDGET_BYTES`].
pub async fn save_undo_state(
    pool: &SqlitePool,
    page_id: &str,
    state_json: &str,
) -> Result<(), String> {
    save_undo_state_within(pool, page_id, state_json, UNDO_STATE_BUDGET_BYTES).await
}

/// Saves the undo state of `page_id` and keeps the newest pages whose states fit in
/// `budget_bytes`. The page just saved is the newest and one state is far below any budget, so
/// it always stays.
pub(crate) async fn save_undo_state_within(
    pool: &SqlitePool,
    page_id: &str,
    state_json: &str,
    budget_bytes: i64,
) -> Result<(), String> {
    let page_id = page_id.trim();
    require_uuid(page_id, "page_id")?;
    require_active_page(pool, page_id).await?;
    validate_undo_state_json(state_json)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| format!("begin notes undo state save: {e}"))?;
    sqlx::query(
        "INSERT INTO notes_undo_state (page_id, state_payload, updated_at)
         VALUES (?, ?, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
         ON CONFLICT(page_id) DO UPDATE SET
             state_payload = excluded.state_payload,
             updated_at = excluded.updated_at",
    )
    .bind(page_id)
    .bind(state_json)
    .execute(&mut *tx)
    .await
    .map_err(|e| format!("save notes undo state: {e}"))?;
    sqlx::query(
        "DELETE FROM notes_undo_state
         WHERE page_id IN (
             SELECT page_id FROM (
                 SELECT page_id,
                        SUM(octet_length(state_payload)) OVER (
                            ORDER BY updated_at DESC, page_id DESC
                        ) AS kept_bytes
                 FROM notes_undo_state
             )
             WHERE kept_bytes > ? AND page_id <> ?
         )",
    )
    .bind(budget_bytes)
    .bind(page_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| format!("evict notes undo state beyond the budget: {e}"))?;
    tx.commit()
        .await
        .map_err(|e| format!("commit notes undo state save: {e}"))
}

pub async fn clear_undo_state(pool: &SqlitePool, page_id: &str) -> Result<(), String> {
    let page_id = page_id.trim();
    require_uuid(page_id, "page_id")?;
    sqlx::query("DELETE FROM notes_undo_state WHERE page_id = ?")
        .bind(page_id)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(|e| format!("clear notes undo state: {e}"))
}
