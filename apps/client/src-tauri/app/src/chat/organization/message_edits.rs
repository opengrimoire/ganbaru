//! Editing and deleting a message its author posted, in a channel, a reply thread, or a direct
//! conversation. Only the local person's own messages qualify: an agent's message, a system
//! row, or another person's message is refused here, and every replica refuses it again through
//! the write rules of the message and its revisions. An edit writes a new revision and starts no
//! work; a delete keeps the message's place and reply thread and removes every revision, with
//! the references and attachments they carry, and the author's own reactions to it.

use super::common::{
    json_object, message_revision_id, validate_attachment_ids, validate_message_references,
    validate_message_size,
};
use super::scheduling::mark_attachment_unreferenced_if_unused;
use super::workflow::{ReferenceDestination, insert_message_reference};
use super::{
    chat_pool, identifier_error, local_participant_id, now_timestamp, persistence_error,
    read_message, space_guard, this_device_id,
};
use ganbaru_chat::coordination::contracts::EditChatMessageCommand;
use ganbaru_chat::ids::new_id;
use ganbaru_chat_contracts::models::*;
use ganbaru_sync::manifest::scopes::Capability;
use sqlx::{Row, Sqlite, SqlitePool, Transaction};

/// The kind of conversation that holds direct messages, whose links are limited.
const DIRECT_CONVERSATION_KIND: &str = "direct_message";

/// Replaces the content of a message the local person posted with a new revision.
#[tauri::command]
pub async fn chat_edit_message(
    app: tauri::AppHandle,
    db_url: String,
    request: EditChatMessageCommand,
) -> ChatResult<ChatMessageRead> {
    let device_id = this_device_id(&app)?;
    let pool = chat_pool(app, db_url).await?;
    edit_own_message(&pool, &device_id, &request).await
}

/// Deletes a message the local person posted, leaving a placeholder in its place.
#[tauri::command]
pub async fn chat_delete_message(
    app: tauri::AppHandle,
    db_url: String,
    item_id: ChatConversationItemId,
) -> ChatResult<ChatMessageRead> {
    let device_id = this_device_id(&app)?;
    let pool = chat_pool(app, db_url).await?;
    delete_own_message(&pool, &device_id, &item_id).await
}

/// Where a message lives and who wrote it, as an edit or delete checks it.
struct OwnMessage {
    conversation_id: String,
    project_id: Option<String>,
    conversation_kind: String,
    channel_archived: bool,
    author_participant_id: Option<String>,
    current_revision_id: Option<String>,
    deleted: bool,
}

/// Reads message `item_id` with its conversation, or refuses an unknown one.
async fn read_own_message(
    connection: &mut sqlx::SqliteConnection,
    item_id: &ChatConversationItemId,
) -> ChatResult<OwnMessage> {
    let row = sqlx::query(
        "SELECT item.conversation_id, conversation.project_id, conversation.conversation_kind,
                channel.archived_at IS NOT NULL AS channel_archived,
                message.author_participant_id, message.current_revision_id,
                message.deleted_at IS NOT NULL AS deleted
         FROM chat_conversation_items item
         JOIN chat_communication_messages message ON message.item_id = item.id
         JOIN chat_conversations conversation ON conversation.id = item.conversation_id
         LEFT JOIN chat_channels channel ON channel.conversation_id = conversation.id
         WHERE item.id = ? AND item.item_kind = 'message'",
    )
    .bind(item_id.as_str())
    .fetch_optional(&mut *connection)
    .await
    .map_err(persistence_error)?
    .ok_or_else(|| ChatError::new(ChatErrorCode::NotFound, "Chat message was not found", true))?;
    Ok(OwnMessage {
        conversation_id: row.try_get("conversation_id").map_err(persistence_error)?,
        project_id: row.try_get("project_id").map_err(persistence_error)?,
        conversation_kind: row
            .try_get("conversation_kind")
            .map_err(persistence_error)?,
        channel_archived: row.try_get("channel_archived").map_err(persistence_error)?,
        author_participant_id: row
            .try_get("author_participant_id")
            .map_err(persistence_error)?,
        current_revision_id: row
            .try_get("current_revision_id")
            .map_err(persistence_error)?,
        deleted: row.try_get("deleted").map_err(persistence_error)?,
    })
}

/// Refuses unless the local person wrote `message`. An agent's message names the agent, and a
/// system row names no author, so neither passes.
async fn require_own_message(
    connection: &mut sqlx::SqliteConnection,
    message: &OwnMessage,
) -> ChatResult<()> {
    let local_id = local_participant_id(&mut *connection).await?;
    if message.author_participant_id.as_deref() != Some(local_id.as_str()) {
        return Err(ChatError::new(
            ChatErrorCode::Permission,
            "Only the author of a message can change it",
            false,
        ));
    }
    Ok(())
}

/// Refuses unless the local person wrote `message`, which is not deleted and whose channel is
/// not archived.
async fn require_own_live_message(
    connection: &mut sqlx::SqliteConnection,
    message: &OwnMessage,
) -> ChatResult<()> {
    require_own_message(connection, message).await?;
    if message.deleted {
        return Err(ChatError::new(
            ChatErrorCode::Conflict,
            "The message was deleted",
            false,
        ));
    }
    if message.channel_archived {
        return Err(ChatError::new(
            ChatErrorCode::Conflict,
            "Restore the channel before changing its messages",
            true,
        ));
    }
    Ok(())
}

/// Checks the edited content on its own: it carries text, links, or attachments, fits one
/// message, and in a direct conversation links channels, tasks, and pages and mentions its
/// people only.
fn validate_edit(request: &EditChatMessageCommand, direct: bool) -> ChatResult<()> {
    if request.normalized_markdown.trim().is_empty()
        && request.attachment_ids.is_empty()
        && request.references.is_empty()
    {
        return Err(ChatError::validation(
            "normalizedMarkdown",
            "Message content is required",
        ));
    }
    validate_message_size(&request.normalized_markdown, &request.rich_content)?;
    if direct
        && request.references.iter().any(|reference| {
            !matches!(
                reference,
                ChatMessageReference::Channel { .. }
                    | ChatMessageReference::Task { .. }
                    | ChatMessageReference::NotesPage { .. }
            ) && !super::direct::is_person_mention(reference)
        })
    {
        return Err(ChatError::validation(
            "references",
            "A direct message links channels, tasks, and pages and mentions its people only",
        ));
    }
    validate_message_references(&request.normalized_markdown, &request.references)?;
    validate_attachment_ids(&request.attachment_ids)
}

/// Writes `request` as the new current revision of a message the local person posted, once this
/// device's person may comment where the message lives and, in a direct conversation, has not
/// blocked its other person. The revision carries the edited text,
/// links, and attachments: an attachment the current revision carries keeps its stored values,
/// and any other must be this device's. The edit starts no work and leaves any assignment the
/// message started as it is.
pub(super) async fn edit_own_message(
    pool: &SqlitePool,
    device_id: &str,
    request: &EditChatMessageCommand,
) -> ChatResult<ChatMessageRead> {
    let message = {
        let mut connection = pool.acquire().await.map_err(persistence_error)?;
        read_own_message(&mut connection, &request.item_id).await?
    };
    validate_edit(
        request,
        message.conversation_kind == DIRECT_CONVERSATION_KIND,
    )?;
    if message.conversation_kind == DIRECT_CONVERSATION_KIND {
        super::direct::require_partner_not_blocked(pool, &message.conversation_id).await?;
    }
    let home = space_guard::require_conversation_capability(
        pool,
        device_id,
        &message.conversation_id,
        message.project_id.as_deref(),
        Capability::Comment,
    )
    .await?;
    space_guard::require_shareable_references(pool, home, &request.references).await?;
    let now = now_timestamp()?;
    let mut transaction = pool.begin().await.map_err(persistence_error)?;
    let message = read_own_message(&mut transaction, &request.item_id).await?;
    require_own_live_message(&mut transaction, &message).await?;
    let Some(previous_revision_id) = message.current_revision_id else {
        return Err(ChatError::new(
            ChatErrorCode::NotFound,
            "Chat message was not found",
            true,
        ));
    };
    if previous_revision_id != request.expected_revision_id.as_str() {
        return Err(ChatError::new(
            ChatErrorCode::Conflict,
            "The message changed while you were editing it",
            true,
        ));
    }
    let local_id = local_participant_id(&mut *transaction).await?;
    let revision_id = message_revision_id(&local_id)?;
    sqlx::query(
        "INSERT INTO chat_communication_message_revisions
            (id, message_item_id, normalized_markdown,
             rich_content_schema_version, rich_content_data, created_at)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(revision_id.as_str())
    .bind(request.item_id.as_str())
    .bind(request.normalized_markdown.trim())
    .bind(i64::from(request.rich_content.schema_version))
    .bind(json_object(&request.rich_content, "richContent")?)
    .bind(now.as_str())
    .execute(&mut *transaction)
    .await
    .map_err(persistence_error)?;
    let conversation_id =
        ChatConversationId::new(message.conversation_id.clone()).map_err(identifier_error)?;
    let destination = ReferenceDestination {
        revision_id: &revision_id,
        conversation_id: &conversation_id,
        invoked_agent_id: None,
        now: &now,
    };
    for (ordinal, reference) in request.references.iter().enumerate() {
        // Each revision owns its reference rows, so a kept link is written again under a key
        // of its own.
        let mut reference = reference.clone();
        reference.metadata_mut().reference_id =
            ChatMessageReferenceId::new(new_id("message-reference")?).map_err(identifier_error)?;
        insert_message_reference(
            &mut transaction,
            destination,
            &local_id,
            &reference,
            ordinal,
        )
        .await?;
    }
    insert_edited_attachments(
        &mut transaction,
        &previous_revision_id,
        revision_id.as_str(),
        &request.attachment_ids,
    )
    .await?;
    sqlx::query(
        "UPDATE chat_communication_messages SET current_revision_id = ?, edited_at = ?
         WHERE item_id = ?",
    )
    .bind(revision_id.as_str())
    .bind(now.as_str())
    .bind(request.item_id.as_str())
    .execute(&mut *transaction)
    .await
    .map_err(persistence_error)?;
    transaction.commit().await.map_err(persistence_error)?;
    read_message(pool, &request.item_id).await
}

/// Gives revision `revision_id` the attachments `attachment_ids` in order. One that revision
/// `previous_revision_id` carries is copied from its stored values, so a replica's attachment
/// stays without a row on this device; any other is copied from this device's attachment row.
///
/// # Errors
///
/// Returns a validation error when an attachment is neither kept nor on this device.
async fn insert_edited_attachments(
    transaction: &mut Transaction<'_, Sqlite>,
    previous_revision_id: &str,
    revision_id: &str,
    attachment_ids: &[ChatAttachmentId],
) -> ChatResult<()> {
    for (ordinal, attachment_id) in attachment_ids.iter().enumerate() {
        let ordinal = i64::try_from(ordinal).unwrap_or(i64::MAX);
        let kept = sqlx::query(
            "INSERT INTO chat_communication_attachment_references
                 (message_revision_id, ordinal, attachment_id, working_folder_id, kind,
                  original_display_name, mime_type, byte_size, sha256)
             SELECT ?, ?, attachment_id, working_folder_id, kind, original_display_name,
                    mime_type, byte_size, sha256
             FROM chat_communication_attachment_references
             WHERE message_revision_id = ? AND attachment_id = ?",
        )
        .bind(revision_id)
        .bind(ordinal)
        .bind(previous_revision_id)
        .bind(attachment_id.as_str())
        .execute(&mut **transaction)
        .await
        .map_err(persistence_error)?
        .rows_affected();
        if kept == 1 {
            continue;
        }
        let added = sqlx::query(
            "INSERT INTO chat_communication_attachment_references
                 (message_revision_id, ordinal, attachment_id, working_folder_id, kind,
                  original_display_name, mime_type, byte_size, sha256)
             SELECT ?, ?, id, working_folder_id, kind, original_display_name, mime_type,
                    byte_size, sha256
             FROM chat_attachments WHERE id = ?",
        )
        .bind(revision_id)
        .bind(ordinal)
        .bind(attachment_id.as_str())
        .execute(&mut **transaction)
        .await
        .map_err(persistence_error)?
        .rows_affected();
        if added != 1 {
            return Err(ChatError::validation(
                "attachmentIds",
                "Attachment was not found",
            ));
        }
    }
    Ok(())
}

/// Deletes a message the local person posted, once this device's person may comment where it
/// lives. The message keeps its place, author, and reply thread, and reads as deleted; every
/// revision goes, and with them the message's text, links, and attachment references, so no
/// replica keeps or serves what it said. Deleting a deleted message returns it unchanged.
pub(super) async fn delete_own_message(
    pool: &SqlitePool,
    device_id: &str,
    item_id: &ChatConversationItemId,
) -> ChatResult<ChatMessageRead> {
    let message = {
        let mut connection = pool.acquire().await.map_err(persistence_error)?;
        read_own_message(&mut connection, item_id).await?
    };
    space_guard::require_conversation_capability(
        pool,
        device_id,
        &message.conversation_id,
        message.project_id.as_deref(),
        Capability::Comment,
    )
    .await?;
    let now = now_timestamp()?;
    let mut transaction = pool.begin().await.map_err(persistence_error)?;
    let message = read_own_message(&mut transaction, item_id).await?;
    require_own_message(&mut transaction, &message).await?;
    if message.deleted {
        drop(transaction);
        return read_message(pool, item_id).await;
    }
    require_own_live_message(&mut transaction, &message).await?;
    let attachment_ids: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT reference.attachment_id
         FROM chat_communication_attachment_references reference
         JOIN chat_communication_message_revisions revision
           ON revision.id = reference.message_revision_id
         WHERE revision.message_item_id = ?",
    )
    .bind(item_id.as_str())
    .fetch_all(&mut *transaction)
    .await
    .map_err(persistence_error)?;
    sqlx::query("UPDATE chat_communication_messages SET deleted_at = ? WHERE item_id = ?")
        .bind(now.as_str())
        .bind(item_id.as_str())
        .execute(&mut *transaction)
        .await
        .map_err(persistence_error)?;
    sqlx::query("DELETE FROM chat_communication_message_revisions WHERE message_item_id = ?")
        .bind(item_id.as_str())
        .execute(&mut *transaction)
        .await
        .map_err(persistence_error)?;
    sqlx::query("DELETE FROM chat_communication_search_fts WHERE message_item_id = ?")
        .bind(item_id.as_str())
        .execute(&mut *transaction)
        .await
        .map_err(persistence_error)?;
    // Each person removes only their own reactions, so the author drops theirs here and a
    // deleted message reads with none.
    let local_id = local_participant_id(&mut *transaction).await?;
    sqlx::query("DELETE FROM chat_message_reactions WHERE message_item_id = ? AND person_id = ?")
        .bind(item_id.as_str())
        .bind(local_id.as_str())
        .execute(&mut *transaction)
        .await
        .map_err(persistence_error)?;
    for attachment_id in &attachment_ids {
        mark_attachment_unreferenced_if_unused(&mut transaction, attachment_id, &now).await?;
    }
    transaction.commit().await.map_err(persistence_error)?;
    read_message(pool, item_id).await
}

#[cfg(test)]
mod tests;
