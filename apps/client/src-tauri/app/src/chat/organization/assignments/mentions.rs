//! Work that another person's mention of this person's published agent starts on this device.
//!
//! The mention arrives as an ordinary message. Every device of the owner sees it, so the work
//! must start once: each device picks the same executing device from replicated state, only that
//! device creates the assignment, and the assignment id derives from the message and the agent
//! alone, so copies two devices wrote merge into one. The grant is checked again when the work
//! freezes, in the same transaction, so a grant revoked before then starts nothing.

use super::super::common::work_assignment_id;
use super::super::remote_requests::{Requester, local_agent_of_published, message_requester};
use super::super::workflow::{NewAssignment, PostingDevice, create_assignment};
use super::super::{identifier_error, local_participant_id, now_timestamp, persistence_error};
use crate::chat::space_guard::{ConversationHome, conversation_home_on};
use ganbaru_chat_contracts::models::*;
use sqlx::{Row, SqliteConnection, SqlitePool};

/// The message a mention belongs to and the reply thread its work runs in.
struct MentionedWork {
    published_agent_id: String,
    message_item_id: ChatConversationItemId,
    conversation_id: String,
    reply_thread_id: ChatReplyThreadId,
}

/// Starts the work that mention `reference_id` asks of this person's agent when this device
/// executes it, returning the assignment to dispatch. A mention of another person's agent, one
/// this person wrote, one whose author holds no live grant, and one in a thread whose work is
/// still open start nothing: a reply in such a thread reaches the open work only when this
/// person writes it.
pub(super) async fn start_granted_mention(
    pool: &SqlitePool,
    reference_id: &str,
    device: PostingDevice<'_>,
) -> ChatResult<Option<ChatWorkAssignmentId>> {
    let mut transaction = pool.begin().await.map_err(persistence_error)?;
    let Some(work) = read_mentioned_work(&mut transaction, reference_id).await? else {
        return Ok(None);
    };
    let own = local_participant_id(&mut *transaction).await?;
    let Some(agent_id) =
        local_agent_of_published(&mut transaction, &own, &work.published_agent_id).await?
    else {
        return Ok(None);
    };
    let ConversationHome::Shared(space) =
        conversation_home_on(&mut transaction, &work.conversation_id).await?
    else {
        return Ok(None);
    };
    let requester =
        message_requester(&mut transaction, space, work.message_item_id.as_str(), &own).await;
    if !matches!(requester, Ok(Requester::Remote { .. })) {
        return Ok(None);
    }
    let assignment_id = work_assignment_id(&work.message_item_id, &agent_id, None)?;
    if thread_has_open_work(&mut transaction, &work.reply_thread_id, &assignment_id).await? {
        return Ok(None);
    }
    let Some(executor) = mention_executor(&mut transaction, &agent_id, device).await? else {
        return Ok(None);
    };
    if executor != device.id || !provider_ready(&mut transaction, &agent_id, device).await? {
        return Ok(None);
    }
    let now = now_timestamp()?;
    // A request another person makes never follows earlier work: it settles no reviewed work of
    // this person, resumes no session, and its id is the same on every device.
    let created = create_assignment(
        &mut transaction,
        NewAssignment {
            reply_thread_id: &work.reply_thread_id,
            message_item_id: &work.message_item_id,
            agent_id: &agent_id,
            latest_assignment: None,
            executing_device_id: &executor,
            execution_target: None,
            poster_participant_id: None,
            delegation: None,
        },
        device,
        &now,
    )
    .await;
    match created {
        Ok(assignment_id) => {
            transaction.commit().await.map_err(persistence_error)?;
            Ok(Some(assignment_id))
        }
        // The freeze refuses work whose grant, membership, or channel access no longer holds,
        // and the rollback leaves no assignment behind.
        Err(error) if error.code == ChatErrorCode::Permission => Ok(None),
        Err(error) => Err(error),
    }
}

/// The published agent a participant mention names, with its message and the reply thread the
/// message opens or answers, or `None` when the mention names no published agent or its thread
/// has not arrived.
async fn read_mentioned_work(
    conn: &mut SqliteConnection,
    reference_id: &str,
) -> ChatResult<Option<MentionedWork>> {
    let row = sqlx::query(
        "SELECT target.participant_id, revision.message_item_id, item.conversation_id,
                coalesce(item.reply_thread_id, opened.id) AS reply_thread_id
         FROM chat_participant_reference_targets target
         JOIN chat_message_references reference ON reference.id = target.reference_id
         JOIN chat_communication_message_revisions revision
           ON revision.id = reference.message_revision_id
         JOIN chat_communication_messages message
           ON message.item_id = revision.message_item_id
          AND message.current_revision_id = revision.id
         JOIN chat_conversation_items item ON item.id = revision.message_item_id
         LEFT JOIN chat_reply_threads opened ON opened.root_item_id = item.id
         WHERE target.reference_id = ? AND substr(target.participant_id, 1, 9) = 'agent-of:'",
    )
    .bind(reference_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(persistence_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    let Some(reply_thread_id) = row
        .try_get::<Option<String>, _>("reply_thread_id")
        .map_err(persistence_error)?
    else {
        return Ok(None);
    };
    Ok(Some(MentionedWork {
        published_agent_id: row.try_get("participant_id").map_err(persistence_error)?,
        message_item_id: ChatConversationItemId::new(
            row.try_get::<String, _>("message_item_id")
                .map_err(persistence_error)?,
        )
        .map_err(identifier_error)?,
        conversation_id: row.try_get("conversation_id").map_err(persistence_error)?,
        reply_thread_id: ChatReplyThreadId::new(reply_thread_id).map_err(identifier_error)?,
    }))
}

/// Whether `reply_thread_id` holds work that has not ended, or the mention's own assignment
/// already exists.
async fn thread_has_open_work(
    conn: &mut SqliteConnection,
    reply_thread_id: &ChatReplyThreadId,
    assignment_id: &ChatWorkAssignmentId,
) -> ChatResult<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS(
           SELECT 1 FROM chat_work_assignments
           WHERE id = ?2 OR (
             reply_thread_id = ?1 AND state IN (
               'queued', 'working', 'waiting_for_answer', 'waiting_for_approval',
               'ready_for_review'
             )
           )
         )",
    )
    .bind(reply_thread_id.as_str())
    .bind(assignment_id.as_str())
    .fetch_one(conn)
    .await
    .map_err(persistence_error)
}

/// The device that runs work another person asks of `agent_id`, chosen from replicated state so
/// every device of this person picks the same one: the Chat writer that most recently ran the
/// agent's work, else the linked desktop Chat writer with the lowest id.
async fn mention_executor(
    conn: &mut SqliteConnection,
    agent_id: &ChatParticipantId,
    device: PostingDevice<'_>,
) -> ChatResult<Option<String>> {
    let writers = device.chat_writers.json()?;
    let last: Option<String> = sqlx::query_scalar(
        "SELECT executing_device_id FROM chat_work_assignments
         WHERE agent_id = ?1
           AND state IN (
             'working', 'waiting_for_answer', 'waiting_for_approval', 'ready_for_review',
             'completed'
           )
           AND executing_device_id IN (SELECT value FROM json_each(?2))
         ORDER BY created_at DESC, id DESC
         LIMIT 1",
    )
    .bind(agent_id.as_str())
    .bind(&writers)
    .fetch_optional(&mut *conn)
    .await
    .map_err(persistence_error)?;
    if last.is_some() {
        return Ok(last);
    }
    sqlx::query_scalar(
        "SELECT device_id FROM sync_devices
         WHERE kind = 'desktop' AND removed_revision IS NULL
           AND device_id IN (SELECT value FROM json_each(?1))
         ORDER BY device_id
         LIMIT 1",
    )
    .bind(&writers)
    .fetch_optional(conn)
    .await
    .map_err(persistence_error)
}

/// Whether this device runs new work and the provider of `agent_id` is ready here.
async fn provider_ready(
    conn: &mut SqliteConnection,
    agent_id: &ChatParticipantId,
    device: PostingDevice<'_>,
) -> ChatResult<bool> {
    if !device.runs_new_work() {
        return Ok(false);
    }
    let family: Option<String> =
        sqlx::query_scalar("SELECT provider_family_id FROM chat_agents WHERE participant_id = ?")
            .bind(agent_id.as_str())
            .fetch_optional(conn)
            .await
            .map_err(persistence_error)?;
    Ok(family.is_some_and(|family| device.chat_writers.provider_ready_here(&family)))
}

#[cfg(test)]
mod tests;
