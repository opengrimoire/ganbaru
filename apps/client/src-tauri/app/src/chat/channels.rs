//! Organizational project channels.

use chrono::{DateTime, SecondsFormat, Utc};
use ganbaru_chat::derived_keys::{conversation_cursor_key, membership_key};
use ganbaru_chat::ids::{creator_bound_id, derived_creator_id, new_creator_id};
use ganbaru_chat::local_participant::{local_participant_id, local_participant_sql};
/// The local participant id of test vaults.
#[cfg(test)]
const LOCAL_PARTICIPANT_ID: &str = ganbaru_db::test_support::TEST_LOCAL_PARTICIPANT_ID;
use ganbaru_chat::project_defaults;
use ganbaru_chat_contracts::models::{
    ChatChannelAudience, ChatChannelId, ChatChannelRead, ChatConversationId,
    ChatConversationMembershipRead, ChatError, ChatErrorCode, ChatResult, ChatWorkAssignmentState,
    UtcTimestamp,
};
use ganbaru_sync::manifest::scopes::Capability;
use ganbaru_sync::manifest::vault::chat::{CHANNELS_TABLE, CONVERSATIONS_TABLE};
use icu_normalizer::ComposingNormalizerBorrowed;
use icu_properties::CodePointMapData;
use icu_properties::props::{GeneralCategory, GeneralCategoryGroup};
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, Row, SqlitePool};
use std::time::SystemTime;

use super::space_guard::{self, guard_device_id};
use super::sync::RevocationWake;

const MAX_CHANNEL_NAME_CHARS: usize = 80;
const MAX_CHANNEL_TOPIC_CHARS: usize = 250;
/// Error detail reason of a channel name another channel of the project holds, which the client
/// shows as a localized explanation.
const CHANNEL_NAME_TAKEN_REASON: &str = "channel_name_taken";
/// Error detail reason of deleting a channel that roots a shared space of its own.
const CHANNEL_SHARED_REASON: &str = "channel_shared";
const MAX_CHANNEL_RESULTS: u32 = 500;
/// Tasks and pages, each, that one `#` query returns.
const MAX_REFERENCE_ITEM_RESULTS: i64 = 20;
/// Characters of a `#` query that the search matches.
const MAX_REFERENCE_QUERY_CHARS: usize = 200;

/// Days a failed assignment keeps asking for attention after it settled. Failures have no
/// review outcome, so they age out instead; Retry and a successor end them sooner, and the
/// reply thread keeps the failure in its history.
pub(crate) const REVIEW_QUEUE_FAILURE_WINDOW_DAYS: i64 = 7;

/// States of an assignment that waits for the person, in attention priority order.
pub(crate) const PERSON_ATTENTION_STATES_SQL: &str =
    "'waiting_for_answer', 'waiting_for_approval', 'ready_for_review', 'failed'";

/// Whether the assignment aliased `assignment` still asks for attention: no later assignment
/// continues it, and a failure settled at or after the failure window start, the one bound
/// parameter, unless it is delegated work whose parent is still open, since that parent
/// receives the failure as its outcome and decides what follows.
pub(crate) const ASSIGNMENT_ATTENTION_PREDICATE_SQL: &str = "NOT EXISTS (
        SELECT 1 FROM chat_work_assignments successor
        WHERE successor.previous_assignment_id = assignment.id
    )
    AND (
        assignment.state <> 'failed'
        OR (
            coalesce(assignment.settled_at, assignment.updated_at) >= ?
            AND NOT EXISTS (
                SELECT 1 FROM chat_work_assignments parent
                WHERE parent.id = assignment.parent_assignment_id
                  AND parent.state IN (
                      'queued', 'working', 'waiting_for_answer', 'waiting_for_approval'
                  )
            )
        )
    )";

/// Attention priority of the assignment aliased `assignment`: answer, approval, review,
/// failure, working, then queued.
pub(crate) const ASSIGNMENT_ATTENTION_PRIORITY_SQL: &str = "CASE assignment.state
        WHEN 'waiting_for_answer' THEN 1
        WHEN 'waiting_for_approval' THEN 2
        WHEN 'ready_for_review' THEN 3
        WHEN 'failed' THEN 4
        WHEN 'working' THEN 5
        ELSE 6
    END";

/// States of an assignment that a channel row marks with its attention state. Failures are not
/// among them: a channel marks a failure only until it is seen, through `unseen_failure`.
const CHANNEL_ATTENTION_STATES_SQL: &str =
    "'queued', 'working', 'waiting_for_answer', 'waiting_for_approval', 'ready_for_review'";

/// Whether the reply thread aliased `thread` ends in a failure the local person has not read in
/// that thread: its current assignment failed, nothing continues it, delegated work's open parent
/// is not deciding what follows, and the failure message, aliased `failure_item`, lies after the
/// thread's read cursor. `seen_elsewhere` adds further conditions on `failure_item`, starting
/// with `AND`, or is empty.
pub(crate) fn unseen_thread_failure_sql(local_sql: &str, seen_elsewhere: &str) -> String {
    format!(
        "EXISTS (
            SELECT 1 FROM chat_work_assignments assignment
            JOIN chat_work_semantic_updates failure
              ON failure.assignment_id = assignment.id AND failure.update_kind = 'failure'
            JOIN chat_conversation_items failure_item ON failure_item.id = failure.item_id
            WHERE assignment.reply_thread_id = thread.id
              AND assignment.state = 'failed'
              AND NOT EXISTS (
                  SELECT 1 FROM chat_work_assignments successor
                  WHERE successor.previous_assignment_id = assignment.id
              )
              AND NOT EXISTS (
                  SELECT 1 FROM chat_work_assignments parent
                  WHERE parent.id = assignment.parent_assignment_id
                    AND parent.state IN (
                        'queued', 'working', 'waiting_for_answer', 'waiting_for_approval'
                    )
              )
              AND NOT EXISTS (
                  SELECT 1 FROM chat_reply_thread_read_cursors thread_cursor
                  WHERE thread_cursor.reply_thread_id = thread.id
                    AND thread_cursor.participant_id = {local_sql}
                    AND (thread_cursor.last_read_order_key, thread_cursor.last_read_item_id)
                        >= (failure_item.order_key, failure_item.id)
              )
              {seen_elsewhere}
        )"
    )
}

/// The time the local person last opened the conversation aliased `channel`, or an empty string
/// when they never did. Opening a channel stamps its read cursor even when no top-level message
/// arrived, so replies and failures posted before then count as seen.
fn channel_seen_at_sql(local_sql: &str) -> String {
    format!(
        "coalesce((
            SELECT seen.updated_at FROM chat_conversation_read_cursors seen
            WHERE seen.conversation_id = channel.conversation_id
              AND seen.participant_id = {local_sql}
        ), '')"
    )
}

/// The earliest settle time at which a failure still asks for attention at `now`, in the stored
/// timestamp format so it compares as text.
pub(crate) fn failure_window_start(now: DateTime<Utc>) -> String {
    (now - chrono::Duration::days(REVIEW_QUEUE_FAILURE_WINDOW_DAYS))
        .to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// The failure window start at the current time.
pub(crate) fn current_failure_window_start() -> String {
    failure_window_start(DateTime::<Utc>::from(SystemTime::now()))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateChatChannelCommand {
    pub id: ChatChannelId,
    pub project_id: String,
    pub name: String,
    #[serde(default)]
    pub topic: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateChatChannelDetailsCommand {
    pub channel_id: ChatChannelId,
    pub name: String,
    #[serde(default)]
    pub topic: String,
    pub expected_revision: u64,
}

#[tauri::command]
pub async fn chat_list_channels(
    app: tauri::AppHandle,
    db_url: String,
    project_id: String,
    archived: bool,
) -> ChatResult<Vec<ChatChannelRead>> {
    validate_project_id(&project_id)?;
    let pool = chat_pool(app, db_url).await?;
    ensure_chat_defaults(&pool, ChatDefaultsScope::Project(&project_id)).await?;
    read_channels(&pool, Some(&project_id), archived).await
}

#[tauri::command]
pub async fn chat_list_navigation_channels(
    app: tauri::AppHandle,
    db_url: String,
) -> ChatResult<Vec<ChatChannelRead>> {
    let pool = chat_pool(app, db_url).await?;
    ensure_chat_defaults(&pool, ChatDefaultsScope::AllProjects).await?;
    read_channels(&pool, None, false).await
}

/// One task or Notes page a `#` link can name, with its current title.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatReferenceItem {
    pub id: String,
    pub title: String,
}

/// The tasks and Notes pages of one project whose titles match a `#` query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatReferenceItems {
    pub tasks: Vec<ChatReferenceItem>,
    pub pages: Vec<ChatReferenceItem>,
}

/// Lists the open tasks and Notes pages of a project that a message may link with `#`.
#[tauri::command]
pub async fn chat_search_reference_items(
    app: tauri::AppHandle,
    db_url: String,
    project_id: String,
    query: String,
) -> ChatResult<ChatReferenceItems> {
    validate_project_id(&project_id)?;
    let query = query
        .trim()
        .chars()
        .take(MAX_REFERENCE_QUERY_CHARS)
        .collect::<String>();
    search_reference_items(&chat_pool(app, db_url).await?, &project_id, &query).await
}

/// Reads the titled, open tasks and pages of `project_id` whose titles contain `query`, ignoring
/// case, most recently changed first.
pub(crate) async fn search_reference_items(
    pool: &SqlitePool,
    project_id: &str,
    query: &str,
) -> ChatResult<ChatReferenceItems> {
    let tasks = read_reference_items(
        pool,
        "SELECT id, title FROM project_tasks
         WHERE project_id = ? AND archived_at IS NULL AND instr(lower(title), lower(?)) > 0
         ORDER BY updated_at DESC, id LIMIT ?",
        project_id,
        query,
    )
    .await?;
    let pages = read_reference_items(
        pool,
        "SELECT id, title FROM notes_pages
         WHERE project_id = ? AND in_trash = 0 AND archived = 0 AND trim(title) <> ''
           AND instr(lower(title), lower(?)) > 0
         ORDER BY last_edited_time DESC, id LIMIT ?",
        project_id,
        query,
    )
    .await?;
    Ok(ChatReferenceItems { tasks, pages })
}

async fn read_reference_items(
    pool: &SqlitePool,
    sql: &'static str,
    project_id: &str,
    query: &str,
) -> ChatResult<Vec<ChatReferenceItem>> {
    let rows = sqlx::query(sql)
        .bind(project_id)
        .bind(query)
        .bind(MAX_REFERENCE_ITEM_RESULTS)
        .fetch_all(pool)
        .await
        .map_err(persistence_error)?;
    rows.into_iter()
        .map(|row| {
            Ok(ChatReferenceItem {
                id: row.try_get("id").map_err(persistence_error)?,
                title: row.try_get("title").map_err(persistence_error)?,
            })
        })
        .collect()
}

#[tauri::command]
pub async fn chat_read_channel(
    app: tauri::AppHandle,
    db_url: String,
    channel_id: ChatChannelId,
) -> ChatResult<ChatChannelRead> {
    read_channel(&chat_pool(app, db_url).await?, &channel_id).await
}

/// Returns the id of the participant that is the local person, which every device derives from
/// the same person key.
#[tauri::command]
pub async fn chat_read_local_participant_id(
    app: tauri::AppHandle,
    db_url: String,
) -> ChatResult<String> {
    local_participant_id(&chat_pool(app, db_url).await?).await
}

#[tauri::command]
pub async fn chat_create_channel(
    app: tauri::AppHandle,
    db_url: String,
    request: CreateChatChannelCommand,
) -> ChatResult<ChatChannelRead> {
    validate_project_id(&request.project_id)?;
    let device_id = guard_device_id(&app)?;
    let pool = chat_pool(app, db_url).await?;
    space_guard::require_project_capability(
        &pool,
        &device_id,
        &request.project_id,
        Capability::ManageChannels,
    )
    .await?;
    let (name, topic) =
        new_channel_details(&pool, &request.project_id, &request.name, &request.topic).await?;
    let local_id = local_participant_id(&pool).await?;
    let rows = NewConversationRows::channel(&local_id, &request.project_id, &request.id)?;
    let channel_id = rows.channel_id()?;
    let mut transaction = pool.begin().await.map_err(persistence_error)?;
    insert_conversation_rows(&mut transaction, &rows, Some((&name, &topic))).await?;
    transaction.commit().await.map_err(persistence_error)?;
    read_channel(&pool, &channel_id).await
}

/// The ids of a new channel's or direct conversation's rows. A channel and its conversation take
/// ids that commit to their creator, since either may root a space of its own and a shared space
/// accepts the create of such a root only from its creator.
pub(crate) struct NewConversationRows {
    /// The creator's participant id, which is their person id.
    pub(crate) local_id: String,
    /// The project the rows belong to.
    pub(crate) project_id: String,
    /// The channel, `None` for a direct conversation.
    pub(crate) channel_id: Option<String>,
    /// The conversation.
    pub(crate) conversation_id: String,
}

impl NewConversationRows {
    /// The rows of a channel whose client proposed `requested` as its id: the stored id is
    /// creator-bound with the unique part of `requested`, and the conversation id is random.
    pub(crate) fn channel(
        local_id: &str,
        project_id: &str,
        requested: &ChatChannelId,
    ) -> ChatResult<Self> {
        Ok(Self {
            local_id: local_id.to_string(),
            project_id: project_id.to_string(),
            channel_id: Some(creator_bound_id(
                CHANNEL_ID_PREFIX,
                local_id,
                requested.as_str(),
            )?),
            conversation_id: new_creator_id(CONVERSATION_ID_PREFIX, local_id)?,
        })
    }

    /// The rows of a new direct conversation the creator starts in `project_id`. The id is
    /// random, so the parent log's clear record of the child root never names the other person.
    #[cfg(desktop)]
    pub(crate) fn direct(local_id: &str, project_id: &str) -> ChatResult<Self> {
        Ok(Self {
            local_id: local_id.to_string(),
            project_id: project_id.to_string(),
            channel_id: None,
            conversation_id: new_creator_id(CONVERSATION_ID_PREFIX, local_id)?,
        })
    }

    /// The rows a private conversation start founds, a channel when `channel` holds and a
    /// direct conversation otherwise. Their ids derive from the start id `start_id` and commit
    /// to the creator, so every desktop of the person that acts on the start founds the same
    /// root, which the project's authorization log binds at most once. The start id is random,
    /// so the ids name nobody else.
    pub(crate) fn for_start(
        local_id: &str,
        project_id: &str,
        start_id: &str,
        channel: bool,
    ) -> ChatResult<Self> {
        let derived = |prefix: &str, part: &str| {
            derived_creator_id(prefix, local_id, &[START_ID_PART, start_id, part])
        };
        Ok(Self {
            local_id: local_id.to_string(),
            project_id: project_id.to_string(),
            channel_id: if channel {
                Some(derived(CHANNEL_ID_PREFIX, CHANNEL_ID_PREFIX)?)
            } else {
                None
            },
            conversation_id: derived(CONVERSATION_ID_PREFIX, CONVERSATION_ID_PREFIX)?,
        })
    }

    /// The channel id, checked.
    pub(crate) fn channel_id(&self) -> ChatResult<ChatChannelId> {
        let id = self.channel_id.clone().ok_or_else(|| {
            ChatError::validation("channelId", "A direct conversation has no channel")
        })?;
        ChatChannelId::new(id).map_err(identifier_error)
    }
}

/// The prefix of channel ids.
const CHANNEL_ID_PREFIX: &str = "channel";

/// The prefix of conversation ids.
const CONVERSATION_ID_PREFIX: &str = "conversation";

/// The first derivation part of the ids a private conversation start founds.
const START_ID_PART: &str = "private-start";

/// Inserts `rows` in `transaction`: the conversation, the channel with `details` (its name and
/// topic, already normalized) when the rows name one, and the creator's owner membership.
pub(crate) async fn insert_conversation_rows(
    transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    rows: &NewConversationRows,
    details: Option<(&str, &str)>,
) -> ChatResult<()> {
    let now = now_timestamp()?;
    let kind = if rows.channel_id.is_some() {
        "channel"
    } else {
        "direct_message"
    };
    sqlx::query(
        "INSERT INTO chat_conversations
            (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&rows.conversation_id)
    .bind(&rows.project_id)
    .bind(kind)
    .bind(now.as_str())
    .bind(now.as_str())
    .bind(now.as_str())
    .execute(&mut **transaction)
    .await
    .map_err(persistence_error)?;
    if let Some(channel_id) = &rows.channel_id {
        let (name, topic) = details
            .ok_or_else(|| ChatError::validation("name", "A channel needs its name and topic"))?;
        sqlx::query(
            "INSERT INTO chat_channels
                (id, project_id, conversation_id, name, topic, is_default, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, 0, ?, ?)",
        )
        .bind(channel_id)
        .bind(&rows.project_id)
        .bind(&rows.conversation_id)
        .bind(name)
        .bind(topic)
        .bind(now.as_str())
        .bind(now.as_str())
        .execute(&mut **transaction)
        .await
        .map_err(persistence_error)?;
    }
    sqlx::query(
        "INSERT INTO chat_conversation_memberships
            (conversation_id, participant_id, sync_key, membership_role, created_at, updated_at)
         VALUES (?, ?, ?, 'owner', ?, ?)",
    )
    .bind(&rows.conversation_id)
    .bind(&rows.local_id)
    .bind(sync_key(membership_key(
        &rows.conversation_id,
        &rows.local_id,
    ))?)
    .bind(now.as_str())
    .bind(now.as_str())
    .execute(&mut **transaction)
    .await
    .map_err(persistence_error)?;
    Ok(())
}

/// The normalized name and topic of a new channel of `project_id`, refused when the name is
/// taken in the project or the project is not active.
pub(crate) async fn new_channel_details(
    pool: &SqlitePool,
    project_id: &str,
    name: &str,
    topic: &str,
) -> ChatResult<(String, String)> {
    validate_project_id(project_id)?;
    let name = normalized_channel_name(name)?;
    let topic = normalized_topic(topic)?;
    require_unique_name(pool, project_id, &name, None).await?;
    require_active_project(pool, project_id).await?;
    Ok((name, topic))
}

#[tauri::command]
pub async fn chat_update_channel_details(
    app: tauri::AppHandle,
    db_url: String,
    request: UpdateChatChannelDetailsCommand,
) -> ChatResult<ChatChannelRead> {
    let device_id = guard_device_id(&app)?;
    let pool = chat_pool(app, db_url).await?;
    space_guard::require_channel_capability(
        &pool,
        &device_id,
        request.channel_id.as_str(),
        Capability::ManageChannels,
    )
    .await?;
    let current = read_channel(&pool, &request.channel_id).await?;
    let name = normalized_channel_name(&request.name)?;
    if current.is_default && name != "general" {
        return Err(ChatError::validation(
            "name",
            "The general channel name is fixed",
        ));
    }
    require_unique_name(&pool, &current.project_id, &name, Some(&request.channel_id)).await?;
    let topic = normalized_topic(&request.topic)?;
    let now = now_timestamp()?;
    let updated = sqlx::query(
        "UPDATE chat_channels
         SET name = ?, topic = ?, revision = revision + 1, updated_at = ?
         WHERE id = ? AND revision = ?",
    )
    .bind(name)
    .bind(topic)
    .bind(now.as_str())
    .bind(request.channel_id.as_str())
    .bind(i64_value(request.expected_revision)?)
    .execute(&pool)
    .await
    .map_err(persistence_error)?;
    require_updated(&pool, &request.channel_id, updated.rows_affected()).await?;
    read_channel(&pool, &request.channel_id).await
}

#[tauri::command]
pub async fn chat_archive_channel(
    app: tauri::AppHandle,
    db_url: String,
    channel_id: ChatChannelId,
    expected_revision: u64,
) -> ChatResult<ChatChannelRead> {
    set_channel_archived(app, db_url, channel_id, expected_revision, true).await
}

#[tauri::command]
pub async fn chat_restore_channel(
    app: tauri::AppHandle,
    db_url: String,
    channel_id: ChatChannelId,
    expected_revision: u64,
) -> ChatResult<ChatChannelRead> {
    set_channel_archived(app, db_url, channel_id, expected_revision, false).await
}

/// Deletes an archived channel with everything posted in it.
#[tauri::command]
pub async fn chat_delete_channel(
    app: tauri::AppHandle,
    db_url: String,
    channel_id: ChatChannelId,
    expected_revision: u64,
) -> ChatResult<()> {
    let device_id = guard_device_id(&app)?;
    let pool = chat_pool(app.clone(), db_url).await?;
    space_guard::require_channel_capability(
        &pool,
        &device_id,
        channel_id.as_str(),
        Capability::ManageChannels,
    )
    .await?;
    delete_channel_and_wake(&pool, &channel_id, expected_revision, &app).await
}

/// Deletes the conversation of archived channel `?1` at revision `?2` when both live in one
/// space. `?3` and `?4` are the sync table ids of channels and conversations.
const DELETE_CHANNEL_WITH_CONVERSATION_SQL: &str = "DELETE FROM chat_conversations
     WHERE id = (
         SELECT channel.conversation_id FROM chat_channels AS channel
         WHERE channel.id = ?1 AND channel.revision = ?2 AND channel.archived_at IS NOT NULL
           AND (SELECT space_id FROM sync_rows WHERE table_id = ?3 AND row_key = channel.id)
            IS (SELECT space_id FROM sync_rows
                WHERE table_id = ?4 AND row_key = channel.conversation_id)
     )";

/// Deletes archived channel `?1` at revision `?2` alone when its conversation lives in another
/// space, with the parameters of [`DELETE_CHANNEL_WITH_CONVERSATION_SQL`].
const DELETE_CHANNEL_OF_OTHER_CONVERSATION_SQL: &str = "DELETE FROM chat_channels
     WHERE id = ?1 AND revision = ?2 AND archived_at IS NOT NULL
       AND (SELECT space_id FROM sync_rows WHERE table_id = ?3 AND row_key = chat_channels.id)
        IS NOT (SELECT space_id FROM sync_rows
                WHERE table_id = ?4 AND row_key = chat_channels.conversation_id)";

/// Deletes an archived channel's conversation, whose cascade takes the channel, its messages, and
/// its runs, then wakes the revocation drain, which stops those runs and removes what they leave
/// on this device.
///
/// A synced channel can name a conversation of another space. Deleting it then removes only the
/// channel. Two rows without a recorded space yet count as one space.
///
/// The default channel stays, because its id derives from the project and a deleted id is never
/// used again, so the project could not have one afterwards. A channel shared on its own stays
/// too: it is the root its space is bound to.
async fn delete_channel_and_wake(
    pool: &SqlitePool,
    channel_id: &ChatChannelId,
    expected_revision: u64,
    wake: &impl RevocationWake,
) -> ChatResult<()> {
    let current = read_channel(pool, channel_id).await?;
    if current.is_default {
        return Err(ChatError::new(
            ChatErrorCode::Conflict,
            "The default channel cannot be deleted",
            false,
        ));
    }
    let shared: bool = sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM sync_scopes WHERE scope_kind = 'chat_channel' AND root_key = ?1
            UNION ALL
            SELECT 1 FROM sync_held_roots WHERE scope_kind = 'chat_channel' AND root_key = ?1
         )",
    )
    .bind(channel_id.as_str())
    .fetch_one(pool)
    .await
    .map_err(persistence_error)?;
    if shared {
        let mut error = ChatError::new(
            ChatErrorCode::Conflict,
            "A channel shared on its own cannot be deleted",
            false,
        );
        error.details = Some(Box::new(
            serde_json::json!({ "reason": CHANNEL_SHARED_REASON }),
        ));
        return Err(error);
    }
    let revision = i64_value(expected_revision)?;
    let mut deleted = 0;
    for statement in [
        DELETE_CHANNEL_WITH_CONVERSATION_SQL,
        DELETE_CHANNEL_OF_OTHER_CONVERSATION_SQL,
    ] {
        deleted = sqlx::query(statement)
            .bind(channel_id.as_str())
            .bind(revision)
            .bind(i64::from(CHANNELS_TABLE.0))
            .bind(i64::from(CONVERSATIONS_TABLE.0))
            .execute(pool)
            .await
            .map_err(persistence_error)?
            .rows_affected();
        if deleted > 0 {
            break;
        }
    }
    if deleted != 1 {
        return Err(ChatError::new(
            ChatErrorCode::StaleRevision,
            "The channel changed before it was deleted",
            true,
        ));
    }
    wake.wake_revocation_drain();
    Ok(())
}

#[tauri::command]
pub async fn chat_set_channel_read(
    app: tauri::AppHandle,
    db_url: String,
    channel_id: ChatChannelId,
    read: bool,
) -> ChatResult<ChatChannelRead> {
    let pool = chat_pool(app, db_url).await?;
    let channel = read_channel(&pool, &channel_id).await?;
    let local_id = local_participant_id(&pool).await?;
    let now = now_timestamp()?;
    if read {
        mark_conversation_read(&pool, &channel.conversation_id, &local_id, &now).await?;
    } else {
        mark_conversation_unread(&pool, &channel.conversation_id, &local_id, &now).await?;
    }
    read_channel(&pool, &channel_id).await
}

/// Advances a participant's read cursor of a conversation to its last root item and stamps it
/// with `now`, the time the conversation was last seen.
///
/// The cursor never moves backward, because sync merges read cursors as a maximum. The row is
/// rewritten only when the position grows or a reply arrived after the last stamp, so opening a
/// quiet channel writes nothing.
pub(crate) async fn mark_conversation_read(
    pool: &SqlitePool,
    conversation_id: &ChatConversationId,
    participant_id: &str,
    now: &UtcTimestamp,
) -> ChatResult<()> {
    let last = sqlx::query_as::<_, (String, String)>(
        "SELECT order_key, id FROM chat_conversation_items
         WHERE conversation_id = ? AND reply_thread_id IS NULL
         ORDER BY order_key DESC, id DESC LIMIT 1",
    )
    .bind(conversation_id.as_str())
    .fetch_optional(pool)
    .await
    .map_err(persistence_error)?;
    let Some((order_key, item_id)) = last else {
        return Ok(());
    };
    sqlx::query(
        "INSERT INTO chat_conversation_read_cursors
            (conversation_id, participant_id, sync_key, last_read_order_key,
             last_read_item_id, updated_at)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT(conversation_id, participant_id) DO UPDATE SET
            last_read_order_key = CASE
                WHEN (excluded.last_read_order_key, excluded.last_read_item_id)
                    > (last_read_order_key, last_read_item_id)
                THEN excluded.last_read_order_key ELSE last_read_order_key END,
            last_read_item_id = CASE
                WHEN (excluded.last_read_order_key, excluded.last_read_item_id)
                    > (last_read_order_key, last_read_item_id)
                THEN excluded.last_read_item_id ELSE last_read_item_id END,
            updated_at = max(updated_at, excluded.updated_at)
         WHERE (excluded.last_read_order_key, excluded.last_read_item_id)
             > (last_read_order_key, last_read_item_id)
            OR EXISTS (
                SELECT 1 FROM chat_conversation_items reply
                WHERE reply.conversation_id = excluded.conversation_id
                  AND reply.reply_thread_id IS NOT NULL
                  AND reply.created_at > chat_conversation_read_cursors.updated_at
            )",
    )
    .bind(conversation_id.as_str())
    .bind(participant_id)
    .bind(sync_key(conversation_cursor_key(
        conversation_id.as_str(),
        participant_id,
    ))?)
    .bind(order_key)
    .bind(item_id)
    .bind(now.as_str())
    .execute(pool)
    .await
    .map_err(persistence_error)?;
    Ok(())
}

/// Counts the root messages of conversation `conversation_id` that another author posted past
/// the read cursor of `participant_id`, the same count a channel row carries.
pub(crate) async fn conversation_unread_count(
    pool: &SqlitePool,
    conversation_id: &str,
    participant_id: &str,
) -> ChatResult<u32> {
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM chat_conversation_items item
         JOIN chat_communication_messages message ON message.item_id = item.id
         WHERE item.conversation_id = ?1
           AND item.reply_thread_id IS NULL
           AND item.item_kind = 'message'
           AND message.deleted_at IS NULL
           AND message.author_participant_id IS NOT ?2
           AND NOT EXISTS (
                SELECT 1 FROM chat_conversation_read_cursors cursor
                WHERE cursor.conversation_id = item.conversation_id
                  AND cursor.participant_id = ?2
                  AND (cursor.last_read_order_key, cursor.last_read_item_id)
                      >= (item.order_key, item.id)
           )",
    )
    .bind(conversation_id)
    .bind(participant_id)
    .fetch_one(pool)
    .await
    .map_err(persistence_error)?;
    Ok(u32::try_from(count).unwrap_or(u32::MAX))
}

/// Resets a participant's read cursor of a conversation to nothing read.
///
/// This is the one write that moves a cursor backward. Sync merges read cursors as a maximum,
/// so a device that has read further keeps its position, and a later read on any device
/// replaces the reset.
async fn mark_conversation_unread(
    pool: &SqlitePool,
    conversation_id: &ChatConversationId,
    participant_id: &str,
    now: &UtcTimestamp,
) -> ChatResult<()> {
    sqlx::query(
        "INSERT INTO chat_conversation_read_cursors
            (conversation_id, participant_id, sync_key, last_read_order_key,
             last_read_item_id, updated_at)
         VALUES (?, ?, ?, '', '', ?)
         ON CONFLICT(conversation_id, participant_id) DO UPDATE SET
            last_read_order_key = '',
            last_read_item_id = '',
            updated_at = excluded.updated_at",
    )
    .bind(conversation_id.as_str())
    .bind(participant_id)
    .bind(sync_key(conversation_cursor_key(
        conversation_id.as_str(),
        participant_id,
    ))?)
    .bind(now.as_str())
    .execute(pool)
    .await
    .map_err(persistence_error)?;
    Ok(())
}

pub(crate) async fn read_channel(
    pool: &SqlitePool,
    channel_id: &ChatChannelId,
) -> ChatResult<ChatChannelRead> {
    let local_sql = local_participant_sql(&local_participant_id(pool).await?)?;
    let row = sqlx::query(AssertSqlSafe(channel_read_query(
        &local_sql,
        "channel.id = ?",
        None,
    )))
    .bind(current_failure_window_start())
    .bind(channel_id.as_str())
    .fetch_optional(pool)
    .await
    .map_err(persistence_error)?;
    channels_from_rows(pool, row.as_slice())
        .await?
        .pop()
        .ok_or_else(|| ChatError::new(ChatErrorCode::NotFound, "Chat channel was not found", true))
}

/// Lists channels as `chat_list_channels` and `chat_list_navigation_channels` do, for the query
/// plan guard.
#[cfg(test)]
pub(crate) async fn read_channels_for_plan_guard(
    pool: &SqlitePool,
    project_id: Option<&str>,
) -> ChatResult<Vec<ChatChannelRead>> {
    read_channels(pool, project_id, false).await
}

async fn read_channels(
    pool: &SqlitePool,
    project_id: Option<&str>,
    archived: bool,
) -> ChatResult<Vec<ChatChannelRead>> {
    let archive_clause = if archived {
        "channel.archived_at IS NOT NULL"
    } else {
        "channel.archived_at IS NULL"
    };
    let project_clause = if project_id.is_some() {
        " AND channel.project_id = ?"
    } else {
        " AND EXISTS (
            SELECT 1 FROM projects project
            WHERE project.id = channel.project_id AND project.status != 'archived'
          )"
    };
    let local_sql = local_participant_sql(&local_participant_id(pool).await?)?;
    let query = channel_read_query(
        &local_sql,
        &format!("{archive_clause}{project_clause}"),
        Some("channel.is_default DESC, channel.name COLLATE NOCASE, channel.id LIMIT ?"),
    );
    let mut prepared =
        sqlx::query(AssertSqlSafe(query.as_str())).bind(current_failure_window_start());
    if let Some(project_id) = project_id {
        prepared = prepared.bind(project_id);
    }
    let rows = prepared
        .bind(i64::from(MAX_CHANNEL_RESULTS))
        .fetch_all(pool)
        .await
        .map_err(persistence_error)?;
    channels_from_rows(pool, &rows).await
}

/// Who reads `channel`: held while its root waits on this device for its private space,
/// private once it roots a restricted child of a shared space, and the project otherwise. An
/// earlier share adopted as an inheriting child is read by the project.
const CHANNEL_AUDIENCE_SQL: &str = "CASE
    WHEN EXISTS (
        SELECT 1 FROM sync_held_roots held
        WHERE held.scope_kind = 'chat_channel' AND held.root_key = channel.id
    ) THEN 'held'
    WHEN EXISTS (
        SELECT 1 FROM sync_scopes scope
        JOIN sync_spaces space ON space.space_id = scope.space_id
        JOIN sync_spaces parent ON parent.space_id = space.parent_space_id
        WHERE scope.scope_kind = 'chat_channel' AND scope.root_key = channel.id
          AND space.membership = 'explicit' AND parent.kind = 'shared'
    ) THEN 'private'
    ELSE 'project'
END";

/// Whether the person `local_sql` wrote the root of the reply thread aliased `thread` or a reply
/// in it. The two halves are separate lookups, because one condition over both reads every
/// message of the vault for each reply it tests.
fn took_part_in_thread_sql(local_sql: &str) -> String {
    format!(
        "(EXISTS (
                    SELECT 1 FROM chat_communication_messages own_root
                    WHERE own_root.item_id = thread.root_item_id
                      AND own_root.author_participant_id = {local_sql}
               ) OR EXISTS (
                    SELECT 1 FROM chat_conversation_items own
                    JOIN chat_communication_messages own_reply ON own_reply.item_id = own.id
                    WHERE own.reply_thread_id = thread.id
                      AND own_reply.author_participant_id = {local_sql}
               ))"
    )
}

fn channel_read_query(local_sql: &str, predicate: &str, order: Option<&str>) -> String {
    let seen_at = channel_seen_at_sql(local_sql);
    let took_part = took_part_in_thread_sql(local_sql);
    let unseen_failure = unseen_thread_failure_sql(
        local_sql,
        &format!("AND failure_item.created_at > {seen_at}"),
    );
    format!(
        "{}
         SELECT
            channel.id,
            channel.conversation_id,
            channel.project_id,
            channel.name,
            channel.topic,
            channel.is_default,
            channel.revision,
            channel.archived_at,
            channel.created_at,
            channel.updated_at,
            conversation.last_activity_at,
            (SELECT count(*) FROM chat_conversation_items item
             WHERE item.conversation_id = channel.conversation_id
               AND item.reply_thread_id IS NULL
               AND item.item_kind = 'message'
               AND NOT EXISTS (
                    SELECT 1 FROM chat_communication_messages message
                    WHERE message.item_id = item.id AND message.deleted_at IS NOT NULL
               )) AS message_count,
            (SELECT count(*) FROM chat_conversation_items item
             JOIN chat_communication_messages message ON message.item_id = item.id
             WHERE item.conversation_id = channel.conversation_id
               AND item.reply_thread_id IS NULL
               AND item.item_kind = 'message'
               AND message.deleted_at IS NULL
               AND message.author_participant_id IS NOT {local_sql}
               AND NOT EXISTS (
                    SELECT 1 FROM chat_conversation_read_cursors cursor
                    WHERE cursor.conversation_id = channel.conversation_id
                      AND cursor.participant_id = {local_sql}
                      AND (cursor.last_read_order_key, cursor.last_read_item_id)
                          >= (item.order_key, item.id)
               )) AS unread_count,
            (SELECT count(*) FROM chat_conversation_items item
             JOIN chat_communication_messages message ON message.item_id = item.id
             JOIN chat_reply_threads thread ON thread.id = item.reply_thread_id
             WHERE item.conversation_id = channel.conversation_id
               AND item.item_kind = 'message'
               AND message.deleted_at IS NULL
               AND message.author_participant_id IS NOT {local_sql}
               AND item.created_at > {seen_at}
               AND NOT EXISTS (
                    SELECT 1 FROM chat_reply_thread_read_cursors thread_cursor
                    WHERE thread_cursor.reply_thread_id = thread.id
                      AND thread_cursor.participant_id = {local_sql}
                      AND (thread_cursor.last_read_order_key, thread_cursor.last_read_item_id)
                          >= (item.order_key, item.id)
               )
               AND {took_part}) AS unread_reply_count,
            EXISTS (
                SELECT 1 FROM chat_reply_threads thread
                WHERE thread.conversation_id = channel.conversation_id
                  AND {unseen_failure}
            ) AS unseen_failure,
            (SELECT revision.normalized_markdown
             FROM chat_conversation_items item
             JOIN chat_communication_messages message ON message.item_id = item.id
             JOIN chat_communication_message_revisions revision
               ON revision.id = message.current_revision_id
             WHERE item.conversation_id = channel.conversation_id
               AND item.reply_thread_id IS NULL
               AND message.deleted_at IS NULL
             ORDER BY item.order_key DESC, item.id DESC LIMIT 1) AS latest_preview,
            attention.state AS attention_state,
            {CHANNEL_AUDIENCE_SQL} AS audience
         FROM chat_channels channel
         JOIN chat_conversations conversation ON conversation.id = channel.conversation_id
         LEFT JOIN open_assignment_attention attention
           ON attention.conversation_id = channel.conversation_id AND attention.attention_rank = 1
         WHERE {predicate}{}",
        open_assignment_attention_cte(),
        order
            .map(|value| format!(" ORDER BY {value}"))
            .unwrap_or_default(),
    )
}

/// The `open_assignment_attention` common table expression: every open assignment that still
/// asks for attention, ranked per conversation by priority, then newest update, then id, so
/// rank 1 is the channel's attention state. It binds the failure window start. The cross join starts
/// from the open assignments, which are few, instead of every reply thread.
fn open_assignment_attention_cte() -> String {
    format!(
        "WITH open_assignment_attention AS (
            SELECT conversation_id, state,
                   ROW_NUMBER() OVER (
                       PARTITION BY conversation_id
                       ORDER BY priority, updated_at DESC, id
                   ) AS attention_rank
            FROM (
                SELECT thread.conversation_id, assignment.state, assignment.updated_at,
                       assignment.id, {ASSIGNMENT_ATTENTION_PRIORITY_SQL} AS priority
                FROM chat_work_assignments assignment
                CROSS JOIN chat_reply_threads thread ON thread.id = assignment.reply_thread_id
                WHERE assignment.state IN ({CHANNEL_ATTENTION_STATES_SQL})
                  AND {ASSIGNMENT_ATTENTION_PREDICATE_SQL}
            )
         )"
    )
}

/// Reads the channels of `rows` in their order, with every channel's memberships read at once.
async fn channels_from_rows(
    pool: &SqlitePool,
    rows: &[sqlx::sqlite::SqliteRow],
) -> ChatResult<Vec<ChatChannelRead>> {
    let conversation_ids = rows
        .iter()
        .map(|row| row.try_get::<String, _>("conversation_id"))
        .collect::<Result<Vec<_>, _>>()
        .map_err(persistence_error)?;
    let mut memberships =
        super::organization::read_memberships_by_conversation(pool, &conversation_ids, false)
            .await?;
    rows.iter()
        .zip(&conversation_ids)
        .map(|(row, conversation_id)| {
            channel_from_row(row, memberships.remove(conversation_id).unwrap_or_default())
        })
        .collect()
}

fn channel_from_row(
    row: &sqlx::sqlite::SqliteRow,
    memberships: Vec<ChatConversationMembershipRead>,
) -> ChatResult<ChatChannelRead> {
    let conversation_id = ChatConversationId::new(
        row.try_get::<String, _>("conversation_id")
            .map_err(persistence_error)?,
    )
    .map_err(identifier_error)?;
    let attention_state = row
        .try_get::<Option<String>, _>("attention_state")
        .map_err(persistence_error)?
        .map(|value| parse_work_state(&value))
        .transpose()?;
    Ok(ChatChannelRead {
        id: ChatChannelId::new(row.try_get::<String, _>("id").map_err(persistence_error)?)
            .map_err(identifier_error)?,
        conversation_id,
        project_id: row.try_get("project_id").map_err(persistence_error)?,
        name: row.try_get("name").map_err(persistence_error)?,
        topic: row.try_get("topic").map_err(persistence_error)?,
        is_default: row
            .try_get::<i64, _>("is_default")
            .map_err(persistence_error)?
            != 0,
        memberships,
        message_count: u64_value(row.try_get("message_count").map_err(persistence_error)?)?,
        unread_count: u64_value(row.try_get("unread_count").map_err(persistence_error)?)?,
        unread_reply_count: u64_value(
            row.try_get("unread_reply_count")
                .map_err(persistence_error)?,
        )?,
        unseen_failure: row
            .try_get::<i64, _>("unseen_failure")
            .map_err(persistence_error)?
            != 0,
        latest_preview: row.try_get("latest_preview").map_err(persistence_error)?,
        last_activity_at: timestamp(row.try_get("last_activity_at").map_err(persistence_error)?)?,
        attention_state,
        revision: u64_value(row.try_get("revision").map_err(persistence_error)?)?,
        archived_at: optional_timestamp(row.try_get("archived_at").map_err(persistence_error)?)?,
        created_at: timestamp(row.try_get("created_at").map_err(persistence_error)?)?,
        updated_at: timestamp(row.try_get("updated_at").map_err(persistence_error)?)?,
        audience: parse_audience(
            &row.try_get::<String, _>("audience")
                .map_err(persistence_error)?,
        )?,
    })
}

fn parse_audience(value: &str) -> ChatResult<ChatChannelAudience> {
    match value {
        "project" => Ok(ChatChannelAudience::Project),
        "private" => Ok(ChatChannelAudience::Private),
        "held" => Ok(ChatChannelAudience::Held),
        _ => Err(ChatError::new(
            ChatErrorCode::Persistence,
            "A channel audience is unknown",
            false,
        )),
    }
}

async fn set_channel_archived(
    app: tauri::AppHandle,
    db_url: String,
    channel_id: ChatChannelId,
    expected_revision: u64,
    archived: bool,
) -> ChatResult<ChatChannelRead> {
    let device_id = guard_device_id(&app)?;
    let pool = chat_pool(app, db_url).await?;
    space_guard::require_channel_capability(
        &pool,
        &device_id,
        channel_id.as_str(),
        Capability::ManageChannels,
    )
    .await?;
    let current = read_channel(&pool, &channel_id).await?;
    let now = now_timestamp()?;
    let archived_at = archived.then(|| now.as_str());
    let mut transaction = pool.begin().await.map_err(persistence_error)?;
    let updated = sqlx::query(
        "UPDATE chat_channels
         SET archived_at = ?, revision = revision + 1, updated_at = ?
         WHERE id = ? AND revision = ?",
    )
    .bind(archived_at)
    .bind(now.as_str())
    .bind(channel_id.as_str())
    .bind(i64_value(expected_revision)?)
    .execute(&mut *transaction)
    .await
    .map_err(persistence_error)?;
    if updated.rows_affected() != 1 {
        return Err(ChatError::new(
            ChatErrorCode::StaleRevision,
            "The channel changed before the update",
            true,
        ));
    }
    sqlx::query(
        "UPDATE chat_conversations
         SET archived_at = ?, revision = revision + 1, updated_at = ?
         WHERE id = ?",
    )
    .bind(archived_at)
    .bind(now.as_str())
    .bind(current.conversation_id.as_str())
    .execute(&mut *transaction)
    .await
    .map_err(persistence_error)?;
    transaction.commit().await.map_err(persistence_error)?;
    read_channel(&pool, &channel_id).await
}

pub(crate) async fn require_active_project(pool: &SqlitePool, project_id: &str) -> ChatResult<()> {
    let status: Option<String> = sqlx::query_scalar("SELECT status FROM projects WHERE id = ?")
        .bind(project_id)
        .fetch_optional(pool)
        .await
        .map_err(persistence_error)?;
    match status.as_deref() {
        Some("archived") => Err(ChatError::new(
            ChatErrorCode::Conflict,
            "Restore the project before creating a channel",
            true,
        )),
        Some(_) => Ok(()),
        None => Err(ChatError::new(
            ChatErrorCode::NotFound,
            "The Chat project was not found",
            true,
        )),
    }
}

async fn require_unique_name(
    pool: &SqlitePool,
    project_id: &str,
    name: &str,
    except: Option<&ChatChannelId>,
) -> ChatResult<()> {
    let exists: i64 = sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM chat_channels
            WHERE project_id = ? AND name = ? COLLATE NOCASE
              AND (? IS NULL OR id != ?)
         )",
    )
    .bind(project_id)
    .bind(name)
    .bind(except.map(ChatChannelId::as_str))
    .bind(except.map(ChatChannelId::as_str))
    .fetch_one(pool)
    .await
    .map_err(persistence_error)?;
    if exists != 0 {
        let mut error = ChatError::validation(
            "name",
            "A channel with this name already exists in the project",
        );
        error.details = Some(Box::new(
            serde_json::json!({ "reason": CHANNEL_NAME_TAKEN_REASON }),
        ));
        return Err(error);
    }
    Ok(())
}

/// The name a channel stores for `value`: lowercase in NFC, made of letters, marks, numbers,
/// underscores, and dashes. Each run of whitespace, punctuation, or symbols (emoji included) and
/// the dashes around it becomes one dash; apostrophes, variation selectors, and invisible
/// characters are dropped; and no dash starts or ends the name. Agents read and write channel
/// names, so they hold no symbols. The client's name field applies the same rule as the person
/// types. Refuses a name that ends up empty or longer than 80 characters.
pub(crate) fn normalized_channel_name(value: &str) -> ChatResult<String> {
    let normalized = channel_name_text(value);
    if normalized.is_empty() || normalized.chars().count() > MAX_CHANNEL_NAME_CHARS {
        return Err(ChatError::validation(
            "name",
            "Channel name must contain 1 to 80 characters",
        ));
    }
    Ok(normalized)
}

/// What a channel name does with one character of the lowercase text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NameCharacter {
    /// A letter, mark, number, or underscore, which the name keeps.
    Kept,
    /// A dash, which stays as typed unless a separator joins its run.
    Dash,
    /// Whitespace, punctuation, or a symbol, which separates words.
    Separator,
    /// An apostrophe, variation selector, or invisible character, which the name drops.
    Dropped,
}

fn name_character(character: char) -> NameCharacter {
    if character == '-' {
        return NameCharacter::Dash;
    }
    if character == '_' {
        return NameCharacter::Kept;
    }
    if character.is_whitespace() {
        return NameCharacter::Separator;
    }
    if matches!(
        character,
        '\'' | '\u{2018}' | '\u{2019}' | '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}'
    ) {
        return NameCharacter::Dropped;
    }
    let category = CodePointMapData::<GeneralCategory>::new().get(character);
    let kept = [
        GeneralCategoryGroup::Letter,
        GeneralCategoryGroup::NonspacingMark,
        GeneralCategoryGroup::SpacingMark,
        GeneralCategoryGroup::Number,
    ];
    if kept.iter().any(|group| group.contains(category)) {
        NameCharacter::Kept
    } else if GeneralCategoryGroup::Other.contains(category) {
        NameCharacter::Dropped
    } else {
        NameCharacter::Separator
    }
}

/// `value` lowercased, in NFC, and reduced to the characters a channel name keeps, with each run
/// of separators and dashes between them written as one dash or as the dashes typed alone.
fn channel_name_text(value: &str) -> String {
    let lowered = value.to_lowercase();
    let composed = ComposingNormalizerBorrowed::new_nfc().normalize(&lowered);
    let mut name = String::with_capacity(composed.len());
    let mut dashes = String::new();
    let mut separated = false;
    for character in composed.chars() {
        match name_character(character) {
            NameCharacter::Kept => {
                if !name.is_empty() {
                    name.push_str(if separated { "-" } else { &dashes });
                }
                dashes.clear();
                separated = false;
                name.push(character);
            }
            NameCharacter::Dash => dashes.push('-'),
            NameCharacter::Separator => separated = true,
            NameCharacter::Dropped => {}
        }
    }
    name
}

fn normalized_topic(value: &str) -> ChatResult<String> {
    let normalized = value.trim().to_string();
    if normalized.chars().count() > MAX_CHANNEL_TOPIC_CHARS {
        return Err(ChatError::validation(
            "topic",
            "Channel topic cannot exceed 250 characters",
        ));
    }
    Ok(normalized)
}

/// Rejects a project id that is empty, too long, or holds control characters.
pub(crate) fn validate_project_id(value: &str) -> ChatResult<()> {
    if value.trim().is_empty() || value.len() > 1024 || value.chars().any(char::is_control) {
        return Err(ChatError::validation("projectId", "Project ID is invalid"));
    }
    Ok(())
}

async fn require_updated(
    pool: &SqlitePool,
    channel_id: &ChatChannelId,
    rows_affected: u64,
) -> ChatResult<()> {
    if rows_affected == 1 {
        return Ok(());
    }
    let exists: i64 = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM chat_channels WHERE id = ?)")
        .bind(channel_id.as_str())
        .fetch_one(pool)
        .await
        .map_err(persistence_error)?;
    Err(if exists == 0 {
        ChatError::new(ChatErrorCode::NotFound, "Chat channel was not found", true)
    } else {
        ChatError::new(
            ChatErrorCode::StaleRevision,
            "The channel changed before the update",
            true,
        )
    })
}

fn parse_work_state(value: &str) -> ChatResult<ChatWorkAssignmentState> {
    ChatWorkAssignmentState::parse(value).ok_or_else(|| {
        ChatError::new(
            ChatErrorCode::Persistence,
            "Stored assignment state is invalid",
            false,
        )
    })
}

pub(crate) use super::command_support::chat_pool;

pub(crate) use ganbaru_chat::project_defaults::ChatDefaultsScope;

/// Creates missing default channels and current-folder execution environments for `scope`.
///
/// Nearly every call finds nothing missing, so it reads first and takes the write lock only when
/// a project of `scope` lacks a default. A missing project or working folder leaves nothing to
/// create.
pub(crate) async fn ensure_chat_defaults(
    pool: &SqlitePool,
    scope: ChatDefaultsScope<'_>,
) -> ChatResult<()> {
    let mut connection = pool.acquire().await.map_err(persistence_error)?;
    let lacking = project_defaults::projects_lacking_chat_defaults(&mut connection, scope).await?;
    drop(connection);
    if lacking.is_empty() {
        return Ok(());
    }
    let now = now_timestamp()?;
    let mut transaction = pool.begin().await.map_err(persistence_error)?;
    let ensured = match scope {
        ChatDefaultsScope::Project(project_id) => {
            project_defaults::ensure_project_chat_defaults(&mut transaction, project_id, &now).await
        }
        ChatDefaultsScope::WorkingFolder(working_folder_id) => {
            project_defaults::ensure_working_folder_chat_defaults(
                &mut transaction,
                working_folder_id,
                &now,
            )
            .await
        }
        ChatDefaultsScope::AllProjects => {
            project_defaults::ensure_all_project_chat_defaults(&mut transaction, &now).await
        }
    };
    match ensured {
        Ok(()) => transaction.commit().await.map_err(persistence_error),
        Err(error) if error.code == ChatErrorCode::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

pub(crate) fn now_timestamp() -> ChatResult<UtcTimestamp> {
    timestamp(DateTime::<Utc>::from(SystemTime::now()).to_rfc3339_opts(SecondsFormat::Millis, true))
}

pub(crate) fn timestamp(value: String) -> ChatResult<UtcTimestamp> {
    UtcTimestamp::new(value).map_err(|_| {
        ChatError::new(
            ChatErrorCode::Persistence,
            "Stored Chat timestamp is invalid",
            false,
        )
    })
}

pub(crate) fn optional_timestamp(value: Option<String>) -> ChatResult<Option<UtcTimestamp>> {
    value.map(timestamp).transpose()
}

pub(crate) fn i64_value(value: u64) -> ChatResult<i64> {
    i64::try_from(value).map_err(|_| ChatError::validation("revision", "Revision is too large"))
}

pub(crate) fn u64_value(value: i64) -> ChatResult<u64> {
    u64::try_from(value).map_err(|_| {
        ChatError::new(
            ChatErrorCode::Persistence,
            "Stored Chat number is invalid",
            false,
        )
    })
}

/// Maps a failed `sync_key` derivation, which only an id outside the row key bounds causes.
pub(crate) fn sync_key(derived: Result<String, String>) -> ChatResult<String> {
    derived.map_err(|_| {
        ChatError::new(
            ChatErrorCode::Validation,
            "Chat identifiers are too long to save",
            false,
        )
    })
}

pub(crate) fn persistence_error(_error: sqlx::Error) -> ChatError {
    ChatError::new(
        ChatErrorCode::Persistence,
        "Chat data could not be saved or read",
        true,
    )
}

pub(crate) fn identifier_error(_error: String) -> ChatError {
    ChatError::new(
        ChatErrorCode::Persistence,
        "Stored Chat identifier is invalid",
        false,
    )
}

#[cfg(test)]
mod tests;
