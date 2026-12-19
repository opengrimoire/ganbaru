//! Direct conversations in the Chat timeline: reading a page of a direct message conversation,
//! posting a message to one, and scheduling one. A direct conversation carries people's
//! messages only, so a post names text, attachments, links to channels its two people may read,
//! and mentions of its two people, and never an agent, a folder, or a reply thread. Its
//! attachment references
//! are homed with the message in the conversation's own space, so their files reach only its
//! two people. A scheduled message waits in its author's personal space and posts through the
//! same write path.

use super::common::{
    AttachmentSource, ScheduledPostTarget, conversation_item_id, map_command_receipt_error,
    message_revision_id, scheduled_post_ids, serialization_error, this_device_id,
    validate_attachment_ids, validate_message_references, validate_message_size,
};
use super::workflow::{
    CommunicationMessageWrite, MessageAuthor, MessageContent, insert_communication_message,
    next_item_order_key, read_post_receipt,
};
use super::{
    PostOutcome, ScheduledSend, StoredPostMessageReceipt, chat_pool, local_participant_id,
    now_timestamp, persistence_error, read_message, read_root_message_page, scheduling,
    space_guard,
};
use chrono::{DateTime, Utc};
use ganbaru_chat::coordination::contracts::ChatScheduledMessageRead;
use ganbaru_chat::scheduling::RecurrenceSpec;
use ganbaru_chat_contracts::models::*;
use ganbaru_sync::manifest::scopes::Capability;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::collections::HashMap;

/// A message to a direct conversation: text, this device's attachments, and channel links, and
/// nothing that names an agent or a reply thread, which unknown fields refuse.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PostDirectMessageCommand {
    /// Client command id, which makes a retried post land once.
    pub client_command_id: ChatCommandId,
    /// The direct conversation posted to.
    pub conversation_id: ChatConversationId,
    /// The message Markdown.
    pub normalized_markdown: String,
    /// The message rich content.
    pub rich_content: VersionedJson,
    /// This device's attachments, in order, copied into the message by value.
    pub attachment_ids: Vec<ChatAttachmentId>,
    /// Inline links in the text, each to a channel of the project or of this conversation's
    /// space.
    #[serde(default)]
    pub references: Vec<ChatMessageReference>,
}

/// A direct message to send later, once or on a repeat rule, from this device.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScheduleDirectMessageCommand {
    /// Id of the scheduled message, which makes a retried schedule land once.
    pub scheduled_message_id: ChatScheduledMessageId,
    /// Delivery time of a one-time message, or the anchor of a repeating one.
    pub scheduled_for: UtcTimestamp,
    /// The message posted when it is due.
    pub message: PostDirectMessageCommand,
    /// Repeat rule; `None` sends the message once.
    #[serde(default)]
    pub recurrence: Option<RecurrenceSpec>,
}

/// One page of a direct conversation's messages, oldest first.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatDirectConversationPageRead {
    /// The direct conversation read.
    pub conversation_id: ChatConversationId,
    /// The page's messages, oldest first.
    pub messages: Vec<ChatMessageRead>,
    /// The cursor of the page before this one, or `None` at the first message.
    pub previous_cursor: Option<String>,
    /// The conversation's revision.
    pub revision: u64,
    /// Whether this device's person may post here now, so the view says why before anyone types.
    pub posting: DirectPosting,
}

/// Whether this device's person may post to a direct conversation, as the post guard judges it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DirectPosting {
    /// Posts are accepted.
    Allowed,
    /// The conversation's space is held on this device or still being bound, so posts wait until
    /// its setup finishes.
    Pending,
    /// The person may read the conversation but not comment in it.
    ReadOnly,
    /// The conversation's shared space cannot be found.
    Unavailable,
}

/// The posting standing of a Comment `standing`.
fn posting_of(standing: space_guard::HomeStanding) -> DirectPosting {
    match standing {
        space_guard::HomeStanding::Allowed(_) => DirectPosting::Allowed,
        space_guard::HomeStanding::Pending => DirectPosting::Pending,
        space_guard::HomeStanding::Denied => DirectPosting::ReadOnly,
        space_guard::HomeStanding::Unresolved => DirectPosting::Unavailable,
    }
}

/// The stored facts of a direct conversation a command needs.
pub(super) struct DirectConversation {
    project_id: Option<String>,
    revision: u64,
}

#[tauri::command]
pub async fn chat_read_direct_conversation_page(
    app: tauri::AppHandle,
    db_url: String,
    conversation_id: ChatConversationId,
    cursor: Option<String>,
    limit: Option<u32>,
) -> ChatResult<ChatDirectConversationPageRead> {
    let device_id = this_device_id(&app)?;
    let pool = chat_pool(app, db_url).await?;
    read_direct_conversation_page(&pool, &device_id, conversation_id, cursor.as_deref(), limit)
        .await
}

#[tauri::command]
pub async fn chat_post_direct_message(
    app: tauri::AppHandle,
    db_url: String,
    request: PostDirectMessageCommand,
) -> ChatResult<ChatMessageRead> {
    let device_id = this_device_id(&app)?;
    let pool = chat_pool(app, db_url).await?;
    post_direct_message(&pool, &device_id, &request).await
}

/// Marks direct conversation `conversation_id` read up to its latest message for this
/// device's person. The cursor is personal and never reaches the conversation's shared space.
#[tauri::command]
pub async fn chat_set_direct_conversation_read(
    app: tauri::AppHandle,
    db_url: String,
    conversation_id: ChatConversationId,
) -> ChatResult<()> {
    let pool = chat_pool(app, db_url).await?;
    mark_direct_conversation_read(&pool, &conversation_id).await
}

/// Schedules a direct message for delivery from this device, which records itself as the
/// executing device.
#[tauri::command]
pub async fn chat_schedule_direct_message(
    app: tauri::AppHandle,
    db_url: String,
    request: ScheduleDirectMessageCommand,
) -> ChatResult<ChatScheduledMessageRead> {
    let device_id = this_device_id(&app)?;
    let pool = chat_pool(app, db_url).await?;
    scheduling::schedule_direct_message(&pool, &device_id, request).await
}

/// Lists the messages waiting to be sent to direct conversation `conversation_id`, soonest
/// first. Edit, cancel, retry, and Send now use the commands every scheduled message shares.
#[tauri::command]
pub async fn chat_list_scheduled_direct_messages(
    app: tauri::AppHandle,
    db_url: String,
    conversation_id: ChatConversationId,
) -> ChatResult<Vec<ChatScheduledMessageRead>> {
    let pool = chat_pool(app, db_url).await?;
    scheduling::list_scheduled_direct_messages(&pool, &conversation_id).await
}

/// Advances this device's person's read cursor of direct conversation `conversation_id`.
async fn mark_direct_conversation_read(
    pool: &SqlitePool,
    conversation_id: &ChatConversationId,
) -> ChatResult<()> {
    read_direct_conversation(pool, conversation_id).await?;
    let local_id = local_participant_id(pool).await?;
    let now = now_timestamp()?;
    crate::chat::channels::mark_conversation_read(pool, conversation_id, &local_id, &now).await
}

/// Posts `request` from `device_id` once this device's person may comment where the direct
/// conversation lives and has not blocked its other person.
async fn post_direct_message(
    pool: &SqlitePool,
    device_id: &str,
    request: &PostDirectMessageCommand,
) -> ChatResult<ChatMessageRead> {
    let conversation = read_direct_conversation(pool, &request.conversation_id).await?;
    require_direct_open(pool, request.conversation_id.as_str()).await?;
    let home = space_guard::require_conversation_capability(
        pool,
        device_id,
        request.conversation_id.as_str(),
        conversation.project_id.as_deref(),
        Capability::Comment,
    )
    .await?;
    space_guard::require_shareable_references(pool, home, &request.references).await?;
    write_direct_message(pool, request, None).await
}

/// Sends the scheduled direct message `send` with its stored `request` from `device_id`. A
/// request that does not match its stored row is refused and posts nothing; otherwise the post
/// waits for this device's person to be able to comment where the conversation lives, and a
/// refusal there or a block of the other person fails the send as any other error does; the
/// dispatch holds a blocked one before claiming it.
pub(super) async fn post_scheduled_direct_message(
    pool: &SqlitePool,
    device_id: &str,
    request: &PostDirectMessageCommand,
    send: ScheduledSend<'_>,
) -> ChatResult<PostOutcome<ChatMessageRead>> {
    if let Some(refusal) = scheduling::refuse_mismatched_direct_request(pool, send, request).await?
    {
        return Ok(PostOutcome::Refused(refusal));
    }
    let conversation = read_direct_conversation(pool, &request.conversation_id).await?;
    require_direct_open(pool, request.conversation_id.as_str()).await?;
    let home = space_guard::require_conversation_capability(
        pool,
        device_id,
        request.conversation_id.as_str(),
        conversation.project_id.as_deref(),
        Capability::Comment,
    )
    .await?;
    space_guard::require_shareable_references(pool, home, &request.references).await?;
    write_direct_message(pool, request, Some(send))
        .await
        .map(PostOutcome::Posted)
}

/// Checks `request` on its own: it carries text or attachments, fits one message, and names
/// each attachment once.
pub(super) fn validate_direct_message(request: &PostDirectMessageCommand) -> ChatResult<()> {
    if request.normalized_markdown.trim().is_empty() && request.attachment_ids.is_empty() {
        return Err(ChatError::validation(
            "normalizedMarkdown",
            "Message content is required",
        ));
    }
    validate_message_size(&request.normalized_markdown, &request.rich_content)?;
    if request.references.iter().any(|reference| {
        !matches!(
            reference,
            ChatMessageReference::Channel { .. }
                | ChatMessageReference::Task { .. }
                | ChatMessageReference::NotesPage { .. }
        ) && !is_person_mention(reference)
    }) {
        return Err(ChatError::validation(
            "references",
            "A direct message links channels, tasks, and pages and mentions its people only",
        ));
    }
    validate_message_references(&request.normalized_markdown, &request.references)?;
    validate_attachment_ids(&request.attachment_ids)
}

/// Whether `reference` mentions a person rather than an agent. Posting checks that the person
/// reads the conversation.
pub(super) fn is_person_mention(reference: &ChatMessageReference) -> bool {
    matches!(
        reference,
        ChatMessageReference::Participant { participant_id, participant_kind, .. }
            if *participant_kind != ChatParticipantKind::AiAgent
                && ganbaru_sync_contracts::chat_agents::is_person_participant_key(
                    participant_id.as_str(),
                )
    )
}

/// Reads one page of direct conversation `conversation_id` ending at `cursor`, oldest first,
/// with whether `device_id` may post to it.
async fn read_direct_conversation_page(
    pool: &SqlitePool,
    device_id: &str,
    conversation_id: ChatConversationId,
    cursor: Option<&str>,
    limit: Option<u32>,
) -> ChatResult<ChatDirectConversationPageRead> {
    let conversation = read_direct_conversation(pool, &conversation_id).await?;
    let posting = space_guard::conversation_standing(
        pool,
        device_id,
        conversation_id.as_str(),
        conversation.project_id.as_deref(),
        Capability::Comment,
    )
    .await?;
    let page = read_root_message_page(pool, &conversation_id, cursor, limit).await?;
    let blocked = crate::contacts::store::blocked_since(pool)
        .await
        .map_err(|_| {
            ChatError::new(
                ChatErrorCode::Persistence,
                "The people you blocked could not be read",
                true,
            )
        })?;
    let messages = page
        .messages
        .into_iter()
        .filter(|message| !posted_after_block(message, &blocked))
        .collect();
    Ok(ChatDirectConversationPageRead {
        conversation_id,
        messages,
        previous_cursor: page.previous_cursor,
        revision: conversation.revision,
        posting: posting_of(posting),
    })
}

/// Whether `message` was written by a person in `blocked`, or by their published agent, after
/// the time they were blocked. The creation time is the one its writer claims, so a message
/// whose time does not parse counts as written after the block.
fn posted_after_block(message: &ChatMessageRead, blocked: &HashMap<String, DateTime<Utc>>) -> bool {
    let Some(since) = message
        .shared_author
        .as_ref()
        .and_then(|author| author.person_key.as_ref())
        .and_then(|key| blocked.get(key))
    else {
        return false;
    };
    DateTime::parse_from_rfc3339(message.created_at.as_str())
        .map_or(true, |created| created.with_timezone(&Utc) > *since)
}

/// Error detail reason of a write refused because the local person blocked the other person of
/// the direct conversation, which the client shows as a localized explanation.
pub(super) const PARTNER_BLOCKED_REASON: &str = "partner_blocked";

/// Whether conversation `conversation_id` is a direct conversation whose other person this
/// vault blocks. Any other conversation answers `false`.
pub(super) async fn partner_blocked(pool: &SqlitePool, conversation_id: &str) -> ChatResult<bool> {
    let direct: Option<bool> = sqlx::query_scalar(
        "SELECT conversation_kind = 'direct_message' FROM chat_conversations WHERE id = ?",
    )
    .bind(conversation_id)
    .fetch_optional(pool)
    .await
    .map_err(persistence_error)?;
    if direct != Some(true) {
        return Ok(false);
    }
    crate::collaboration::private_chat::direct_partner_blocked(pool, conversation_id)
        .await
        .map_err(|error| {
            ChatError::new(
                ChatErrorCode::Persistence,
                format!("The people you blocked could not be read: {error:?}"),
                true,
            )
        })
}

/// Error detail reason of a write refused because the other person of the direct conversation
/// is no longer a member of its project, which the client shows as a localized explanation.
pub(super) const PARTNER_LEFT_REASON: &str = "partner_left";

/// Whether conversation `conversation_id` is a direct conversation whose other person is no
/// longer an active member of its shared project. Any other conversation answers `false`.
pub(super) async fn partner_left(pool: &SqlitePool, conversation_id: &str) -> ChatResult<bool> {
    let direct: Option<bool> = sqlx::query_scalar(
        "SELECT conversation_kind = 'direct_message' FROM chat_conversations WHERE id = ?",
    )
    .bind(conversation_id)
    .fetch_optional(pool)
    .await
    .map_err(persistence_error)?;
    if direct != Some(true) {
        return Ok(false);
    }
    crate::collaboration::private_chat::direct_partner_left(pool, conversation_id)
        .await
        .map_err(|error| {
            ChatError::new(
                ChatErrorCode::Persistence,
                format!("The project's members could not be read: {error:?}"),
                true,
            )
        })
}

/// Refuses a write to conversation `conversation_id` while it is a direct conversation that is
/// closed to writing: one whose other person this vault blocks waits for an unblock, and one
/// whose other person left the project stays read only. Posting, editing, reacting, and
/// scheduling are refused, while reading and deleting one's own messages stay open.
pub(super) async fn require_direct_open(
    pool: &SqlitePool,
    conversation_id: &str,
) -> ChatResult<()> {
    if partner_left(pool, conversation_id).await? {
        let mut error = ChatError::new(
            ChatErrorCode::Permission,
            "The other person of this conversation is no longer in the project",
            false,
        );
        error.details = Some(Box::new(
            serde_json::json!({ "reason": PARTNER_LEFT_REASON }),
        ));
        return Err(error);
    }
    if partner_blocked(pool, conversation_id).await? {
        let mut error = ChatError::new(
            ChatErrorCode::Permission,
            "You blocked the other person of this conversation",
            true,
        );
        error.details = Some(Box::new(
            serde_json::json!({ "reason": PARTNER_BLOCKED_REASON }),
        ));
        return Err(error);
    }
    Ok(())
}

/// Reads conversation `conversation_id`, refusing one that is not a direct conversation, so
/// these commands never reach a channel past its own guards and options.
pub(super) async fn read_direct_conversation(
    pool: &SqlitePool,
    conversation_id: &ChatConversationId,
) -> ChatResult<DirectConversation> {
    let row: Option<(Option<String>, String, i64)> = sqlx::query_as(
        "SELECT project_id, conversation_kind, revision FROM chat_conversations WHERE id = ?",
    )
    .bind(conversation_id.as_str())
    .fetch_optional(pool)
    .await
    .map_err(persistence_error)?;
    match row {
        Some((project_id, kind, revision)) if kind == "direct_message" => Ok(DirectConversation {
            project_id,
            revision: u64::try_from(revision).unwrap_or_default(),
        }),
        _ => Err(ChatError::new(
            ChatErrorCode::NotFound,
            "Direct conversation was not found",
            false,
        )),
    }
}

/// Writes the post of `request` in one transaction under a command receipt, so a retried
/// command returns the message it already posted. A scheduled send `scheduled` posts under ids
/// derived from the scheduled message and its occurrence, copies its stored attachment values,
/// and in the same transaction deletes a one-time scheduled message or advances a repeating one,
/// so each occurrence posts once.
async fn write_direct_message(
    pool: &SqlitePool,
    request: &PostDirectMessageCommand,
    scheduled: Option<ScheduledSend<'_>>,
) -> ChatResult<ChatMessageRead> {
    validate_direct_message(request)?;
    let receipt_command_id = match scheduled {
        Some(scheduled) => scheduled.receipt_command_id(&request.client_command_id)?,
        None => request.client_command_id.clone(),
    };
    if let Some(result) = read_post_receipt(pool, &receipt_command_id).await? {
        if result.message.conversation_id != request.conversation_id {
            return Err(ChatError::validation(
                "clientCommandId",
                "This command id already posted to another conversation",
            ));
        }
        if let Some(scheduled) = scheduled {
            scheduled.settle_already_posted(pool).await?;
        }
        return Ok(result.message);
    }
    read_direct_conversation(pool, &request.conversation_id).await?;
    let now = now_timestamp()?;
    // This device's person posts the message, so its ids commit to that person.
    let person_id = local_participant_id(pool).await?;
    let (item_id, revision_id, attachments) = match scheduled {
        Some(scheduled) => {
            let ids = scheduled_post_ids(
                &person_id,
                scheduled.scheduled_message_id.as_str(),
                ScheduledPostTarget::Message,
                scheduled.occurrence.map(|occurrence| occurrence.key),
            )?;
            (
                ids.item_id,
                ids.revision_id,
                AttachmentSource::Scheduled {
                    scheduled_message_id: scheduled.scheduled_message_id.as_str(),
                    expected: request.attachment_ids.len(),
                },
            )
        }
        None => (
            conversation_item_id(&person_id)?,
            message_revision_id(&person_id)?,
            AttachmentSource::Device(&request.attachment_ids),
        ),
    };
    let mut transaction = pool.begin().await.map_err(persistence_error)?;
    sqlx::query(
        "INSERT INTO chat_organizational_command_receipts
            (client_command_id, command_kind, state, created_at, updated_at)
         VALUES (?, 'post_message', 'accepted', ?, ?)",
    )
    .bind(receipt_command_id.as_str())
    .bind(now.as_str())
    .bind(now.as_str())
    .execute(&mut *transaction)
    .await
    .map_err(map_command_receipt_error)?;
    let order_key = next_item_order_key(&mut transaction, &request.conversation_id, None).await?;
    insert_communication_message(
        &mut transaction,
        CommunicationMessageWrite {
            author: MessageAuthor::LocalPerson,
            item_id: &item_id,
            revision_id: &revision_id,
            conversation_id: &request.conversation_id,
            reply_thread_id: None,
            order_key: &order_key,
            content: MessageContent {
                normalized_markdown: &request.normalized_markdown,
                rich_content: &request.rich_content,
                references: &request.references,
            },
            attachments,
            invoked_agent_id: None,
            now: &now,
        },
    )
    .await?;
    sqlx::query(
        "UPDATE chat_conversations
         SET last_activity_at = ?, revision = revision + 1, updated_at = ? WHERE id = ?",
    )
    .bind(now.as_str())
    .bind(now.as_str())
    .bind(request.conversation_id.as_str())
    .execute(&mut *transaction)
    .await
    .map_err(persistence_error)?;
    if let Some(scheduled) = scheduled {
        scheduled.finish_in(&mut transaction, &now).await?;
    }
    let receipt_locator = StoredPostMessageReceipt::Locator {
        message_item_id: item_id.clone(),
        reply_thread_id: None,
        assignment_id: None,
        assignment_input_queued: false,
        routed_as: None,
    };
    sqlx::query(
        "UPDATE chat_organizational_command_receipts
         SET state = 'completed', result_schema_version = 1, result_data = ?, updated_at = ?
         WHERE client_command_id = ? AND state = 'accepted'",
    )
    .bind(serde_json::to_string(&receipt_locator).map_err(serialization_error)?)
    .bind(now.as_str())
    .bind(receipt_command_id.as_str())
    .execute(&mut *transaction)
    .await
    .map_err(persistence_error)?;
    transaction.commit().await.map_err(persistence_error)?;
    read_message(pool, &item_id).await
}

#[cfg(test)]
mod tests;
