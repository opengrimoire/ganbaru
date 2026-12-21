//! Durable organizational messages, reply threads, agents, and work assignments.

#[cfg(desktop)]
use super::channels::sync_key;
use super::channels::{
    chat_pool, i64_value, identifier_error, now_timestamp, optional_timestamp, persistence_error,
    timestamp, u64_value,
};
use super::space_guard;
pub use channel_notes::{
    AcceptChatNoteProposalCommand, ChatNoteProposalStateRead, CreateChatChannelNoteCommand,
    DeleteChatChannelNoteCommand, DismissChatNoteProposalCommand, UpdateChatChannelNoteCommand,
};
pub use ganbaru_chat::coordination::contracts::*;
use ganbaru_chat_contracts::models::*;
use ganbaru_sync::manifest::scopes::Capability;
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};
#[cfg(desktop)]
use sqlx::{Sqlite, Transaction};

use ganbaru_chat::local_participant::local_participant_id;
/// The local participant id of test vaults.
#[cfg(test)]
const LOCAL_PARTICIPANT_ID: &str = ganbaru_db::test_support::TEST_LOCAL_PARTICIPANT_ID;
#[cfg(desktop)]
const MAX_CHANNEL_CONTEXT_MESSAGES: usize = 20;
#[cfg(desktop)]
const MAX_THREAD_CONTEXT_REPLIES: usize = 50;
const MAX_PAGE_SIZE: u32 = 100;
const DEFAULT_PAGE_SIZE: u32 = 50;
const MAX_SEARCH_RESULTS: u32 = 100;

#[cfg(desktop)]
pub mod access;
mod agent_kinds;
mod agent_lifecycle;
#[cfg(desktop)]
mod assignments;
mod channel_notes;
mod common;
#[cfg(desktop)]
mod context;
#[cfg(desktop)]
mod continuation;
#[cfg(desktop)]
mod delegation;
pub mod direct;
#[cfg(desktop)]
mod dispatch;
mod inputs;
#[cfg(desktop)]
mod instruction_files;
pub mod message_edits;
mod message_reads;
mod model_choice;
pub mod notices;
pub mod people;
mod primary_folder;
#[cfg(desktop)]
mod provider_agents;
mod push_approvals;
#[cfg(desktop)]
mod push_requests;
pub mod reactions;
mod reads;
mod remembered_approvals;
mod remote_requests;
pub(crate) mod review_queue;
mod scheduling;
mod shared_revocation;
mod unattended_starts;
mod workflow;

#[cfg(desktop)]
use agent_lifecycle::{remove_custom_agent, restore_custom_agent, set_agent_archived};
#[cfg(desktop)]
pub(crate) use assignments::{
    continue_queued_replies_after_turn, deliver_delegation_outcomes_of_assignments,
    deliver_delegation_outcomes_of_thread, resume_answered_work_of_thread,
    start_synced_assignment_work,
};
#[cfg(desktop)]
use common::validate_policy;
use common::{
    AttachmentSource, PageCursor, ScheduledPostTarget, chat_writers, conversation_item_id,
    has_thread_eligible_mention, map_command_receipt_error, message_revision_id,
    normalized_fts_query, parse_cursor, parse_participant_kind, reply_thread_id,
    scheduled_post_ids, serialization_error, this_device_id, validate_message_request,
};
#[cfg(desktop)]
pub(crate) use common::{native_assignment_safety_mode, parse_runtime_approval_policy};
#[cfg(desktop)]
pub(crate) use delegation::{
    DelegatedFolder, DelegationRequest, delegate_assignment, is_lifecycle_revocation,
};
#[cfg(desktop)]
use dispatch::{deliver_assignment_input, dispatch_assignment_job};
#[cfg(test)]
pub(crate) use message_reads::read_reply_thread_summary;
use message_reads::{read_message, read_messages};
#[cfg(desktop)]
pub(crate) use provider_agents::{DeviceProviders, read_device_providers};
#[cfg(desktop)]
pub(crate) use push_requests::push_standing_requests_after_turn;
use reads::{
    read_active_or_latest_assignment, read_agent, read_assignment, read_reply_thread_page,
};
pub(crate) use reads::{read_memberships_by_conversation, read_memberships_for_conversation};
#[cfg(desktop)]
pub(crate) use scheduling::validate_proposed_schedule;
pub(crate) use shared_revocation::revoke_uncovered_shared_work;
use unattended_starts::{UnattendedStartRule, require_unattended_start};
#[cfg(desktop)]
use workflow::insert_policy_revision;
use workflow::{
    AssignmentWrite, ChannelCopy, CommunicationMessageWrite, MessageAuthor, PostRoutingChoices,
    PostingDevice, REVIEW_REFUSED_NO_EXECUTING_DEVICE, insert_channel_copy,
    insert_communication_message, next_item_order_key, persist_assignment_routing,
    read_post_receipt, require_continuation_scope_is_unchanged, require_reply_thread,
    require_reviewable_assignment, require_reviewed_work_is_latest, resolve_invoked_agent,
    review_refusal,
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "receiptKind", rename_all = "snake_case")]
enum StoredPostMessageReceipt {
    Locator {
        message_item_id: ChatConversationItemId,
        reply_thread_id: Option<ChatReplyThreadId>,
        assignment_id: Option<ChatWorkAssignmentId>,
        assignment_input_queued: bool,
        #[serde(default)]
        routed_as: Option<ChatFollowupRouting>,
    },
}

#[tauri::command]
pub async fn chat_list_agents(
    app: tauri::AppHandle,
    db_url: String,
    archived: bool,
) -> ChatResult<Vec<ChatAiAgentRead>> {
    let local_instances = local_provider_instances(&app);
    let pool = chat_pool(app.clone(), db_url).await?;
    #[cfg(desktop)]
    provider_agents::ensure_device_provider_agents(
        &pool,
        &provider_agents::read_device_providers(&app),
    )
    .await?;
    let rows = sqlx::query(
        "SELECT participant_id
         FROM chat_agents agent
         JOIN chat_participants participant ON participant.id = agent.participant_id
         WHERE (participant.archived_at IS NOT NULL) = ?
         ORDER BY participant.display_name COLLATE NOCASE, participant.id",
    )
    .bind(i64::from(archived))
    .fetch_all(&pool)
    .await
    .map_err(persistence_error)?;
    let mut agents = Vec::with_capacity(rows.len());
    for row in rows {
        let id = ChatParticipantId::new(
            row.try_get::<String, _>("participant_id")
                .map_err(persistence_error)?,
        )
        .map_err(identifier_error)?;
        agents.push(read_agent(&pool, &id, &local_instances).await?);
    }
    Ok(agents)
}

#[tauri::command]
pub async fn chat_read_agent(
    app: tauri::AppHandle,
    db_url: String,
    agent_id: ChatParticipantId,
) -> ChatResult<ChatAiAgentRead> {
    let local_instances = local_provider_instances(&app);
    read_agent(&chat_pool(app, db_url).await?, &agent_id, &local_instances).await
}

/// The provider instance of each family on this device. Android runs no provider, so it has
/// none and reads what the enrolled desktop that would run each agent shares instead.
fn local_provider_instances(app: &tauri::AppHandle) -> reads::LocalProviderInstances {
    #[cfg(desktop)]
    {
        provider_agents::read_device_providers(app).local_instances()
    }
    #[cfg(mobile)]
    {
        match common::this_device_id(app) {
            Ok(device_id) => reads::LocalProviderInstances::peer_reader(device_id),
            Err(error) => {
                eprintln!(
                    "Chat could not read device provider status: {}",
                    error.message
                );
                reads::LocalProviderInstances::new()
            }
        }
    }
}

/// Sets the default model and options of an agent as a new policy revision.
#[tauri::command]
#[cfg(desktop)]
pub async fn chat_set_agent_policy(
    app: tauri::AppHandle,
    db_url: String,
    request: SetChatAgentPolicyCommand,
) -> ChatResult<ChatAiAgentRead> {
    validate_policy(&request.policy)?;
    let local_instances = local_provider_instances(&app);
    let pool = chat_pool(app, db_url).await?;
    set_agent_policy(&pool, &request).await?;
    read_agent(&pool, &request.agent_id, &local_instances).await
}

/// Creates an agent a person names, with its own model and effort, on a provider family this
/// device runs.
#[tauri::command]
#[cfg(desktop)]
pub async fn chat_create_agent(
    app: tauri::AppHandle,
    db_url: String,
    request: CreateChatAgentCommand,
) -> ChatResult<ChatAiAgentRead> {
    validate_policy(&request.policy)?;
    let providers = provider_agents::read_device_providers(&app);
    if providers.get(request.provider_family_id.as_str()).is_none() {
        return Err(ChatError::validation(
            "providerFamilyId",
            "This provider is not set up on this device",
        ));
    }
    let local_instances = providers.local_instances();
    let pool = chat_pool(app, db_url).await?;
    let agent_id = provider_agents::create_custom_agent(
        &pool,
        &request.provider_family_id,
        &request.display_name,
        &request.policy,
    )
    .await?;
    read_agent(&pool, &agent_id, &local_instances).await
}

/// Stores the policy of `request` as the newest revision of a non-archived agent.
#[cfg(desktop)]
async fn set_agent_policy(
    pool: &SqlitePool,
    request: &SetChatAgentPolicyCommand,
) -> ChatResult<()> {
    let now = now_timestamp()?;
    let mut transaction = pool.begin().await.map_err(persistence_error)?;
    let exists: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM chat_agents agent
         JOIN chat_participants participant ON participant.id = agent.participant_id
         WHERE agent.participant_id = ? AND participant.archived_at IS NULL",
    )
    .bind(request.agent_id.as_str())
    .fetch_optional(&mut *transaction)
    .await
    .map_err(persistence_error)?;
    if exists.is_none() {
        return Err(ChatError::new(
            ChatErrorCode::NotFound,
            "The AI agent was not found",
            true,
        ));
    }
    insert_policy_revision(&mut transaction, &request.agent_id, &request.policy, &now).await?;
    transaction.commit().await.map_err(persistence_error)
}

#[tauri::command]
#[cfg(desktop)]
pub async fn chat_archive_agent(
    app: tauri::AppHandle,
    db_url: String,
    agent_id: ChatParticipantId,
    expected_revision: u64,
    archived: bool,
) -> ChatResult<ChatAiAgentRead> {
    let local_instances = local_provider_instances(&app);
    let pool = chat_pool(app, db_url).await?;
    set_agent_archived(
        &pool,
        &agent_id,
        expected_revision,
        archived,
        &local_instances,
    )
    .await
}

/// Removes an agent a person named: deletes it when it was never used, and archives and hides it
/// otherwise.
#[tauri::command]
#[cfg(desktop)]
pub async fn chat_remove_custom_agent(
    app: tauri::AppHandle,
    db_url: String,
    agent_id: ChatParticipantId,
    expected_revision: u64,
) -> ChatResult<ChatCustomAgentRemoval> {
    let local_instances = local_provider_instances(&app);
    let pool = chat_pool(app, db_url).await?;
    remove_custom_agent(&pool, &agent_id, expected_revision, &local_instances).await
}

/// Brings a hidden agent a person named back to the agent list, still archived.
#[tauri::command]
#[cfg(desktop)]
pub async fn chat_restore_custom_agent(
    app: tauri::AppHandle,
    db_url: String,
    agent_id: ChatParticipantId,
    expected_revision: u64,
) -> ChatResult<ChatAiAgentRead> {
    let local_instances = local_provider_instances(&app);
    let pool = chat_pool(app, db_url).await?;
    restore_custom_agent(&pool, &agent_id, expected_revision, &local_instances).await
}

#[tauri::command]
#[cfg(any(test, mobile))]
pub async fn chat_read_mobile_channel_roster(
    app: tauri::AppHandle,
    db_url: String,
    channel_id: ChatChannelId,
) -> ChatResult<ChatChannelRosterRead> {
    let pool = chat_pool(app, db_url).await?;
    let channel = super::channels::read_channel(&pool, &channel_id).await?;
    let audience_revision: i64 = sqlx::query_scalar(
        "SELECT revision FROM chat_conversation_audience_state WHERE conversation_id = ?",
    )
    .bind(channel.conversation_id.as_str())
    .fetch_one(&pool)
    .await
    .map_err(persistence_error)?;
    Ok(ChatChannelRosterRead {
        channel_id,
        conversation_id: channel.conversation_id.clone(),
        audience_revision: u64_value(audience_revision)?,
        memberships: read_memberships_for_conversation(&pool, &channel.conversation_id, false)
            .await?,
    })
}

#[tauri::command]
pub async fn chat_read_project_primary_working_folder(
    app: tauri::AppHandle,
    db_url: String,
    project_id: String,
) -> ChatResult<ChatProjectPrimaryWorkingFolderRead> {
    let pool = chat_pool(app, db_url).await?;
    primary_folder::read_effective_primary_working_folder(&pool, &project_id).await
}

#[tauri::command]
#[cfg(desktop)]
pub async fn chat_set_project_primary_working_folder(
    app: tauri::AppHandle,
    db_url: String,
    project_id: String,
    working_folder_id: ProjectWorkingFolderId,
    expected_revision: u64,
) -> ChatResult<ChatProjectPrimaryWorkingFolderRead> {
    let pool = chat_pool(app, db_url).await?;
    primary_folder::set_primary_working_folder(
        &pool,
        &project_id,
        &working_folder_id,
        expected_revision,
        &now_timestamp()?,
    )
    .await
}

#[tauri::command]
pub async fn chat_post_message(
    app: tauri::AppHandle,
    db_url: String,
    request: PostChatMessageCommand,
) -> ChatResult<PostChatMessageResult> {
    match post_message(app, db_url, &request, None, None).await? {
        PostOutcome::Posted(result) => Ok(result),
        PostOutcome::Refused(refusal) => Err(refusal),
    }
}

/// What the step that writes a post did.
pub(super) enum PostOutcome<T> {
    /// The post was written.
    Posted(T),
    /// The scheduled request did not match its stored row. The refusal is already recorded as
    /// the failure of the scheduled message, and nothing was posted.
    Refused(ChatError),
}

/// A scheduled message being sent under the claim `claim_token`.
#[derive(Clone, Copy, Debug)]
pub(super) struct ScheduledSend<'a> {
    /// Scheduled message posted.
    pub(super) scheduled_message_id: &'a ChatScheduledMessageId,
    /// Claim the sender holds on it.
    pub(super) claim_token: &'a str,
    /// Occurrence a repeating message posts, or `None` for a one-time message.
    pub(super) occurrence: Option<ScheduledOccurrence<'a>>,
    /// The families the timer may start work of, or `None` when a person sends the message now.
    pub(super) unattended: Option<UnattendedStartRule>,
}

/// The occurrence of a repeating scheduled message a send posts. The post advances the series
/// instead of deleting the message.
#[derive(Clone, Copy, Debug)]
pub(super) struct ScheduledOccurrence<'a> {
    /// Occurrence key that the post ids and the command receipt derive from.
    pub(super) key: &'a str,
    /// Due time of the occurrence as stored when the send claimed it; the series advances only
    /// while it still names this occurrence.
    pub(super) due_at: &'a str,
    /// Due time of the occurrence after it.
    pub(super) next_at: &'a str,
}

impl ScheduledSend<'_> {
    /// Command id the post of this send records its receipt under: the stored request's id for
    /// a one-time message, and one derived from it and the occurrence for a repeating message,
    /// so each occurrence posts once.
    fn receipt_command_id(&self, client_command_id: &ChatCommandId) -> ChatResult<ChatCommandId> {
        match self.occurrence {
            None => Ok(client_command_id.clone()),
            Some(occurrence) => ChatCommandId::new(ganbaru_chat::ids::derived_id(
                ganbaru_chat::ids::SCHEDULED_OCCURRENCE_COMMAND_ID_PREFIX,
                &[client_command_id.as_str(), occurrence.key],
            )?)
            .map_err(identifier_error),
        }
    }

    /// Settles the claim of a send whose post already landed: a repeating message advances
    /// past the occurrence, and a one-time message is deleted.
    async fn settle_already_posted(&self, pool: &SqlitePool) -> ChatResult<()> {
        match self.occurrence {
            Some(occurrence) => {
                scheduling::finish_posted_occurrence(
                    pool,
                    self.scheduled_message_id,
                    self.claim_token,
                    occurrence,
                )
                .await
            }
            None => {
                sqlx::query(DELETE_CLAIMED_SCHEDULED_MESSAGE)
                    .bind(self.scheduled_message_id.as_str())
                    .bind(self.claim_token)
                    .execute(pool)
                    .await
                    .map_err(persistence_error)?;
                Ok(())
            }
        }
    }

    /// Finishes the send in `transaction`, the one that posts it: a repeating message advances
    /// past the occurrence, and a one-time message is deleted. A lost claim or a series that
    /// moved, as after a cancel, refuses the post so it rolls back.
    async fn finish_in(
        &self,
        transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        now: &UtcTimestamp,
    ) -> ChatResult<()> {
        let finished = match self.occurrence {
            Some(occurrence) => {
                scheduling::advance_claimed_series(
                    transaction,
                    self.scheduled_message_id,
                    self.claim_token,
                    occurrence,
                    now,
                )
                .await?
            }
            None => {
                sqlx::query(DELETE_CLAIMED_SCHEDULED_MESSAGE)
                    .bind(self.scheduled_message_id.as_str())
                    .bind(self.claim_token)
                    .execute(&mut **transaction)
                    .await
                    .map_err(persistence_error)?
                    .rows_affected()
                    == 1
            }
        };
        if finished {
            Ok(())
        } else {
            Err(ChatError::new(
                ChatErrorCode::Conflict,
                "The scheduled message changed before it was sent",
                true,
            ))
        }
    }
}

/// Ready-for-review work a post asks changes on. The post checks it in its own transaction and
/// refuses it unless the post continues it in a follow-up, which completes it with changes
/// requested.
#[cfg_attr(mobile, allow(dead_code))]
#[derive(Clone, Copy, Debug)]
pub(super) struct ReviewedWork<'a> {
    /// Assignment under review, which must be the latest work of the post's reply thread.
    pub(super) assignment_id: &'a ChatWorkAssignmentId,
    /// Revision the reviewer saw.
    pub(super) expected_revision: u64,
}

/// Posts `request`, or sends the scheduled message `scheduled` with it, and starts the work the
/// post routes to. A scheduled send whose request does not match its stored row is refused
/// and starts nothing. With `review`, the post is the note that asks changes on that work.
pub(super) async fn post_message(
    app: tauri::AppHandle,
    db_url: String,
    request: &PostChatMessageCommand,
    scheduled: Option<ScheduledSend<'_>>,
    review: Option<ReviewedWork<'_>>,
) -> ChatResult<PostOutcome<PostChatMessageResult>> {
    #[cfg(desktop)]
    let dispatch_app = app.clone();
    #[cfg(desktop)]
    let dispatch_db_url = db_url.clone();
    let device_id = this_device_id(&app)?;
    let pool = chat_pool(app.clone(), db_url).await?;
    let home = space_guard::require_channel_capability(
        &pool,
        &device_id,
        request.channel_id.as_str(),
        Capability::Comment,
    )
    .await?;
    space_guard::require_shareable_references(&pool, home, &request.references).await?;
    let writers = chat_writers(&app, &pool).await?;
    let posted = match write_post(
        &pool,
        request,
        scheduled,
        review,
        PostingDevice::this_device(&device_id, &writers),
    )
    .await?
    {
        PostOutcome::Posted(posted) => posted,
        PostOutcome::Refused(refusal) => return Ok(PostOutcome::Refused(refusal)),
    };
    #[cfg(desktop)]
    if let Some(assignment_id) = posted
        .assignment_write
        .assignment_id
        .clone()
        .filter(|_| posted.assignment_write.executes_here)
    {
        if posted.assignment_write.routed_as == Some(ChatFollowupRouting::Steer) {
            // A queued reply waits for the current turn to end, when follow-up recovery
            // continues the work with it.
            let input_message_id = posted.item_id.clone();
            tauri::async_runtime::spawn(async move {
                let _ = deliver_assignment_input(
                    dispatch_app.clone(),
                    dispatch_db_url.clone(),
                    assignment_id.clone(),
                    input_message_id,
                )
                .await;
                // An answer to a question whose asking run ended needs a new run to reach.
                if let Err(error) = assignments::resume_answered_assignments(
                    dispatch_app,
                    dispatch_db_url,
                    [assignment_id.as_str().to_owned()],
                )
                .await
                {
                    eprintln!("Answered Chat work did not continue: {error}");
                }
            });
        } else {
            tauri::async_runtime::spawn(async move {
                let _ = dispatch_assignment_job(dispatch_app, dispatch_db_url, assignment_id).await;
            });
        }
    }
    Ok(PostOutcome::Posted(posted.result))
}

/// Writes the post of `request` from `device`, the step every user post and scheduled send
/// runs before any work starts. A scheduled send first refuses a request that does not match
/// its stored row, so a peer that rewrote the request cannot redirect the post.
async fn write_post(
    pool: &SqlitePool,
    request: &PostChatMessageCommand,
    scheduled: Option<ScheduledSend<'_>>,
    review: Option<ReviewedWork<'_>>,
    device: PostingDevice<'_>,
) -> ChatResult<PostOutcome<PersistedPost>> {
    if let Some(send) = scheduled
        && let Some(refusal) = scheduling::refuse_mismatched_request(pool, send, request).await?
    {
        return Ok(PostOutcome::Refused(refusal));
    }
    validate_message_request(request)?;
    if scheduled.is_some() {
        scheduling::refuse_scheduled_post_choices(request)?;
    }
    persist_post_with(pool, request, scheduled, review, device)
        .await
        .map(PostOutcome::Posted)
}

/// A post written to the vault. Only desktop dispatches the work it routed.
#[cfg_attr(mobile, allow(dead_code))]
struct PersistedPost {
    result: PostChatMessageResult,
    item_id: ChatConversationItemId,
    assignment_write: AssignmentWrite,
}

/// Deletes a scheduled message whose device-local dispatch row holds the claim `?2`; the
/// dispatch row goes with it by cascade.
const DELETE_CLAIMED_SCHEDULED_MESSAGE: &str = "DELETE FROM chat_scheduled_messages
     WHERE id = ?1 AND EXISTS (
         SELECT 1 FROM chat_scheduled_message_dispatch dispatch
         WHERE dispatch.scheduled_message_id = ?1 AND dispatch.claim_token = ?2
     )";

/// Writes the post of `request` from `device` with no review.
#[cfg(test)]
async fn persist_post(
    pool: &SqlitePool,
    request: &PostChatMessageCommand,
    scheduled: Option<ScheduledSend<'_>>,
    device: PostingDevice<'_>,
) -> ChatResult<PersistedPost> {
    persist_post_with(pool, request, scheduled, None, device).await
}

/// Writes the post of `request` from `device` in one transaction. A scheduled send posts under
/// ids derived from the scheduled message and its occurrence, copies its stored attachment
/// values, and in the same transaction deletes a one-time scheduled message or advances a
/// repeating one past the occurrence, so each occurrence posts once even when the device stops
/// between steps. With `review`, the same transaction refuses the post
/// unless that work is still the latest of the reply thread, ready for review, and at the
/// revision the reviewer saw, and unless the post continues it in a follow-up assignment, which
/// completes it with changes requested and carries its pending replies.
async fn persist_post_with(
    pool: &SqlitePool,
    request: &PostChatMessageCommand,
    scheduled: Option<ScheduledSend<'_>>,
    review: Option<ReviewedWork<'_>>,
    device: PostingDevice<'_>,
) -> ChatResult<PersistedPost> {
    let receipt_command_id = match scheduled {
        Some(scheduled) => scheduled.receipt_command_id(&request.client_command_id)?,
        None => request.client_command_id.clone(),
    };
    if let Some(result) = read_post_receipt(pool, &receipt_command_id).await? {
        if let Some(scheduled) = scheduled {
            scheduled.settle_already_posted(pool).await?;
        }
        return Ok(PersistedPost {
            item_id: result.message.item_id.clone(),
            result,
            assignment_write: AssignmentWrite::NONE,
        });
    }
    let channel = super::channels::read_channel(pool, &request.channel_id).await?;
    if channel.archived_at.is_some() {
        return Err(ChatError::new(
            ChatErrorCode::Conflict,
            "Restore the channel before posting a message",
            true,
        ));
    }
    if let Some(reply_thread_id) = request.reply_thread_id.as_ref() {
        require_reply_thread(pool, reply_thread_id, &channel.conversation_id).await?;
    }
    let resolved_invocation = resolve_invoked_agent(
        pool,
        &channel.conversation_id,
        request.reply_thread_id.as_ref(),
        &request.references,
    )
    .await?;
    require_continuation_scope_is_unchanged(
        resolved_invocation
            .as_ref()
            .and_then(|invocation| invocation.active_assignment.as_ref())
            .is_some(),
        &request.references,
    )?;
    if let Some(rule) = scheduled.and_then(|scheduled| scheduled.unattended)
        && let Some(invocation) = resolved_invocation.as_ref()
    {
        let mut connection = pool.acquire().await.map_err(persistence_error)?;
        require_unattended_start(&mut connection, &invocation.agent_id, rule).await?;
    }
    if let Some(review) = review {
        require_reviewed_work_is_latest(resolved_invocation.as_ref(), review)?;
    }
    let now = now_timestamp()?;
    // This device's person posts the message, so its ids commit to that person.
    let person_id = local_participant_id(pool).await?;
    let (item_id, revision_id) = match scheduled {
        Some(scheduled) => {
            let ids = scheduled_post_ids(
                &person_id,
                scheduled.scheduled_message_id.as_str(),
                ScheduledPostTarget::Message,
                scheduled.occurrence.map(|occurrence| occurrence.key),
            )?;
            (ids.item_id, ids.revision_id)
        }
        None => (
            conversation_item_id(&person_id)?,
            message_revision_id(&person_id)?,
        ),
    };
    let attachments = match scheduled {
        Some(scheduled) => AttachmentSource::Scheduled {
            scheduled_message_id: scheduled.scheduled_message_id.as_str(),
            expected: request.attachment_ids.len(),
        },
        None => AttachmentSource::Device(&request.attachment_ids),
    };
    let target_reply_thread_id = match request.reply_thread_id.as_ref() {
        Some(reply_thread_id) => Some(reply_thread_id.clone()),
        None if has_thread_eligible_mention(request) => Some(reply_thread_id(&item_id)?),
        None => None,
    };
    let mut transaction = pool.begin().await.map_err(persistence_error)?;
    if let Some(review) = review {
        require_reviewable_assignment(
            &mut transaction,
            review.assignment_id,
            review.expected_revision,
        )
        .await?;
    }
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
    let order_key = next_item_order_key(
        &mut transaction,
        &channel.conversation_id,
        request.reply_thread_id.as_ref(),
    )
    .await?;
    insert_communication_message(
        &mut transaction,
        CommunicationMessageWrite {
            author: MessageAuthor::LocalPerson,
            item_id: &item_id,
            revision_id: &revision_id,
            conversation_id: &channel.conversation_id,
            reply_thread_id: request.reply_thread_id.as_ref(),
            order_key: &order_key,
            content: request.into(),
            attachments,
            invoked_agent_id: resolved_invocation
                .as_ref()
                .map(|invocation| &invocation.agent_id),
            now: &now,
        },
    )
    .await?;
    if request.reply_thread_id.is_none() {
        if let Some(reply_thread_id) = target_reply_thread_id.as_ref() {
            sqlx::query(
                "INSERT INTO chat_reply_threads
                (id, conversation_id, root_item_id, last_activity_at, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(reply_thread_id.as_str())
            .bind(channel.conversation_id.as_str())
            .bind(item_id.as_str())
            .bind(now.as_str())
            .bind(now.as_str())
            .bind(now.as_str())
            .execute(&mut *transaction)
            .await
            .map_err(persistence_error)?;
        }
    } else {
        let reply_thread_id = target_reply_thread_id.as_ref().ok_or_else(|| {
            ChatError::new(
                ChatErrorCode::Persistence,
                "A reply message lost its thread identity",
                true,
            )
        })?;
        sqlx::query(
            "UPDATE chat_reply_threads
             SET last_activity_at = ?,
                 revision = revision + 1, updated_at = ? WHERE id = ?",
        )
        .bind(now.as_str())
        .bind(now.as_str())
        .bind(reply_thread_id.as_str())
        .execute(&mut *transaction)
        .await
        .map_err(persistence_error)?;
    }
    sqlx::query(
        "UPDATE chat_conversations
         SET last_activity_at = ?, revision = revision + 1, updated_at = ? WHERE id = ?",
    )
    .bind(now.as_str())
    .bind(now.as_str())
    .bind(channel.conversation_id.as_str())
    .execute(&mut *transaction)
    .await
    .map_err(persistence_error)?;
    let assignment_write = match target_reply_thread_id.as_ref() {
        Some(reply_thread_id) => {
            persist_assignment_routing(
                &mut transaction,
                reply_thread_id,
                &item_id,
                resolved_invocation.as_ref(),
                PostRoutingChoices {
                    execution_target: request.execution_target.as_ref(),
                    followup_routing: request.followup_routing,
                },
                device,
                &now,
            )
            .await?
        }
        None => AssignmentWrite::NONE,
    };
    if let Some(review) = review {
        // Only a follow-up completes the reviewed work and carries its pending replies. Without
        // one no device can run the agent, so the note and the replies would reach no run:
        // the whole post rolls back and the reviewer keeps the note.
        let continued = assignment_write
            .assignment_id
            .as_ref()
            .is_some_and(|id| id != review.assignment_id);
        if !continued {
            return Err(review_refusal(
                REVIEW_REFUSED_NO_EXECUTING_DEVICE,
                "No device can run this agent, so the changes cannot be requested yet",
            ));
        }
    }
    if request.also_send_to_channel && request.reply_thread_id.is_some() {
        insert_channel_copy(
            &mut transaction,
            &channel.conversation_id,
            request,
            ChannelCopy {
                ids: scheduled
                    .map(|scheduled| {
                        scheduled_post_ids(
                            &person_id,
                            scheduled.scheduled_message_id.as_str(),
                            ScheduledPostTarget::ChannelCopy,
                            scheduled.occurrence.map(|occurrence| occurrence.key),
                        )
                    })
                    .transpose()?,
                attachments,
            },
            resolved_invocation
                .as_ref()
                .map(|invocation| &invocation.agent_id),
            &now,
        )
        .await?;
    }
    if let Some(scheduled) = scheduled {
        scheduled.finish_in(&mut transaction, &now).await?;
    }
    let receipt_locator = StoredPostMessageReceipt::Locator {
        message_item_id: item_id.clone(),
        reply_thread_id: target_reply_thread_id.clone(),
        assignment_id: assignment_write.assignment_id.clone(),
        assignment_input_queued: assignment_write.input_queued,
        routed_as: assignment_write.routed_as,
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
    let message = read_message(pool, &item_id).await?;
    let assignment = match assignment_write.assignment_id.as_ref() {
        Some(assignment_id) => Some(read_assignment(pool, assignment_id).await?),
        None => match target_reply_thread_id.as_ref() {
            Some(reply_thread_id) => {
                read_active_or_latest_assignment(pool, reply_thread_id).await?
            }
            None => None,
        },
    };
    let result = PostChatMessageResult {
        message,
        reply_thread_id: target_reply_thread_id,
        assignment,
        assignment_input_queued: assignment_write.input_queued,
        routed_as: assignment_write.routed_as,
    };
    let serialized = serde_json::to_string(&result).map_err(serialization_error)?;
    sqlx::query(
        "UPDATE chat_organizational_command_receipts
         SET state = 'completed', result_schema_version = 1, result_data = ?, updated_at = ?
         WHERE client_command_id = ?",
    )
    .bind(serialized)
    .bind(now_timestamp()?.as_str())
    .bind(receipt_command_id.as_str())
    .execute(pool)
    .await
    .map_err(persistence_error)?;
    Ok(PersistedPost {
        result,
        item_id,
        assignment_write,
    })
}

#[tauri::command]
pub async fn chat_schedule_message(
    app: tauri::AppHandle,
    db_url: String,
    request: ScheduleChatMessageCommand,
) -> ChatResult<ChatScheduledMessageRead> {
    scheduling::schedule_message(app, db_url, request).await
}

/// Schedules the message a person confirmed from an agent's schedule proposal.
#[tauri::command]
pub async fn chat_confirm_schedule_proposal(
    app: tauri::AppHandle,
    db_url: String,
    request: ConfirmScheduleProposalCommand,
) -> ChatResult<ChatScheduledMessageRead> {
    scheduling::confirm_schedule_proposal(app, db_url, request).await
}

/// Hides an agent's schedule proposal on this device. The dismissal never syncs.
#[tauri::command]
pub fn chat_dismiss_schedule_proposal(
    app: tauri::AppHandle,
    proposal_item_id: ChatConversationItemId,
) -> ChatResult<()> {
    scheduling::dismiss_schedule_proposal(&app, &proposal_item_id)
}

/// Reads whether each schedule proposal is pending, confirmed, or dismissed on this device.
#[tauri::command]
pub async fn chat_read_schedule_proposal_states(
    app: tauri::AppHandle,
    db_url: String,
    proposal_item_ids: Vec<ChatConversationItemId>,
) -> ChatResult<Vec<ChatScheduleProposalStateRead>> {
    scheduling::read_schedule_proposal_states(app, db_url, proposal_item_ids).await
}

/// Pushes the commit an agent's open push request names, after checking that the folder
/// still names it, and answers the request.
#[cfg(desktop)]
#[tauri::command]
pub async fn chat_confirm_push_request(
    app: tauri::AppHandle,
    db_url: String,
    request: ConfirmPushRequestCommand,
) -> ChatResult<PostChatMessageResult> {
    push_requests::confirm_push_request(app, db_url, request).await
}

/// Reads whether each push request is waiting, open, pushed, or closed.
#[cfg(desktop)]
#[tauri::command]
pub async fn chat_read_push_request_states(
    app: tauri::AppHandle,
    db_url: String,
    request_item_ids: Vec<ChatConversationItemId>,
) -> ChatResult<Vec<ChatPushRequestStateRead>> {
    push_requests::read_push_request_states(app, db_url, request_item_ids).await
}

/// Lists the active standing push approvals of a channel.
#[tauri::command]
pub async fn chat_list_push_approvals(
    app: tauri::AppHandle,
    db_url: String,
    channel_id: ChatChannelId,
) -> ChatResult<Vec<ChatChannelPushApprovalRead>> {
    let pool = chat_pool(app, db_url).await?;
    let channel = super::channels::read_channel(&pool, &channel_id).await?;
    push_approvals::list_push_approvals(&pool, &channel.conversation_id).await
}

/// Revokes a standing push approval, so later matching push requests ask again.
#[tauri::command]
pub async fn chat_revoke_push_approval(
    app: tauri::AppHandle,
    db_url: String,
    request: RevokeChatPushApprovalCommand,
) -> ChatResult<()> {
    let pool = chat_pool(app, db_url).await?;
    push_approvals::revoke_push_approval(&pool, &request).await
}

/// Lists the active remembered agent approvals of a channel.
#[tauri::command]
pub async fn chat_list_remembered_approvals(
    app: tauri::AppHandle,
    db_url: String,
    channel_id: ChatChannelId,
) -> ChatResult<Vec<ChatChannelRememberedApprovalRead>> {
    let pool = chat_pool(app, db_url).await?;
    let channel = super::channels::read_channel(&pool, &channel_id).await?;
    remembered_approvals::list_remembered_approvals(&pool, &channel.conversation_id).await
}

/// Revokes a remembered agent approval, so later matching requests ask again.
#[tauri::command]
pub async fn chat_revoke_remembered_approval(
    app: tauri::AppHandle,
    db_url: String,
    request: RevokeChatRememberedApprovalCommand,
) -> ChatResult<()> {
    let pool = chat_pool(app, db_url).await?;
    remembered_approvals::revoke(&pool, &request).await
}

/// Lists the live notes of a channel the local person belongs to, newest updated first.
#[tauri::command]
pub async fn chat_list_channel_notes(
    app: tauri::AppHandle,
    db_url: String,
    channel_id: ChatChannelId,
) -> ChatResult<Vec<ChatChannelNoteRead>> {
    channel_notes::list_channel_notes(&chat_pool(app, db_url).await?, &channel_id).await
}

/// Saves a note a person wrote in a channel.
#[tauri::command]
pub async fn chat_create_channel_note(
    app: tauri::AppHandle,
    db_url: String,
    request: CreateChatChannelNoteCommand,
) -> ChatResult<ChatChannelNoteRead> {
    let device_id = this_device_id(&app)?;
    let pool = chat_pool(app, db_url).await?;
    space_guard::require_channel_capability(
        &pool,
        &device_id,
        request.channel_id.as_str(),
        Capability::Comment,
    )
    .await?;
    channel_notes::create_channel_note(&pool, &request).await
}

/// Rewords a channel note at the revision the person saw.
#[tauri::command]
pub async fn chat_update_channel_note(
    app: tauri::AppHandle,
    db_url: String,
    request: UpdateChatChannelNoteCommand,
) -> ChatResult<ChatChannelNoteRead> {
    let device_id = this_device_id(&app)?;
    let pool = chat_pool(app, db_url).await?;
    space_guard::require_note_capability(
        &pool,
        &device_id,
        request.note_id.as_str(),
        Capability::Comment,
    )
    .await?;
    channel_notes::update_channel_note(&pool, &request).await
}

/// Deletes a channel note at the revision the person saw.
#[tauri::command]
pub async fn chat_delete_channel_note(
    app: tauri::AppHandle,
    db_url: String,
    request: DeleteChatChannelNoteCommand,
) -> ChatResult<()> {
    let device_id = this_device_id(&app)?;
    let pool = chat_pool(app, db_url).await?;
    space_guard::require_note_capability(
        &pool,
        &device_id,
        request.note_id.as_str(),
        Capability::Comment,
    )
    .await?;
    channel_notes::delete_channel_note(&pool, &request).await
}

/// Saves an agent's note proposal as a channel note, as suggested or with the person's text.
#[tauri::command]
pub async fn chat_accept_note_proposal(
    app: tauri::AppHandle,
    db_url: String,
    request: AcceptChatNoteProposalCommand,
) -> ChatResult<ChatChannelNoteRead> {
    let device_id = this_device_id(&app)?;
    let pool = chat_pool(app, db_url).await?;
    space_guard::require_item_capability(
        &pool,
        &device_id,
        request.item_id.as_str(),
        Capability::Comment,
    )
    .await?;
    channel_notes::accept_note_proposal(&pool, &request).await
}

/// Dismisses an agent's note proposal so no device saves it.
#[tauri::command]
pub async fn chat_dismiss_note_proposal(
    app: tauri::AppHandle,
    db_url: String,
    request: DismissChatNoteProposalCommand,
) -> ChatResult<()> {
    let device_id = this_device_id(&app)?;
    let pool = chat_pool(app, db_url).await?;
    space_guard::require_item_capability(
        &pool,
        &device_id,
        request.item_id.as_str(),
        Capability::Comment,
    )
    .await?;
    channel_notes::dismiss_note_proposal(&pool, &request).await
}

/// Reads whether each note proposal is pending, saved, or dismissed on every enrolled device.
#[tauri::command]
pub async fn chat_read_note_proposal_states(
    app: tauri::AppHandle,
    db_url: String,
    proposal_item_ids: Vec<ChatConversationItemId>,
) -> ChatResult<Vec<ChatNoteProposalStateRead>> {
    channel_notes::read_note_proposal_states(&chat_pool(app, db_url).await?, proposal_item_ids)
        .await
}

#[tauri::command]
pub async fn chat_list_scheduled_messages(
    app: tauri::AppHandle,
    db_url: String,
    channel_id: ChatChannelId,
    reply_thread_id: Option<ChatReplyThreadId>,
) -> ChatResult<Vec<ChatScheduledMessageRead>> {
    scheduling::list_scheduled_messages(app, db_url, channel_id, reply_thread_id).await
}

#[tauri::command]
pub async fn chat_cancel_scheduled_message(
    app: tauri::AppHandle,
    db_url: String,
    scheduled_message_id: ChatScheduledMessageId,
) -> ChatResult<()> {
    scheduling::cancel_scheduled_message(app, db_url, scheduled_message_id).await
}

#[tauri::command]
pub async fn chat_update_scheduled_message(
    app: tauri::AppHandle,
    db_url: String,
    request: UpdateScheduledChatMessageCommand,
) -> ChatResult<ChatScheduledMessageRead> {
    scheduling::update_scheduled_message(app, db_url, request).await
}

#[tauri::command]
pub async fn chat_retry_scheduled_message(
    app: tauri::AppHandle,
    db_url: String,
    scheduled_message_id: ChatScheduledMessageId,
) -> ChatResult<ChatScheduledMessageRead> {
    scheduling::retry_scheduled_message(app, db_url, scheduled_message_id).await
}

#[tauri::command]
pub async fn chat_send_scheduled_message_now(
    app: tauri::AppHandle,
    db_url: String,
    scheduled_message_id: ChatScheduledMessageId,
) -> ChatResult<PostChatMessageResult> {
    scheduling::send_scheduled_message_now(app, db_url, scheduled_message_id).await
}

#[tauri::command]
pub async fn chat_dispatch_due_scheduled_messages(
    app: tauri::AppHandle,
    db_url: String,
) -> ChatResult<ChatScheduledMessageDispatchRead> {
    scheduling::dispatch_due_scheduled_messages(app, db_url).await
}

#[tauri::command]
#[cfg(desktop)]
pub async fn chat_recover_assignment_dispatch_jobs(
    app: tauri::AppHandle,
    db_url: String,
) -> ChatResult<u32> {
    assignments::recover_assignment_dispatch_jobs(app, db_url).await
}

#[tauri::command]
pub async fn chat_read_channel_page(
    app: tauri::AppHandle,
    db_url: String,
    channel_id: ChatChannelId,
    cursor: Option<String>,
    limit: Option<u32>,
) -> ChatResult<ChatChannelPageRead> {
    let pool = chat_pool(app, db_url).await?;
    read_channel_page(&pool, channel_id, cursor.as_deref(), limit).await
}

/// Posts `request` from device `device_id` as `chat_post_message` does for a device with no
/// provider configured, for the action contracts. It starts no work.
#[cfg(test)]
pub(crate) async fn post_message_for_scale_guards(
    pool: &SqlitePool,
    device_id: &str,
    request: &PostChatMessageCommand,
) -> ChatResult<PostChatMessageResult> {
    let home = space_guard::require_channel_capability(
        pool,
        device_id,
        request.channel_id.as_str(),
        Capability::Comment,
    )
    .await?;
    space_guard::require_shareable_references(pool, home, &request.references).await?;
    let enrolled = common::active_writer_devices(pool).await?;
    let writers =
        workflow::ChatWriters::new(std::iter::once(device_id.to_string()).chain(enrolled));
    let device = PostingDevice::this_device(device_id, &writers);
    match write_post(pool, request, None, None, device).await? {
        PostOutcome::Posted(posted) => Ok(posted.result),
        PostOutcome::Refused(refusal) => Err(refusal),
    }
}

/// Reads the newest channel page as `chat_read_channel_page` does, for the query plan guard.
#[cfg(test)]
pub(crate) async fn read_channel_page_for_plan_guard(
    pool: &sqlx::SqlitePool,
    channel_id: ChatChannelId,
) -> ChatResult<ChatChannelPageRead> {
    read_channel_page(pool, channel_id, None, None).await
}

/// Reads the newest reply thread page as `chat_read_reply_thread_page` does, for the query plan
/// guard.
#[cfg(test)]
pub(crate) async fn read_reply_thread_page_for_plan_guard(
    pool: &sqlx::SqlitePool,
    reply_thread_id: &ChatReplyThreadId,
) -> ChatResult<ChatReplyThreadPageRead> {
    read_reply_thread_page(pool, reply_thread_id, None, DEFAULT_PAGE_SIZE).await
}

/// Reads one page of a channel's root messages ending at `cursor`, oldest first.
async fn read_channel_page(
    pool: &sqlx::SqlitePool,
    channel_id: ChatChannelId,
    cursor: Option<&str>,
    limit: Option<u32>,
) -> ChatResult<ChatChannelPageRead> {
    let channel = super::channels::read_channel(pool, &channel_id).await?;
    let page = read_root_message_page(pool, &channel.conversation_id, cursor, limit).await?;
    Ok(ChatChannelPageRead {
        channel_id,
        messages: page.messages,
        previous_cursor: page.previous_cursor,
        revision: channel.revision,
    })
}

/// One page of a conversation's root messages, oldest first.
struct RootMessagePage {
    messages: Vec<ChatMessageRead>,
    previous_cursor: Option<String>,
}

/// Reads one page of conversation `conversation_id`'s root messages ending at `cursor`, oldest
/// first.
///
/// Root messages order by `(order_key, id)`, so messages that share an order key after a
/// concurrent post page in a stable order without gaps or repeats.
async fn read_root_message_page(
    pool: &sqlx::SqlitePool,
    conversation_id: &ChatConversationId,
    cursor: Option<&str>,
    limit: Option<u32>,
) -> ChatResult<RootMessagePage> {
    let end = parse_cursor(cursor)?;
    let limit = limit.unwrap_or(DEFAULT_PAGE_SIZE).clamp(1, MAX_PAGE_SIZE);
    let rows = sqlx::query(
        "SELECT id, order_key
         FROM chat_conversation_items
         WHERE conversation_id = ? AND reply_thread_id IS NULL AND item_kind = 'message'
           AND (? IS NULL OR (order_key, id) < (?, ?) OR (? AND order_key = ? AND id = ?))
         ORDER BY order_key DESC, id DESC LIMIT ?",
    )
    .bind(conversation_id.as_str())
    .bind(end.as_ref().map(|end| end.order_key.as_str()))
    .bind(end.as_ref().map(|end| end.order_key.as_str()))
    .bind(end.as_ref().map(|end| end.item_id.as_str()))
    .bind(end.as_ref().is_some_and(|end| end.inclusive))
    .bind(end.as_ref().map(|end| end.order_key.as_str()))
    .bind(end.as_ref().map(|end| end.item_id.as_str()))
    .bind(i64::from(limit))
    .fetch_all(pool)
    .await
    .map_err(persistence_error)?;
    let previous_cursor = rows
        .last()
        .filter(|_| rows.len() == limit as usize)
        .map(|row| {
            Ok::<_, sqlx::Error>(PageCursor::before(
                &row.try_get::<String, _>("order_key")?,
                &row.try_get::<String, _>("id")?,
            ))
        })
        .transpose()
        .map_err(persistence_error)?;
    let item_ids = rows
        .iter()
        .rev()
        .map(|row| {
            ChatConversationItemId::new(row.try_get::<String, _>("id").map_err(persistence_error)?)
                .map_err(identifier_error)
        })
        .collect::<ChatResult<Vec<_>>>()?;
    let mut authors = crate::chat::shared_authors::SharedAuthors::default();
    let messages = read_messages(pool, &item_ids, &mut authors).await?;
    Ok(RootMessagePage {
        messages,
        previous_cursor,
    })
}

#[tauri::command]
pub async fn chat_read_reply_thread_page(
    app: tauri::AppHandle,
    db_url: String,
    reply_thread_id: ChatReplyThreadId,
    cursor: Option<String>,
    limit: Option<u32>,
) -> ChatResult<ChatReplyThreadPageRead> {
    let pool = chat_pool(app, db_url).await?;
    read_reply_thread_page(
        &pool,
        &reply_thread_id,
        parse_cursor(cursor.as_deref())?,
        limit.unwrap_or(DEFAULT_PAGE_SIZE).clamp(1, MAX_PAGE_SIZE),
    )
    .await
}

#[tauri::command]
pub async fn chat_search_messages(
    app: tauri::AppHandle,
    db_url: String,
    query: String,
    project_id: Option<String>,
    limit: Option<u32>,
) -> ChatResult<Vec<ChatMessageSearchResultRead>> {
    let fts_query = normalized_fts_query(&query)?;
    let pool = chat_pool(app, db_url).await?;
    search_messages(&pool, fts_query, project_id.as_deref(), limit).await
}

/// Searches organizational messages. A result whose author has no local participant shows the
/// author label snapshot in the personal space and the verified author's name in a shared one.
/// Search runs over project channels, so a channel held without its project is left out.
async fn search_messages(
    pool: &sqlx::SqlitePool,
    fts_query: String,
    project_id: Option<&str>,
    limit: Option<u32>,
) -> ChatResult<Vec<ChatMessageSearchResultRead>> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT
            channel.project_id,
            channel.id AS channel_id,
            channel.name AS channel_name,
            search.conversation_id,
            search.reply_thread_id,
            search.message_item_id,
            item.order_key,
            participant.id AS author_participant_id,
            participant.participant_kind AS author_participant_kind,
            coalesce(participant.display_name, message.author_label_snapshot)
                AS author_display_name,
            snippet(chat_communication_search_fts, 4, '<mark>', '</mark>', '…', 24) AS excerpt,
            item.created_at
         FROM chat_communication_search_fts search
         JOIN chat_conversation_items item ON item.id = search.message_item_id
         JOIN chat_communication_messages message ON message.item_id = item.id
         LEFT JOIN chat_participants participant
           ON participant.id = message.author_participant_id
         JOIN chat_channels channel ON channel.conversation_id = search.conversation_id
         WHERE chat_communication_search_fts MATCH ?
           AND channel.project_id IS NOT NULL
           AND (? IS NULL OR channel.project_id = ?)
           AND NOT {}
         ORDER BY rank, item.created_at DESC
         LIMIT ?",
        inputs::AWAITING_DELIVERY_SQL
    )))
    .bind(fts_query)
    .bind(project_id)
    .bind(project_id)
    .bind(i64::from(limit.unwrap_or(50).clamp(1, MAX_SEARCH_RESULTS)))
    .fetch_all(pool)
    .await
    .map_err(persistence_error)?;
    let mut results = rows
        .into_iter()
        .map(|row| {
            Ok(ChatMessageSearchResultRead {
                project_id: row.try_get("project_id").map_err(persistence_error)?,
                channel_id: ChatChannelId::new(
                    row.try_get::<String, _>("channel_id")
                        .map_err(persistence_error)?,
                )
                .map_err(identifier_error)?,
                channel_name: row.try_get("channel_name").map_err(persistence_error)?,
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
                message_item_id: ChatConversationItemId::new(
                    row.try_get::<String, _>("message_item_id")
                        .map_err(persistence_error)?,
                )
                .map_err(identifier_error)?,
                anchor_cursor: PageCursor::through(
                    &row.try_get::<String, _>("order_key")
                        .map_err(persistence_error)?,
                    &row.try_get::<String, _>("message_item_id")
                        .map_err(persistence_error)?,
                ),
                author_participant_id: row
                    .try_get::<Option<String>, _>("author_participant_id")
                    .map_err(persistence_error)?
                    .map(ChatParticipantId::new)
                    .transpose()
                    .map_err(identifier_error)?,
                author_kind: row
                    .try_get::<Option<String>, _>("author_participant_kind")
                    .map_err(persistence_error)?
                    .as_deref()
                    .map(parse_participant_kind)
                    .transpose()?,
                author_display_name: row
                    .try_get("author_display_name")
                    .map_err(persistence_error)?,
                excerpt: row.try_get("excerpt").map_err(persistence_error)?,
                created_at: timestamp(row.try_get("created_at").map_err(persistence_error)?)?,
            })
        })
        .collect::<ChatResult<Vec<_>>>()?;
    let mut authors = crate::chat::shared_authors::SharedAuthors::default();
    for result in &mut results {
        if result.author_participant_id.is_some() {
            continue;
        }
        if let Some(author) = crate::chat::shared_authors::shared_message_author(
            pool,
            result.message_item_id.as_str(),
            &mut authors,
        )
        .await?
        {
            result.author_display_name = author.display_name.unwrap_or_default();
        }
    }
    Ok(results)
}

/// Cancels active work from any enrolled device. The settled state replicates, and the executing
/// device stops the run when it applies it; a desktop also stops what it runs itself.
#[tauri::command]
pub async fn chat_cancel_assignment(
    app: tauri::AppHandle,
    db_url: String,
    assignment_id: ChatWorkAssignmentId,
    expected_revision: u64,
) -> ChatResult<ChatWorkAssignmentRead> {
    let pool = chat_pool(app.clone(), db_url.clone()).await?;
    let cancelled =
        workflow::cancel_assignment_work(&pool, &assignment_id, expected_revision).await?;
    let assignment = cancelled.assignment.clone();
    #[cfg(desktop)]
    assignments::end_cancelled_work(&app, &db_url, &pool, cancelled, "assignment-cancel").await?;
    Ok(assignment)
}

/// Accepts ready-for-review work or requests changes with a note, which continues the work in the same thread.
#[tauri::command]
#[cfg(desktop)]
pub async fn chat_review_assignment(
    app: tauri::AppHandle,
    db_url: String,
    assignment_id: ChatWorkAssignmentId,
    expected_revision: u64,
    review: ChatAssignmentReviewRequest,
) -> ChatResult<ChatWorkAssignmentRead> {
    assignments::review_assignment(app, db_url, assignment_id, expected_revision, review).await
}

#[tauri::command]
#[cfg(desktop)]
pub async fn chat_retry_assignment(
    app: tauri::AppHandle,
    db_url: String,
    assignment_id: ChatWorkAssignmentId,
    expected_revision: u64,
) -> ChatResult<ChatWorkAssignmentRead> {
    assignments::retry_assignment(app, db_url, assignment_id, expected_revision).await
}

/// Lists the assignments that wait for the person in every channel, or in one project's
/// channels, by priority and recency, with how many match in all.
#[tauri::command]
pub async fn chat_list_review_queue(
    app: tauri::AppHandle,
    db_url: String,
    project_id: Option<String>,
) -> ChatResult<ChatReviewQueueRead> {
    review_queue::list_review_queue(app, db_url, project_id).await
}

/// Lists the replies routed to an assignment after the message that started it, with their
/// delivery state.
#[tauri::command]
pub async fn chat_list_assignment_inputs(
    app: tauri::AppHandle,
    db_url: String,
    assignment_id: ChatWorkAssignmentId,
) -> ChatResult<Vec<ChatAssignmentInputRead>> {
    inputs::list_assignment_inputs_command(app, db_url, assignment_id).await
}

/// Replaces the text of a reply that has not reached the agent yet.
#[tauri::command]
pub async fn chat_edit_assignment_input(
    app: tauri::AppHandle,
    db_url: String,
    input_id: ChatAssignmentInputId,
    edit: ChatAssignmentInputEditRequest,
) -> ChatResult<ChatAssignmentInputRead> {
    inputs::edit_assignment_input_command(app, db_url, input_id, edit).await
}

/// Cancels a reply that has not reached the agent yet, keeping it in the thread.
#[tauri::command]
pub async fn chat_cancel_assignment_input(
    app: tauri::AppHandle,
    db_url: String,
    input_id: ChatAssignmentInputId,
) -> ChatResult<ChatAssignmentInputRead> {
    inputs::cancel_assignment_input_command(app, db_url, input_id).await
}

/// Holds a waiting reply back from delivery, or resumes it, keeping its place in the queue.
#[tauri::command]
pub async fn chat_set_assignment_input_held(
    app: tauri::AppHandle,
    db_url: String,
    input_id: ChatAssignmentInputId,
    held: bool,
) -> ChatResult<ChatAssignmentInputRead> {
    inputs::set_assignment_input_held_command(app, db_url, input_id, held).await
}

/// Sends a waiting reply into the current turn of its work instead of after it.
#[tauri::command]
pub async fn chat_steer_assignment_input(
    app: tauri::AppHandle,
    db_url: String,
    input_id: ChatAssignmentInputId,
) -> ChatResult<ChatAssignmentInputRead> {
    inputs::steer_assignment_input_command(app, db_url, input_id).await
}

/// Puts the waiting replies of an assignment in a new order, returning every input it lists.
#[tauri::command]
pub async fn chat_reorder_assignment_inputs(
    app: tauri::AppHandle,
    db_url: String,
    assignment_id: ChatWorkAssignmentId,
    ordered_input_ids: Vec<ChatAssignmentInputId>,
) -> ChatResult<Vec<ChatAssignmentInputRead>> {
    inputs::reorder_assignment_inputs_command(app, db_url, assignment_id, ordered_input_ids).await
}

/// Starts the work of a mention whose post recorded no assignment, running it on this device.
#[tauri::command]
#[cfg(desktop)]
pub async fn chat_start_mentioned_assignment(
    app: tauri::AppHandle,
    db_url: String,
    message_item_id: ChatConversationItemId,
    agent_id: ChatParticipantId,
) -> ChatResult<ChatWorkAssignmentRead> {
    assignments::start_mentioned_assignment(app, db_url, message_item_id, agent_id).await
}

#[cfg(test)]
mod tests;
