//! Reads of whole messages: one statement per kind of child for every message of a page, so a
//! page costs the same number of statements however many messages it holds.
//!
//! A shared message still resolves its home and its verified author on its own, because that
//! check is what decides whose name the message shows.

use super::common::{parse_json, parse_participant_kind, parse_work_state, u32_value};
use super::inputs::AWAITING_DELIVERY_SQL;
use super::reads::{json_list, known_participant, read_participants};
use super::{identifier_error, optional_timestamp, persistence_error, timestamp, u64_value};
use crate::channels::unseen_thread_failure_sql;
use crate::shared_authors::{SharedAuthors, reaction_people, shared_message_author};
use ganbaru_chat::local_participant::local_participant_sql;
use ganbaru_chat_contracts::models::*;
use sqlx::sqlite::SqliteRow;
use sqlx::{AssertSqlSafe, Row, SqlitePool};
use std::collections::{BTreeSet, HashMap};

#[cfg(any(test, feature = "test-support"))]
pub mod reference;
#[cfg(test)]
mod tests;

/// How many of the people who wrote in a thread its summary shows.
const SUMMARY_AUTHORS: i64 = 3;

/// Reads message `item_id`.
pub(super) async fn read_message(
    pool: &SqlitePool,
    item_id: &ChatConversationItemId,
) -> ChatResult<ChatMessageRead> {
    read_messages(
        pool,
        std::slice::from_ref(item_id),
        &mut SharedAuthors::default(),
    )
    .await?
    .pop()
    .ok_or_else(message_not_found)
}

/// Reads the messages `item_ids` in the given order, naming a shared author from what `authors`
/// already learned, so a page of messages reads each space's people once. One message this
/// device cannot show fails the whole read.
pub(super) async fn read_messages(
    pool: &SqlitePool,
    item_ids: &[ChatConversationItemId],
    authors: &mut SharedAuthors,
) -> ChatResult<Vec<ChatMessageRead>> {
    if item_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut rows = read_message_rows(pool, item_ids).await?;
    let messages = item_ids
        .iter()
        .map(|item_id| rows.remove(item_id.as_str()).ok_or_else(message_not_found))
        .collect::<ChatResult<Vec<_>>>()?;

    let root_ids = messages
        .iter()
        .filter(|message| message.reply_thread_id.is_none())
        .map(|message| message.item_id.as_str())
        .collect::<Vec<_>>();
    let threads = read_thread_rows(pool, ThreadsOf::Roots(&root_ids), authors).await?;
    let participants = read_participants(
        pool,
        messages
            .iter()
            .filter_map(|message| message.author_id.as_deref())
            .chain(threads.iter().flat_map(ThreadRow::author_ids))
            .collect::<BTreeSet<_>>(),
    )
    .await?;
    let mut threads = threads
        .into_iter()
        .map(|thread| Ok((thread.root_item_id.clone(), thread.summary(&participants)?)))
        .collect::<ChatResult<HashMap<_, _>>>()?;

    // A deleted message shows none of what it said, even a revision a concurrent edit left.
    let shown = || messages.iter().filter(|message| message.content.is_some());
    let revision_ids = shown()
        .map(|message| message.revision_id.as_str())
        .collect::<Vec<_>>();
    let shown_ids = shown()
        .map(|message| message.item_id.as_str())
        .collect::<Vec<_>>();
    let mut references = read_revision_references(pool, &revision_ids).await?;
    let mut attachments = read_attachment_ids(pool, &revision_ids).await?;
    let mut reactions = read_reactions(pool, &shown_ids).await?;

    let mut reads = Vec::with_capacity(messages.len());
    for message in messages {
        let author = message
            .author_id
            .as_deref()
            .map(|author_id| known_participant(&participants, author_id))
            .transpose()?;
        let item_id = message.item_id.as_str();
        let mut reaction_reads = Vec::new();
        for (value, person_ids) in reactions.remove(item_id).unwrap_or_default() {
            let people = reaction_people(pool, item_id, person_ids, authors).await?;
            reaction_reads.push(ChatMessageReactionRead { value, people });
        }
        let shared_author = shared_message_author(pool, item_id, authors).await?;
        let reply_thread = threads.remove(item_id);
        let RevisionReferences {
            references,
            targets: reference_targets,
        } = references
            .remove(message.revision_id.as_str())
            .unwrap_or_default();
        let attachment_ids = attachments
            .remove(message.revision_id.as_str())
            .unwrap_or_default();
        let content = message.content.unwrap_or_else(RevisionContent::deleted);
        reads.push(ChatMessageRead {
            item_id: message.item_id,
            conversation_id: message.conversation_id,
            reply_thread_id: message.reply_thread_id,
            revision_id: message.revision_id,
            revision: content.revision,
            author,
            author_label_snapshot: message.author_label_snapshot,
            shared_author,
            normalized_markdown: content.normalized_markdown,
            rich_content: content.rich_content,
            attachment_ids,
            references,
            reference_targets,
            reply_thread,
            order_key: message.order_key,
            edited_at: message.edited_at,
            deleted_at: message.deleted_at,
            created_at: message.created_at,
            awaiting_delivery: message.awaiting_delivery,
            reactions: reaction_reads,
        });
    }
    Ok(reads)
}

/// Reads the summary of one reply thread.
pub(crate) async fn read_reply_thread_summary(
    pool: &SqlitePool,
    reply_thread_id: &ChatReplyThreadId,
) -> ChatResult<ChatReplyThreadSummaryRead> {
    let thread = read_thread_rows(
        pool,
        ThreadsOf::Thread(reply_thread_id),
        &mut SharedAuthors::default(),
    )
    .await?
    .pop()
    .ok_or_else(|| ChatError::new(ChatErrorCode::NotFound, "Reply thread was not found", true))?;
    let participants = read_participants(pool, thread.author_ids()).await?;
    thread.summary(&participants)
}

pub(super) fn message_not_found() -> ChatError {
    ChatError::new(ChatErrorCode::NotFound, "Chat message was not found", true)
}

/// A message with its current revision, before its children are read.
struct MessageRow {
    item_id: ChatConversationItemId,
    conversation_id: ChatConversationId,
    reply_thread_id: Option<ChatReplyThreadId>,
    revision_id: ChatMessageRevisionId,
    /// What the message says, or `None` when it was deleted.
    content: Option<RevisionContent>,
    author_id: Option<String>,
    author_label_snapshot: String,
    order_key: String,
    created_at: UtcTimestamp,
    edited_at: Option<UtcTimestamp>,
    deleted_at: Option<UtcTimestamp>,
    awaiting_delivery: bool,
}

/// Reads the rows of `item_ids` with their current revisions, by item id.
async fn read_message_rows(
    pool: &SqlitePool,
    item_ids: &[ChatConversationItemId],
) -> ChatResult<HashMap<String, MessageRow>> {
    let rows = sqlx::query(AssertSqlSafe(format!(
        "SELECT item.id, item.conversation_id, item.reply_thread_id, item.order_key,
                item.created_at,
                {AWAITING_DELIVERY_SQL} AS awaiting_delivery,
                message.author_participant_id, message.author_label_snapshot,
                message.current_revision_id, message.edited_at, message.deleted_at,
                revision.revision, revision.normalized_markdown,
                revision.rich_content_schema_version, revision.rich_content_data
         FROM chat_conversation_items item
         JOIN chat_communication_messages message ON message.item_id = item.id
         LEFT JOIN chat_communication_message_revisions_numbered revision
           ON revision.id = message.current_revision_id
         WHERE item.id IN (SELECT value FROM json_each(?))"
    )))
    .bind(json_list(item_ids)?)
    .fetch_all(pool)
    .await
    .map_err(persistence_error)?;
    rows.iter()
        .map(|row| {
            let message = message_row(row)?;
            Ok((message.item_id.as_str().to_owned(), message))
        })
        .collect()
}

fn message_row(row: &SqliteRow) -> ChatResult<MessageRow> {
    let deleted_at = optional_timestamp(row.try_get("deleted_at").map_err(persistence_error)?)?;
    let content = match deleted_at {
        Some(_) => None,
        None => Some(revision_content(row)?.ok_or_else(message_not_found)?),
    };
    Ok(MessageRow {
        item_id: ChatConversationItemId::new(
            row.try_get::<String, _>("id").map_err(persistence_error)?,
        )
        .map_err(identifier_error)?,
        conversation_id: ChatConversationId::new(
            row.try_get::<String, _>("conversation_id")
                .map_err(persistence_error)?,
        )
        .map_err(identifier_error)?,
        reply_thread_id: row
            .try_get::<Option<String>, _>("reply_thread_id")
            .map_err(persistence_error)?
            .map(ChatReplyThreadId::new)
            .transpose()
            .map_err(identifier_error)?,
        revision_id: ChatMessageRevisionId::new(
            row.try_get::<Option<String>, _>("current_revision_id")
                .map_err(persistence_error)?
                .ok_or_else(message_not_found)?,
        )
        .map_err(identifier_error)?,
        content,
        author_id: row
            .try_get("author_participant_id")
            .map_err(persistence_error)?,
        author_label_snapshot: row
            .try_get("author_label_snapshot")
            .map_err(persistence_error)?,
        order_key: row.try_get("order_key").map_err(persistence_error)?,
        created_at: timestamp(row.try_get("created_at").map_err(persistence_error)?)?,
        edited_at: optional_timestamp(row.try_get("edited_at").map_err(persistence_error)?)?,
        deleted_at,
        awaiting_delivery: row
            .try_get("awaiting_delivery")
            .map_err(persistence_error)?,
    })
}

/// What the current revision of a message says, with its display number.
struct RevisionContent {
    revision: u64,
    normalized_markdown: String,
    rich_content: VersionedJson,
}

impl RevisionContent {
    /// The empty content a deleted message reads with, numbered 0 as no revision is shown.
    fn deleted() -> Self {
        Self {
            revision: 0,
            normalized_markdown: String::new(),
            rich_content: VersionedJson {
                schema_version: 1,
                value: serde_json::json!({ "type": "doc", "content": [] }),
            },
        }
    }
}

/// The current revision `row` joined, or `None` when the row names a revision this device does
/// not hold.
fn revision_content(row: &SqliteRow) -> ChatResult<Option<RevisionContent>> {
    let Some(revision) = row
        .try_get::<Option<i64>, _>("revision")
        .map_err(persistence_error)?
    else {
        return Ok(None);
    };
    Ok(Some(RevisionContent {
        revision: u64_value(revision)?,
        normalized_markdown: row
            .try_get("normalized_markdown")
            .map_err(persistence_error)?,
        rich_content: VersionedJson {
            schema_version: u32_value(
                row.try_get("rich_content_schema_version")
                    .map_err(persistence_error)?,
            )?,
            value: parse_json(
                row.try_get("rich_content_data")
                    .map_err(persistence_error)?,
            )?,
        },
    }))
}

/// Which reply threads a read is for.
#[derive(Clone, Copy)]
enum ThreadsOf<'a> {
    /// The threads under these root messages. A message without replies has none.
    Roots(&'a [&'a str]),
    /// One thread.
    Thread(&'a ChatReplyThreadId),
}

/// A reply thread's summary, before its participants are read.
struct ThreadRow {
    id: ChatReplyThreadId,
    root_item_id: String,
    reply_count: u64,
    last_activity_at: UtcTimestamp,
    unread: bool,
    unseen_failure: bool,
    work_state: Option<ChatWorkAssignmentState>,
    /// The people and agents who joined last, newest first, at most [`SUMMARY_AUTHORS`].
    last_authors: Vec<String>,
}

impl ThreadRow {
    fn author_ids(&self) -> impl Iterator<Item = &str> {
        self.last_authors.iter().map(String::as_str)
    }

    fn summary(
        self,
        participants: &HashMap<String, ChatParticipantRead>,
    ) -> ChatResult<ChatReplyThreadSummaryRead> {
        Ok(ChatReplyThreadSummaryRead {
            participants: self
                .author_ids()
                .map(|author_id| known_participant(participants, author_id))
                .collect::<ChatResult<Vec<_>>>()?,
            id: self.id,
            reply_count: self.reply_count,
            last_activity_at: self.last_activity_at,
            unread: self.unread,
            unseen_failure: self.unseen_failure,
            work_state: self.work_state,
        })
    }
}

/// Reads the summaries of `threads`, each with the authors who joined it last.
async fn read_thread_rows(
    pool: &SqlitePool,
    threads: ThreadsOf<'_>,
    authors: &mut SharedAuthors,
) -> ChatResult<Vec<ThreadRow>> {
    let (column, ids) = match threads {
        ThreadsOf::Roots([]) => return Ok(Vec::new()),
        ThreadsOf::Roots(root_ids) => ("root_item_id", json_list(root_ids)?),
        ThreadsOf::Thread(thread_id) => ("id", json_list(&[thread_id])?),
    };
    let local_sql = local_participant_sql(authors.own_participant_id(pool).await?)?;
    // The work state is the one `read_active_or_latest_assignment` picks: open work before
    // settled work, then the newest.
    let rows = sqlx::query(AssertSqlSafe(format!(
        "SELECT thread.id, thread.root_item_id, thread.last_activity_at,
                (SELECT count(*)
                 FROM chat_conversation_items item
                 JOIN chat_communication_messages message ON message.item_id = item.id
                 WHERE item.reply_thread_id = thread.id
                   AND item.item_kind = 'message'
                   AND message.deleted_at IS NULL
                   AND NOT {AWAITING_DELIVERY_SQL}) AS reply_count,
                EXISTS (
                    SELECT 1
                    FROM chat_conversation_items item
                    JOIN chat_communication_messages message ON message.item_id = item.id
                    WHERE item.reply_thread_id = thread.id
                      AND item.item_kind = 'message'
                      AND message.author_participant_id IS NOT {local_sql}
                      AND NOT EXISTS (
                          SELECT 1 FROM chat_reply_thread_read_cursors cursor
                          WHERE cursor.reply_thread_id = thread.id
                            AND cursor.participant_id = {local_sql}
                            AND (cursor.last_read_order_key, cursor.last_read_item_id)
                                >= (item.order_key, item.id)
                      )
                ) AS unread,
                {} AS unseen_failure,
                (SELECT assignment.state FROM chat_work_assignments assignment
                 WHERE assignment.reply_thread_id = thread.id
                 ORDER BY
                   CASE WHEN assignment.state IN (
                     'queued', 'working', 'waiting_for_answer', 'waiting_for_approval',
                     'ready_for_review'
                   ) THEN 0 ELSE 1 END,
                   assignment.created_at DESC
                 LIMIT 1) AS work_state
         FROM chat_reply_threads thread
         WHERE thread.{column} IN (SELECT value FROM json_each(?))",
        unseen_thread_failure_sql(&local_sql, "")
    )))
    .bind(ids)
    .fetch_all(pool)
    .await
    .map_err(persistence_error)?;
    let mut threads = rows
        .iter()
        .map(thread_row)
        .collect::<ChatResult<Vec<_>>>()?;
    let mut last_authors = read_last_authors(pool, &threads).await?;
    for thread in &mut threads {
        thread.last_authors = last_authors.remove(thread.id.as_str()).unwrap_or_default();
    }
    Ok(threads)
}

fn thread_row(row: &SqliteRow) -> ChatResult<ThreadRow> {
    Ok(ThreadRow {
        id: ChatReplyThreadId::new(row.try_get::<String, _>("id").map_err(persistence_error)?)
            .map_err(identifier_error)?,
        root_item_id: row.try_get("root_item_id").map_err(persistence_error)?,
        reply_count: u64_value(row.try_get("reply_count").map_err(persistence_error)?)?,
        last_activity_at: timestamp(row.try_get("last_activity_at").map_err(persistence_error)?)?,
        unread: row.try_get("unread").map_err(persistence_error)?,
        unseen_failure: row.try_get("unseen_failure").map_err(persistence_error)?,
        work_state: row
            .try_get::<Option<String>, _>("work_state")
            .map_err(persistence_error)?
            .map(|state| parse_work_state(&state))
            .transpose()?,
        last_authors: Vec::new(),
    })
}

/// The authors each of `threads` shows, by thread id. An author stands at their first reply, so
/// the ones shown are the latest to join.
async fn read_last_authors(
    pool: &SqlitePool,
    threads: &[ThreadRow],
) -> ChatResult<HashMap<String, Vec<String>>> {
    if threads.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query_as::<_, (String, String)>(
        "SELECT thread_id, author_id FROM (
             SELECT thread_id, author_id,
                    ROW_NUMBER() OVER (
                        PARTITION BY thread_id ORDER BY order_key DESC, id DESC
                    ) AS place
             FROM (
                 SELECT item.reply_thread_id AS thread_id,
                        message.author_participant_id AS author_id, item.order_key, item.id,
                        ROW_NUMBER() OVER (
                            PARTITION BY item.reply_thread_id, message.author_participant_id
                            ORDER BY item.order_key, item.id
                        ) AS occurrence
                 FROM chat_conversation_items item
                 JOIN chat_communication_messages message ON message.item_id = item.id
                 WHERE item.reply_thread_id IN (SELECT value FROM json_each(?))
                   AND message.author_participant_id IS NOT NULL
             )
             WHERE occurrence = 1
         )
         WHERE place <= ?
         ORDER BY thread_id, place",
    )
    .bind(json_list(
        &threads.iter().map(|thread| &thread.id).collect::<Vec<_>>(),
    )?)
    .bind(SUMMARY_AUTHORS)
    .fetch_all(pool)
    .await
    .map_err(persistence_error)?;
    let mut authors: HashMap<String, Vec<String>> = HashMap::new();
    for (thread_id, author_id) in rows {
        authors.entry(thread_id).or_default().push(author_id);
    }
    Ok(authors)
}

/// The references of one message revision, in their order.
#[derive(Debug, Default)]
pub(super) struct RevisionReferences {
    pub(super) references: Vec<ChatMessageReference>,
    /// What this device holds of each channel, task, and Notes page reference's target: its
    /// current name or title, or none when it is not on this device, as when it lives in a space
    /// this device does not hold or was deleted, archived, or trashed.
    pub(super) targets: Vec<ChatReferenceTargetRead>,
}

/// Reads the references of the message revisions `revision_ids`, by revision id.
pub(super) async fn read_revision_references(
    pool: &SqlitePool,
    revision_ids: &[&str],
) -> ChatResult<HashMap<String, RevisionReferences>> {
    if revision_ids.is_empty() {
        return Ok(HashMap::new());
    }
    // A person mention has no participant row except for the local person, so a missing row under
    // a person id is another person. A mention can also outlive its target when an enrolled device
    // deletes a named agent concurrently; only named agents are ever deleted, so any other missing
    // target is one.
    let rows = sqlx::query(
        "SELECT reference.message_revision_id, reference.id, reference.reference_kind,
                reference.label_snapshot, reference.plain_text_projection,
                reference.start_offset, reference.end_offset,
                mention.participant_id,
                coalesce(
                    participant.participant_kind,
                    CASE WHEN mention.participant_id LIKE 'person:%'
                         THEN 'human' ELSE 'ai_agent' END
                ) AS participant_kind,
                channel.channel_id,
                task.task_id,
                page.page_id,
                environment.execution_environment_id,
                coalesce(folder.working_folder_id, path.working_folder_id) AS working_folder_id,
                path.path_kind, path.relative_path,
                CASE reference.reference_kind
                    WHEN 'channel' THEN (
                        SELECT name FROM chat_channels WHERE id = channel.channel_id
                    )
                    WHEN 'task' THEN (
                        SELECT title FROM project_tasks
                        WHERE id = task.task_id AND archived_at IS NULL
                    )
                    WHEN 'notes_page' THEN (
                        SELECT title FROM notes_pages WHERE id = page.page_id AND in_trash = 0
                    )
                END AS target_title
         FROM chat_message_references reference
         LEFT JOIN chat_participant_reference_targets mention
           ON mention.reference_id = reference.id
         LEFT JOIN chat_participants participant ON participant.id = mention.participant_id
         LEFT JOIN chat_channel_reference_targets channel ON channel.reference_id = reference.id
         LEFT JOIN chat_working_folder_reference_targets folder
           ON folder.reference_id = reference.id
         LEFT JOIN chat_workspace_path_reference_targets path ON path.reference_id = reference.id
         LEFT JOIN chat_task_reference_targets task ON task.reference_id = reference.id
         LEFT JOIN chat_notes_page_reference_targets page ON page.reference_id = reference.id
         LEFT JOIN chat_execution_environment_reference_targets environment
           ON environment.reference_id = reference.id
         WHERE reference.message_revision_id IN (SELECT value FROM json_each(?))
         ORDER BY reference.message_revision_id, reference.ordinal, reference.id",
    )
    .bind(json_list(revision_ids)?)
    .fetch_all(pool)
    .await
    .map_err(persistence_error)?;
    let mut revisions: HashMap<String, RevisionReferences> = HashMap::new();
    for row in &rows {
        let revision_id: String = row
            .try_get("message_revision_id")
            .map_err(persistence_error)?;
        let reference = message_reference(row)?;
        let revision = revisions.entry(revision_id).or_default();
        if let ChatMessageReference::Channel { metadata, .. }
        | ChatMessageReference::Task { metadata, .. }
        | ChatMessageReference::NotesPage { metadata, .. } = &reference
        {
            revision.targets.push(ChatReferenceTargetRead {
                reference_id: metadata.reference_id.clone(),
                title: row.try_get("target_title").map_err(persistence_error)?,
            });
        }
        revision.references.push(reference);
    }
    Ok(revisions)
}

/// The reference `row` stores. A reference whose target row is missing fails the read.
fn message_reference(row: &SqliteRow) -> ChatResult<ChatMessageReference> {
    let target = |column: &str| -> ChatResult<String> {
        row.try_get::<Option<String>, _>(column)
            .map_err(persistence_error)?
            .ok_or_else(|| persistence_error(sqlx::Error::RowNotFound))
    };
    let metadata = ChatReferenceMetadata {
        reference_id: ChatMessageReferenceId::new(
            row.try_get::<String, _>("id").map_err(persistence_error)?,
        )
        .map_err(identifier_error)?,
        label_snapshot: row.try_get("label_snapshot").map_err(persistence_error)?,
        start_offset: u64_value(row.try_get("start_offset").map_err(persistence_error)?)?,
        end_offset: u64_value(row.try_get("end_offset").map_err(persistence_error)?)?,
        plain_text_projection: row
            .try_get("plain_text_projection")
            .map_err(persistence_error)?,
    };
    let kind: String = row.try_get("reference_kind").map_err(persistence_error)?;
    Ok(match kind.as_str() {
        "participant" => ChatMessageReference::Participant {
            metadata,
            participant_id: ChatParticipantId::new(target("participant_id")?)
                .map_err(identifier_error)?,
            participant_kind: parse_participant_kind(&target("participant_kind")?)?,
        },
        "channel" => ChatMessageReference::Channel {
            metadata,
            channel_id: ChatChannelId::new(target("channel_id")?).map_err(identifier_error)?,
        },
        "working_folder" => ChatMessageReference::WorkingFolder {
            metadata,
            working_folder_id: ProjectWorkingFolderId::new(target("working_folder_id")?)
                .map_err(identifier_error)?,
        },
        "workspace_path" => {
            let path_kind = match target("path_kind")?.as_str() {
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
                working_folder_id: ProjectWorkingFolderId::new(target("working_folder_id")?)
                    .map_err(identifier_error)?,
                path_kind,
                relative_path: target("relative_path")?,
            }
        }
        "task" => ChatMessageReference::Task {
            metadata,
            task_id: ProjectTaskId::new(target("task_id")?).map_err(identifier_error)?,
        },
        "notes_page" => ChatMessageReference::NotesPage {
            metadata,
            page_id: NotesPageId::new(target("page_id")?).map_err(identifier_error)?,
        },
        "execution_environment" => ChatMessageReference::ExecutionEnvironment {
            metadata,
            execution_environment_id: ChatExecutionEnvironmentId::new(target(
                "execution_environment_id",
            )?)
            .map_err(identifier_error)?,
        },
        _ => {
            return Err(ChatError::new(
                ChatErrorCode::Persistence,
                "Stored message reference kind is invalid",
                false,
            ));
        }
    })
}

/// Reads the attachment ids of the message revisions `revision_ids` in their order, by revision
/// id.
async fn read_attachment_ids(
    pool: &SqlitePool,
    revision_ids: &[&str],
) -> ChatResult<HashMap<String, Vec<ChatAttachmentId>>> {
    if revision_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query_as::<_, (String, String)>(
        "SELECT message_revision_id, attachment_id FROM chat_communication_attachment_references
         WHERE message_revision_id IN (SELECT value FROM json_each(?))
         ORDER BY message_revision_id, ordinal",
    )
    .bind(json_list(revision_ids)?)
    .fetch_all(pool)
    .await
    .map_err(persistence_error)?;
    let mut attachments: HashMap<String, Vec<ChatAttachmentId>> = HashMap::new();
    for (revision_id, attachment_id) in rows {
        attachments
            .entry(revision_id)
            .or_default()
            .push(ChatAttachmentId::new(attachment_id).map_err(identifier_error)?);
    }
    Ok(attachments)
}

/// The reactions on one message: each value in the order it was first left, with the people who
/// left it.
type ReactionsByValue = Vec<(String, Vec<String>)>;

/// Reads the reactions on the messages `item_ids`, by item id.
async fn read_reactions(
    pool: &SqlitePool,
    item_ids: &[&str],
) -> ChatResult<HashMap<String, ReactionsByValue>> {
    if item_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query_as::<_, (String, String, String)>(
        "SELECT message_item_id, emoji, person_id FROM chat_message_reactions
         WHERE message_item_id IN (SELECT value FROM json_each(?))
         ORDER BY message_item_id, created_at, person_id, emoji",
    )
    .bind(json_list(item_ids)?)
    .fetch_all(pool)
    .await
    .map_err(persistence_error)?;
    let mut reactions: HashMap<String, ReactionsByValue> = HashMap::new();
    for (item_id, value, person_id) in rows {
        let grouped = reactions.entry(item_id).or_default();
        match grouped.iter_mut().find(|(known, _)| *known == value) {
            Some((_, people)) => people.push(person_id),
            None => grouped.push((value, vec![person_id])),
        }
    }
    Ok(reactions)
}
