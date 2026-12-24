use super::ids::new_note_id;
use crate::{assets, creator_keys, local_user};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// Sets the page of the comment threads, anchors, and suggestions on `block_id` and the blocks
/// nested under it to `page_id`, so they follow a block moved to another page.
pub(super) async fn update_block_comment_thread_pages(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    block_id: &str,
    page_id: &str,
) -> Result<(), String> {
    for (table, condition) in [
        (
            "notes_comment_threads",
            "parent_type = 'block_id' AND parent_block_id",
        ),
        ("notes_comment_thread_anchors", "block_id"),
        ("notes_suggestions", "block_id"),
    ] {
        let sql = format!(
            "WITH RECURSIVE subtree(id, depth) AS (
                SELECT id, 1 FROM notes_blocks WHERE id = ?
                UNION
                SELECT notes_blocks.id, subtree.depth + 1
                FROM notes_blocks
                JOIN subtree ON notes_blocks.parent_block_id = subtree.id
                WHERE subtree.depth < ?
             )
             UPDATE {table}
             SET page_id = ?
             WHERE {condition} IN (SELECT id FROM subtree)"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(block_id)
            .bind(crate::writes::MAX_BLOCK_DEPTH)
            .bind(page_id)
            .execute(&mut **tx)
            .await
            .map_err(|e| format!("move notes block comments in {table}: {e}"))?;
    }
    Ok(())
}

/// Copies the comment threads of each source block in `duplicate_ids` onto its duplicate.
///
/// A duplicate is new rows this person writes, so it carries only the comments this person
/// authored: copying another person's comment would claim their authorship, which every
/// replica of a shared space refuses. A copied thread stays resolved only when this person
/// resolved it, and a thread left with none of this person's comments is not copied.
pub(super) async fn duplicate_block_comment_threads(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    duplicate_ids: &HashMap<String, String>,
    page_id: &str,
) -> Result<(), String> {
    let person_id = match local_user::current_local_user_tx(tx).await {
        Ok(person) => person.id,
        // Without a person identity no comment can be this person's, so none is copied.
        Err(error) if error == local_user::PERSON_IDENTITY_MISSING => return Ok(()),
        Err(error) => return Err(error),
    };
    let mut reserved_ids = HashSet::new();
    for (source_id, duplicate_id) in duplicate_ids {
        let threads = sqlx::query_as::<
            _,
            (
                String,
                String,
                Option<String>,
                Option<String>,
                String,
                String,
            ),
        >(
            "SELECT id, status, resolved_at, resolved_by, created_time, last_edited_time
             FROM notes_comment_threads
             WHERE parent_type = 'block_id' AND parent_block_id = ?",
        )
        .bind(source_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| format!("load notes block comment threads: {e}"))?;
        for (thread_id, status, resolved_at, resolved_by, created_time, last_edited_time) in threads
        {
            let comments = sqlx::query_as::<
                _,
                (
                    String,
                    String,
                    String,
                    Option<String>,
                    String,
                    Option<String>,
                    String,
                    String,
                ),
            >(
                "SELECT rich_text,
                        plain_text,
                        created_by,
                        display_name,
                        attachments,
                        deleted_at,
                        created_time,
                        last_edited_time
                 FROM notes_comments
                 WHERE thread_id = ? AND created_by = ?
                 ORDER BY created_time ASC, id ASC",
            )
            .bind(&thread_id)
            .bind(&person_id)
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| format!("load notes block comments: {e}"))?;
            if comments.is_empty() {
                continue;
            }
            let (status, resolved_at, resolved_by) =
                if resolved_by.as_deref() == Some(person_id.as_str()) {
                    (status, resolved_at, resolved_by)
                } else {
                    ("open".to_string(), None, None)
                };
            let duplicate_thread_id = creator_keys::mint(
                creator_keys::THREAD_KEY_PREFIX,
                &person_id,
                &new_note_id(tx, &mut reserved_ids).await?,
            )?;
            sqlx::query(
                "INSERT INTO notes_comment_threads (
                    id,
                    page_id,
                    parent_type,
                    parent_page_id,
                    parent_block_id,
                    status,
                    resolved_at,
                    resolved_by,
                    created_time,
                    last_edited_time
                 )
                 VALUES (?, ?, 'block_id', NULL, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&duplicate_thread_id)
            .bind(page_id)
            .bind(duplicate_id)
            .bind(&status)
            .bind(&resolved_at)
            .bind(&resolved_by)
            .bind(&created_time)
            .bind(&last_edited_time)
            .execute(&mut **tx)
            .await
            .map_err(|e| format!("duplicate notes block comment thread: {e}"))?;
            for (
                rich_text,
                plain_text,
                created_by,
                display_name,
                attachments,
                deleted_at,
                comment_created_time,
                comment_last_edited_time,
            ) in comments
            {
                let duplicate_comment_id = creator_keys::mint(
                    creator_keys::COMMENT_KEY_PREFIX,
                    &person_id,
                    &new_note_id(tx, &mut reserved_ids).await?,
                )?;
                sqlx::query(
                    "INSERT INTO notes_comments (
                        id,
                        thread_id,
                        rich_text,
                        plain_text,
                        created_by,
                        display_name,
                        attachments,
                        deleted_at,
                        created_time,
                        last_edited_time
                     )
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                )
                .bind(&duplicate_comment_id)
                .bind(&duplicate_thread_id)
                .bind(&rich_text)
                .bind(&plain_text)
                .bind(&created_by)
                .bind(&display_name)
                .bind(&attachments)
                .bind(&deleted_at)
                .bind(&comment_created_time)
                .bind(&comment_last_edited_time)
                .execute(&mut **tx)
                .await
                .map_err(|e| format!("duplicate notes block comment: {e}"))?;
                if deleted_at.is_none() {
                    let attachment_values: Vec<Value> = serde_json::from_str(&attachments)
                        .map_err(|e| format!("parse duplicated notes comment attachments: {e}"))?;
                    assets::sync_comment_asset_references_tx(
                        tx,
                        page_id,
                        &duplicate_comment_id,
                        &attachment_values,
                    )
                    .await?;
                }
            }
        }
    }
    Ok(())
}
