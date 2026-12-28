//! Reacting to a posted message with an emoji. Each person adds and removes only their own
//! reactions: this command writes rows under the local person's participant id, and every
//! replica refuses a reaction row whose writer is not the person it names. A deleted message
//! takes no reactions and reads with none.

use super::{
    chat_pool, local_participant_id, now_timestamp, persistence_error, read_message, space_guard,
    this_device_id,
};
use crate::chat::context::ChatStore;
use ganbaru_chat::derived_keys::reaction_key;
use ganbaru_chat_contracts::models::*;
use ganbaru_sync::domains::chat::is_reaction_value;
use ganbaru_sync::manifest::scopes::Capability;
use sqlx::{Row, SqlitePool};

/// Most different reaction values one message holds, so a message cannot grow without bound.
pub const MAX_MESSAGE_REACTION_KINDS: i64 = 20;

/// Adds the local person's `reaction` to message `item_id`, or removes it when they already
/// left it, and returns the message as it now reads.
pub async fn chat_toggle_message_reaction(
    store: &ChatStore,
    db_url: String,
    item_id: ChatConversationItemId,
    reaction: String,
) -> ChatResult<ChatMessageRead> {
    let device_id = this_device_id(store)?;
    let pool = chat_pool(store, db_url).await?;
    toggle_reaction(&pool, &device_id, &item_id, &reaction).await
}

/// Where a reacted message lives, as the toggle checks it.
struct ReactedMessage {
    conversation_id: String,
    project_id: Option<String>,
    channel_archived: bool,
    deleted: bool,
}

/// Reads message `item_id` with its conversation, or refuses an unknown one.
async fn read_reacted_message(
    connection: &mut sqlx::SqliteConnection,
    item_id: &ChatConversationItemId,
) -> ChatResult<ReactedMessage> {
    let row = sqlx::query(
        "SELECT item.conversation_id, conversation.project_id,
                channel.archived_at IS NOT NULL AS channel_archived,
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
    Ok(ReactedMessage {
        conversation_id: row.try_get("conversation_id").map_err(persistence_error)?,
        project_id: row.try_get("project_id").map_err(persistence_error)?,
        channel_archived: row.try_get("channel_archived").map_err(persistence_error)?,
        deleted: row.try_get("deleted").map_err(persistence_error)?,
    })
}

/// Refuses a deleted message or one in an archived channel.
fn require_reactable(message: &ReactedMessage) -> ChatResult<()> {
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
            "Restore the channel before reacting to its messages",
            true,
        ));
    }
    Ok(())
}

/// Toggles the local person's `reaction` on message `item_id`, once this device's person may
/// comment where the message lives and has not blocked the other person of a direct
/// conversation. A new value is refused once the message holds
/// [`MAX_MESSAGE_REACTION_KINDS`] different ones.
pub(super) async fn toggle_reaction(
    pool: &SqlitePool,
    device_id: &str,
    item_id: &ChatConversationItemId,
    reaction: &str,
) -> ChatResult<ChatMessageRead> {
    if !is_reaction_value(reaction) {
        return Err(ChatError::validation("reaction", "Reaction is not valid"));
    }
    let message = {
        let mut connection = pool.acquire().await.map_err(persistence_error)?;
        read_reacted_message(&mut connection, item_id).await?
    };
    require_reactable(&message)?;
    super::direct::require_direct_open(pool, &message.conversation_id).await?;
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
    require_reactable(&read_reacted_message(&mut transaction, item_id).await?)?;
    let person_id = local_participant_id(&mut *transaction).await?;
    let removed = sqlx::query(
        "DELETE FROM chat_message_reactions
         WHERE message_item_id = ? AND person_id = ? AND emoji = ?",
    )
    .bind(item_id.as_str())
    .bind(person_id.as_str())
    .bind(reaction)
    .execute(&mut *transaction)
    .await
    .map_err(persistence_error)?
    .rows_affected();
    if removed == 0 {
        let (kinds, present): (i64, i64) = sqlx::query_as(
            "SELECT COUNT(DISTINCT emoji), COALESCE(MAX(emoji = ?), 0)
             FROM chat_message_reactions WHERE message_item_id = ?",
        )
        .bind(reaction)
        .bind(item_id.as_str())
        .fetch_one(&mut *transaction)
        .await
        .map_err(persistence_error)?;
        if present == 0 && kinds >= MAX_MESSAGE_REACTION_KINDS {
            return Err(ChatError::validation(
                "reaction",
                "The message holds as many different reactions as it can",
            ));
        }
        let sync_key = reaction_key(item_id.as_str(), &person_id, reaction)
            .map_err(|error| ChatError::new(ChatErrorCode::Internal, error, false))?;
        sqlx::query(
            "INSERT INTO chat_message_reactions
                 (message_item_id, person_id, emoji, sync_key, created_at)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(item_id.as_str())
        .bind(person_id.as_str())
        .bind(reaction)
        .bind(sync_key)
        .bind(now.as_str())
        .execute(&mut *transaction)
        .await
        .map_err(persistence_error)?;
    }
    transaction.commit().await.map_err(persistence_error)?;
    read_message(pool, item_id).await
}

#[cfg(test)]
mod tests;
