//! Durable scheduled organizational message delivery.
//!
//! A scheduled message replicates, but only its executing device sends it, retries it, or sends
//! it at once; that device keeps the claim, attempt count, and retry time in its local dispatch
//! row. Any device may edit or cancel a scheduled message. A repeating message stays scheduled
//! and posts once per occurrence.

mod proposals;
mod series;

#[cfg(desktop)]
use crate::chat::context::{AgentRuns, ChatStore};
pub(crate) use proposals::validate_proposed_schedule;
pub(super) use proposals::{
    confirm_schedule_proposal, dismiss_schedule_proposal, read_schedule_proposal_states,
};
pub(super) use series::{advance_claimed_series, finish_posted_occurrence};

use super::common::{
    AttachmentReferenceOwner, insert_attachment_references, new_id, serialization_error,
    this_device_id, validate_message_request, wire_participant_kind,
};
use super::direct::{
    PostDirectMessageCommand, ScheduleDirectMessageCommand, post_scheduled_direct_message,
};
use super::unattended_starts::{
    UnattendedStartRule, is_unattended_start_refusal, require_unattended_start,
};
use super::{
    PostOutcome, ScheduledSend, chat_pool, i64_value, identifier_error, now_timestamp,
    persistence_error, post_message, require_continuation_scope_is_unchanged, require_reply_thread,
    resolve_invoked_agent,
};
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use ganbaru_chat::coordination::contracts::*;
use ganbaru_chat::scheduling::{QuietPeriodState, RecurrenceSpec, validate_recurrence};
use ganbaru_chat_contracts::models::*;
use ganbaru_chat_contracts::unattended_starts::allows_unattended_starts;
use ganbaru_sync::domains::chat::{
    MAX_SCHEDULED_CONTENT_BYTES, MAX_SCHEDULED_REFERENCES, MAX_SCHEDULED_REQUEST_BYTES,
};
use series::{ClaimedSeries, PendingOccurrence, QuietGate, RECURRENCE_RULE_COLUMNS};
use sqlx::{Row, Sqlite, SqlitePool, Transaction};
use std::time::SystemTime;

const MIN_SCHEDULE_LEAD_SECONDS: i64 = 30;
const MAX_SCHEDULE_DAYS: i64 = 366;
const MAX_SCHEDULE_DISPATCH_ATTEMPTS: i64 = 3;
const SCHEDULE_RETRY_SECONDS: i64 = 60;

/// Refuses a scheduled `request` that chooses how its reply reaches active work: the send
/// happens later, when the work it would steer or queue behind may have settled.
pub(super) fn refuse_scheduled_post_choices(request: &PostChatMessageCommand) -> ChatResult<()> {
    if request.followup_routing.is_some() {
        return Err(ChatError::validation(
            "followupRouting",
            "A scheduled message cannot choose Steer now or Queue",
        ));
    }
    Ok(())
}

/// Schedules `request` for delivery. The scheduling device sends it: it records itself as the
/// executing device and keeps the claim and retry state in its local dispatch row.
pub(super) async fn schedule_message(
    store: &ChatStore,
    db_url: String,
    request: ScheduleChatMessageCommand,
) -> ChatResult<ChatScheduledMessageRead> {
    let device_id = this_device_id(store)?;
    let pool = chat_pool(store, db_url).await?;
    store_scheduled(
        &pool,
        &device_id,
        NewScheduled {
            scheduled_message_id: request.scheduled_message_id,
            scheduled_for: request.scheduled_for,
            recurrence: request.recurrence,
            request: StoredRequest::Channel(request.message),
        },
    )
    .await
}

/// Schedules the direct message `request` for delivery from `device_id`. The row stays in its
/// author's personal space, so the other person sees nothing until it posts.
pub(super) async fn schedule_direct_message(
    pool: &SqlitePool,
    device_id: &str,
    request: ScheduleDirectMessageCommand,
) -> ChatResult<ChatScheduledMessageRead> {
    store_scheduled(
        pool,
        device_id,
        NewScheduled {
            scheduled_message_id: request.scheduled_message_id,
            scheduled_for: request.scheduled_for,
            recurrence: request.recurrence,
            request: StoredRequest::Direct(request.message),
        },
    )
    .await
}

/// A scheduled message about to be stored.
struct NewScheduled {
    scheduled_message_id: ChatScheduledMessageId,
    scheduled_for: UtcTimestamp,
    recurrence: Option<RecurrenceSpec>,
    request: StoredRequest,
}

/// The request a scheduled message stores, by where its row sends it.
pub(super) enum StoredRequest {
    /// A post to a channel, optionally in a reply thread.
    Channel(PostChatMessageCommand),
    /// A post to a direct conversation.
    Direct(PostDirectMessageCommand),
}

impl StoredRequest {
    /// Parses `request_data` as the request of a row that names a direct conversation when
    /// `direct` is set, and a channel otherwise.
    pub(super) fn parse(direct: bool, request_data: &str) -> ChatResult<Self> {
        if direct {
            serde_json::from_str(request_data).map(Self::Direct)
        } else {
            serde_json::from_str(request_data).map(Self::Channel)
        }
        .map_err(serialization_error)
    }

    fn client_command_id(&self) -> &ChatCommandId {
        match self {
            Self::Channel(request) => &request.client_command_id,
            Self::Direct(request) => &request.client_command_id,
        }
    }

    fn channel_id(&self) -> Option<&ChatChannelId> {
        match self {
            Self::Channel(request) => Some(&request.channel_id),
            Self::Direct(_) => None,
        }
    }

    fn direct_conversation_id(&self) -> Option<&ChatConversationId> {
        match self {
            Self::Channel(_) => None,
            Self::Direct(request) => Some(&request.conversation_id),
        }
    }

    fn reply_thread_id(&self) -> Option<&ChatReplyThreadId> {
        match self {
            Self::Channel(request) => request.reply_thread_id.as_ref(),
            Self::Direct(_) => None,
        }
    }

    fn attachment_ids(&self) -> &[ChatAttachmentId] {
        match self {
            Self::Channel(request) => &request.attachment_ids,
            Self::Direct(request) => &request.attachment_ids,
        }
    }

    fn references(&self) -> &[ChatMessageReference] {
        match self {
            Self::Channel(request) => &request.references,
            Self::Direct(request) => &request.references,
        }
    }

    /// Checks the request on its own and returns the text it stores.
    fn validate(&self) -> ChatResult<String> {
        match self {
            Self::Channel(request) => validate_scheduled_message(request),
            Self::Direct(request) => {
                super::direct::validate_direct_message(request)?;
                let serialized = serde_json::to_string(request).map_err(serialization_error)?;
                validate_scheduled_content(&serialized, &request.references)?;
                Ok(serialized)
            }
        }
    }

    /// Refuses a request whose destination cannot take it now, such as a direct conversation
    /// whose other person this vault blocks, and returns the conversation it posts to.
    async fn require_destination(&self, pool: &SqlitePool) -> ChatResult<ChatConversationId> {
        match self {
            Self::Channel(request) => {
                require_scheduled_destination(pool, request, allows_unattended_starts).await
            }
            Self::Direct(request) => {
                super::direct::read_direct_conversation(pool, &request.conversation_id).await?;
                super::direct::require_direct_open(pool, request.conversation_id.as_str()).await?;
                Ok(request.conversation_id.clone())
            }
        }
    }

    /// Refuses another repeating message once the destination holds as many as it can.
    async fn require_series_room(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
    ) -> ChatResult<()> {
        match self {
            Self::Channel(request) => {
                series::require_series_room(transaction, &request.channel_id).await
            }
            Self::Direct(request) => {
                series::require_direct_series_room(transaction, &request.conversation_id).await
            }
        }
    }
}

/// Stores `scheduled` with `device_id` as its executing device and a local dispatch row due at
/// its first delivery. Storing the same request again returns the stored message.
async fn store_scheduled(
    pool: &SqlitePool,
    device_id: &str,
    scheduled: NewScheduled,
) -> ChatResult<ChatScheduledMessageRead> {
    let NewScheduled {
        scheduled_message_id,
        scheduled_for,
        recurrence,
        request,
    } = scheduled;
    let serialized = request.validate()?;
    let now = now_timestamp()?;
    let first_occurrence_at = validate_schedule(&scheduled_for, recurrence.as_ref(), &now)?;
    let conversation_id = request.require_destination(pool).await?;
    validate_scheduled_attachments(pool, request.attachment_ids()).await?;
    if let Some(existing) =
        sqlx::query("SELECT request_data, scheduled_for FROM chat_scheduled_messages WHERE id = ?")
            .bind(scheduled_message_id.as_str())
            .fetch_optional(pool)
            .await
            .map_err(persistence_error)?
    {
        let existing_request: String = existing
            .try_get("request_data")
            .map_err(persistence_error)?;
        let existing_schedule: String = existing
            .try_get("scheduled_for")
            .map_err(persistence_error)?;
        let existing_recurrence = series::read_series(pool, &scheduled_message_id)
            .await?
            .map(|series| series.spec);
        if existing_request == serialized
            && existing_schedule == scheduled_for.as_str()
            && existing_recurrence == recurrence
        {
            return read_scheduled_message(pool, &scheduled_message_id).await;
        }
        return Err(ChatError::new(
            ChatErrorCode::Conflict,
            "Scheduled message ID already belongs to another request",
            false,
        ));
    }
    let mut transaction = pool.begin().await.map_err(persistence_error)?;
    if recurrence.is_some() {
        request.require_series_room(&mut transaction).await?;
    }
    sqlx::query(
        "INSERT INTO chat_scheduled_messages
            (id, client_command_id, channel_id, direct_conversation_id, reply_thread_id,
             executing_device_id, request_data, scheduled_for, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(scheduled_message_id.as_str())
    .bind(request.client_command_id().as_str())
    .bind(request.channel_id().map(ChatChannelId::as_str))
    .bind(
        request
            .direct_conversation_id()
            .map(ChatConversationId::as_str),
    )
    .bind(request.reply_thread_id().map(ChatReplyThreadId::as_str))
    .bind(device_id)
    .bind(&serialized)
    .bind(scheduled_for.as_str())
    .bind(now.as_str())
    .bind(now.as_str())
    .execute(&mut *transaction)
    .await
    .map_err(persistence_error)?;
    sqlx::query(
        "INSERT INTO chat_scheduled_message_dispatch
            (scheduled_message_id, attempt_count, available_at, updated_at)
         VALUES (?, 0, ?, ?)",
    )
    .bind(scheduled_message_id.as_str())
    .bind(
        first_occurrence_at
            .as_deref()
            .unwrap_or(scheduled_for.as_str()),
    )
    .bind(now.as_str())
    .execute(&mut *transaction)
    .await
    .map_err(persistence_error)?;
    if let (Some(spec), Some(first_at)) = (recurrence.as_ref(), &first_occurrence_at) {
        series::insert_series(
            &mut transaction,
            &scheduled_message_id,
            spec,
            first_at,
            &now,
        )
        .await?;
    }
    insert_attachment_references(
        &mut transaction,
        AttachmentReferenceOwner::ScheduledMessage,
        scheduled_message_id.as_str(),
        request.attachment_ids(),
    )
    .await?;
    for (index, reference) in request.references().iter().enumerate() {
        insert_scheduled_reference(
            &mut transaction,
            &scheduled_message_id,
            &conversation_id,
            reference,
            index,
        )
        .await?;
    }
    transaction.commit().await.map_err(persistence_error)?;
    read_scheduled_message(pool, &scheduled_message_id).await
}

/// Checks the scheduled `message` on its own and returns the request it stores.
fn validate_scheduled_message(message: &PostChatMessageCommand) -> ChatResult<String> {
    validate_message_request(message)?;
    refuse_scheduled_post_choices(message)?;
    let serialized = serde_json::to_string(message).map_err(serialization_error)?;
    validate_scheduled_content(&serialized, &message.references)?;
    Ok(serialized)
}

/// Checks the delivery time `scheduled_for` and the repeat rule `recurrence` at `now`, and
/// returns when a repeating message first posts.
fn validate_schedule(
    scheduled_for: &UtcTimestamp,
    recurrence: Option<&RecurrenceSpec>,
    now: &UtcTimestamp,
) -> ChatResult<Option<String>> {
    validate_scheduled_for(scheduled_for, now)?;
    recurrence
        .map(|spec| {
            validate_recurrence(spec)?;
            series::first_occurrence_at(spec, scheduled_for)
        })
        .transpose()
}

/// Refuses a scheduled `message` whose channel is archived, whose reply thread is not in the
/// channel's conversation, whose mentions would widen the scope of work it continues, or whose
/// agent `rule` does not let a timer start, and returns the channel's conversation.
pub(super) async fn require_scheduled_destination(
    pool: &SqlitePool,
    message: &PostChatMessageCommand,
    rule: UnattendedStartRule,
) -> ChatResult<ChatConversationId> {
    let channel = super::super::channels::read_channel(pool, &message.channel_id).await?;
    if channel.archived_at.is_some() {
        return Err(ChatError::new(
            ChatErrorCode::Conflict,
            "Restore the channel before scheduling a message",
            true,
        ));
    }
    if let Some(reply_thread_id) = message.reply_thread_id.as_ref() {
        require_reply_thread(pool, reply_thread_id, &channel.conversation_id).await?;
    }
    let resolved_invocation = resolve_invoked_agent(
        pool,
        &channel.conversation_id,
        message.reply_thread_id.as_ref(),
        &message.references,
    )
    .await?;
    require_continuation_scope_is_unchanged(
        resolved_invocation
            .as_ref()
            .and_then(|invocation| invocation.active_assignment.as_ref())
            .is_some(),
        &message.references,
    )?;
    if let Some(invocation) = resolved_invocation.as_ref() {
        let mut connection = pool.acquire().await.map_err(persistence_error)?;
        require_unattended_start(&mut connection, &invocation.agent_id, rule).await?;
    }
    Ok(channel.conversation_id)
}

/// Refuses a scheduled request whose stored content would not fit one sync operation: the
/// serialized request within [`MAX_SCHEDULED_REQUEST_BYTES`], at most
/// [`MAX_SCHEDULED_REFERENCES`] mentions, and the request with its mentions within
/// [`MAX_SCHEDULED_CONTENT_BYTES`]. The serialized mentions overstate their stored encoding, so
/// an accepted request always replicates.
pub(super) fn validate_scheduled_content(
    serialized_request: &str,
    references: &[ChatMessageReference],
) -> ChatResult<()> {
    if references.len() > MAX_SCHEDULED_REFERENCES {
        return Err(ChatError::validation(
            "references",
            "A scheduled message has too many mentions",
        ));
    }
    let references_bytes = serde_json::to_string(references)
        .map_err(serialization_error)?
        .len();
    if serialized_request.len() > MAX_SCHEDULED_REQUEST_BYTES
        || serialized_request.len().saturating_add(references_bytes) > MAX_SCHEDULED_CONTENT_BYTES
    {
        return Err(ChatError::validation(
            "message",
            "This message is too large to schedule",
        ));
    }
    Ok(())
}

/// What one stored scheduled mention points at. Stored mentions keep no reference id, so this is
/// what binds a mention to the stored request.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct ScheduledReferenceTarget {
    pub(super) kind: String,
    pub(super) participant_id: Option<String>,
    pub(super) participant_kind: Option<String>,
    pub(super) channel_id: Option<String>,
    pub(super) working_folder_id: Option<String>,
    pub(super) path_kind: Option<String>,
    pub(super) relative_path: Option<String>,
    pub(super) execution_environment_id: Option<String>,
    pub(super) task_id: Option<String>,
    pub(super) page_id: Option<String>,
    /// The person a person mention names, who needs no participant row.
    pub(super) person_id: Option<String>,
}

/// The columns a stored mention of `reference` holds. A person mention keeps its person in
/// `person_id`, since people of a shared space have no participant row on each other's devices.
pub(super) fn scheduled_reference_target(
    reference: &ChatMessageReference,
) -> ScheduledReferenceTarget {
    match reference {
        ChatMessageReference::Participant {
            participant_id,
            participant_kind,
            ..
        } if super::direct::is_person_mention(reference) => ScheduledReferenceTarget {
            kind: "participant".to_owned(),
            participant_kind: Some(wire_participant_kind(*participant_kind).to_owned()),
            person_id: Some(participant_id.as_str().to_owned()),
            ..Default::default()
        },
        ChatMessageReference::Participant {
            participant_id,
            participant_kind,
            ..
        } => ScheduledReferenceTarget {
            kind: "participant".to_owned(),
            participant_id: Some(participant_id.as_str().to_owned()),
            participant_kind: Some(wire_participant_kind(*participant_kind).to_owned()),
            ..Default::default()
        },
        ChatMessageReference::Channel { channel_id, .. } => ScheduledReferenceTarget {
            kind: "channel".to_owned(),
            channel_id: Some(channel_id.as_str().to_owned()),
            ..Default::default()
        },
        ChatMessageReference::WorkingFolder {
            working_folder_id, ..
        } => ScheduledReferenceTarget {
            kind: "working_folder".to_owned(),
            working_folder_id: Some(working_folder_id.as_str().to_owned()),
            ..Default::default()
        },
        ChatMessageReference::WorkspacePath {
            working_folder_id,
            path_kind,
            relative_path,
            ..
        } => ScheduledReferenceTarget {
            kind: "workspace_path".to_owned(),
            working_folder_id: Some(working_folder_id.as_str().to_owned()),
            path_kind: Some(
                match path_kind {
                    ChatWorkspacePathKind::File => "file",
                    ChatWorkspacePathKind::Folder => "folder",
                }
                .to_owned(),
            ),
            relative_path: Some(relative_path.clone()),
            ..Default::default()
        },
        ChatMessageReference::ExecutionEnvironment {
            execution_environment_id,
            ..
        } => ScheduledReferenceTarget {
            kind: "execution_environment".to_owned(),
            execution_environment_id: Some(execution_environment_id.as_str().to_owned()),
            ..Default::default()
        },
        ChatMessageReference::Task { task_id, .. } => ScheduledReferenceTarget {
            kind: "task".to_owned(),
            task_id: Some(task_id.as_str().to_owned()),
            ..Default::default()
        },
        ChatMessageReference::NotesPage { page_id, .. } => ScheduledReferenceTarget {
            kind: "notes_page".to_owned(),
            page_id: Some(page_id.as_str().to_owned()),
            ..Default::default()
        },
    }
}

/// Stores `reference` as mention `ordinal` of `scheduled_message_id`, which posts to
/// `conversation_id`. A person mention must name someone who reads that conversation, as posting
/// checks again; any other participant mention must name a participant row of its kind.
pub(super) async fn insert_scheduled_reference(
    transaction: &mut Transaction<'_, Sqlite>,
    scheduled_message_id: &ChatScheduledMessageId,
    conversation_id: &ChatConversationId,
    reference: &ChatMessageReference,
    ordinal: usize,
) -> ChatResult<()> {
    let metadata = reference.metadata();
    match reference {
        ChatMessageReference::Participant { participant_id, .. }
            if super::direct::is_person_mention(reference) =>
        {
            crate::chat::shared_authors::require_conversation_reader_on(
                transaction,
                conversation_id.as_str(),
                participant_id.as_str(),
            )
            .await?;
        }
        ChatMessageReference::Participant {
            participant_id,
            participant_kind,
            ..
        } => {
            let stored_kind = sqlx::query_scalar::<_, String>(
                "SELECT participant_kind FROM chat_participants WHERE id = ?",
            )
            .bind(participant_id.as_str())
            .fetch_optional(&mut **transaction)
            .await
            .map_err(persistence_error)?
            .ok_or_else(|| {
                ChatError::validation("references", "Referenced participant was not found")
            })?;
            if stored_kind != wire_participant_kind(*participant_kind) {
                return Err(ChatError::validation(
                    "references",
                    "Referenced participant identity is stale",
                ));
            }
        }
        _ => {}
    }
    let target = scheduled_reference_target(reference);
    sqlx::query(
        "INSERT INTO chat_scheduled_message_references
            (scheduled_message_id, reference_kind, label_snapshot,
             plain_text_projection, start_offset, end_offset, participant_id,
             participant_kind, channel_id, working_folder_id, path_kind,
             relative_path, execution_environment_id, task_id, page_id, person_id, ordinal)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(scheduled_message_id.as_str())
    .bind(&target.kind)
    .bind(&metadata.label_snapshot)
    .bind(&metadata.plain_text_projection)
    .bind(i64_value(metadata.start_offset)?)
    .bind(i64_value(metadata.end_offset)?)
    .bind(&target.participant_id)
    .bind(&target.participant_kind)
    .bind(&target.channel_id)
    .bind(&target.working_folder_id)
    .bind(&target.path_kind)
    .bind(&target.relative_path)
    .bind(&target.execution_environment_id)
    .bind(&target.task_id)
    .bind(&target.page_id)
    .bind(&target.person_id)
    .bind(i64::try_from(ordinal).unwrap_or(i64::MAX))
    .execute(&mut **transaction)
    .await
    .map_err(persistence_error)?;
    Ok(())
}

pub(super) async fn list_scheduled_messages(
    store: &ChatStore,
    db_url: String,
    channel_id: ChatChannelId,
    reply_thread_id: Option<ChatReplyThreadId>,
) -> ChatResult<Vec<ChatScheduledMessageRead>> {
    let pool = chat_pool(store, db_url).await?;
    super::super::channels::read_channel(&pool, &channel_id).await?;
    let ids = sqlx::query_scalar::<_, String>(
        "SELECT scheduled.id FROM chat_scheduled_messages scheduled
         LEFT JOIN chat_scheduled_message_recurrences recurrence
           ON recurrence.scheduled_message_id = scheduled.id
         WHERE scheduled.channel_id = ?
           AND ((? IS NULL AND scheduled.reply_thread_id IS NULL)
             OR scheduled.reply_thread_id = ?)
         ORDER BY coalesce(recurrence.next_occurrence_at, scheduled.scheduled_for),
                  scheduled.created_at, scheduled.id
         LIMIT 100",
    )
    .bind(channel_id.as_str())
    .bind(reply_thread_id.as_ref().map(ChatReplyThreadId::as_str))
    .bind(reply_thread_id.as_ref().map(ChatReplyThreadId::as_str))
    .fetch_all(&pool)
    .await
    .map_err(persistence_error)?;
    read_scheduled_messages(&pool, ids).await
}

/// Lists the messages waiting to be sent to direct conversation `conversation_id`, soonest
/// first.
pub(super) async fn list_scheduled_direct_messages(
    pool: &SqlitePool,
    conversation_id: &ChatConversationId,
) -> ChatResult<Vec<ChatScheduledMessageRead>> {
    super::direct::read_direct_conversation(pool, conversation_id).await?;
    let ids = sqlx::query_scalar::<_, String>(
        "SELECT scheduled.id FROM chat_scheduled_messages scheduled
         LEFT JOIN chat_scheduled_message_recurrences recurrence
           ON recurrence.scheduled_message_id = scheduled.id
         WHERE scheduled.direct_conversation_id = ?
         ORDER BY coalesce(recurrence.next_occurrence_at, scheduled.scheduled_for),
                  scheduled.created_at, scheduled.id
         LIMIT 100",
    )
    .bind(conversation_id.as_str())
    .fetch_all(pool)
    .await
    .map_err(persistence_error)?;
    read_scheduled_messages(pool, ids).await
}

/// Reads the scheduled messages `ids` in order.
async fn read_scheduled_messages(
    pool: &SqlitePool,
    ids: Vec<String>,
) -> ChatResult<Vec<ChatScheduledMessageRead>> {
    let mut scheduled = Vec::with_capacity(ids.len());
    for id in ids {
        scheduled.push(
            read_scheduled_message(
                pool,
                &ChatScheduledMessageId::new(id).map_err(identifier_error)?,
            )
            .await?,
        );
    }
    Ok(scheduled)
}

fn scheduled_not_found() -> ChatError {
    ChatError::new(
        ChatErrorCode::NotFound,
        "Scheduled message was not found",
        true,
    )
}

fn scheduled_busy() -> ChatError {
    ChatError::new(
        ChatErrorCode::Busy,
        "This scheduled message is already being sent",
        true,
    )
}

/// Cancels a scheduled message from any device. Only a send this device has claimed refuses the
/// cancel; a send claimed on the executing device fails to post once the cancel reaches it.
pub(super) async fn cancel_scheduled_message(
    store: &ChatStore,
    db_url: String,
    scheduled_message_id: ChatScheduledMessageId,
) -> ChatResult<()> {
    let pool = chat_pool(store, db_url).await?;
    remove_scheduled_message(&pool, &scheduled_message_id).await
}

/// Deletes scheduled message `scheduled_message_id` unless this device is sending it, and
/// releases the attachments only it referenced.
pub(super) async fn remove_scheduled_message(
    pool: &SqlitePool,
    scheduled_message_id: &ChatScheduledMessageId,
) -> ChatResult<()> {
    let now = now_timestamp()?;
    let mut transaction = pool.begin().await.map_err(persistence_error)?;
    let attachment_ids = sqlx::query_scalar::<_, String>(
        "SELECT attachment_id FROM chat_scheduled_message_attachment_references
         WHERE scheduled_message_id = ?",
    )
    .bind(scheduled_message_id.as_str())
    .fetch_all(&mut *transaction)
    .await
    .map_err(persistence_error)?;
    let deleted = sqlx::query(
        "DELETE FROM chat_scheduled_messages
         WHERE id = ?1 AND NOT EXISTS (
           SELECT 1 FROM chat_scheduled_message_dispatch dispatch
           WHERE dispatch.scheduled_message_id = ?1 AND dispatch.claim_token IS NOT NULL
         )",
    )
    .bind(scheduled_message_id.as_str())
    .execute(&mut *transaction)
    .await
    .map_err(persistence_error)?
    .rows_affected();
    if deleted == 0 {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM chat_scheduled_messages WHERE id = ?)")
                .bind(scheduled_message_id.as_str())
                .fetch_one(&mut *transaction)
                .await
                .map_err(persistence_error)?;
        return Err(if exists {
            scheduled_busy()
        } else {
            scheduled_not_found()
        });
    }
    for attachment_id in attachment_ids {
        mark_attachment_unreferenced_if_unused(&mut transaction, &attachment_id, &now).await?;
    }
    transaction.commit().await.map_err(persistence_error)?;
    Ok(())
}

/// Replaces the content, delivery time, and repeat rule of a scheduled message from any device.
/// The message keeps its id, client command id, channel, reply thread, and executing device, so
/// its eventual post stays idempotent. A message this device is sending refuses the edit, and a
/// message already sent or cancelled is not found.
///
/// The request, its mentions, and its attachments replace the stored content as one unit, so a
/// concurrent edit on another device resolves to one whole edit. A repeating message keeps its
/// count of posted occurrences; a changed rule or time makes its pending occurrence the first
/// the rule names at or after `scheduled_for`.
pub(super) async fn update_scheduled_message(
    store: &ChatStore,
    db_url: String,
    request: UpdateScheduledChatMessageCommand,
) -> ChatResult<ChatScheduledMessageRead> {
    let pool = chat_pool(store, db_url).await?;
    let now = now_timestamp()?;
    apply_scheduled_update(&pool, request, &now).await
}

/// Applies the edit `request` at `now`.
pub(super) async fn apply_scheduled_update(
    pool: &SqlitePool,
    request: UpdateScheduledChatMessageCommand,
    now: &UtcTimestamp,
) -> ChatResult<ChatScheduledMessageRead> {
    let pool = pool.clone();
    let now = now.clone();
    let scheduled_message_id = request.scheduled_message_id.clone();
    let stored = sqlx::query(
        "SELECT request_data, scheduled_for, direct_conversation_id IS NOT NULL AS direct
         FROM chat_scheduled_messages WHERE id = ?",
    )
    .bind(scheduled_message_id.as_str())
    .fetch_optional(&pool)
    .await
    .map_err(persistence_error)?
    .ok_or_else(scheduled_not_found)?;
    let stored_request: String = stored.try_get("request_data").map_err(persistence_error)?;
    let stored_scheduled_for: String =
        stored.try_get("scheduled_for").map_err(persistence_error)?;
    let previous = StoredRequest::parse(
        stored.try_get("direct").map_err(persistence_error)?,
        &stored_request,
    )?;
    let previous_series = series::read_series(&pool, &scheduled_message_id).await?;
    let attachments_changed = previous.attachment_ids() != request.attachment_ids.as_slice();
    let message = match previous {
        StoredRequest::Channel(previous) => StoredRequest::Channel(PostChatMessageCommand {
            client_command_id: previous.client_command_id,
            channel_id: previous.channel_id,
            reply_thread_id: previous.reply_thread_id,
            normalized_markdown: request.normalized_markdown,
            rich_content: request.rich_content,
            attachment_ids: request.attachment_ids,
            references: request.references,
            execution_target: previous.execution_target,
            also_send_to_channel: request.also_send_to_channel,
            followup_routing: None,
        }),
        StoredRequest::Direct(previous) => {
            if request.also_send_to_channel {
                return Err(ChatError::validation(
                    "alsoSendToChannel",
                    "A direct message has no channel to also send to",
                ));
            }
            StoredRequest::Direct(PostDirectMessageCommand {
                client_command_id: previous.client_command_id,
                conversation_id: previous.conversation_id,
                normalized_markdown: request.normalized_markdown,
                rich_content: request.rich_content,
                attachment_ids: request.attachment_ids,
                references: request.references,
            })
        }
    };
    let serialized = message.validate()?;
    let timing = scheduled_timing_change(
        &request.scheduled_for,
        request.recurrence.as_ref(),
        &stored_scheduled_for,
        previous_series.as_ref(),
        &now,
    )?;
    let rule_changed =
        previous_series.as_ref().map(|series| &series.spec) != request.recurrence.as_ref();
    if serialized == stored_request && timing.is_none() && !rule_changed {
        return read_scheduled_message(&pool, &scheduled_message_id).await;
    }
    let conversation_id = message.require_destination(&pool).await?;
    if attachments_changed {
        validate_scheduled_attachments(&pool, message.attachment_ids()).await?;
    }
    let mut transaction = pool.begin().await.map_err(persistence_error)?;
    let updated = sqlx::query(
        "UPDATE chat_scheduled_messages
         SET request_data = ?1, scheduled_for = ?2, updated_at = ?3
         WHERE id = ?4 AND NOT EXISTS (
           SELECT 1 FROM chat_scheduled_message_dispatch dispatch
           WHERE dispatch.scheduled_message_id = ?4 AND dispatch.claim_token IS NOT NULL
         )",
    )
    .bind(&serialized)
    .bind(timing.as_ref().map_or(stored_scheduled_for.as_str(), |_| {
        request.scheduled_for.as_str()
    }))
    .bind(now.as_str())
    .bind(scheduled_message_id.as_str())
    .execute(&mut *transaction)
    .await
    .map_err(persistence_error)?;
    if updated.rows_affected() != 1 {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM chat_scheduled_messages WHERE id = ?)")
                .bind(scheduled_message_id.as_str())
                .fetch_one(&mut *transaction)
                .await
                .map_err(persistence_error)?;
        return Err(if exists {
            scheduled_busy()
        } else {
            scheduled_not_found()
        });
    }
    sqlx::query("DELETE FROM chat_scheduled_message_references WHERE scheduled_message_id = ?")
        .bind(scheduled_message_id.as_str())
        .execute(&mut *transaction)
        .await
        .map_err(persistence_error)?;
    for (index, reference) in message.references().iter().enumerate() {
        insert_scheduled_reference(
            &mut transaction,
            &scheduled_message_id,
            &conversation_id,
            reference,
            index,
        )
        .await?;
    }
    if attachments_changed {
        replace_scheduled_attachments(
            &mut transaction,
            &scheduled_message_id,
            message.attachment_ids(),
            &now,
        )
        .await?;
    }
    let due_at = match (request.recurrence.as_ref(), previous_series.as_ref()) {
        (None, None) => timing
            .as_ref()
            .map(|_| request.scheduled_for.as_str().to_owned()),
        (None, Some(_)) => {
            series::delete_series(&mut transaction, &scheduled_message_id).await?;
            Some(request.scheduled_for.as_str().to_owned())
        }
        (Some(spec), None) => {
            message.require_series_room(&mut transaction).await?;
            let first_at = timing
                .clone()
                .unwrap_or_else(|| request.scheduled_for.as_str().to_owned());
            series::insert_series(
                &mut transaction,
                &scheduled_message_id,
                spec,
                &first_at,
                &now,
            )
            .await?;
            Some(first_at)
        }
        (Some(spec), Some(_)) => match timing.as_ref() {
            Some(next_at) => {
                series::reschedule_series(
                    &mut transaction,
                    &scheduled_message_id,
                    rule_changed.then_some(spec),
                    next_at,
                    &now,
                )
                .await?;
                Some(next_at.clone())
            }
            None => None,
        },
    };
    if let Some(due_at) = due_at.as_deref() {
        sqlx::query(
            "UPDATE chat_scheduled_message_dispatch
             SET available_at = ?1, attempt_count = 0, deferred_until = NULL, updated_at = ?2
             WHERE scheduled_message_id = ?3 AND claim_token IS NULL",
        )
        .bind(due_at)
        .bind(now.as_str())
        .bind(scheduled_message_id.as_str())
        .execute(&mut *transaction)
        .await
        .map_err(persistence_error)?;
    }
    transaction.commit().await.map_err(persistence_error)?;
    read_scheduled_message(&pool, &scheduled_message_id).await
}

/// When a scheduled message edited to `scheduled_for` on the rule `recurrence` is next due, or
/// `None` when the edit keeps its timing: the same rule and pending occurrence for a repeating
/// message, or the same delivery time for a one-time one. Changed timing must be valid at `now`.
fn scheduled_timing_change(
    scheduled_for: &UtcTimestamp,
    recurrence: Option<&RecurrenceSpec>,
    stored_scheduled_for: &str,
    stored_series: Option<&series::StoredSeries>,
    now: &UtcTimestamp,
) -> ChatResult<Option<String>> {
    let unchanged = match (recurrence, stored_series) {
        (None, None) => scheduled_for.as_str() == stored_scheduled_for,
        (Some(spec), Some(stored)) if *spec == stored.spec => {
            series::first_occurrence_at(spec, scheduled_for)? == stored.next_occurrence_at
        }
        _ => false,
    };
    if unchanged {
        return Ok(None);
    }
    let first_at = validate_schedule(scheduled_for, recurrence, now)?;
    Ok(Some(
        first_at.unwrap_or_else(|| scheduled_for.as_str().to_owned()),
    ))
}

/// Replaces the attachments of `scheduled_message_id` with `attachment_ids`, marking each one
/// it no longer holds unreferenced when nothing else does.
async fn replace_scheduled_attachments(
    transaction: &mut Transaction<'_, Sqlite>,
    scheduled_message_id: &ChatScheduledMessageId,
    attachment_ids: &[ChatAttachmentId],
    now: &UtcTimestamp,
) -> ChatResult<()> {
    let removed = sqlx::query_scalar::<_, String>(
        "DELETE FROM chat_scheduled_message_attachment_references
         WHERE scheduled_message_id = ? RETURNING attachment_id",
    )
    .bind(scheduled_message_id.as_str())
    .fetch_all(&mut **transaction)
    .await
    .map_err(persistence_error)?;
    insert_attachment_references(
        transaction,
        AttachmentReferenceOwner::ScheduledMessage,
        scheduled_message_id.as_str(),
        attachment_ids,
    )
    .await?;
    for attachment_id in removed {
        if !attachment_ids
            .iter()
            .any(|kept| kept.as_str() == attachment_id)
        {
            mark_attachment_unreferenced_if_unused(transaction, &attachment_id, now).await?;
        }
    }
    Ok(())
}

/// Refuses work on the scheduled message `scheduled_message_id` unless the device `device_id`
/// sends it: it is the recorded executing device, or no device is recorded and this device holds
/// the message's local dispatch row.
pub(super) async fn require_scheduled_executor(
    pool: &SqlitePool,
    scheduled_message_id: &ChatScheduledMessageId,
    device_id: &str,
) -> ChatResult<()> {
    let row = sqlx::query(
        "SELECT scheduled.executing_device_id,
                EXISTS(
                  SELECT 1 FROM chat_scheduled_message_dispatch dispatch
                  WHERE dispatch.scheduled_message_id = scheduled.id
                ) AS dispatches_here
         FROM chat_scheduled_messages scheduled WHERE scheduled.id = ?",
    )
    .bind(scheduled_message_id.as_str())
    .fetch_optional(pool)
    .await
    .map_err(persistence_error)?
    .ok_or_else(scheduled_not_found)?;
    let executing: Option<String> = row
        .try_get("executing_device_id")
        .map_err(persistence_error)?;
    let executes_here = match executing {
        Some(executing) => executing == device_id,
        None => row
            .try_get::<bool, _>("dispatches_here")
            .map_err(persistence_error)?,
    };
    if executes_here {
        Ok(())
    } else {
        Err(ChatError::new(
            ChatErrorCode::Conflict,
            "Another device sends this scheduled message",
            true,
        ))
    }
}

/// Makes the failed scheduled message `scheduled_message_id` due again on its executing device.
pub(super) async fn retry_scheduled_message(
    store: &ChatStore,
    db_url: String,
    scheduled_message_id: ChatScheduledMessageId,
) -> ChatResult<ChatScheduledMessageRead> {
    let device_id = this_device_id(store)?;
    let pool = chat_pool(store, db_url).await?;
    let now = now_timestamp()?;
    require_scheduled_executor(&pool, &scheduled_message_id, &device_id).await?;
    let mut transaction = pool.begin().await.map_err(persistence_error)?;
    let updated = sqlx::query(
        "UPDATE chat_scheduled_messages
         SET failed_at = NULL, last_error = NULL, updated_at = ?
         WHERE id = ? AND failed_at IS NOT NULL",
    )
    .bind(now.as_str())
    .bind(scheduled_message_id.as_str())
    .execute(&mut *transaction)
    .await
    .map_err(persistence_error)?;
    if updated.rows_affected() != 1 {
        return Err(ChatError::new(
            ChatErrorCode::Conflict,
            "Only a failed scheduled message can be retried",
            true,
        ));
    }
    sqlx::query(
        "INSERT INTO chat_scheduled_message_dispatch
            (scheduled_message_id, attempt_count, available_at, updated_at)
         VALUES (?1, 0, ?2, ?2)
         ON CONFLICT(scheduled_message_id) DO UPDATE SET
            attempt_count = 0, available_at = excluded.available_at, claimed_at = NULL,
            claim_token = NULL, updated_at = excluded.updated_at",
    )
    .bind(scheduled_message_id.as_str())
    .bind(now.as_str())
    .execute(&mut *transaction)
    .await
    .map_err(persistence_error)?;
    transaction.commit().await.map_err(persistence_error)?;
    read_scheduled_message(&pool, &scheduled_message_id).await
}

/// Sends the scheduled message `scheduled_message_id` at once from its executing device. A
/// repeating message posts its pending occurrence now and stays scheduled for the next one.
pub(super) async fn send_scheduled_message_now(
    runs: &AgentRuns,
    db_url: String,
    scheduled_message_id: ChatScheduledMessageId,
) -> ChatResult<PostChatMessageResult> {
    let device_id = this_device_id(runs.store())?;
    let pool = chat_pool(runs.store(), db_url.clone()).await?;
    let now = now_timestamp()?;
    let claim_token = new_id("scheduled-message-immediate-claim")?;
    let request_data = claim_scheduled_message_for_immediate_send(
        &pool,
        &scheduled_message_id,
        &device_id,
        &now,
        &claim_token,
    )
    .await?;
    let occurrence = match pending_occurrence_sent_now(&pool, &scheduled_message_id, &now).await {
        Ok(occurrence) => occurrence,
        Err(error) => {
            record_send_failure(&pool, &scheduled_message_id, &claim_token, &error, None).await?;
            return Err(error);
        }
    };
    let send = ScheduledSend {
        scheduled_message_id: &scheduled_message_id,
        claim_token: &claim_token,
        occurrence: occurrence.as_ref().map(PendingOccurrence::as_send),
        unattended: None,
    };
    let result = match parse_claimed_request(&pool, &scheduled_message_id, &request_data).await {
        Ok(request) => {
            match post_stored_request(runs, &db_url, &pool, &device_id, &request, send).await {
                Ok(PostOutcome::Posted(result)) => Ok(result),
                Ok(PostOutcome::Refused(refusal)) => return Err(refusal),
                Err(error) => Err(error),
            }
        }
        Err(error) => Err(error),
    };
    match result {
        Ok(result) => Ok(result),
        Err(error) => {
            record_send_failure(&pool, &scheduled_message_id, &claim_token, &error, None).await?;
            Err(error)
        }
    }
}

/// Parses the claimed `request_data` of `scheduled_message_id` by where its row sends it.
async fn parse_claimed_request(
    pool: &SqlitePool,
    scheduled_message_id: &ChatScheduledMessageId,
    request_data: &str,
) -> ChatResult<StoredRequest> {
    let direct: bool = sqlx::query_scalar(
        "SELECT direct_conversation_id IS NOT NULL FROM chat_scheduled_messages WHERE id = ?",
    )
    .bind(scheduled_message_id.as_str())
    .fetch_optional(pool)
    .await
    .map_err(persistence_error)?
    .ok_or_else(scheduled_not_found)?;
    StoredRequest::parse(direct, request_data)
}

/// Posts the stored `request` of the claimed send `send` from `device_id`: a channel post
/// through the channel write path, which may start work, and a direct message through the
/// direct write path, which reports the posted message alone.
async fn post_stored_request(
    runs: &AgentRuns,
    db_url: &str,
    pool: &SqlitePool,
    device_id: &str,
    request: &StoredRequest,
    send: ScheduledSend<'_>,
) -> ChatResult<PostOutcome<PostChatMessageResult>> {
    match request {
        StoredRequest::Channel(request) => {
            post_message(runs, db_url.to_owned(), request, Some(send), None).await
        }
        StoredRequest::Direct(request) => Ok(
            match post_scheduled_direct_message(pool, device_id, request, send).await? {
                PostOutcome::Posted(message) => PostOutcome::Posted(PostChatMessageResult {
                    message,
                    reply_thread_id: None,
                    assignment: None,
                    assignment_input_queued: false,
                    routed_as: None,
                }),
                PostOutcome::Refused(refusal) => PostOutcome::Refused(refusal),
            },
        ),
    }
}

/// The pending occurrence Send now posts at `now` for a repeating `scheduled_message_id`, or
/// `None` for a one-time message.
async fn pending_occurrence_sent_now(
    pool: &SqlitePool,
    scheduled_message_id: &ChatScheduledMessageId,
    now: &UtcTimestamp,
) -> ChatResult<Option<PendingOccurrence>> {
    let Some(series) = series::read_series(pool, scheduled_message_id).await? else {
        return Ok(None);
    };
    series::occurrence_sent_now(
        scheduled_message_id.as_str(),
        &series,
        series::timestamp_millis(now.as_str())?,
    )
    .map(Some)
}

/// Reason a scheduled message records when its stored request does not match its row.
pub(super) const SCHEDULED_REQUEST_MISMATCH_REASON: &str =
    "The stored request does not match its scheduled message";

/// The stored fields of a scheduled message that its request must repeat.
pub(super) struct ScheduledRowBinding<'a> {
    pub(super) client_command_id: &'a str,
    /// Stored channel, or `None` on a direct message row, which no channel request matches.
    pub(super) channel_id: Option<&'a str>,
    pub(super) reply_thread_id: Option<&'a str>,
    /// Stored mentions in ordinal order.
    pub(super) references: &'a [ScheduledReferenceTarget],
}

/// Returns the first field of `request` that differs from its stored row.
pub(super) fn scheduled_request_mismatch(
    row: &ScheduledRowBinding<'_>,
    request: &PostChatMessageCommand,
) -> Option<&'static str> {
    if Some(request.channel_id.as_str()) != row.channel_id {
        return Some("channelId");
    }
    if request
        .reply_thread_id
        .as_ref()
        .map(ChatReplyThreadId::as_str)
        != row.reply_thread_id
    {
        return Some("replyThreadId");
    }
    if request.client_command_id.as_str() != row.client_command_id {
        return Some("clientCommandId");
    }
    let references_match = request.references.len() == row.references.len()
        && request
            .references
            .iter()
            .zip(row.references)
            .all(|(reference, stored)| scheduled_reference_target(reference) == *stored);
    (!references_match).then_some("references")
}

/// The stored mentions of `scheduled_message_id` in ordinal order.
async fn read_scheduled_references(
    pool: &SqlitePool,
    scheduled_message_id: &ChatScheduledMessageId,
) -> ChatResult<Vec<ScheduledReferenceTarget>> {
    let rows = sqlx::query(
        "SELECT reference_kind, participant_id, participant_kind, channel_id, working_folder_id,
                path_kind, relative_path, execution_environment_id, task_id, page_id,
                person_id
         FROM chat_scheduled_message_references
         WHERE scheduled_message_id = ? ORDER BY ordinal",
    )
    .bind(scheduled_message_id.as_str())
    .fetch_all(pool)
    .await
    .map_err(persistence_error)?;
    rows.iter()
        .map(|row| {
            Ok(ScheduledReferenceTarget {
                kind: row.try_get("reference_kind").map_err(persistence_error)?,
                participant_id: row.try_get("participant_id").map_err(persistence_error)?,
                participant_kind: row.try_get("participant_kind").map_err(persistence_error)?,
                channel_id: row.try_get("channel_id").map_err(persistence_error)?,
                working_folder_id: row
                    .try_get("working_folder_id")
                    .map_err(persistence_error)?,
                path_kind: row.try_get("path_kind").map_err(persistence_error)?,
                relative_path: row.try_get("relative_path").map_err(persistence_error)?,
                execution_environment_id: row
                    .try_get("execution_environment_id")
                    .map_err(persistence_error)?,
                task_id: row.try_get("task_id").map_err(persistence_error)?,
                page_id: row.try_get("page_id").map_err(persistence_error)?,
                person_id: row.try_get("person_id").map_err(persistence_error)?,
            })
        })
        .collect()
}

/// Fails the claimed send `send` when `request` does not match its stored row, returning the
/// refusal. A refused message posts nothing and stays failed: retrying cannot make it match, and
/// any device can cancel it.
pub(super) async fn refuse_mismatched_request(
    pool: &SqlitePool,
    send: ScheduledSend<'_>,
    request: &PostChatMessageCommand,
) -> ChatResult<Option<ChatError>> {
    let (client_command_id, channel_id, reply_thread_id): (String, Option<String>, Option<String>) =
        sqlx::query_as(
            "SELECT client_command_id, channel_id, reply_thread_id
             FROM chat_scheduled_messages WHERE id = ?",
        )
        .bind(send.scheduled_message_id.as_str())
        .fetch_optional(pool)
        .await
        .map_err(persistence_error)?
        .ok_or_else(scheduled_not_found)?;
    let references = read_scheduled_references(pool, send.scheduled_message_id).await?;
    let row = ScheduledRowBinding {
        client_command_id: &client_command_id,
        channel_id: channel_id.as_deref(),
        reply_thread_id: reply_thread_id.as_deref(),
        references: &references,
    };
    match scheduled_request_mismatch(&row, request) {
        Some(field) => refuse_mismatch(pool, send, field).await.map(Some),
        None => Ok(None),
    }
}

/// Fails the claimed send `send` when the direct `request` does not name its row's direct
/// conversation and client command id, or the row holds mentions a direct message never has,
/// returning the refusal.
pub(super) async fn refuse_mismatched_direct_request(
    pool: &SqlitePool,
    send: ScheduledSend<'_>,
    request: &PostDirectMessageCommand,
) -> ChatResult<Option<ChatError>> {
    let (client_command_id, conversation_id): (String, Option<String>) = sqlx::query_as(
        "SELECT client_command_id, direct_conversation_id
         FROM chat_scheduled_messages WHERE id = ?",
    )
    .bind(send.scheduled_message_id.as_str())
    .fetch_optional(pool)
    .await
    .map_err(persistence_error)?
    .ok_or_else(scheduled_not_found)?;
    let references = read_scheduled_references(pool, send.scheduled_message_id).await?;
    let field = if conversation_id.as_deref() != Some(request.conversation_id.as_str()) {
        Some("conversationId")
    } else if client_command_id != request.client_command_id.as_str() {
        Some("clientCommandId")
    } else if references.len() != request.references.len()
        || request
            .references
            .iter()
            .zip(&references)
            .any(|(reference, stored)| scheduled_reference_target(reference) != *stored)
    {
        Some("references")
    } else {
        None
    };
    match field {
        Some(field) => refuse_mismatch(pool, send, field).await.map(Some),
        None => Ok(None),
    }
}

/// Records the refusal of the claimed send `send`, whose request differs from its row in
/// `field`, as the failure of the scheduled message, and returns it.
async fn refuse_mismatch(
    pool: &SqlitePool,
    send: ScheduledSend<'_>,
    field: &str,
) -> ChatResult<ChatError> {
    eprintln!(
        "Scheduled message {} was not sent: its request differs in {field}",
        send.scheduled_message_id.as_str()
    );
    let refusal = ChatError::new(
        ChatErrorCode::Conflict,
        SCHEDULED_REQUEST_MISMATCH_REASON,
        false,
    );
    record_send_failure(
        pool,
        send.scheduled_message_id,
        send.claim_token,
        &refusal,
        None,
    )
    .await?;
    Ok(refusal)
}

/// Releases the claim `claim_token` of a send that failed with `error`. With `retry_at` the
/// message stays due at that time and keeps the error for display; without it the message
/// fails until it is retried.
async fn record_send_failure(
    pool: &SqlitePool,
    scheduled_message_id: &ChatScheduledMessageId,
    claim_token: &str,
    error: &ChatError,
    retry_at: Option<&str>,
) -> ChatResult<()> {
    let now = now_timestamp()?;
    let last_error = error.message.chars().take(4000).collect::<String>();
    let mut transaction = pool.begin().await.map_err(persistence_error)?;
    let released = sqlx::query(
        "UPDATE chat_scheduled_message_dispatch
         SET available_at = coalesce(?, available_at), claimed_at = NULL, claim_token = NULL,
             updated_at = ?
         WHERE scheduled_message_id = ? AND claim_token = ?",
    )
    .bind(retry_at)
    .bind(now.as_str())
    .bind(scheduled_message_id.as_str())
    .bind(claim_token)
    .execute(&mut *transaction)
    .await
    .map_err(persistence_error)?;
    if released.rows_affected() == 1 {
        sqlx::query(
            "UPDATE chat_scheduled_messages
             SET failed_at = ?, last_error = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(retry_at.map_or(Some(now.as_str()), |_| None))
        .bind(last_error)
        .bind(now.as_str())
        .bind(scheduled_message_id.as_str())
        .execute(&mut *transaction)
        .await
        .map_err(persistence_error)?;
    }
    transaction.commit().await.map_err(persistence_error)
}

/// Records the failed attempt `attempt_count` of the send claimed under `claim_token`: it
/// retries after [`SCHEDULE_RETRY_SECONDS`] until [`MAX_SCHEDULE_DISPATCH_ATTEMPTS`], then
/// fails the message until it is retried. A refused unattended start fails at once, since the
/// same send would be refused again.
pub(super) async fn record_failed_attempt(
    pool: &SqlitePool,
    scheduled_message_id: &ChatScheduledMessageId,
    claim_token: &str,
    attempt_count: i64,
    error: &ChatError,
) -> ChatResult<()> {
    let retry_at = (DateTime::<Utc>::from(SystemTime::now())
        + Duration::seconds(SCHEDULE_RETRY_SECONDS))
    .to_rfc3339_opts(SecondsFormat::Millis, true);
    let retries =
        attempt_count < MAX_SCHEDULE_DISPATCH_ATTEMPTS && !is_unattended_start_refusal(error);
    let retry_at = retries.then_some(retry_at);
    record_send_failure(
        pool,
        scheduled_message_id,
        claim_token,
        error,
        retry_at.as_deref(),
    )
    .await
}

/// This device's quiet state at `now` as repeating messages that defer see it. A quiet period
/// with no known end, as a paused Focus phase, holds them for one retry interval at a time.
async fn quiet_gate(store: &ChatStore, now: &UtcTimestamp) -> ChatResult<QuietGate> {
    let now_ms = series::timestamp_millis(now.as_str())?;
    Ok(
        match crate::chat::quiet_periods::quiet_reading_at(store, now_ms).await {
            Ok(reading) => quiet_gate_of(reading, now_ms),
            Err(error) => {
                eprintln!(
                    "Quiet state is unavailable for scheduled messages: {}",
                    error.message
                );
                QuietGate::Unavailable(error)
            }
        },
    )
}

/// The gate of `reading` taken at `now_ms`.
fn quiet_gate_of(reading: crate::chat::quiet_periods::QuietReading, now_ms: i64) -> QuietGate {
    match reading.state {
        QuietPeriodState::Open => QuietGate::Open,
        QuietPeriodState::Quiet { .. } => QuietGate::Quiet {
            until_ms: reading
                .ends_at_ms
                .unwrap_or_else(|| now_ms.saturating_add(SCHEDULE_RETRY_SECONDS * 1000)),
        },
    }
}

/// Sends the scheduled messages this device executes that are due, and reports when the next
/// one is due here.
pub(super) async fn dispatch_due_scheduled_messages(
    runs: &AgentRuns,
    db_url: String,
) -> ChatResult<ChatScheduledMessageDispatchRead> {
    let device_id = this_device_id(runs.store())?;
    let pool = chat_pool(runs.store(), db_url.clone()).await?;
    let now = now_timestamp()?;
    prepare_scheduled_dispatch(&pool, &device_id, &now).await?;
    let quiet = quiet_gate(runs.store(), &now).await?;
    series::release_stale_quiet_holds(&pool, &quiet, &now).await?;
    let due = sqlx::query_as::<_, (String, Option<String>)>(
        "SELECT scheduled.id, scheduled.direct_conversation_id
         FROM chat_scheduled_message_dispatch dispatch
         JOIN chat_scheduled_messages scheduled ON scheduled.id = dispatch.scheduled_message_id
         WHERE dispatch.claim_token IS NULL AND dispatch.available_at <= ?1
           AND scheduled.failed_at IS NULL
           AND coalesce(scheduled.executing_device_id, ?2) = ?2
         ORDER BY dispatch.available_at, scheduled.id LIMIT 32",
    )
    .bind(now.as_str())
    .bind(&device_id)
    .fetch_all(&pool)
    .await
    .map_err(persistence_error)?;
    let mut processed_count = 0_u32;
    let mut dispatched_count = 0_u32;
    let mut dispatched_channel_ids = Vec::new();
    let mut dispatched_conversation_ids = Vec::new();
    for (id, direct_conversation_id) in due {
        let scheduled_message_id = ChatScheduledMessageId::new(id).map_err(identifier_error)?;
        if waits_for_unblock(
            &pool,
            &scheduled_message_id,
            direct_conversation_id.as_deref(),
            &now,
        )
        .await?
        {
            continue;
        }
        let claim_token = new_id("scheduled-message-claim")?;
        let claimed = sqlx::query(
            "UPDATE chat_scheduled_message_dispatch
             SET attempt_count = attempt_count + 1, claimed_at = ?1, claim_token = ?2,
                 updated_at = ?1
             WHERE scheduled_message_id = ?3 AND claim_token IS NULL AND available_at <= ?1",
        )
        .bind(now.as_str())
        .bind(&claim_token)
        .bind(scheduled_message_id.as_str())
        .execute(&pool)
        .await
        .map_err(persistence_error)?;
        if claimed.rows_affected() != 1 {
            continue;
        }
        processed_count = processed_count.saturating_add(1);
        let row = sqlx::query(
            "SELECT scheduled.request_data, dispatch.attempt_count,
                    scheduled.direct_conversation_id IS NOT NULL AS direct
             FROM chat_scheduled_message_dispatch dispatch
             JOIN chat_scheduled_messages scheduled ON scheduled.id = dispatch.scheduled_message_id
             WHERE dispatch.scheduled_message_id = ? AND dispatch.claim_token = ?",
        )
        .bind(scheduled_message_id.as_str())
        .bind(&claim_token)
        .fetch_optional(&pool)
        .await
        .map_err(persistence_error)?;
        let Some(row) = row else {
            continue;
        };
        let request_data: String = row.try_get("request_data").map_err(persistence_error)?;
        let attempt_count: i64 = row.try_get("attempt_count").map_err(persistence_error)?;
        let direct: bool = row.try_get("direct").map_err(persistence_error)?;
        let occurrence = match series::resolve_claimed_series(
            &pool,
            &scheduled_message_id,
            &claim_token,
            &now,
            &quiet,
        )
        .await?
        {
            ClaimedSeries::OneTime => None,
            ClaimedSeries::Post(occurrence) => Some(occurrence),
            ClaimedSeries::Settled => continue,
            ClaimedSeries::Failed(error) => {
                record_failed_attempt(
                    &pool,
                    &scheduled_message_id,
                    &claim_token,
                    attempt_count,
                    &error,
                )
                .await?;
                continue;
            }
        };
        let message = StoredRequest::parse(direct, &request_data);
        let result = match message {
            Ok(message) => {
                let send = ScheduledSend {
                    scheduled_message_id: &scheduled_message_id,
                    claim_token: &claim_token,
                    occurrence: occurrence.as_ref().map(PendingOccurrence::as_send),
                    unattended: Some(allows_unattended_starts),
                };
                match post_stored_request(runs, &db_url, &pool, &device_id, &message, send).await {
                    Ok(PostOutcome::Posted(_)) => Ok(message),
                    Ok(PostOutcome::Refused(_)) => continue,
                    Err(error) => Err(error),
                }
            }
            Err(error) => Err(error),
        };
        match result {
            Ok(message) => {
                dispatched_count = dispatched_count.saturating_add(1);
                if let Some(channel_id) = message.channel_id()
                    && !dispatched_channel_ids.contains(channel_id)
                {
                    dispatched_channel_ids.push(channel_id.clone());
                }
                if let Some(conversation_id) = message.direct_conversation_id()
                    && !dispatched_conversation_ids.contains(conversation_id)
                {
                    dispatched_conversation_ids.push(conversation_id.clone());
                }
            }
            Err(error) => {
                record_failed_attempt(
                    &pool,
                    &scheduled_message_id,
                    &claim_token,
                    attempt_count,
                    &error,
                )
                .await?;
            }
        }
    }
    let next_dispatch_at = sqlx::query_scalar::<_, Option<String>>(
        "SELECT MIN(dispatch.available_at)
         FROM chat_scheduled_message_dispatch dispatch
         JOIN chat_scheduled_messages scheduled ON scheduled.id = dispatch.scheduled_message_id
         WHERE dispatch.claim_token IS NULL AND scheduled.failed_at IS NULL
           AND coalesce(scheduled.executing_device_id, ?) = ?",
    )
    .bind(&device_id)
    .bind(&device_id)
    .fetch_one(&pool)
    .await
    .map_err(persistence_error)?
    .map(UtcTimestamp::new)
    .transpose()
    .map_err(identifier_error)?;
    Ok(ChatScheduledMessageDispatchRead {
        processed_count,
        dispatched_count,
        dispatched_channel_ids,
        dispatched_conversation_ids,
        next_dispatch_at,
    })
}

/// Releases claims a stopped send left behind and gives every scheduled message this device
/// executes a dispatch row, such as one that reached this device's restored vault. A repeating
/// message is due at its pending occurrence.
pub(super) async fn prepare_scheduled_dispatch(
    pool: &SqlitePool,
    device_id: &str,
    now: &UtcTimestamp,
) -> ChatResult<()> {
    sqlx::query(
        "UPDATE chat_scheduled_message_dispatch
         SET claimed_at = NULL, claim_token = NULL, available_at = ?1, updated_at = ?1
         WHERE claim_token IS NOT NULL
           AND claimed_at < strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-5 minutes')",
    )
    .bind(now.as_str())
    .execute(pool)
    .await
    .map_err(persistence_error)?;
    sqlx::query(
        "INSERT INTO chat_scheduled_message_dispatch
            (scheduled_message_id, attempt_count, available_at, updated_at)
         SELECT scheduled.id, 0,
                coalesce(recurrence.next_occurrence_at, scheduled.scheduled_for), ?1
         FROM chat_scheduled_messages scheduled
         LEFT JOIN chat_scheduled_message_recurrences recurrence
           ON recurrence.scheduled_message_id = scheduled.id
         WHERE scheduled.executing_device_id = ?2
         ON CONFLICT(scheduled_message_id) DO NOTHING",
    )
    .bind(now.as_str())
    .bind(device_id)
    .execute(pool)
    .await
    .map_err(persistence_error)?;
    // A delivery time edited on another device moves the local due time: a row with no failed
    // attempt follows it either way, and a row waiting to retry follows it when it moved later.
    sqlx::query(
        "UPDATE chat_scheduled_message_dispatch AS dispatch
         SET available_at = due.due_at, attempt_count = 0, updated_at = ?1
         FROM (
           SELECT scheduled.id,
                  coalesce(recurrence.next_occurrence_at, scheduled.scheduled_for) AS due_at
           FROM chat_scheduled_messages scheduled
           LEFT JOIN chat_scheduled_message_recurrences recurrence
             ON recurrence.scheduled_message_id = scheduled.id
           WHERE scheduled.executing_device_id = ?2 AND scheduled.failed_at IS NULL
         ) AS due
         WHERE dispatch.scheduled_message_id = due.id
           AND dispatch.claim_token IS NULL AND dispatch.deferred_until IS NULL
           AND dispatch.available_at <> due.due_at
           AND (dispatch.attempt_count = 0 OR dispatch.available_at < due.due_at)",
    )
    .bind(now.as_str())
    .bind(device_id)
    .execute(pool)
    .await
    .map_err(persistence_error)?;
    Ok(())
}

pub(super) fn validate_scheduled_for(
    scheduled_for: &UtcTimestamp,
    now: &UtcTimestamp,
) -> ChatResult<()> {
    let scheduled = DateTime::parse_from_rfc3339(scheduled_for.as_str())
        .map_err(|_| ChatError::validation("scheduledFor", "Scheduled delivery time is invalid"))?;
    let current = DateTime::parse_from_rfc3339(now.as_str()).map_err(|_| {
        ChatError::new(
            ChatErrorCode::Internal,
            "Current time could not be resolved",
            true,
        )
    })?;
    if scheduled < current + Duration::seconds(MIN_SCHEDULE_LEAD_SECONDS) {
        return Err(ChatError::validation(
            "scheduledFor",
            "Choose a delivery time at least 30 seconds from now",
        ));
    }
    if scheduled > current + Duration::days(MAX_SCHEDULE_DAYS) {
        return Err(ChatError::validation(
            "scheduledFor",
            "Scheduled delivery must be within one year",
        ));
    }
    Ok(())
}

async fn validate_scheduled_attachments(
    pool: &SqlitePool,
    attachment_ids: &[ChatAttachmentId],
) -> ChatResult<()> {
    for attachment_id in attachment_ids {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(
                SELECT 1 FROM chat_attachments
                WHERE id = ? AND deletion_state = 'active'
             )",
        )
        .bind(attachment_id.as_str())
        .fetch_one(pool)
        .await
        .map_err(persistence_error)?;
        if !exists {
            return Err(ChatError::validation(
                "attachmentIds",
                "A scheduled attachment is no longer available",
            ));
        }
    }
    Ok(())
}

/// The direct conversation the scheduled message `scheduled_message_id` posts to, or `None`
/// for a channel message.
async fn direct_conversation_of(
    pool: &SqlitePool,
    scheduled_message_id: &ChatScheduledMessageId,
) -> ChatResult<Option<String>> {
    sqlx::query_scalar::<_, Option<String>>(
        "SELECT direct_conversation_id FROM chat_scheduled_messages WHERE id = ?",
    )
    .bind(scheduled_message_id.as_str())
    .fetch_optional(pool)
    .await
    .map_err(persistence_error)?
    .ok_or_else(scheduled_not_found)
}

/// Whether the due scheduled message `scheduled_message_id`, posting to direct conversation
/// `direct_conversation_id` when it names one, waits because this vault blocks that
/// conversation's other person. A waiting message stays unclaimed, scheduled, and with its
/// attempts, and is checked again after [`SCHEDULE_RETRY_SECONDS`], so it sends once they are
/// unblocked unless it is cancelled first.
pub(super) async fn waits_for_unblock(
    pool: &SqlitePool,
    scheduled_message_id: &ChatScheduledMessageId,
    direct_conversation_id: Option<&str>,
    now: &UtcTimestamp,
) -> ChatResult<bool> {
    let Some(conversation_id) = direct_conversation_id else {
        return Ok(false);
    };
    if !super::direct::partner_blocked(pool, conversation_id).await? {
        return Ok(false);
    }
    let recheck_at = DateTime::parse_from_rfc3339(now.as_str())
        .map_err(|_| {
            ChatError::new(
                ChatErrorCode::Internal,
                "Current time could not be resolved",
                true,
            )
        })?
        .with_timezone(&Utc)
        + Duration::seconds(SCHEDULE_RETRY_SECONDS);
    let recheck_at = recheck_at.to_rfc3339_opts(SecondsFormat::Millis, true);
    sqlx::query(
        "UPDATE chat_scheduled_message_dispatch
         SET available_at = ?1, updated_at = ?2
         WHERE scheduled_message_id = ?3 AND claim_token IS NULL",
    )
    .bind(recheck_at.as_str())
    .bind(now.as_str())
    .bind(scheduled_message_id.as_str())
    .execute(pool)
    .await
    .map_err(persistence_error)?;
    Ok(true)
}

/// Claims the scheduled message `scheduled_message_id` for an immediate send by its executing
/// device `device_id` and returns its stored request. A direct message whose other person this
/// vault blocks is refused before any claim, so it stays scheduled.
pub(super) async fn claim_scheduled_message_for_immediate_send(
    pool: &SqlitePool,
    scheduled_message_id: &ChatScheduledMessageId,
    device_id: &str,
    now: &UtcTimestamp,
    claim_token: &str,
) -> ChatResult<String> {
    require_scheduled_executor(pool, scheduled_message_id, device_id).await?;
    if let Some(conversation_id) = direct_conversation_of(pool, scheduled_message_id).await? {
        super::direct::require_direct_open(pool, &conversation_id).await?;
    }
    let mut transaction = pool.begin().await.map_err(persistence_error)?;
    sqlx::query(
        "INSERT INTO chat_scheduled_message_dispatch
            (scheduled_message_id, attempt_count, available_at, updated_at)
         VALUES (?1, 0, ?2, ?2)
         ON CONFLICT(scheduled_message_id) DO NOTHING",
    )
    .bind(scheduled_message_id.as_str())
    .bind(now.as_str())
    .execute(&mut *transaction)
    .await
    .map_err(persistence_error)?;
    let claimed = sqlx::query(
        "UPDATE chat_scheduled_message_dispatch
         SET attempt_count = attempt_count + 1, claimed_at = ?1, claim_token = ?2,
             updated_at = ?1
         WHERE scheduled_message_id = ?3 AND claim_token IS NULL",
    )
    .bind(now.as_str())
    .bind(claim_token)
    .bind(scheduled_message_id.as_str())
    .execute(&mut *transaction)
    .await
    .map_err(persistence_error)?;
    if claimed.rows_affected() != 1 {
        return Err(scheduled_busy());
    }
    let request_data = sqlx::query_scalar::<_, String>(
        "SELECT request_data FROM chat_scheduled_messages WHERE id = ?",
    )
    .bind(scheduled_message_id.as_str())
    .fetch_optional(&mut *transaction)
    .await
    .map_err(persistence_error)?
    .ok_or_else(scheduled_not_found)?;
    transaction.commit().await.map_err(persistence_error)?;
    Ok(request_data)
}

/// Reads the scheduled message `scheduled_message_id`, deriving its state from its send claim and
/// recorded failure through [`ChatScheduledMessageState::from_columns`].
async fn read_scheduled_message(
    pool: &SqlitePool,
    scheduled_message_id: &ChatScheduledMessageId,
) -> ChatResult<ChatScheduledMessageRead> {
    let query = format!(
        "SELECT scheduled.id, scheduled.channel_id, scheduled.direct_conversation_id,
                scheduled.reply_thread_id,
                scheduled.request_data, scheduled.scheduled_for, scheduled.last_error,
                scheduled.created_at,
                dispatch.claim_token IS NOT NULL AS claimed,
                scheduled.failed_at IS NOT NULL AS failed,
                {RECURRENCE_RULE_COLUMNS}, recurrence.next_occurrence_at, recurrence.fired_count,
                dispatch.skipped_occurrences, dispatch.deferred_until
         FROM chat_scheduled_messages scheduled
         LEFT JOIN chat_scheduled_message_dispatch dispatch
           ON dispatch.scheduled_message_id = scheduled.id
         LEFT JOIN chat_scheduled_message_recurrences recurrence
           ON recurrence.scheduled_message_id = scheduled.id
         WHERE scheduled.id = ?"
    );
    // The fragment is a constant column list, so the query carries no external text.
    let row = sqlx::query(sqlx::AssertSqlSafe(query))
        .bind(scheduled_message_id.as_str())
        .fetch_optional(pool)
        .await
        .map_err(persistence_error)?
        .ok_or_else(scheduled_not_found)?;
    let direct_conversation_id = row
        .try_get::<Option<String>, _>("direct_conversation_id")
        .map_err(persistence_error)?
        .map(ChatConversationId::new)
        .transpose()
        .map_err(identifier_error)?;
    let request = StoredRequest::parse(
        direct_conversation_id.is_some(),
        &row.try_get::<String, _>("request_data")
            .map_err(persistence_error)?,
    )?;
    let (normalized_markdown, rich_content, attachment_ids, references, also_send_to_channel) =
        match request {
            StoredRequest::Channel(request) => (
                request.normalized_markdown,
                request.rich_content,
                request.attachment_ids,
                request.references,
                request.also_send_to_channel,
            ),
            StoredRequest::Direct(request) => (
                request.normalized_markdown,
                request.rich_content,
                request.attachment_ids,
                request.references,
                false,
            ),
        };
    Ok(ChatScheduledMessageRead {
        id: ChatScheduledMessageId::new(row.try_get::<String, _>("id").map_err(persistence_error)?)
            .map_err(identifier_error)?,
        channel_id: row
            .try_get::<Option<String>, _>("channel_id")
            .map_err(persistence_error)?
            .map(ChatChannelId::new)
            .transpose()
            .map_err(identifier_error)?,
        direct_conversation_id,
        reply_thread_id: row
            .try_get::<Option<String>, _>("reply_thread_id")
            .map_err(persistence_error)?
            .map(ChatReplyThreadId::new)
            .transpose()
            .map_err(identifier_error)?,
        normalized_markdown,
        rich_content,
        attachment_ids,
        references,
        also_send_to_channel,
        state: ChatScheduledMessageState::from_columns(
            row.try_get("claimed").map_err(persistence_error)?,
            row.try_get("failed").map_err(persistence_error)?,
        ),
        scheduled_for: UtcTimestamp::new(
            row.try_get::<String, _>("scheduled_for")
                .map_err(persistence_error)?,
        )
        .map_err(identifier_error)?,
        last_error: row.try_get("last_error").map_err(persistence_error)?,
        created_at: UtcTimestamp::new(
            row.try_get::<String, _>("created_at")
                .map_err(persistence_error)?,
        )
        .map_err(identifier_error)?,
        recurrence: series::recurrence_read_from_row(&row)?,
    })
}

/// Marks attachment `attachment_id` unreferenced at `now` once no draft, queued input, message
/// revision, or scheduled message refers to it, so cleanup can reclaim its file.
pub(super) async fn mark_attachment_unreferenced_if_unused(
    transaction: &mut Transaction<'_, Sqlite>,
    attachment_id: &str,
    now: &UtcTimestamp,
) -> ChatResult<()> {
    sqlx::query(
        "UPDATE chat_attachments SET unreferenced_at = ?
         WHERE id = ?
           AND NOT EXISTS (
             SELECT 1 FROM chat_attachment_references WHERE attachment_id = ?
           )
           AND NOT EXISTS (
             SELECT 1 FROM chat_queued_attachment_references WHERE attachment_id = ?
           )
           AND NOT EXISTS (
             SELECT 1 FROM chat_communication_attachment_references WHERE attachment_id = ?
           )
           AND NOT EXISTS (
             SELECT 1 FROM chat_scheduled_message_attachment_references WHERE attachment_id = ?
           )",
    )
    .bind(now.as_str())
    .bind(attachment_id)
    .bind(attachment_id)
    .bind(attachment_id)
    .bind(attachment_id)
    .bind(attachment_id)
    .execute(&mut **transaction)
    .await
    .map_err(persistence_error)?;
    Ok(())
}
