//! Commands over [`crate::chat::organization`].

pub mod access;
pub mod direct;
pub mod message_edits;
pub mod notices;
pub mod people;
pub mod reactions;

use crate::chat::context::{AgentRuns, ChatStore};
use crate::chat::organization as service;
use crate::chat::organization::{
    AcceptChatNoteProposalCommand, ChatNoteProposalStateRead, CreateChatChannelNoteCommand,
    DeleteChatChannelNoteCommand, DismissChatNoteProposalCommand, UpdateChatChannelNoteCommand,
};
#[cfg(desktop)]
use ganbaru_chat::coordination::contracts::{
    ChatPushRequestStateRead, ConfirmPushRequestCommand, CreateChatAgentCommand,
    SetChatAgentPolicyCommand,
};
use ganbaru_chat::coordination::contracts::{
    ChatScheduleProposalStateRead, ChatScheduledMessageRead, ConfirmScheduleProposalCommand,
    PostChatMessageCommand, PostChatMessageResult, RevokeChatPushApprovalCommand,
    RevokeChatRememberedApprovalCommand, ScheduleChatMessageCommand,
    UpdateScheduledChatMessageCommand,
};
use ganbaru_chat_contracts::models::{
    ChatAiAgentRead, ChatAssignmentInputEditRequest, ChatAssignmentInputId,
    ChatAssignmentInputRead, ChatChannelId, ChatChannelNoteRead, ChatChannelPageRead,
    ChatChannelPushApprovalRead, ChatChannelRememberedApprovalRead, ChatConversationItemId,
    ChatMessageSearchResultRead, ChatParticipantId, ChatProjectPrimaryWorkingFolderRead,
    ChatReplyThreadId, ChatReplyThreadPageRead, ChatResult, ChatReviewQueueRead,
    ChatScheduledMessageDispatchRead, ChatScheduledMessageId, ChatWorkAssignmentId,
    ChatWorkAssignmentRead,
};
#[cfg(desktop)]
use ganbaru_chat_contracts::models::{
    ChatAssignmentReviewRequest, ChatCustomAgentRemoval, ProjectWorkingFolderId,
};
use tauri::State;

#[tauri::command]
pub async fn chat_list_agents(
    store: State<'_, ChatStore>,
    db_url: String,
    archived: bool,
) -> ChatResult<Vec<ChatAiAgentRead>> {
    service::chat_list_agents(&store, db_url, archived).await
}

#[tauri::command]
pub async fn chat_read_agent(
    store: State<'_, ChatStore>,
    db_url: String,
    agent_id: ChatParticipantId,
) -> ChatResult<ChatAiAgentRead> {
    service::chat_read_agent(&store, db_url, agent_id).await
}

#[tauri::command]
#[cfg(desktop)]
pub async fn chat_create_agent(
    store: State<'_, ChatStore>,
    db_url: String,
    request: CreateChatAgentCommand,
) -> ChatResult<ChatAiAgentRead> {
    service::chat_create_agent(&store, db_url, request).await
}

#[tauri::command]
#[cfg(desktop)]
pub async fn chat_set_agent_policy(
    store: State<'_, ChatStore>,
    db_url: String,
    request: SetChatAgentPolicyCommand,
) -> ChatResult<ChatAiAgentRead> {
    service::chat_set_agent_policy(&store, db_url, request).await
}

#[tauri::command]
#[cfg(desktop)]
pub async fn chat_archive_agent(
    store: State<'_, ChatStore>,
    db_url: String,
    agent_id: ChatParticipantId,
    expected_revision: u64,
    archived: bool,
) -> ChatResult<ChatAiAgentRead> {
    service::chat_archive_agent(&store, db_url, agent_id, expected_revision, archived).await
}

#[tauri::command]
#[cfg(desktop)]
pub async fn chat_remove_custom_agent(
    store: State<'_, ChatStore>,
    db_url: String,
    agent_id: ChatParticipantId,
    expected_revision: u64,
) -> ChatResult<ChatCustomAgentRemoval> {
    service::chat_remove_custom_agent(&store, db_url, agent_id, expected_revision).await
}

#[tauri::command]
#[cfg(desktop)]
pub async fn chat_restore_custom_agent(
    store: State<'_, ChatStore>,
    db_url: String,
    agent_id: ChatParticipantId,
    expected_revision: u64,
) -> ChatResult<ChatAiAgentRead> {
    service::chat_restore_custom_agent(&store, db_url, agent_id, expected_revision).await
}

#[tauri::command]
pub async fn chat_read_project_primary_working_folder(
    store: State<'_, ChatStore>,
    db_url: String,
    project_id: String,
) -> ChatResult<ChatProjectPrimaryWorkingFolderRead> {
    service::chat_read_project_primary_working_folder(&store, db_url, project_id).await
}

#[tauri::command]
#[cfg(desktop)]
pub async fn chat_set_project_primary_working_folder(
    store: State<'_, ChatStore>,
    db_url: String,
    project_id: String,
    working_folder_id: ProjectWorkingFolderId,
    expected_revision: u64,
) -> ChatResult<ChatProjectPrimaryWorkingFolderRead> {
    service::chat_set_project_primary_working_folder(
        &store,
        db_url,
        project_id,
        working_folder_id,
        expected_revision,
    )
    .await
}

#[tauri::command]
pub async fn chat_post_message(
    runs: State<'_, AgentRuns>,
    db_url: String,
    request: PostChatMessageCommand,
) -> ChatResult<PostChatMessageResult> {
    service::chat_post_message(&runs, db_url, request).await
}

#[tauri::command]
pub async fn chat_schedule_message(
    store: State<'_, ChatStore>,
    db_url: String,
    request: ScheduleChatMessageCommand,
) -> ChatResult<ChatScheduledMessageRead> {
    service::chat_schedule_message(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_confirm_schedule_proposal(
    store: State<'_, ChatStore>,
    db_url: String,
    request: ConfirmScheduleProposalCommand,
) -> ChatResult<ChatScheduledMessageRead> {
    service::chat_confirm_schedule_proposal(&store, db_url, request).await
}

#[tauri::command]
pub fn chat_dismiss_schedule_proposal(
    store: State<'_, ChatStore>,
    proposal_item_id: ChatConversationItemId,
) -> ChatResult<()> {
    service::chat_dismiss_schedule_proposal(&store, proposal_item_id)
}

#[tauri::command]
pub async fn chat_read_schedule_proposal_states(
    store: State<'_, ChatStore>,
    db_url: String,
    proposal_item_ids: Vec<ChatConversationItemId>,
) -> ChatResult<Vec<ChatScheduleProposalStateRead>> {
    service::chat_read_schedule_proposal_states(&store, db_url, proposal_item_ids).await
}

#[cfg(desktop)]
#[tauri::command]
pub async fn chat_confirm_push_request(
    runs: State<'_, AgentRuns>,
    db_url: String,
    request: ConfirmPushRequestCommand,
) -> ChatResult<PostChatMessageResult> {
    service::chat_confirm_push_request(&runs, db_url, request).await
}

#[cfg(desktop)]
#[tauri::command]
pub async fn chat_read_push_request_states(
    store: State<'_, ChatStore>,
    db_url: String,
    request_item_ids: Vec<ChatConversationItemId>,
) -> ChatResult<Vec<ChatPushRequestStateRead>> {
    service::chat_read_push_request_states(&store, db_url, request_item_ids).await
}

#[tauri::command]
pub async fn chat_list_push_approvals(
    store: State<'_, ChatStore>,
    db_url: String,
    channel_id: ChatChannelId,
) -> ChatResult<Vec<ChatChannelPushApprovalRead>> {
    service::chat_list_push_approvals(&store, db_url, channel_id).await
}

#[tauri::command]
pub async fn chat_revoke_push_approval(
    store: State<'_, ChatStore>,
    db_url: String,
    request: RevokeChatPushApprovalCommand,
) -> ChatResult<()> {
    service::chat_revoke_push_approval(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_list_remembered_approvals(
    store: State<'_, ChatStore>,
    db_url: String,
    channel_id: ChatChannelId,
) -> ChatResult<Vec<ChatChannelRememberedApprovalRead>> {
    service::chat_list_remembered_approvals(&store, db_url, channel_id).await
}

#[tauri::command]
pub async fn chat_revoke_remembered_approval(
    store: State<'_, ChatStore>,
    db_url: String,
    request: RevokeChatRememberedApprovalCommand,
) -> ChatResult<()> {
    service::chat_revoke_remembered_approval(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_list_channel_notes(
    store: State<'_, ChatStore>,
    db_url: String,
    channel_id: ChatChannelId,
) -> ChatResult<Vec<ChatChannelNoteRead>> {
    service::chat_list_channel_notes(&store, db_url, channel_id).await
}

#[tauri::command]
pub async fn chat_create_channel_note(
    store: State<'_, ChatStore>,
    db_url: String,
    request: CreateChatChannelNoteCommand,
) -> ChatResult<ChatChannelNoteRead> {
    service::chat_create_channel_note(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_update_channel_note(
    store: State<'_, ChatStore>,
    db_url: String,
    request: UpdateChatChannelNoteCommand,
) -> ChatResult<ChatChannelNoteRead> {
    service::chat_update_channel_note(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_delete_channel_note(
    store: State<'_, ChatStore>,
    db_url: String,
    request: DeleteChatChannelNoteCommand,
) -> ChatResult<()> {
    service::chat_delete_channel_note(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_accept_note_proposal(
    store: State<'_, ChatStore>,
    db_url: String,
    request: AcceptChatNoteProposalCommand,
) -> ChatResult<ChatChannelNoteRead> {
    service::chat_accept_note_proposal(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_dismiss_note_proposal(
    store: State<'_, ChatStore>,
    db_url: String,
    request: DismissChatNoteProposalCommand,
) -> ChatResult<()> {
    service::chat_dismiss_note_proposal(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_read_note_proposal_states(
    store: State<'_, ChatStore>,
    db_url: String,
    proposal_item_ids: Vec<ChatConversationItemId>,
) -> ChatResult<Vec<ChatNoteProposalStateRead>> {
    service::chat_read_note_proposal_states(&store, db_url, proposal_item_ids).await
}

#[tauri::command]
pub async fn chat_list_scheduled_messages(
    store: State<'_, ChatStore>,
    db_url: String,
    channel_id: ChatChannelId,
    reply_thread_id: Option<ChatReplyThreadId>,
) -> ChatResult<Vec<ChatScheduledMessageRead>> {
    service::chat_list_scheduled_messages(&store, db_url, channel_id, reply_thread_id).await
}

#[tauri::command]
pub async fn chat_cancel_scheduled_message(
    store: State<'_, ChatStore>,
    db_url: String,
    scheduled_message_id: ChatScheduledMessageId,
) -> ChatResult<()> {
    service::chat_cancel_scheduled_message(&store, db_url, scheduled_message_id).await
}

#[tauri::command]
pub async fn chat_retry_scheduled_message(
    store: State<'_, ChatStore>,
    db_url: String,
    scheduled_message_id: ChatScheduledMessageId,
) -> ChatResult<ChatScheduledMessageRead> {
    service::chat_retry_scheduled_message(&store, db_url, scheduled_message_id).await
}

#[tauri::command]
pub async fn chat_update_scheduled_message(
    store: State<'_, ChatStore>,
    db_url: String,
    request: UpdateScheduledChatMessageCommand,
) -> ChatResult<ChatScheduledMessageRead> {
    service::chat_update_scheduled_message(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_send_scheduled_message_now(
    runs: State<'_, AgentRuns>,
    db_url: String,
    scheduled_message_id: ChatScheduledMessageId,
) -> ChatResult<PostChatMessageResult> {
    service::chat_send_scheduled_message_now(&runs, db_url, scheduled_message_id).await
}

#[tauri::command]
pub async fn chat_dispatch_due_scheduled_messages(
    runs: State<'_, AgentRuns>,
    db_url: String,
) -> ChatResult<ChatScheduledMessageDispatchRead> {
    service::chat_dispatch_due_scheduled_messages(&runs, db_url).await
}

#[tauri::command]
pub async fn chat_read_channel_page(
    store: State<'_, ChatStore>,
    db_url: String,
    channel_id: ChatChannelId,
    cursor: Option<String>,
    limit: Option<u32>,
) -> ChatResult<ChatChannelPageRead> {
    service::chat_read_channel_page(&store, db_url, channel_id, cursor, limit).await
}

#[tauri::command]
pub async fn chat_read_reply_thread_page(
    store: State<'_, ChatStore>,
    db_url: String,
    reply_thread_id: ChatReplyThreadId,
    cursor: Option<String>,
    limit: Option<u32>,
) -> ChatResult<ChatReplyThreadPageRead> {
    service::chat_read_reply_thread_page(&store, db_url, reply_thread_id, cursor, limit).await
}

#[tauri::command]
pub async fn chat_search_messages(
    store: State<'_, ChatStore>,
    db_url: String,
    query: String,
    project_id: Option<String>,
    limit: Option<u32>,
) -> ChatResult<Vec<ChatMessageSearchResultRead>> {
    service::chat_search_messages(&store, db_url, query, project_id, limit).await
}

#[tauri::command]
pub async fn chat_cancel_assignment(
    runs: State<'_, AgentRuns>,
    db_url: String,
    assignment_id: ChatWorkAssignmentId,
    expected_revision: u64,
) -> ChatResult<ChatWorkAssignmentRead> {
    service::chat_cancel_assignment(&runs, db_url, assignment_id, expected_revision).await
}

#[tauri::command]
pub async fn chat_list_assignment_inputs(
    store: State<'_, ChatStore>,
    db_url: String,
    assignment_id: ChatWorkAssignmentId,
) -> ChatResult<Vec<ChatAssignmentInputRead>> {
    service::chat_list_assignment_inputs(&store, db_url, assignment_id).await
}

#[tauri::command]
pub async fn chat_list_review_queue(
    store: State<'_, ChatStore>,
    db_url: String,
    project_id: Option<String>,
) -> ChatResult<ChatReviewQueueRead> {
    service::chat_list_review_queue(&store, db_url, project_id).await
}

#[tauri::command]
pub async fn chat_edit_assignment_input(
    store: State<'_, ChatStore>,
    db_url: String,
    input_id: ChatAssignmentInputId,
    edit: ChatAssignmentInputEditRequest,
) -> ChatResult<ChatAssignmentInputRead> {
    service::chat_edit_assignment_input(&store, db_url, input_id, edit).await
}

#[tauri::command]
pub async fn chat_cancel_assignment_input(
    store: State<'_, ChatStore>,
    db_url: String,
    input_id: ChatAssignmentInputId,
) -> ChatResult<ChatAssignmentInputRead> {
    service::chat_cancel_assignment_input(&store, db_url, input_id).await
}

#[tauri::command]
pub async fn chat_set_assignment_input_held(
    runs: State<'_, AgentRuns>,
    db_url: String,
    input_id: ChatAssignmentInputId,
    held: bool,
) -> ChatResult<ChatAssignmentInputRead> {
    service::chat_set_assignment_input_held(&runs, db_url, input_id, held).await
}

#[tauri::command]
pub async fn chat_steer_assignment_input(
    runs: State<'_, AgentRuns>,
    db_url: String,
    input_id: ChatAssignmentInputId,
) -> ChatResult<ChatAssignmentInputRead> {
    service::chat_steer_assignment_input(&runs, db_url, input_id).await
}

#[tauri::command]
pub async fn chat_reorder_assignment_inputs(
    store: State<'_, ChatStore>,
    db_url: String,
    assignment_id: ChatWorkAssignmentId,
    ordered_input_ids: Vec<ChatAssignmentInputId>,
) -> ChatResult<Vec<ChatAssignmentInputRead>> {
    service::chat_reorder_assignment_inputs(&store, db_url, assignment_id, ordered_input_ids).await
}

#[tauri::command]
#[cfg(desktop)]
pub async fn chat_review_assignment(
    runs: State<'_, AgentRuns>,
    db_url: String,
    assignment_id: ChatWorkAssignmentId,
    expected_revision: u64,
    review: ChatAssignmentReviewRequest,
) -> ChatResult<ChatWorkAssignmentRead> {
    service::chat_review_assignment(&runs, db_url, assignment_id, expected_revision, review).await
}

#[tauri::command]
#[cfg(desktop)]
pub async fn chat_retry_assignment(
    runs: State<'_, AgentRuns>,
    db_url: String,
    assignment_id: ChatWorkAssignmentId,
    expected_revision: u64,
) -> ChatResult<ChatWorkAssignmentRead> {
    service::chat_retry_assignment(&runs, db_url, assignment_id, expected_revision).await
}

#[tauri::command]
#[cfg(desktop)]
pub async fn chat_start_mentioned_assignment(
    runs: State<'_, AgentRuns>,
    db_url: String,
    message_item_id: ChatConversationItemId,
    agent_id: ChatParticipantId,
) -> ChatResult<ChatWorkAssignmentRead> {
    service::chat_start_mentioned_assignment(&runs, db_url, message_item_id, agent_id).await
}

#[tauri::command]
#[cfg(desktop)]
pub async fn chat_recover_assignment_dispatch_jobs(
    runs: State<'_, AgentRuns>,
    db_url: String,
) -> ChatResult<u32> {
    service::chat_recover_assignment_dispatch_jobs(&runs, db_url).await
}

#[tauri::command]
#[cfg(any(test, mobile))]
pub async fn chat_read_mobile_channel_roster(
    store: State<'_, ChatStore>,
    db_url: String,
    channel_id: ChatChannelId,
) -> ChatResult<ganbaru_chat_contracts::models::ChatChannelRosterRead> {
    service::chat_read_mobile_channel_roster(&store, db_url, channel_id).await
}
