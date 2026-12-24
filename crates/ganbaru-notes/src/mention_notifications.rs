use crate::models::{
    NoteMentionNotificationDeliveryUpdate, NoteMentionNotificationDto, NoteMentionNotificationRow,
    NotePageNotificationSettingsDto,
};
use crate::validation::{date_mention_reminder_minutes_before, require_uuid};
use ganbaru_contacts::PersonPublicKey;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{QueryBuilder, Sqlite, SqlitePool, Transaction};

const PAGE_NOTIFICATION_LEVEL_ALL: &str = "all";
/// `all` delivers reminders and mentions, `mentions` delivers only person mentions, and `none` stays silent.
const PAGE_NOTIFICATION_LEVELS: [&str; 3] = [PAGE_NOTIFICATION_LEVEL_ALL, "mentions", "none"];
const MAX_NOTIFICATION_BATCH: usize = 200;
/// The most mentions one recent listing returns.
const MAX_RECENT_MENTIONS: usize = 50;
const MAX_PLAIN_TEXT_LENGTH: usize = 500;
const MAX_SOURCE_TEXT_LENGTH: usize = 2000;
/// Reminders of a database row's date properties, keyed by the row page and named by their property.
pub(crate) const PAGE_PROPERTY_SOURCE: &str = "page_property";

struct MentionNotificationCandidate {
    kind: &'static str,
    target_type: &'static str,
    target_id: Option<String>,
    trigger_at: Option<String>,
    remind_minutes_before: i64,
    plain_text: String,
    fingerprint: String,
}

pub async fn list_pending(pool: &SqlitePool) -> Result<Vec<NoteMentionNotificationDto>, String> {
    let local_person_id = crate::comments::current_local_person_id(pool).await?;
    let rows = active_notification_rows(pool, &local_person_id, NotificationSelection::Pending)
        .await?
        .into_iter()
        .map(NoteMentionNotificationDto::new)
        .collect();
    Ok(rows)
}

/// A recent mention of the local person and who wrote it.
#[derive(Serialize)]
pub struct RecentPersonMention {
    #[serde(flatten)]
    pub notification: NoteMentionNotificationDto,
    author_person_id: String,
    /// The author's key, for callers that leave out people the vault blocked and show who wrote it.
    #[serde(rename = "author_key", serialize_with = "serialize_person_key")]
    pub author: PersonPublicKey,
    /// The name the caller knows the author by: `None` as listed here, and after the caller looks
    /// the author up when it knows none.
    pub author_name: Option<String>,
}

/// Writes a person key as its text form.
fn serialize_person_key<S: serde::Serializer>(
    key: &PersonPublicKey,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&key.to_text())
}

/// Lists the mentions of the local person created at or after `since` that another person wrote,
/// newest first, whether or not they were delivered.
///
/// The author is the person behind the newest replicated version of the block or comment, as the
/// signed log names them. A mention the local person wrote is left out, since it tells them nothing new,
/// and so is one no chain attributes. Muted pages and discussions are left out too.
pub async fn list_recent_person_mentions(
    pool: &SqlitePool,
    since: &str,
) -> Result<Vec<RecentPersonMention>, String> {
    use ganbaru_sync::manifest::vault::notes::{BLOCKS_TABLE, COMMENTS_TABLE};
    let local_person_id = crate::comments::current_local_person_id(pool).await?;
    let rows = active_notification_rows(
        pool,
        &local_person_id,
        NotificationSelection::PersonMentionsSince(since),
    )
    .await?;
    let mut connection = pool
        .acquire()
        .await
        .map_err(|e| format!("acquire notes mention author read: {e}"))?;
    let mut mentions = Vec::new();
    for row in rows {
        if mentions.len() == MAX_RECENT_MENTIONS {
            break;
        }
        if row.suppressed {
            continue;
        }
        let table = if row.source_type == "comment" {
            COMMENTS_TABLE
        } else {
            BLOCKS_TABLE
        };
        let author = ganbaru_sync::provenance::latest_version_person(
            &mut connection,
            &[(table, row.source_id.as_str())],
        )
        .await
        .map_err(|e| format!("read notes mention author: {e}"))?;
        let Some(author) = author else { continue };
        let author_person_id = author.contact_id();
        if author_person_id == local_person_id {
            continue;
        }
        mentions.push(RecentPersonMention {
            notification: NoteMentionNotificationDto::new(row),
            author_person_id,
            author,
            author_name: None,
        });
    }
    Ok(mentions)
}

pub async fn mark_delivered(
    pool: &SqlitePool,
    request: NoteMentionNotificationDeliveryUpdate,
) -> Result<Vec<NoteMentionNotificationDto>, String> {
    if request.ids.len() > MAX_NOTIFICATION_BATCH {
        return Err("too many mention notifications to mark delivered at once".to_string());
    }
    let mut ids = Vec::with_capacity(request.ids.len());
    for id in request.ids {
        let id = id.trim().to_string();
        if id.is_empty() || id.len() > 128 || contains_control_characters(&id) {
            return Err("mention notification id is invalid".to_string());
        }
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    if ids.is_empty() {
        return list_pending(pool).await;
    }

    let mut query = QueryBuilder::<Sqlite>::new(
        "UPDATE notes_mention_notifications
         SET status = 'delivered',
             delivered_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
             last_edited_time = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE status = 'pending'
           AND suppressed_by_history_restore = 0
           AND id IN (",
    );
    let mut separated = query.separated(", ");
    for id in &ids {
        separated.push_bind(id);
    }
    query.push(")");
    query
        .build()
        .execute(pool)
        .await
        .map_err(|e| format!("mark notes mention notifications delivered: {e}"))?;

    list_pending(pool).await
}

/// Reads which notifications from a page reach the current local user. A page without a stored choice
/// notifies about everything.
pub async fn page_notification_settings(
    pool: &SqlitePool,
    page_id: &str,
) -> Result<NotePageNotificationSettingsDto, String> {
    let page_id = page_id.trim();
    require_uuid(page_id, "page_id")?;
    let local_person_id = crate::comments::current_local_person_id(pool).await?;
    ensure_live_page(pool, page_id).await?;
    let level: Option<String> = sqlx::query_scalar(
        "SELECT level FROM notes_page_notification_settings WHERE page_id = ? AND person_id = ?",
    )
    .bind(page_id)
    .bind(&local_person_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| format!("load notes page notification level: {e}"))?;
    Ok(NotePageNotificationSettingsDto::new(
        page_id.to_string(),
        level.unwrap_or_else(|| PAGE_NOTIFICATION_LEVEL_ALL.to_string()),
    ))
}

/// Stores the current local user's notification level for a page. The level is a device-local
/// preference, so it does not mark project history dirty.
pub async fn set_page_notification_level(
    pool: &SqlitePool,
    page_id: &str,
    level: &str,
) -> Result<NotePageNotificationSettingsDto, String> {
    let page_id = page_id.trim();
    require_uuid(page_id, "page_id")?;
    let level = level.trim();
    if !PAGE_NOTIFICATION_LEVELS.contains(&level) {
        return Err("page notification level must be all, mentions, or none".to_string());
    }
    let local_person_id = crate::comments::current_local_person_id(pool).await?;
    ensure_live_page(pool, page_id).await?;
    if level == PAGE_NOTIFICATION_LEVEL_ALL {
        sqlx::query(
            "DELETE FROM notes_page_notification_settings WHERE page_id = ? AND person_id = ?",
        )
        .bind(page_id)
        .bind(&local_person_id)
        .execute(pool)
        .await
        .map_err(|e| format!("reset notes page notification level: {e}"))?;
    } else {
        sqlx::query(
            "INSERT INTO notes_page_notification_settings (page_id, person_id, level)
             VALUES (?, ?, ?)
             ON CONFLICT(page_id, person_id) DO UPDATE
             SET level = excluded.level,
                 updated_time = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
        )
        .bind(page_id)
        .bind(&local_person_id)
        .bind(level)
        .execute(pool)
        .await
        .map_err(|e| format!("store notes page notification level: {e}"))?;
    }
    page_notification_settings(pool, page_id).await
}

async fn ensure_live_page(pool: &SqlitePool, page_id: &str) -> Result<(), String> {
    let exists: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM notes_pages WHERE id = ? AND in_trash = 0 AND archived = 0",
    )
    .bind(page_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| format!("check notes page for notification settings: {e}"))?;
    exists
        .map(|_| ())
        .ok_or_else(|| "notes page not found".to_string())
}

pub async fn refresh_all(pool: &SqlitePool) -> Result<i64, String> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| format!("begin notes mention notification refresh: {e}"))?;
    let deleted = sqlx::query(
        "DELETE FROM notes_mention_notifications
         WHERE status = 'pending'
           AND suppressed_by_history_restore = 0",
    )
    .execute(&mut *tx)
    .await
    .map_err(|e| format!("clear pending notes mention notifications: {e}"))?
    .rows_affected() as i64;

    let block_rows = sqlx::query_as::<_, (String, String, String, String, String)>(concat!(
        "SELECT block.id, block.page_id, block.type, ",
        crate::note_block_content_sql!("block"),
        ", block.plain_text
             FROM notes_blocks AS block
             JOIN notes_pages AS page ON page.id = block.page_id
             WHERE block.in_trash = 0
               AND page.in_trash = 0
               AND page.archived = 0"
    ))
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| format!("load notes blocks for mention notification refresh: {e}"))?;
    for (block_id, page_id, block_type, payload, plain_text) in block_rows {
        let payload = serde_json::from_str::<Value>(&payload)
            .map_err(|e| format!("parse notes block payload for notification refresh: {e}"))?;
        sync_block_tx(
            &mut tx,
            &block_id,
            &page_id,
            &block_type,
            &payload,
            &plain_text,
        )
        .await?;
    }

    let comment_rows = sqlx::query_as::<_, (String, String, String, String, Option<String>)>(
        "SELECT comment.id,
                thread.page_id,
                comment.rich_text,
                comment.plain_text,
                thread.parent_block_id
         FROM notes_comments AS comment
         JOIN notes_comment_threads AS thread ON thread.id = comment.thread_id
         JOIN notes_pages AS page ON page.id = thread.page_id
         WHERE comment.deleted_at IS NULL
           AND thread.status = 'open'
           AND page.in_trash = 0
           AND page.archived = 0
           AND (
               thread.parent_type = 'page_id'
               OR EXISTS (
                   SELECT 1
                   FROM notes_blocks AS block
                   WHERE block.id = thread.parent_block_id
                     AND block.in_trash = 0
               )
           )",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| format!("load notes comments for mention notification refresh: {e}"))?;
    for (comment_id, page_id, rich_text, plain_text, block_id) in comment_rows {
        let rich_text = serde_json::from_str::<Vec<Value>>(&rich_text)
            .map_err(|e| format!("parse notes comment rich text for notification refresh: {e}"))?;
        sync_comment_tx(
            &mut tx,
            &comment_id,
            &page_id,
            block_id.as_deref(),
            &rich_text,
            &plain_text,
        )
        .await?;
    }

    let row_page_ids = sqlx::query_scalar::<_, String>(
        "SELECT id
         FROM notes_pages
         WHERE parent_type = 'data_source_id'
           AND in_trash = 0
           AND archived = 0",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| format!("load notes database rows for reminder refresh: {e}"))?;
    for page_id in row_page_ids {
        sync_page_properties_tx(&mut tx, &page_id).await?;
    }

    tx.commit()
        .await
        .map_err(|e| format!("commit notes mention notification refresh: {e}"))?;
    Ok(deleted)
}

pub async fn sync_block_tx(
    tx: &mut Transaction<'_, Sqlite>,
    block_id: &str,
    page_id: &str,
    _block_type: &str,
    payload: &Value,
    source_plain_text: &str,
) -> Result<(), String> {
    let mut rich_text_arrays = Vec::new();
    collect_rich_text_arrays(payload, &mut rich_text_arrays);
    let candidates = candidates_from_rich_text_arrays(rich_text_arrays, source_plain_text);
    replace_source_candidates(
        tx,
        SourceTarget {
            source_type: "block",
            source_id: block_id,
            page_id,
            block_id: Some(block_id),
            comment_id: None,
            source_plain_text,
        },
        candidates,
    )
    .await
}

pub async fn sync_comment_tx(
    tx: &mut Transaction<'_, Sqlite>,
    comment_id: &str,
    page_id: &str,
    block_id: Option<&str>,
    rich_text: &[Value],
    source_plain_text: &str,
) -> Result<(), String> {
    let candidates = candidates_from_rich_text_arrays(vec![rich_text], source_plain_text);
    replace_source_candidates(
        tx,
        SourceTarget {
            source_type: "comment",
            source_id: comment_id,
            page_id,
            block_id,
            comment_id: Some(comment_id),
            source_plain_text,
        },
        candidates,
    )
    .await
}

/// Replaces the pending reminders of a database row's date properties. A page outside a database has none.
pub async fn sync_page_properties_tx(
    tx: &mut Transaction<'_, Sqlite>,
    page_id: &str,
) -> Result<(), String> {
    let row = sqlx::query_as::<_, (String, String, Option<String>)>(sqlx::AssertSqlSafe(format!(
        "SELECT page.title, {properties}, CASE WHEN source.id IS NULL THEN NULL ELSE {schema} END
         FROM notes_pages AS page
         LEFT JOIN notes_data_sources AS source
           ON page.parent_type = 'data_source_id'
          AND source.id = page.parent_data_source_id
         WHERE page.id = ?",
        properties = crate::page_property_storage::page_properties_sql("page"),
        schema = crate::note_data_source_properties_json!("source"),
    )))
    .bind(page_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| format!("load notes page properties for reminders: {e}"))?;
    let Some((title, properties, schema)) = row else {
        return clear_source_tx(tx, PAGE_PROPERTY_SOURCE, page_id).await;
    };
    let candidates = match schema {
        Some(schema) => {
            let properties = serde_json::from_str::<Value>(&properties)
                .map_err(|e| format!("parse notes page properties for reminders: {e}"))?;
            let schema = serde_json::from_str::<Value>(&schema)
                .map_err(|e| format!("parse notes data source schema for reminders: {e}"))?;
            date_property_candidates(&properties, &schema)
        }
        None => Vec::new(),
    };
    replace_source_candidates(
        tx,
        SourceTarget {
            source_type: PAGE_PROPERTY_SOURCE,
            source_id: page_id,
            page_id,
            block_id: None,
            comment_id: None,
            source_plain_text: &title,
        },
        candidates,
    )
    .await
}

/// Reminders of the schema's date properties whose row value has its reminder on.
fn date_property_candidates(
    properties: &Value,
    schema: &Value,
) -> Vec<MentionNotificationCandidate> {
    let (Some(properties), Some(schema)) = (properties.as_object(), schema.as_object()) else {
        return Vec::new();
    };
    let mut candidates = Vec::new();
    for property in schema.values() {
        if property.get("type").and_then(Value::as_str) != Some("date") {
            continue;
        }
        let Some(id) = property.get("id").and_then(Value::as_str) else {
            continue;
        };
        let Some(date) = properties
            .values()
            .find(|value| value.get("id").and_then(Value::as_str) == Some(id))
            .and_then(|value| value.get("date"))
            .and_then(Value::as_object)
        else {
            continue;
        };
        let Some(reminder) = date.get("ganbaru_reminder").and_then(Value::as_object) else {
            continue;
        };
        if reminder.get("enabled").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        let Some(start) = date
            .get("start")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|start| !start.is_empty())
        else {
            continue;
        };
        let name = property.get("name").and_then(Value::as_str).unwrap_or("");
        candidates.push(MentionNotificationCandidate {
            kind: "reminder",
            target_type: "date",
            target_id: Some(id.to_string()),
            trigger_at: Some(start.to_string()),
            remind_minutes_before: date_mention_reminder_minutes_before(reminder),
            plain_text: truncate_chars(name, MAX_PLAIN_TEXT_LENGTH),
            fingerprint: format!("reminder:{id}:{start}"),
        });
    }
    candidates
}

pub async fn clear_source_tx(
    tx: &mut Transaction<'_, Sqlite>,
    source_type: &str,
    source_id: &str,
) -> Result<(), String> {
    sqlx::query(
        "DELETE FROM notes_mention_notifications
         WHERE source_type = ?
           AND source_id = ?
           AND status = 'pending'
           AND suppressed_by_history_restore = 0",
    )
    .bind(source_type)
    .bind(source_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("clear notes mention notifications for source: {e}"))?;
    Ok(())
}

struct SourceTarget<'a> {
    source_type: &'a str,
    source_id: &'a str,
    page_id: &'a str,
    block_id: Option<&'a str>,
    comment_id: Option<&'a str>,
    source_plain_text: &'a str,
}

async fn replace_source_candidates(
    tx: &mut Transaction<'_, Sqlite>,
    source: SourceTarget<'_>,
    candidates: Vec<MentionNotificationCandidate>,
) -> Result<(), String> {
    clear_source_tx(tx, source.source_type, source.source_id).await?;
    let source_plain_text = truncate_chars(source.source_plain_text, MAX_SOURCE_TEXT_LENGTH);
    for candidate in candidates {
        let id = notification_id(source.source_type, source.source_id, &candidate.fingerprint);
        sqlx::query(
            "INSERT INTO notes_mention_notifications (
                id,
                source_type,
                source_id,
                page_id,
                block_id,
                comment_id,
                kind,
                target_type,
                target_id,
                trigger_at,
                remind_minutes_before,
                plain_text,
                source_plain_text,
                fingerprint
             )
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(source_type, source_id, fingerprint)
             DO UPDATE SET
                page_id = excluded.page_id,
                block_id = excluded.block_id,
                comment_id = excluded.comment_id,
                target_id = excluded.target_id,
                trigger_at = excluded.trigger_at,
                remind_minutes_before = excluded.remind_minutes_before,
                plain_text = excluded.plain_text,
                source_plain_text = excluded.source_plain_text,
                last_edited_time = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
        )
        .bind(id)
        .bind(source.source_type)
        .bind(source.source_id)
        .bind(source.page_id)
        .bind(source.block_id)
        .bind(source.comment_id)
        .bind(candidate.kind)
        .bind(candidate.target_type)
        .bind(candidate.target_id)
        .bind(candidate.trigger_at)
        .bind(candidate.remind_minutes_before)
        .bind(candidate.plain_text)
        .bind(&source_plain_text)
        .bind(candidate.fingerprint)
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("upsert notes mention notification: {e}"))?;
    }
    Ok(())
}

/// Which mention notifications a listing admits.
#[derive(Clone, Copy)]
enum NotificationSelection<'a> {
    /// Every kind still waiting for delivery, in delivery order.
    Pending,
    /// Person mentions created at or after this timestamp, delivered or not, newest first.
    PersonMentionsSince(&'a str),
}

async fn active_notification_rows(
    pool: &SqlitePool,
    local_person_id: &str,
    selection: NotificationSelection<'_>,
) -> Result<Vec<NoteMentionNotificationRow>, String> {
    let (admitted, order, since) = match selection {
        NotificationSelection::Pending => (
            "notification.status = 'pending'",
            "notification.trigger_at IS NULL DESC,
                  notification.trigger_at ASC,
                  notification.created_time ASC,
                  notification.id ASC",
            None,
        ),
        NotificationSelection::PersonMentionsSince(since) => (
            "notification.kind = 'user_mention'
           AND notification.status IN ('pending', 'delivered')
           AND notification.created_time >= ?2",
            "notification.created_time DESC, notification.id DESC",
            Some(since),
        ),
    };
    let page_project = crate::structure::page_project_sql("page");
    let mut query = sqlx::query_as::<_, NoteMentionNotificationRow>(sqlx::AssertSqlSafe(format!(
        "SELECT notification.*,
                page.title AS page_title,
                project.name AS project_name,
                project.color AS project_color,
                project.icon_name AS project_icon_name,
                project.icon_enabled AS project_icon_enabled,
                project.image_path AS project_image_path,
                project.image_center_x AS project_image_center_x,
                project.image_center_y AS project_image_center_y,
                project.image_zoom AS project_image_zoom,
                project.image_enabled AS project_image_enabled,
                CASE
                    WHEN COALESCE(settings.level, 'all') = 'none' THEN 1
                    WHEN COALESCE(settings.level, 'all') = 'mentions'
                     AND notification.kind <> 'user_mention' THEN 1
                    WHEN notification.source_type = 'comment' AND EXISTS (
                        SELECT 1
                        FROM notes_comments AS muted_comment
                        JOIN notes_comment_thread_mutes AS mute
                          ON mute.thread_id = muted_comment.thread_id
                         AND mute.person_id = ?1
                        WHERE muted_comment.id = notification.comment_id
                    ) THEN 1
                    ELSE 0
                END AS suppressed
         FROM notes_mention_notifications AS notification
         JOIN notes_pages AS page ON page.id = notification.page_id
         LEFT JOIN projects AS project ON project.id = {page_project}
         LEFT JOIN notes_page_notification_settings AS settings
           ON settings.page_id = notification.page_id
          AND settings.person_id = ?1
         WHERE {admitted}
           AND notification.suppressed_by_history_restore = 0
           AND (notification.kind <> 'user_mention' OR notification.target_id = ?1)
           AND page.in_trash = 0
           AND page.archived = 0
           AND (
               (
                   notification.source_type = 'block'
                   AND EXISTS (
                       SELECT 1
                       FROM notes_blocks AS block
                       WHERE block.id = notification.block_id
                         AND block.in_trash = 0
                   )
               )
               OR (
                   notification.source_type = 'comment'
                   AND EXISTS (
                       SELECT 1
                       FROM notes_comments AS comment
                       JOIN notes_comment_threads AS thread
                         ON thread.id = comment.thread_id
                       WHERE comment.id = notification.comment_id
                         AND comment.deleted_at IS NULL
                         AND thread.status = 'open'
                         AND (
                             thread.parent_type = 'page_id'
                             OR EXISTS (
                                 SELECT 1
                                 FROM notes_blocks AS block
                                 WHERE block.id = thread.parent_block_id
                                   AND block.in_trash = 0
                             )
                         )
                   )
               )
               OR (
                   notification.source_type = 'page_property'
                   AND page.parent_type = 'data_source_id'
                   AND EXISTS (
                       SELECT 1
                       FROM notes_data_sources AS source
                       JOIN notes_data_source_properties AS property
                         ON property.data_source_id = source.id
                       WHERE source.id = page.parent_data_source_id
                         AND source.in_trash = 0
                         AND property.property_id = notification.target_id
                         AND property.type = 'date'
                   )
               )
           )
         ORDER BY {order}",
    )))
    .bind(local_person_id);
    if let Some(since) = since {
        query = query.bind(since);
    }
    query
        .fetch_all(pool)
        .await
        .map_err(|e| format!("list notes mention notifications: {e}"))
}

fn collect_rich_text_arrays<'a>(value: &'a Value, arrays: &mut Vec<&'a [Value]>) {
    match value {
        Value::Object(record) => {
            if let Some(Value::Array(items)) = record.get("rich_text") {
                arrays.push(items);
            }
            for child in record.values() {
                collect_rich_text_arrays(child, arrays);
            }
        }
        Value::Array(items) => {
            for child in items {
                collect_rich_text_arrays(child, arrays);
            }
        }
        _ => {}
    }
}

fn candidates_from_rich_text_arrays(
    arrays: Vec<&[Value]>,
    source_plain_text: &str,
) -> Vec<MentionNotificationCandidate> {
    let mut candidates = Vec::new();
    let mut mention_index = 0_usize;
    for items in arrays {
        for item in items {
            let Some(candidate) = candidate_from_rich_text_item(item, mention_index) else {
                continue;
            };
            mention_index += 1;
            if !source_plain_text.trim().is_empty() || candidate.kind == "reminder" {
                candidates.push(candidate);
            }
        }
    }
    candidates
}

fn candidate_from_rich_text_item(
    item: &Value,
    index: usize,
) -> Option<MentionNotificationCandidate> {
    let mention = item.get("mention")?.as_object()?;
    let mention_type = mention.get("type")?.as_str()?;
    let plain_text = truncate_chars(
        item.get("plain_text").and_then(Value::as_str).unwrap_or(""),
        MAX_PLAIN_TEXT_LENGTH,
    );
    match mention_type {
        "date" => {
            let date = mention.get("date")?.as_object()?;
            let reminder = date.get("ganbaru_reminder").and_then(Value::as_object)?;
            if reminder.get("enabled").and_then(Value::as_bool) != Some(true) {
                return None;
            }
            let start = date.get("start")?.as_str()?.trim();
            if start.is_empty() {
                return None;
            }
            Some(MentionNotificationCandidate {
                kind: "reminder",
                target_type: "date",
                target_id: None,
                trigger_at: Some(start.to_string()),
                remind_minutes_before: date_mention_reminder_minutes_before(reminder),
                plain_text,
                fingerprint: format!("reminder:{index}:{start}"),
            })
        }
        "user" => {
            let id = mention
                .get("user")?
                .as_object()?
                .get("id")?
                .as_str()?
                .trim()
                .to_string();
            if id.is_empty() {
                return None;
            }
            Some(MentionNotificationCandidate {
                kind: "user_mention",
                target_type: "user",
                target_id: Some(id.clone()),
                trigger_at: None,
                remind_minutes_before: 0,
                plain_text,
                fingerprint: format!("user:{index}:{id}"),
            })
        }
        "ganbaru_object" => {
            let object = mention.get("ganbaru_object")?.as_object()?;
            if object.get("type")?.as_str()? != "project_task" {
                return None;
            }
            let id = object.get("id")?.as_str()?.trim().to_string();
            if id.is_empty() {
                return None;
            }
            Some(MentionNotificationCandidate {
                kind: "task_mention",
                target_type: "project_task",
                target_id: Some(id.clone()),
                trigger_at: None,
                remind_minutes_before: 0,
                plain_text,
                fingerprint: format!("project_task:{index}:{id}"),
            })
        }
        _ => None,
    }
}

fn notification_id(source_type: &str, source_id: &str, fingerprint: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"notes-mention-notification\0");
    hasher.update(source_type.as_bytes());
    hasher.update(b"\0");
    hasher.update(source_id.as_bytes());
    hasher.update(b"\0");
    hasher.update(fingerprint.as_bytes());
    hex_hash(&hasher.finalize())
}

fn hex_hash(bytes: &[u8]) -> String {
    let mut value = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        value.push_str(&format!("{byte:02x}"));
    }
    value
}

fn truncate_chars(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

fn contains_control_characters(value: &str) -> bool {
    value.chars().any(|character| {
        let code_point = character as u32;
        code_point < 32
    })
}
