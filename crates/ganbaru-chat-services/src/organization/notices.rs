//! Personal notices: the recent unread messages that name this device's person in a structured
//! mention, and the recent unread messages of their direct conversations. Notifications are drawn
//! from this read only, so a channel message that mentions someone else never notifies.
//!
//! Only messages in a shared space count. There the author is the one the signed log binds, since
//! the scope table in `ganbaru_sync::manifest::scopes` writes messages on behalf of their author,
//! so a message whose row claims another author, or that claims the reader to stay quiet, is
//! judged by who really wrote it. The personal space holds only this person's own writing and their local
//! agents, whose work already reaches them through the review queue. A person this vault blocks,
//! or their published agent, causes no notice anywhere, though their messages stay readable.

use crate::context::ChatStore;
use chrono::{DateTime, SecondsFormat, Utc};
use ganbaru_chat_contracts::models::{
    ChatError, ChatErrorCode, ChatProjectPictureRead, ChatResult, ChatSharedAuthorRead,
};
use serde::Serialize;
use sqlx::{Row, SqlitePool};
use std::collections::{HashMap, HashSet};
use std::time::SystemTime;

use super::review_queue::project_picture_from_row;
use super::{chat_pool, local_participant_id, persistence_error};
use crate::shared_authors::{SharedAuthors, shared_message_author};

/// How far back a message may still become a notice, so a device that was away long does not
/// announce a backlog.
const NOTICE_WINDOW_DAYS: i64 = 7;
/// The most candidate messages one read considers, newest first.
const MAX_NOTICE_CANDIDATES: i64 = 400;
/// The most candidate messages one read loads from one conversation and kind, newest first, so a
/// busy conversation cannot crowd out the others. The rest are only counted.
const MAX_NOTICES_PER_GROUP: i64 = 10;
/// The longest preview a notice carries, in characters.
const MAX_PREVIEW_CHARS: usize = 160;

/// Why a message is a notice for this device's person.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatPersonalNoticeKind {
    /// The message mentions the person.
    Mention,
    /// The message was posted to one of the person's direct conversations.
    Direct,
}

/// One unread message for this device's person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatPersonalNotice {
    pub item_id: String,
    pub conversation_id: String,
    pub kind: ChatPersonalNoticeKind,
    pub project_id: Option<String>,
    /// The name of the conversation's project, `None` without a project.
    pub project_name: Option<String>,
    /// What the conversation's project draws as its avatar, `None` without a project.
    pub project_picture: Option<ChatProjectPictureRead>,
    /// The channel the message is in, `None` in a direct conversation.
    pub channel_id: Option<String>,
    pub channel_name: Option<String>,
    /// The reply thread the message is in, `None` for a root message.
    pub reply_thread_id: Option<String>,
    /// The verified author's name as this device knows it, `None` when unknown.
    pub author_name: Option<String>,
    /// The author's person key, `None` for an author without one.
    pub author_key: Option<String>,
    /// The start of the message text, shown only when the device allows content in notifications.
    pub preview: String,
    pub created_at: String,
    /// How many unread notices of the same conversation and kind there are, this one included,
    /// counting those the read did not load.
    pub unread_count: u32,
}

/// A stored message that may become a notice, before its author is verified.
#[derive(Clone, Debug, PartialEq, Eq)]
struct NoticeCandidate {
    item_id: String,
    conversation_id: String,
    kind: ChatPersonalNoticeKind,
    project_id: Option<String>,
    project_name: Option<String>,
    project_picture: Option<ChatProjectPictureRead>,
    channel_id: Option<String>,
    channel_name: Option<String>,
    reply_thread_id: Option<String>,
    markdown: String,
    created_at: String,
    /// How many candidates share its conversation and kind, loaded or not.
    group_unread: u32,
}

pub async fn chat_list_personal_notices(
    store: &ChatStore,
    db_url: String,
) -> ChatResult<Vec<ChatPersonalNotice>> {
    let pool = chat_pool(store, db_url).await?;
    personal_notices_now(&pool).await
}

/// The notices of this device's person in the notice window ending now, as
/// `chat_list_personal_notices` lists them.
pub async fn personal_notices_now(pool: &SqlitePool) -> ChatResult<Vec<ChatPersonalNotice>> {
    list_personal_notices(
        pool,
        &window_start(DateTime::<Utc>::from(SystemTime::now())),
    )
    .await
}

/// Lists notices as `chat_list_personal_notices` does at `now`, for the scale guards, whose
/// seeded messages are dated around a fixed anchor.
#[cfg(any(test, feature = "test-support"))]
pub async fn list_personal_notices_for_scale_guards(
    pool: &SqlitePool,
    now: DateTime<Utc>,
) -> ChatResult<Vec<ChatPersonalNotice>> {
    list_personal_notices(pool, &window_start(now)).await
}

/// The notices of this device's person among messages created at or after `since`.
async fn list_personal_notices(
    pool: &SqlitePool,
    since: &str,
) -> ChatResult<Vec<ChatPersonalNotice>> {
    let local_id = local_participant_id(pool).await?;
    let candidates = notice_candidates(pool, &local_id, since).await?;
    let blocked = ganbaru_people::store::blocked_keys(pool)
        .await
        .map_err(|_| {
            ChatError::new(
                ChatErrorCode::Persistence,
                "The people you blocked could not be read",
                true,
            )
        })?;
    let mut authors = SharedAuthors::default();
    let mut notices = Vec::new();
    let mut refused: HashMap<(String, ChatPersonalNoticeKind), u32> = HashMap::new();
    for candidate in candidates {
        let group = (candidate.conversation_id.clone(), candidate.kind);
        let author = shared_message_author(pool, &candidate.item_id, &mut authors).await?;
        match admit(candidate, author, &blocked) {
            Some(notice) => notices.push(notice),
            None => *refused.entry(group).or_default() += 1,
        }
    }
    discount_refused(&mut notices, &refused);
    Ok(notices)
}

/// Takes the loaded candidates that `admit` refused out of the unread count of their group. The
/// candidates a read did not load are counted as they are, since checking each author would read
/// the whole backlog.
fn discount_refused(
    notices: &mut [ChatPersonalNotice],
    refused: &HashMap<(String, ChatPersonalNoticeKind), u32>,
) {
    for notice in notices {
        if let Some(count) = refused.get(&(notice.conversation_id.clone(), notice.kind)) {
            notice.unread_count = notice.unread_count.saturating_sub(*count).max(1);
        }
    }
}

/// The start of the notice window ending at `now`.
fn window_start(now: DateTime<Utc>) -> String {
    (now - chrono::Duration::days(NOTICE_WINDOW_DAYS)).to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// The notice candidates of the person `?1` since `?2`, at most `?3` and at most `?4` of one
/// conversation and kind, newest first, each with the size of its group.
///
/// The cross joins start from the items of the window. With table statistics SQLite would otherwise
/// start from the few conversations and read every message they hold. The candidates are materialized
/// before they are ranked, so the ranking does not turn the read into a walk of every item.
const NOTICE_CANDIDATES_SQL: &str =
    "WITH candidate AS MATERIALIZED (
     SELECT item.id, item.conversation_id, item.reply_thread_id, item.created_at,
            conversation.project_id, project.name AS project_name, conversation.conversation_kind,
            project.color AS project_color, project.icon_name AS project_icon_name,
            project.icon_enabled AS project_icon_enabled, project.image_path AS project_image_path,
            project.image_center_x AS project_image_center_x,
            project.image_center_y AS project_image_center_y,
            project.image_zoom AS project_image_zoom, project.image_enabled AS project_image_enabled,
            channel.id AS channel_id, channel.name AS channel_name,
            revision.normalized_markdown,
            EXISTS (
                SELECT 1 FROM chat_message_references reference
                JOIN chat_participant_reference_targets target
                  ON target.reference_id = reference.id
                WHERE reference.message_revision_id = message.current_revision_id
                  AND target.participant_id = ?1
            ) AS mentioned
     FROM chat_conversation_items item
     CROSS JOIN chat_communication_messages message ON message.item_id = item.id
     JOIN chat_communication_message_revisions revision
       ON revision.id = message.current_revision_id
     CROSS JOIN chat_conversations conversation ON conversation.id = item.conversation_id
     LEFT JOIN chat_channels channel ON channel.conversation_id = conversation.id
     LEFT JOIN projects project ON project.id = conversation.project_id
     WHERE item.item_kind = 'message'
       AND message.deleted_at IS NULL
       AND message.author_participant_id IS NOT ?1
       AND item.created_at >= ?2
       AND conversation.archived_at IS NULL
       AND channel.archived_at IS NULL
       AND (item.reply_thread_id IS NULL OR channel.id IS NOT NULL)
       AND (mentioned
            OR (conversation.conversation_kind = 'direct_message'
                AND item.reply_thread_id IS NULL))
       AND CASE WHEN item.reply_thread_id IS NULL THEN NOT EXISTS (
                SELECT 1 FROM chat_conversation_read_cursors cursor
                WHERE cursor.conversation_id = item.conversation_id
                  AND cursor.participant_id = ?1
                  AND (cursor.last_read_order_key, cursor.last_read_item_id)
                      >= (item.order_key, item.id)
            ) ELSE NOT EXISTS (
                SELECT 1 FROM chat_reply_thread_read_cursors cursor
                WHERE cursor.reply_thread_id = item.reply_thread_id
                  AND cursor.participant_id = ?1
                  AND (cursor.last_read_order_key, cursor.last_read_item_id)
                      >= (item.order_key, item.id)
            ) END
     ),
     ranked AS (
         SELECT candidate.*,
                ROW_NUMBER() OVER (unread_group ORDER BY created_at DESC, id DESC) AS group_rank,
                COUNT(*) OVER unread_group AS group_unread
         FROM candidate
         WINDOW unread_group AS (PARTITION BY conversation_id, mentioned)
     )
     SELECT * FROM ranked
     WHERE group_rank <= ?4
     ORDER BY created_at DESC, id DESC
     LIMIT ?3";

/// The live, unread messages since `since` that mention `local_id` or sit at the root of a direct
/// conversation, newest first. A root message is unread past the conversation cursor and a reply
/// past its thread cursor, both of which are personal and never leave the person's devices. A
/// reply thread belongs to a channel, so a reply in a direct conversation, which only a modified
/// client writes, is never a candidate.
async fn notice_candidates(
    pool: &SqlitePool,
    local_id: &str,
    since: &str,
) -> ChatResult<Vec<NoticeCandidate>> {
    let rows = sqlx::query(NOTICE_CANDIDATES_SQL)
        .bind(local_id)
        .bind(since)
        .bind(MAX_NOTICE_CANDIDATES)
        .bind(MAX_NOTICES_PER_GROUP)
        .fetch_all(pool)
        .await
        .map_err(persistence_error)?;
    rows.iter()
        .map(|row| {
            let mentioned: bool = row.try_get("mentioned").map_err(persistence_error)?;
            let project_name: Option<String> =
                row.try_get("project_name").map_err(persistence_error)?;
            let project_picture = match project_name.as_ref() {
                Some(_) => Some(project_picture_from_row(row)?),
                None => None,
            };
            Ok(NoticeCandidate {
                item_id: row.try_get("id").map_err(persistence_error)?,
                conversation_id: row.try_get("conversation_id").map_err(persistence_error)?,
                kind: if mentioned {
                    ChatPersonalNoticeKind::Mention
                } else {
                    ChatPersonalNoticeKind::Direct
                },
                project_id: row.try_get("project_id").map_err(persistence_error)?,
                project_name,
                project_picture,
                channel_id: row.try_get("channel_id").map_err(persistence_error)?,
                channel_name: row.try_get("channel_name").map_err(persistence_error)?,
                reply_thread_id: row.try_get("reply_thread_id").map_err(persistence_error)?,
                markdown: row
                    .try_get("normalized_markdown")
                    .map_err(persistence_error)?,
                created_at: row.try_get("created_at").map_err(persistence_error)?,
                group_unread: row
                    .try_get::<i64, _>("group_unread")
                    .map_err(persistence_error)?
                    .try_into()
                    .unwrap_or(u32::MAX),
            })
        })
        .collect()
}

/// The notice of `candidate` given its verified `author`: none in the personal space (`None`),
/// none when no creating writer is known, none when the reader or their own agent wrote it, and
/// none when a person in `blocked` wrote it or owns the agent that did.
fn admit(
    candidate: NoticeCandidate,
    author: Option<ChatSharedAuthorRead>,
    blocked: &HashSet<String>,
) -> Option<ChatPersonalNotice> {
    let author = author?;
    if author.participant_id.is_none() || author.is_self {
        return None;
    }
    if author
        .person_key
        .as_ref()
        .is_some_and(|key| blocked.contains(key))
    {
        return None;
    }
    Some(ChatPersonalNotice {
        preview: preview_of(&candidate.markdown),
        item_id: candidate.item_id,
        conversation_id: candidate.conversation_id,
        kind: candidate.kind,
        project_id: candidate.project_id,
        project_name: candidate.project_name,
        project_picture: candidate.project_picture,
        channel_id: candidate.channel_id,
        channel_name: candidate.channel_name,
        reply_thread_id: candidate.reply_thread_id,
        author_key: author.person_key,
        author_name: author.display_name.filter(|name| !name.trim().is_empty()),
        created_at: candidate.created_at,
        unread_count: candidate.group_unread,
    })
}

/// The first [`MAX_PREVIEW_CHARS`] characters of `markdown` with whitespace runs collapsed,
/// ending in an ellipsis when it was cut.
fn preview_of(markdown: &str) -> String {
    let collapsed = markdown.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= MAX_PREVIEW_CHARS {
        return collapsed;
    }
    let mut cut: String = collapsed.chars().take(MAX_PREVIEW_CHARS - 1).collect();
    cut.push('\u{2026}');
    cut
}

#[cfg(any(test, feature = "test-support"))]
pub mod reference;
#[cfg(test)]
mod tests;
