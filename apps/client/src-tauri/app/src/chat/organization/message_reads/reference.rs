//! The reference reader: one message at a time, one statement per child, which the page reader
//! must equal on every message.

use super::super::common::parse_participant_kind;
use super::super::inputs::AWAITING_DELIVERY_SQL;
use super::super::reads::{read_active_or_latest_assignment, read_participant};
use super::super::{
    identifier_error, local_participant_id, optional_timestamp, persistence_error, timestamp,
    u64_value,
};
use super::{RevisionContent, read_messages, revision_content};
use crate::chat::channels::unseen_thread_failure_sql;
use crate::chat::shared_authors::SharedAuthors;
use ganbaru_chat_contracts::models::*;
use sqlx::{AssertSqlSafe, Row, SqlitePool};

/// Reads message `item_id`, naming a shared author from what `authors` already learned, so a page
/// of messages reads each space's people once.
pub(super) async fn read_message_with(
    pool: &SqlitePool,
    item_id: &ChatConversationItemId,
    authors: &mut SharedAuthors,
) -> ChatResult<ChatMessageRead> {
    let not_found = || ChatError::new(ChatErrorCode::NotFound, "Chat message was not found", true);
    let row = sqlx::query(AssertSqlSafe(format!(
        "SELECT item.conversation_id, item.reply_thread_id, item.order_key, item.created_at,
                {AWAITING_DELIVERY_SQL} AS awaiting_delivery,
                message.author_participant_id, message.author_label_snapshot,
                message.current_revision_id, message.edited_at, message.deleted_at,
                revision.revision, revision.normalized_markdown,
                revision.rich_content_schema_version, revision.rich_content_data
         FROM chat_conversation_items item
         JOIN chat_communication_messages message ON message.item_id = item.id
         LEFT JOIN chat_communication_message_revisions_numbered revision
           ON revision.id = message.current_revision_id
         WHERE item.id = ?"
    )))
    .bind(item_id.as_str())
    .fetch_optional(pool)
    .await
    .map_err(persistence_error)?
    .ok_or_else(not_found)?;
    let revision_id = ChatMessageRevisionId::new(
        row.try_get::<Option<String>, _>("current_revision_id")
            .map_err(persistence_error)?
            .ok_or_else(not_found)?,
    )
    .map_err(identifier_error)?;
    let deleted_at = optional_timestamp(row.try_get("deleted_at").map_err(persistence_error)?)?;
    // A deleted message shows none of what it said, even a revision a concurrent edit left.
    let content = match deleted_at {
        Some(_) => None,
        None => Some(revision_content(&row)?.ok_or_else(not_found)?),
    };
    let author_id = row
        .try_get::<Option<String>, _>("author_participant_id")
        .map_err(persistence_error)?
        .map(ChatParticipantId::new)
        .transpose()
        .map_err(identifier_error)?;
    let author = match author_id {
        Some(participant_id) => Some(read_participant(pool, &participant_id).await?),
        None => None,
    };
    let (references, reference_targets, attachment_ids) = if content.is_some() {
        let references = read_message_references(pool, &revision_id).await?;
        let reference_targets = read_reference_targets(pool, &references).await?;
        let attachment_ids = sqlx::query_scalar::<_, String>(
            "SELECT attachment_id FROM chat_communication_attachment_references
             WHERE message_revision_id = ? ORDER BY ordinal",
        )
        .bind(revision_id.as_str())
        .fetch_all(pool)
        .await
        .map_err(persistence_error)?
        .into_iter()
        .map(ChatAttachmentId::new)
        .collect::<Result<Vec<_>, _>>()
        .map_err(identifier_error)?;
        (references, reference_targets, attachment_ids)
    } else {
        (Vec::new(), Vec::new(), Vec::new())
    };
    let reply_thread_id = row
        .try_get::<Option<String>, _>("reply_thread_id")
        .map_err(persistence_error)?
        .map(ChatReplyThreadId::new)
        .transpose()
        .map_err(identifier_error)?;
    let root_thread_id = if reply_thread_id.is_none() {
        sqlx::query_scalar::<_, String>("SELECT id FROM chat_reply_threads WHERE root_item_id = ?")
            .bind(item_id.as_str())
            .fetch_optional(pool)
            .await
            .map_err(persistence_error)?
            .map(ChatReplyThreadId::new)
            .transpose()
            .map_err(identifier_error)?
    } else {
        None
    };
    let reactions = if deleted_at.is_none() {
        read_message_reactions(pool, item_id.as_str(), authors).await?
    } else {
        Vec::new()
    };
    let content = content.unwrap_or_else(RevisionContent::deleted);
    Ok(ChatMessageRead {
        item_id: item_id.clone(),
        conversation_id: ChatConversationId::new(
            row.try_get::<String, _>("conversation_id")
                .map_err(persistence_error)?,
        )
        .map_err(identifier_error)?,
        reply_thread_id,
        revision_id,
        revision: content.revision,
        author,
        author_label_snapshot: row
            .try_get("author_label_snapshot")
            .map_err(persistence_error)?,
        shared_author: crate::chat::shared_authors::shared_message_author(
            pool,
            item_id.as_str(),
            authors,
        )
        .await?,
        normalized_markdown: content.normalized_markdown,
        rich_content: content.rich_content,
        attachment_ids,
        references,
        reference_targets,
        reply_thread: match root_thread_id {
            Some(thread_id) => Some(read_reply_thread_summary(pool, &thread_id).await?),
            None => None,
        },
        order_key: row.try_get("order_key").map_err(persistence_error)?,
        edited_at: optional_timestamp(row.try_get("edited_at").map_err(persistence_error)?)?,
        deleted_at,
        created_at: timestamp(row.try_get("created_at").map_err(persistence_error)?)?,
        awaiting_delivery: row
            .try_get("awaiting_delivery")
            .map_err(persistence_error)?,
        reactions,
    })
}

/// The reactions on message `item_id`, grouped by value in the order each value was first left,
/// with the people who left each one.
async fn read_message_reactions(
    pool: &SqlitePool,
    item_id: &str,
    authors: &mut SharedAuthors,
) -> ChatResult<Vec<ChatMessageReactionRead>> {
    let rows = sqlx::query(
        "SELECT emoji, person_id FROM chat_message_reactions
         WHERE message_item_id = ? ORDER BY created_at, person_id, emoji",
    )
    .bind(item_id)
    .fetch_all(pool)
    .await
    .map_err(persistence_error)?;
    let mut grouped: Vec<(String, Vec<String>)> = Vec::new();
    for row in rows {
        let value: String = row.try_get("emoji").map_err(persistence_error)?;
        let person_id: String = row.try_get("person_id").map_err(persistence_error)?;
        match grouped.iter_mut().find(|(known, _)| *known == value) {
            Some((_, people)) => people.push(person_id),
            None => grouped.push((value, vec![person_id])),
        }
    }
    let mut reactions = Vec::with_capacity(grouped.len());
    for (value, person_ids) in grouped {
        let people =
            crate::chat::shared_authors::reaction_people(pool, item_id, person_ids, authors)
                .await?;
        reactions.push(ChatMessageReactionRead { value, people });
    }
    Ok(reactions)
}

pub(super) async fn read_reply_thread_summary(
    pool: &SqlitePool,
    reply_thread_id: &ChatReplyThreadId,
) -> ChatResult<ChatReplyThreadSummaryRead> {
    let row = sqlx::query(AssertSqlSafe(format!(
        "SELECT thread.last_activity_at,
            (SELECT count(*)
             FROM chat_conversation_items item
             JOIN chat_communication_messages message ON message.item_id = item.id
             WHERE item.reply_thread_id = thread.id
               AND item.item_kind = 'message'
               AND message.deleted_at IS NULL
               AND NOT {AWAITING_DELIVERY_SQL}) AS reply_count
         FROM chat_reply_threads thread WHERE thread.id = ?"
    )))
    .bind(reply_thread_id.as_str())
    .fetch_optional(pool)
    .await
    .map_err(persistence_error)?
    .ok_or_else(|| ChatError::new(ChatErrorCode::NotFound, "Reply thread was not found", true))?;
    // Each author stands at their first reply, so the three shown are the latest to join.
    let participants = sqlx::query_scalar::<_, String>(
        "SELECT author_id FROM (
             SELECT message.author_participant_id AS author_id, item.order_key, item.id,
                    ROW_NUMBER() OVER (
                        PARTITION BY message.author_participant_id
                        ORDER BY item.order_key, item.id
                    ) AS occurrence
             FROM chat_conversation_items item
             JOIN chat_communication_messages message ON message.item_id = item.id
             WHERE item.reply_thread_id = ? AND message.author_participant_id IS NOT NULL
         )
         WHERE occurrence = 1
         ORDER BY order_key DESC, id DESC LIMIT 3",
    )
    .bind(reply_thread_id.as_str())
    .fetch_all(pool)
    .await
    .map_err(persistence_error)?;
    let mut participant_reads = Vec::with_capacity(participants.len());
    for participant_id in participants {
        participant_reads.push(
            read_participant(
                pool,
                &ChatParticipantId::new(participant_id).map_err(identifier_error)?,
            )
            .await?,
        );
    }
    let reply_count = u64_value(row.try_get("reply_count").map_err(persistence_error)?)?;
    let local_id = local_participant_id(pool).await?;
    let local_sql = ganbaru_chat::local_participant::local_participant_sql(&local_id)?;
    let unread: i64 = sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1
            FROM chat_conversation_items item
            JOIN chat_communication_messages message ON message.item_id = item.id
            WHERE item.reply_thread_id = ?
              AND item.item_kind = 'message'
              AND message.author_participant_id IS NOT ?
              AND NOT EXISTS (
                  SELECT 1 FROM chat_reply_thread_read_cursors cursor
                  WHERE cursor.reply_thread_id = ? AND cursor.participant_id = ?
                    AND (cursor.last_read_order_key, cursor.last_read_item_id)
                        >= (item.order_key, item.id)
              )
         )",
    )
    .bind(reply_thread_id.as_str())
    .bind(&local_id)
    .bind(reply_thread_id.as_str())
    .bind(&local_id)
    .fetch_one(pool)
    .await
    .map_err(persistence_error)?;
    let unseen_failure: i64 = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT {} FROM chat_reply_threads thread WHERE thread.id = ?",
        unseen_thread_failure_sql(&local_sql, "")
    )))
    .bind(reply_thread_id.as_str())
    .fetch_one(pool)
    .await
    .map_err(persistence_error)?;
    Ok(ChatReplyThreadSummaryRead {
        id: reply_thread_id.clone(),
        reply_count,
        last_activity_at: timestamp(row.try_get("last_activity_at").map_err(persistence_error)?)?,
        participants: participant_reads,
        unread: unread != 0,
        unseen_failure: unseen_failure != 0,
        work_state: read_active_or_latest_assignment(pool, reply_thread_id)
            .await?
            .map(|assignment| assignment.state),
    })
}

/// Reads what this device holds of each channel, task, and Notes page reference's target in
/// `references`: the target's current name or title, or `None` when it is not on this device,
/// as when it lives in a space this device no longer holds or was deleted, archived, or trashed.
async fn read_reference_targets(
    pool: &SqlitePool,
    references: &[ChatMessageReference],
) -> ChatResult<Vec<ChatReferenceTargetRead>> {
    let mut targets = Vec::new();
    for reference in references {
        let (metadata, query, key) = match reference {
            ChatMessageReference::Channel {
                metadata,
                channel_id,
            } => (
                metadata,
                "SELECT name FROM chat_channels WHERE id = ?",
                channel_id.as_str(),
            ),
            ChatMessageReference::Task { metadata, task_id } => (
                metadata,
                "SELECT title FROM project_tasks WHERE id = ? AND archived_at IS NULL",
                task_id.as_str(),
            ),
            ChatMessageReference::NotesPage { metadata, page_id } => (
                metadata,
                "SELECT title FROM notes_pages WHERE id = ? AND in_trash = 0",
                page_id.as_str(),
            ),
            _ => continue,
        };
        let title = sqlx::query_scalar::<_, String>(query)
            .bind(key)
            .fetch_optional(pool)
            .await
            .map_err(persistence_error)?;
        targets.push(ChatReferenceTargetRead {
            reference_id: metadata.reference_id.clone(),
            title,
        });
    }
    Ok(targets)
}

async fn read_message_references(
    pool: &SqlitePool,
    revision_id: &ChatMessageRevisionId,
) -> ChatResult<Vec<ChatMessageReference>> {
    let rows = sqlx::query(
        "SELECT id, reference_kind, label_snapshot, plain_text_projection,
                start_offset, end_offset
         FROM chat_message_references WHERE message_revision_id = ?
         ORDER BY ordinal",
    )
    .bind(revision_id.as_str())
    .fetch_all(pool)
    .await
    .map_err(persistence_error)?;
    let mut references = Vec::with_capacity(rows.len());
    for row in rows {
        let reference_id =
            ChatMessageReferenceId::new(row.try_get::<String, _>("id").map_err(persistence_error)?)
                .map_err(identifier_error)?;
        let metadata = ChatReferenceMetadata {
            reference_id: reference_id.clone(),
            label_snapshot: row.try_get("label_snapshot").map_err(persistence_error)?,
            start_offset: u64_value(row.try_get("start_offset").map_err(persistence_error)?)?,
            end_offset: u64_value(row.try_get("end_offset").map_err(persistence_error)?)?,
            plain_text_projection: row
                .try_get("plain_text_projection")
                .map_err(persistence_error)?,
        };
        let reference_kind: String = row.try_get("reference_kind").map_err(persistence_error)?;
        let reference = match reference_kind.as_str() {
            "participant" => {
                // A person mention has no participant row except for the local person, so a
                // missing row under a person id is another person. A mention can also outlive
                // its target when an enrolled device deletes a named agent concurrently; only named
                // agents are ever deleted, so any other missing target is one.
                let target = sqlx::query(
                    "SELECT target.participant_id,
                            coalesce(
                                participant.participant_kind,
                                CASE WHEN target.participant_id LIKE 'person:%'
                                     THEN 'human' ELSE 'ai_agent' END
                            ) AS participant_kind
                     FROM chat_participant_reference_targets target
                     LEFT JOIN chat_participants participant
                       ON participant.id = target.participant_id
                     WHERE target.reference_id = ?",
                )
                .bind(reference_id.as_str())
                .fetch_one(pool)
                .await
                .map_err(persistence_error)?;
                ChatMessageReference::Participant {
                    metadata,
                    participant_id: ChatParticipantId::new(
                        target
                            .try_get::<String, _>("participant_id")
                            .map_err(persistence_error)?,
                    )
                    .map_err(identifier_error)?,
                    participant_kind: parse_participant_kind(
                        &target
                            .try_get::<String, _>("participant_kind")
                            .map_err(persistence_error)?,
                    )?,
                }
            }
            "channel" => {
                let channel_id: String = sqlx::query_scalar(
                    "SELECT channel_id FROM chat_channel_reference_targets
                     WHERE reference_id = ?",
                )
                .bind(reference_id.as_str())
                .fetch_one(pool)
                .await
                .map_err(persistence_error)?;
                ChatMessageReference::Channel {
                    metadata,
                    channel_id: ChatChannelId::new(channel_id).map_err(identifier_error)?,
                }
            }
            "working_folder" => {
                let folder_id: String = sqlx::query_scalar(
                    "SELECT working_folder_id FROM chat_working_folder_reference_targets
                     WHERE reference_id = ?",
                )
                .bind(reference_id.as_str())
                .fetch_one(pool)
                .await
                .map_err(persistence_error)?;
                ChatMessageReference::WorkingFolder {
                    metadata,
                    working_folder_id: ProjectWorkingFolderId::new(folder_id)
                        .map_err(identifier_error)?,
                }
            }
            "workspace_path" => {
                let target = sqlx::query(
                    "SELECT working_folder_id, path_kind, relative_path
                     FROM chat_workspace_path_reference_targets WHERE reference_id = ?",
                )
                .bind(reference_id.as_str())
                .fetch_one(pool)
                .await
                .map_err(persistence_error)?;
                let path_kind = match target
                    .try_get::<String, _>("path_kind")
                    .map_err(persistence_error)?
                    .as_str()
                {
                    "file" => ChatWorkspacePathKind::File,
                    "folder" => ChatWorkspacePathKind::Folder,
                    _ => {
                        return Err(ChatError::new(
                            ChatErrorCode::Persistence,
                            "Stored workspace path kind is invalid",
                            false,
                        ));
                    }
                };
                ChatMessageReference::WorkspacePath {
                    metadata,
                    working_folder_id: ProjectWorkingFolderId::new(
                        target
                            .try_get::<String, _>("working_folder_id")
                            .map_err(persistence_error)?,
                    )
                    .map_err(identifier_error)?,
                    path_kind,
                    relative_path: target.try_get("relative_path").map_err(persistence_error)?,
                }
            }
            "task" => {
                let task_id: String = sqlx::query_scalar(
                    "SELECT task_id FROM chat_task_reference_targets WHERE reference_id = ?",
                )
                .bind(reference_id.as_str())
                .fetch_one(pool)
                .await
                .map_err(persistence_error)?;
                ChatMessageReference::Task {
                    metadata,
                    task_id: ProjectTaskId::new(task_id).map_err(identifier_error)?,
                }
            }
            "notes_page" => {
                let page_id: String = sqlx::query_scalar(
                    "SELECT page_id FROM chat_notes_page_reference_targets WHERE reference_id = ?",
                )
                .bind(reference_id.as_str())
                .fetch_one(pool)
                .await
                .map_err(persistence_error)?;
                ChatMessageReference::NotesPage {
                    metadata,
                    page_id: NotesPageId::new(page_id).map_err(identifier_error)?,
                }
            }
            "execution_environment" => {
                let environment_id: String = sqlx::query_scalar(
                    "SELECT execution_environment_id
                     FROM chat_execution_environment_reference_targets
                     WHERE reference_id = ?",
                )
                .bind(reference_id.as_str())
                .fetch_one(pool)
                .await
                .map_err(persistence_error)?;
                ChatMessageReference::ExecutionEnvironment {
                    metadata,
                    execution_environment_id: ChatExecutionEnvironmentId::new(environment_id)
                        .map_err(identifier_error)?,
                }
            }
            _ => {
                return Err(ChatError::new(
                    ChatErrorCode::Persistence,
                    "Stored message reference kind is invalid",
                    false,
                ));
            }
        };
        references.push(reference);
    }
    Ok(references)
}

/// Asserts that one read of `item_ids` equals the reference read of each, and returns it.
pub(crate) async fn assert_page_matches_reference(
    pool: &SqlitePool,
    item_ids: &[ChatConversationItemId],
) -> Vec<ChatMessageRead> {
    let page = read_messages(pool, item_ids, &mut SharedAuthors::default())
        .await
        .unwrap();
    assert_eq!(page.len(), item_ids.len());
    for (item_id, read) in item_ids.iter().zip(&page) {
        let alone = read_message_with(pool, item_id, &mut SharedAuthors::default())
            .await
            .unwrap();
        assert_eq!(*read, alone, "{}", item_id.as_str());
    }
    page
}

/// The newest `limit` root messages of every conversation, and of the replies of every thread.
pub(crate) async fn newest_message_pages(
    pool: &SqlitePool,
    limit: i64,
) -> Vec<Vec<ChatConversationItemId>> {
    let mut pages: std::collections::BTreeMap<String, Vec<ChatConversationItemId>> =
        std::collections::BTreeMap::new();
    let rows = sqlx::query_as::<_, (String, String)>(
        "SELECT scope, id FROM (
             SELECT coalesce(item.reply_thread_id, item.conversation_id) AS scope, item.id,
                    ROW_NUMBER() OVER (
                        PARTITION BY coalesce(item.reply_thread_id, item.conversation_id)
                        ORDER BY item.order_key DESC, item.id DESC
                    ) AS place
             FROM chat_conversation_items item
             JOIN chat_communication_messages message ON message.item_id = item.id
             WHERE item.item_kind = 'message'
         ) WHERE place <= ? ORDER BY scope, place",
    )
    .bind(limit)
    .fetch_all(pool)
    .await
    .unwrap();
    for (scope, id) in rows {
        pages
            .entry(scope)
            .or_default()
            .push(ChatConversationItemId::new(id).unwrap());
    }
    pages.into_values().collect()
}
