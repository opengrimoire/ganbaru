//! Direct conversations in the Chat timeline: reading a page of a direct message conversation
//! and posting a message to one. A direct conversation carries people's messages only, so a
//! post names text and attachments and never an agent, reference, reply thread, or schedule.
//! Its attachment references are homed with the message in the conversation's own space, so
//! their files reach only its two people.

use super::common::{
    AttachmentSource, conversation_item_id, map_command_receipt_error, message_revision_id,
    serialization_error, this_device_id, validate_attachment_ids, validate_message_size,
};
use super::workflow::{
    CommunicationMessageWrite, MessageAuthor, MessageContent, insert_communication_message,
    next_item_order_key, read_post_receipt,
};
use super::{
    StoredPostMessageReceipt, chat_pool, local_participant_id, now_timestamp, persistence_error,
    read_message, read_root_message_page, space_guard,
};
use ganbaru_chat_contracts::models::*;
use ganbaru_sync::manifest::scopes::Capability;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

/// A message to a direct conversation: text and this device's attachments, and nothing that
/// names an agent, reference, reply thread, or schedule, which unknown fields refuse.
#[derive(Clone, Debug, Deserialize)]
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
struct DirectConversation {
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
/// conversation lives.
async fn post_direct_message(
    pool: &SqlitePool,
    device_id: &str,
    request: &PostDirectMessageCommand,
) -> ChatResult<ChatMessageRead> {
    let conversation = read_direct_conversation(pool, &request.conversation_id).await?;
    space_guard::require_conversation_capability(
        pool,
        device_id,
        request.conversation_id.as_str(),
        conversation.project_id.as_deref(),
        Capability::Comment,
    )
    .await?;
    write_direct_message(pool, request).await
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
    Ok(ChatDirectConversationPageRead {
        conversation_id,
        messages: page.messages,
        previous_cursor: page.previous_cursor,
        revision: conversation.revision,
        posting: posting_of(posting),
    })
}

/// Reads conversation `conversation_id`, refusing one that is not a direct conversation, so
/// these commands never reach a channel past its own guards and options.
async fn read_direct_conversation(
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
/// command returns the message it already posted.
async fn write_direct_message(
    pool: &SqlitePool,
    request: &PostDirectMessageCommand,
) -> ChatResult<ChatMessageRead> {
    if request.normalized_markdown.trim().is_empty() && request.attachment_ids.is_empty() {
        return Err(ChatError::validation(
            "normalizedMarkdown",
            "Message content is required",
        ));
    }
    validate_message_size(&request.normalized_markdown, &request.rich_content)?;
    validate_attachment_ids(&request.attachment_ids)?;
    if let Some(result) = read_post_receipt(pool, &request.client_command_id).await? {
        if result.message.conversation_id != request.conversation_id {
            return Err(ChatError::validation(
                "clientCommandId",
                "This command id already posted to another conversation",
            ));
        }
        return Ok(result.message);
    }
    read_direct_conversation(pool, &request.conversation_id).await?;
    let now = now_timestamp()?;
    // This device's person posts the message, so its ids commit to that person.
    let person_id = local_participant_id(pool).await?;
    let item_id = conversation_item_id(&person_id)?;
    let revision_id = message_revision_id(&person_id)?;
    let mut transaction = pool.begin().await.map_err(persistence_error)?;
    sqlx::query(
        "INSERT INTO chat_organizational_command_receipts
            (client_command_id, command_kind, state, created_at, updated_at)
         VALUES (?, 'post_message', 'accepted', ?, ?)",
    )
    .bind(request.client_command_id.as_str())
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
                references: &[],
            },
            attachments: AttachmentSource::Device(&request.attachment_ids),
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
    .bind(request.client_command_id.as_str())
    .execute(&mut *transaction)
    .await
    .map_err(persistence_error)?;
    transaction.commit().await.map_err(persistence_error)?;
    read_message(pool, &item_id).await
}

#[cfg(test)]
mod tests;
