import { invoke } from "@tauri-apps/api/core";
import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
import { ensureDbUrl } from "$lib/api/db";
import type {
  ChatChannelId,
  ChatConversationId,
  ChatChannelRead,
  ChatConversationPersonRead,
  ChatReferenceItemsRead,
  ChatParticipantId,
  ChatReplyThreadId,
  ChatWorkAssignmentId,
  ChatAgentUsageDayRead,
  ChatAssignmentInputEditRequest,
  ChatAssignmentInputId,
  ChatAssignmentInputRead,
  ChatAssignmentReviewRequest,
  ChatAiAgentRead,
  ChatCustomAgentRemoval,
  ChatAppAgentSettingsRead,
  ChatChannelAgentRequest,
  ChatChannelAgentSettingsRead,
  ChatProjectAgentSettingsRead,
  CreateChatAgentRequest,
  SetChatAgentPolicyRequest,
  UpdateChatAppAgentSettingsRequest,
  UpdateChatChannelAgentSettingsRequest,
  UpdateChatProjectAgentSettingsRequest,
  ChatChannelRosterRead,
  ChatLiveFollowRead,
  ChatRemoteApprovalDecision,
  ChatRemoteApprovalOutcome,
  ChatChannelMembershipRemovalPreview,
  PreviewChatChannelMembershipRemovalRequest,
  ChatAssignmentTargetRead,
  ListChatAssignmentTargetsRequest,
  BrowseChatScratchGenerationRequest,
  CleanupChatScratchRequest,
  PreviewChatScratchCleanupRequest,
  PromoteChatScratchFileRequest,
  ChatScratchCleanupPreviewRead,
  ChatScratchCleanupResultRead,
  ChatScratchDirectoryPageRead,
  ChatScratchPromotionResultRead,
  ChatScratchReclaimReportRead,
  ChatScratchScopeRead,
  ChatProjectPrimaryWorkingFolderRead,
  ChatChannelPageRead,
  ChatDirectConversationPageRead,
  ChatMessageRead,
  PostDirectMessageRequest,
  EditChatMessageRequest,
  ChatConversationItemId,
  ChatReplyThreadPageRead,
  ChatMessageSearchResultRead,
  PostChatMessageRequest,
  PostChatMessageResult,
  ScheduleChatMessageRequest,
  ScheduleDirectMessageRequest,
  UpdateScheduledChatMessageRequest,
  ChatScheduledMessageDispatchRead,
  ChatScheduledMessageId,
  ChatScheduledMessageRead,
  ChatReviewQueueRead,
  ChatSecretRequestRead,
  CreateChatChannelRequest,
  UpdateChatChannelDetailsRequest,
  ProjectWorkingFolderId,
} from "$lib/chat/contracts";
import {
  parseChatChannel,
  parseChatAgentUsageDay,
  parseChatChannels,
  parseChatReferenceItems,
  parseChatAiAgent,
  parseChatAiAgents,
  parseChatCustomAgentRemoval,
  parseChatAppAgentSettings,
  parseChatChannelAgentSettings,
  parseChatProjectAgentSettings,
  parseChatChannelRoster,
  parseChatLiveFollow,
  parseChatRemoteApprovalOutcome,
  parseChatChannelMembershipRemovalPreview,
  parseChatAssignmentTargets,
  parseChatScratchCleanupPreview,
  parseChatScratchCleanupResult,
  parseChatScratchDirectoryPage,
  parseChatScratchPromotionResult,
  parseChatScratchReclaimReport,
  parseChatScratchScopes,
  parseChatProjectPrimaryWorkingFolder,
  parseChatChannelPage,
  parseChatDirectConversationPage,
  parseChatConversationPeople,
  parseChatMessage,
  parseChatReplyThreadPage,
  parseChatMessageSearchResults,
  parseChatReviewQueue,
  parseChatSecretRequests,
  parsePostChatMessageResult,
  parseChatScheduledMessage,
  parseChatScheduledMessageDispatch,
  parseChatScheduledMessages,
  parseChatWorkAssignment,
  parseChatAssignmentInput,
  parseChatAssignmentInputs,
} from "$lib/chat/validation";

const localExecutionAvailable = platformHasCapability(
  BUILD_PLATFORM_PROFILE,
  "chat.local-execution",
);

export async function listChatChannels(projectId: string, archived = false): Promise<ChatChannelRead[]> {
  return parseChatChannels(await invoke<unknown>("chat_list_channels", {
    dbUrl: await ensureDbUrl(), projectId, archived,
  }));
}

export async function listChatNavigationChannels(): Promise<ChatChannelRead[]> {
  return parseChatChannels(await invoke<unknown>("chat_list_navigation_channels", {
    dbUrl: await ensureDbUrl(),
  }));
}

/**
 * Lists the open tasks and Notes pages of a project whose titles contain the query, for `#` links.
 *
 * @param projectId The project the message is written in.
 * @param query The typed `#` query; an empty query lists the most recent items.
 */
export async function searchChatReferenceItems(projectId: string, query: string): Promise<ChatReferenceItemsRead> {
  return parseChatReferenceItems(await invoke<unknown>("chat_search_reference_items", {
    dbUrl: await ensureDbUrl(), projectId, query,
  }));
}

export async function readChatChannel(channelId: ChatChannelId): Promise<ChatChannelRead> {
  return parseChatChannel(await invoke<unknown>("chat_read_channel", {
    dbUrl: await ensureDbUrl(), channelId,
  }));
}

/** Reads the id of the participant that is the local person. */
export async function readLocalChatParticipantId(): Promise<string> {
  const id = await invoke<unknown>("chat_read_local_participant_id", { dbUrl: await ensureDbUrl() });
  if (typeof id !== "string" || id.length === 0) throw new Error("The local Chat participant id is invalid");
  return id;
}

export async function createChatChannel(request: CreateChatChannelRequest): Promise<ChatChannelRead> {
  return parseChatChannel(await invoke<unknown>("chat_create_channel", {
    dbUrl: await ensureDbUrl(), request,
  }));
}

export async function updateChatChannelDetails(
  request: UpdateChatChannelDetailsRequest,
): Promise<ChatChannelRead> {
  return parseChatChannel(await invoke<unknown>("chat_update_channel_details", {
    dbUrl: await ensureDbUrl(), request,
  }));
}

export async function archiveChatChannel(
  channelId: ChatChannelId,
  expectedRevision: number,
): Promise<ChatChannelRead> {
  return parseChatChannel(await invoke<unknown>("chat_archive_channel", {
    dbUrl: await ensureDbUrl(), channelId, expectedRevision,
  }));
}

export async function restoreChatChannel(
  channelId: ChatChannelId,
  expectedRevision: number,
): Promise<ChatChannelRead> {
  return parseChatChannel(await invoke<unknown>("chat_restore_channel", {
    dbUrl: await ensureDbUrl(), channelId, expectedRevision,
  }));
}

/**
 * Deletes an archived channel and everything posted in it, on every device.
 *
 * @param channelId The archived channel; the default channel and one shared on its own are refused.
 * @param expectedRevision The revision the person saw.
 */
export async function deleteChatChannel(channelId: ChatChannelId, expectedRevision: number): Promise<void> {
  await invoke<unknown>("chat_delete_channel", {
    dbUrl: await ensureDbUrl(), channelId, expectedRevision,
  });
}

export async function setChatChannelRead(channelId: ChatChannelId, read: boolean): Promise<ChatChannelRead> {
  return parseChatChannel(await invoke<unknown>("chat_set_channel_read", {
    dbUrl: await ensureDbUrl(), channelId, read,
  }));
}

export async function listChatAgents(archived = false): Promise<ChatAiAgentRead[]> {
  return parseChatAiAgents(await invoke<unknown>("chat_list_agents", {
    dbUrl: await ensureDbUrl(), archived,
  }));
}

export async function readChatAgent(agentId: ChatParticipantId): Promise<ChatAiAgentRead> {
  return parseChatAiAgent(await invoke<unknown>("chat_read_agent", {
    dbUrl: await ensureDbUrl(), agentId,
  }));
}

/** Sets an agent's default model, which work starts on unless a channel or a thread overrides it. */
export async function setChatAgentPolicy(request: SetChatAgentPolicyRequest): Promise<ChatAiAgentRead> {
  return parseChatAiAgent(await invoke<unknown>("chat_set_agent_policy", {
    dbUrl: await ensureDbUrl(),
    request: {
      agentId: request.agentId,
      policy: {
        providerManagedModel: request.policy.providerManagedModel,
        modelId: request.policy.modelId,
        modelOptions: request.policy.modelOptions,
        providerOptions: request.policy.providerOptions,
        interactionMode: request.policy.interactionMode,
      },
    },
  }));
}

/**
 * Creates a named agent that runs one provider family with the model and options it keeps. Names are unique, ignoring
 * case, and cannot be a model line such as "Opus" or "Sol"; a taken or malformed name fails validation on `displayName`.
 */
export async function createChatAgent(request: CreateChatAgentRequest): Promise<ChatAiAgentRead> {
  return parseChatAiAgent(await invoke<unknown>("chat_create_agent", {
    dbUrl: await ensureDbUrl(),
    request: {
      displayName: request.displayName,
      providerFamilyId: request.providerFamilyId,
      policy: {
        providerManagedModel: request.policy.providerManagedModel,
        modelId: request.policy.modelId,
        modelOptions: request.policy.modelOptions,
        providerOptions: request.policy.providerOptions,
        interactionMode: request.policy.interactionMode,
      },
    },
  }));
}

/** Reads the app access and instructions every project and channel inherits. */
export async function readChatAppAgentSettings(): Promise<ChatAppAgentSettingsRead> {
  return parseChatAppAgentSettings(await invoke<unknown>("chat_read_app_agent_settings", {
    dbUrl: await ensureDbUrl(),
  }));
}

/** Saves the app access and instructions; a stale revision fails with `stale_revision`. */
export async function updateChatAppAgentSettings(
  request: UpdateChatAppAgentSettingsRequest,
): Promise<ChatAppAgentSettingsRead> {
  return parseChatAppAgentSettings(await invoke<unknown>("chat_update_app_agent_settings", {
    dbUrl: await ensureDbUrl(), request,
  }));
}

/** Reads a project's access and instructions with the access its channels inherit. */
export async function readChatProjectAgentSettings(projectId: string): Promise<ChatProjectAgentSettingsRead> {
  return parseChatProjectAgentSettings(await invoke<unknown>("chat_read_project_agent_settings", {
    dbUrl: await ensureDbUrl(), projectId,
  }));
}

/** Saves a project's access and instructions; revision 0 creates them. */
export async function updateChatProjectAgentSettings(
  request: UpdateChatProjectAgentSettingsRequest,
): Promise<ChatProjectAgentSettingsRead> {
  return parseChatProjectAgentSettings(await invoke<unknown>("chat_update_project_agent_settings", {
    dbUrl: await ensureDbUrl(), request,
  }));
}

/** Reads a channel's agent settings with what each agent in it does on this device. */
export async function readChatChannelAgentSettings(
  channelId: ChatChannelId,
): Promise<ChatChannelAgentSettingsRead> {
  return parseChatChannelAgentSettings(await invoke<unknown>("chat_read_channel_agent_settings", {
    dbUrl: await ensureDbUrl(), channelId,
  }));
}

/** Saves a channel's access and instructions; a null access inherits. */
export async function updateChatChannelAgentSettings(
  request: UpdateChatChannelAgentSettingsRequest,
): Promise<ChatChannelAgentSettingsRead> {
  return parseChatChannelAgentSettings(await invoke<unknown>("chat_update_channel_agent_settings", {
    dbUrl: await ensureDbUrl(), request,
  }));
}

/** Adds an agent to a channel under the channel's access; adding a present agent changes nothing. */
export async function addChatChannelAgent(request: ChatChannelAgentRequest): Promise<ChatChannelAgentSettingsRead> {
  return parseChatChannelAgentSettings(await invoke<unknown>("chat_add_channel_agent", {
    dbUrl: await ensureDbUrl(), request,
  }));
}

/** Removes an agent from a channel, which stops its work there and ends its push approvals. */
export async function removeChatChannelAgent(
  request: ChatChannelAgentRequest,
): Promise<ChatChannelAgentSettingsRead> {
  return parseChatChannelAgentSettings(await invoke<unknown>("chat_remove_channel_agent", {
    dbUrl: await ensureDbUrl(), request,
  }));
}

export async function archiveChatAgent(
  agentId: ChatParticipantId,
  expectedRevision: number,
  archived: boolean,
): Promise<ChatAiAgentRead> {
  return parseChatAiAgent(await invoke<unknown>("chat_archive_agent", {
    dbUrl: await ensureDbUrl(), agentId, expectedRevision, archived,
  }));
}

/**
 * Removes an agent a person named. A never-used agent is deleted on every device; a used one is
 * archived and hidden from the agent list, and the result carries it.
 */
export async function removeCustomChatAgent(
  agentId: ChatParticipantId,
  expectedRevision: number,
): Promise<ChatCustomAgentRemoval> {
  return parseChatCustomAgentRemoval(await invoke<unknown>("chat_remove_custom_agent", {
    dbUrl: await ensureDbUrl(), agentId, expectedRevision,
  }));
}

/** Brings a hidden agent a person named back to the agent list. It stays archived, so it stays off. */
export async function restoreCustomChatAgent(
  agentId: ChatParticipantId,
  expectedRevision: number,
): Promise<ChatAiAgentRead> {
  return parseChatAiAgent(await invoke<unknown>("chat_restore_custom_agent", {
    dbUrl: await ensureDbUrl(), agentId, expectedRevision,
  }));
}

export async function readChatChannelRoster(channelId: ChatChannelId): Promise<ChatChannelRosterRead> {
  const command = localExecutionAvailable
    ? "chat_read_channel_roster"
    : "chat_read_mobile_channel_roster";
  return parseChatChannelRoster(await invoke<unknown>(command, {
    dbUrl: await ensureDbUrl(), channelId,
  }));
}

/**
 * Reads one page of the live execution of work an enrolled desktop runs, from that desktop over the LAN. With `wait`, the
 * desktop holds the answer until the execution changes or a short bound passes. Only phones register the command.
 */
export async function readChatLiveExecution(
  assignmentId: ChatWorkAssignmentId,
  afterChange: number | null,
  wait: boolean,
): Promise<ChatLiveFollowRead> {
  return parseChatLiveFollow(await invoke<unknown>("chat_read_live_execution", {
    dbUrl: await ensureDbUrl(), assignmentId, afterChange, wait,
  }));
}

/**
 * Answers an approval that work an enrolled desktop runs holds open, on that desktop over the LAN. `commandId` names the
 * answer, so sending it again never resolves twice. Only phones register the command.
 */
export async function resolveChatRemoteApproval(request: {
  assignmentId: ChatWorkAssignmentId;
  requestId: string;
  decision: ChatRemoteApprovalDecision;
  providerOptionId: string;
  commandId: string;
}): Promise<ChatRemoteApprovalOutcome> {
  return parseChatRemoteApprovalOutcome(await invoke<unknown>("chat_resolve_remote_approval", {
    dbUrl: await ensureDbUrl(), ...request,
  }));
}

export async function listChatAssignmentTargets(
  request: ListChatAssignmentTargetsRequest,
): Promise<ChatAssignmentTargetRead[]> {
  return parseChatAssignmentTargets(await invoke<unknown>("chat_list_assignment_targets", {
    dbUrl: await ensureDbUrl(), request,
  }));
}

export async function listChatScratchScopes(
  agentId: ChatParticipantId | null = null,
  replyThreadId: ChatReplyThreadId | null = null,
): Promise<ChatScratchScopeRead[]> {
  return parseChatScratchScopes(await invoke<unknown>("chat_list_scratch_scopes", {
    dbUrl: await ensureDbUrl(), agentId, replyThreadId,
  }));
}

export async function browseChatScratchGeneration(
  request: BrowseChatScratchGenerationRequest,
): Promise<ChatScratchDirectoryPageRead> {
  return parseChatScratchDirectoryPage(await invoke<unknown>("chat_browse_scratch_generation", {
    dbUrl: await ensureDbUrl(), request,
  }));
}

export async function promoteChatScratchFile(
  request: PromoteChatScratchFileRequest,
): Promise<ChatScratchPromotionResultRead> {
  return parseChatScratchPromotionResult(await invoke<unknown>("chat_promote_scratch_file", {
    dbUrl: await ensureDbUrl(), request,
  }));
}

export async function previewChatScratchCleanup(
  request: PreviewChatScratchCleanupRequest,
): Promise<ChatScratchCleanupPreviewRead> {
  return parseChatScratchCleanupPreview(await invoke<unknown>("chat_preview_scratch_cleanup", {
    dbUrl: await ensureDbUrl(), request,
  }));
}

export async function cleanupChatScratch(
  request: CleanupChatScratchRequest,
): Promise<ChatScratchCleanupResultRead> {
  return parseChatScratchCleanupResult(await invoke<unknown>("chat_cleanup_scratch", {
    dbUrl: await ensureDbUrl(), request,
  }));
}

/**
 * Reads the largest scratch generations that the confirmed cleanup can reclaim.
 *
 * The report never deletes anything; cleanup stays in the scratch manager.
 */
export async function readChatScratchReclaimReport(): Promise<ChatScratchReclaimReportRead> {
  return parseChatScratchReclaimReport(await invoke<unknown>("chat_read_scratch_reclaim_report", {
    dbUrl: await ensureDbUrl(),
  }));
}

export async function previewChatChannelMembershipRemoval(
  request: PreviewChatChannelMembershipRemovalRequest,
): Promise<ChatChannelMembershipRemovalPreview> {
  return parseChatChannelMembershipRemovalPreview(await invoke<unknown>(
    "chat_preview_channel_membership_removal",
    { dbUrl: await ensureDbUrl(), request },
  ));
}

export async function readChatProjectPrimaryWorkingFolder(
  projectId: string,
): Promise<ChatProjectPrimaryWorkingFolderRead> {
  return parseChatProjectPrimaryWorkingFolder(await invoke<unknown>(
    "chat_read_project_primary_working_folder",
    { dbUrl: await ensureDbUrl(), projectId },
  ));
}

export async function setChatProjectPrimaryWorkingFolder(
  projectId: string,
  workingFolderId: ProjectWorkingFolderId,
  expectedRevision: number,
): Promise<ChatProjectPrimaryWorkingFolderRead> {
  return parseChatProjectPrimaryWorkingFolder(await invoke<unknown>(
    "chat_set_project_primary_working_folder",
    { dbUrl: await ensureDbUrl(), projectId, workingFolderId, expectedRevision },
  ));
}

export async function postChatMessage(request: PostChatMessageRequest): Promise<PostChatMessageResult> {
  return parsePostChatMessageResult(await invoke<unknown>("chat_post_message", {
    dbUrl: await ensureDbUrl(), request,
  }));
}

export async function scheduleChatMessage(
  request: ScheduleChatMessageRequest,
): Promise<ChatScheduledMessageRead> {
  return parseChatScheduledMessage(await invoke<unknown>("chat_schedule_message", {
    dbUrl: await ensureDbUrl(), request,
  }));
}

export async function listScheduledChatMessages(
  channelId: ChatChannelId,
  replyThreadId: ChatReplyThreadId | null,
): Promise<ChatScheduledMessageRead[]> {
  return parseChatScheduledMessages(await invoke<unknown>("chat_list_scheduled_messages", {
    dbUrl: await ensureDbUrl(), channelId, replyThreadId,
  }));
}

export async function cancelScheduledChatMessage(
  scheduledMessageId: ChatScheduledMessageId,
): Promise<void> {
  await invoke("chat_cancel_scheduled_message", {
    dbUrl: await ensureDbUrl(), scheduledMessageId,
  });
}

/** Replaces the content, time, and repeat rule of a scheduled message that is not being sent yet. */
export async function updateScheduledChatMessage(
  request: UpdateScheduledChatMessageRequest,
): Promise<ChatScheduledMessageRead> {
  return parseChatScheduledMessage(await invoke<unknown>("chat_update_scheduled_message", {
    dbUrl: await ensureDbUrl(), request,
  }));
}

export async function retryScheduledChatMessage(
  scheduledMessageId: ChatScheduledMessageId,
): Promise<ChatScheduledMessageRead> {
  return parseChatScheduledMessage(await invoke<unknown>("chat_retry_scheduled_message", {
    dbUrl: await ensureDbUrl(), scheduledMessageId,
  }));
}

export async function sendScheduledChatMessageNow(
  scheduledMessageId: ChatScheduledMessageId,
): Promise<PostChatMessageResult> {
  return parsePostChatMessageResult(await invoke<unknown>("chat_send_scheduled_message_now", {
    dbUrl: await ensureDbUrl(), scheduledMessageId,
  }));
}

/**
 * Calls back with every pass of the native dispatcher that sent or failed scheduled messages. The event also
 * carries `null` for other organizational changes, which this ignores. Android dispatches nothing, so its build
 * listens for nothing and keeps the Tauri event module out of its bundle.
 */
export async function listenForScheduledChatDispatch(
  onDispatch: (dispatch: ChatScheduledMessageDispatchRead) => void,
): Promise<() => void> {
  if (typeof __GANBARU_BUILD_PLATFORM__ !== "undefined" && __GANBARU_BUILD_PLATFORM__ === "android") {
    return () => undefined;
  }
  const { listen } = await import("@tauri-apps/api/event");
  return listen<unknown>("chat://organization-change", ({ payload }) => {
    if (payload === null) return;
    try {
      onDispatch(parseChatScheduledMessageDispatch(payload));
    } catch (error: unknown) {
      console.error("Invalid scheduled Chat message notice", error);
    }
  });
}

export async function readChatChannelPage(
  channelId: ChatChannelId,
  cursor: string | null = null,
  limit = 50,
): Promise<ChatChannelPageRead> {
  return parseChatChannelPage(await invoke<unknown>("chat_read_channel_page", {
    dbUrl: await ensureDbUrl(), channelId, cursor, limit,
  }));
}

/**
 * Reads one page of a direct conversation's messages ending at `cursor`, oldest first.
 *
 * @param conversationId - The direct conversation, which must be of the direct message kind.
 * @param cursor - The page cursor, or null for the newest page.
 * @param limit - The most messages the page holds.
 */
export async function readChatDirectConversationPage(
  conversationId: ChatConversationId,
  cursor: string | null = null,
  limit = 50,
): Promise<ChatDirectConversationPageRead> {
  return parseChatDirectConversationPage(await invoke<unknown>("chat_read_direct_conversation_page", {
    dbUrl: await ensureDbUrl(), conversationId, cursor, limit,
  }));
}

/**
 * Posts a plain message to a direct conversation this person may comment in.
 *
 * @param request - The message and its client command id, which makes a retried post land once.
 */
export async function postChatDirectMessage(request: PostDirectMessageRequest): Promise<ChatMessageRead> {
  return parseChatMessage(await invoke<unknown>("chat_post_direct_message", {
    dbUrl: await ensureDbUrl(), request,
  }));
}

/**
 * Replaces the content of a message this person posted with a new revision; it starts no agent work.
 *
 * @param request - The message, the revision the edit started from, and its new content.
 */
export async function editChatMessage(request: EditChatMessageRequest): Promise<ChatMessageRead> {
  return parseChatMessage(await invoke<unknown>("chat_edit_message", {
    dbUrl: await ensureDbUrl(), request,
  }));
}

/**
 * Deletes a message this person posted, leaving a placeholder that keeps its place and reply thread.
 *
 * @param itemId - The message to delete.
 */
export async function deleteChatMessage(itemId: ChatConversationItemId): Promise<ChatMessageRead> {
  return parseChatMessage(await invoke<unknown>("chat_delete_message", {
    dbUrl: await ensureDbUrl(), itemId,
  }));
}

/**
 * Adds this person's reaction to a posted message, or removes it when they already left it.
 *
 * @param itemId - The message to react to.
 * @param reaction - The reaction value, `emoji:` or `custom-emoji:` followed by its name.
 */
export async function toggleChatMessageReaction(
  itemId: ChatConversationItemId,
  reaction: string,
): Promise<ChatMessageRead> {
  return parseChatMessage(await invoke<unknown>("chat_toggle_message_reaction", {
    dbUrl: await ensureDbUrl(), itemId, reaction,
  }));
}

/**
 * Lists the people who can read a conversation and so can be mentioned in it, this person first.
 *
 * @param conversationId - The channel, reply thread, or direct message conversation.
 */
export async function listChatConversationPeople(
  conversationId: ChatConversationId,
): Promise<ChatConversationPersonRead[]> {
  return parseChatConversationPeople(await invoke<unknown>("chat_list_conversation_people", {
    dbUrl: await ensureDbUrl(), conversationId,
  }));
}

/**
 * Schedules a direct message to post later from this device. The other person sees nothing until it posts.
 *
 * @param request - The message, its delivery time, and its repeat rule.
 */
export async function scheduleChatDirectMessage(
  request: ScheduleDirectMessageRequest,
): Promise<ChatScheduledMessageRead> {
  return parseChatScheduledMessage(await invoke<unknown>("chat_schedule_direct_message", {
    dbUrl: await ensureDbUrl(), request,
  }));
}

/**
 * Lists the messages waiting to be sent to a direct conversation, soonest first.
 *
 * @param conversationId - The direct conversation, which must be of the direct message kind.
 */
export async function listScheduledChatDirectMessages(
  conversationId: ChatConversationId,
): Promise<ChatScheduledMessageRead[]> {
  return parseChatScheduledMessages(await invoke<unknown>("chat_list_scheduled_direct_messages", {
    dbUrl: await ensureDbUrl(), conversationId,
  }));
}

/**
 * Marks a direct conversation read up to its newest message for this person. The read cursor stays on this person's
 * devices and never reaches the other person.
 *
 * @param conversationId - The direct conversation, which must be of the direct message kind.
 */
export async function setChatDirectConversationRead(conversationId: ChatConversationId): Promise<void> {
  await invoke("chat_set_direct_conversation_read", { dbUrl: await ensureDbUrl(), conversationId });
}

export async function readChatReplyThreadPage(
  replyThreadId: ChatReplyThreadId,
  cursor: string | null = null,
  limit = 50,
): Promise<ChatReplyThreadPageRead> {
  return parseChatReplyThreadPage(await invoke<unknown>("chat_read_reply_thread_page", {
    dbUrl: await ensureDbUrl(), replyThreadId, cursor, limit,
  }));
}

export async function searchChatMessages(
  query: string,
  projectId: string | null = null,
  limit = 50,
): Promise<ChatMessageSearchResultRead[]> {
  return parseChatMessageSearchResults(await invoke<unknown>("chat_search_messages", {
    dbUrl: await ensureDbUrl(), query, projectId, limit,
  }));
}

export async function cancelChatAssignment(
  assignmentId: ChatWorkAssignmentId,
  expectedRevision: number,
): Promise<import("$lib/chat/contracts").ChatWorkAssignmentRead> {
  return parseChatWorkAssignment(await invoke<unknown>("chat_cancel_assignment", {
    dbUrl: await ensureDbUrl(), assignmentId, expectedRevision,
  }));
}

/** Accepts ready-for-review work, or posts a note that continues it in a follow-up assignment. */
export async function reviewChatAssignment(
  assignmentId: ChatWorkAssignmentId,
  expectedRevision: number,
  review: ChatAssignmentReviewRequest,
): Promise<import("$lib/chat/contracts").ChatWorkAssignmentRead> {
  return parseChatWorkAssignment(await invoke<unknown>("chat_review_assignment", {
    dbUrl: await ensureDbUrl(), assignmentId, expectedRevision, review,
  }));
}

export async function retryChatAssignment(
  assignmentId: ChatWorkAssignmentId,
  expectedRevision: number,
): Promise<import("$lib/chat/contracts").ChatWorkAssignmentRead> {
  return parseChatWorkAssignment(await invoke<unknown>("chat_retry_assignment", {
    dbUrl: await ensureDbUrl(), assignmentId, expectedRevision,
  }));
}

/**
 * Lists the assignments that wait for the person, ordered by priority and recency and capped,
 * with the total count.
 *
 * @param projectId Limits the queue to one project, or `null` for every project.
 */
export async function listChatReviewQueue(projectId: string | null): Promise<ChatReviewQueueRead> {
  return parseChatReviewQueue(await invoke<unknown>("chat_list_review_queue", {
    dbUrl: await ensureDbUrl(),
    projectId,
  }));
}

export async function recoverChatAssignmentDispatchJobs(): Promise<number> {
  return invoke<number>("chat_recover_assignment_dispatch_jobs", { dbUrl: await ensureDbUrl() });
}

/**
 * Lists the secret requests still open in a reply thread. Secret requests come from local runs, so a
 * device without local execution has none.
 */
export async function listChatSecretRequests(
  replyThreadId: ChatReplyThreadId,
): Promise<ChatSecretRequestRead[]> {
  if (!localExecutionAvailable) return [];
  return parseChatSecretRequests(await invoke<unknown>("chat_list_secret_requests", {
    dbUrl: await ensureDbUrl(), replyThreadId,
  }));
}

/**
 * Hands a secret value to the run that asked for it. The value goes to a private file for the run and
 * is never stored in the vault.
 *
 * @throws When this device cannot run agents, or when the backend refuses the value with a secret refusal code.
 */
export async function provideChatSecret(requestId: string, value: string): Promise<void> {
  requireLocalSecretRequests();
  await invoke<unknown>("chat_provide_secret", { dbUrl: await ensureDbUrl(), requestId, value });
}

/**
 * Declines a secret request so the run continues without the value.
 *
 * @throws When this device cannot run agents, or when the request is no longer open.
 */
export async function declineChatSecret(requestId: string): Promise<void> {
  requireLocalSecretRequests();
  await invoke<unknown>("chat_decline_secret", { dbUrl: await ensureDbUrl(), requestId });
}

function requireLocalSecretRequests(): void {
  if (!localExecutionAvailable) {
    throw new Error("Chat secret requests need local execution on this device");
  }
}

/** Lists the replies addressed to one assignment, in delivery order. */
export async function listChatAssignmentInputs(assignmentId: ChatWorkAssignmentId): Promise<ChatAssignmentInputRead[]> {
  return parseChatAssignmentInputs(await invoke<unknown>("chat_list_assignment_inputs", {
    dbUrl: await ensureDbUrl(), assignmentId,
  }));
}

/** Replaces the text of a reply that has not reached the agent yet. */
export async function editChatAssignmentInput(
  inputId: ChatAssignmentInputId,
  edit: ChatAssignmentInputEditRequest,
): Promise<ChatAssignmentInputRead> {
  return parseChatAssignmentInput(await invoke<unknown>("chat_edit_assignment_input", {
    dbUrl: await ensureDbUrl(), inputId, edit,
  }));
}

/** Cancels a reply that has not reached the agent yet, keeping it in the thread. */
export async function cancelChatAssignmentInput(inputId: ChatAssignmentInputId): Promise<ChatAssignmentInputRead> {
  return parseChatAssignmentInput(await invoke<unknown>("chat_cancel_assignment_input", {
    dbUrl: await ensureDbUrl(), inputId,
  }));
}

/** Holds a waiting reply back from delivery, or resumes it so it is delivered in its turn. */
export async function setChatAssignmentInputHeld(
  inputId: ChatAssignmentInputId,
  held: boolean,
): Promise<ChatAssignmentInputRead> {
  return parseChatAssignmentInput(await invoke<unknown>("chat_set_assignment_input_held", {
    dbUrl: await ensureDbUrl(), inputId, held,
  }));
}

/** Sends one waiting reply into the agent's current turn now, resuming it when held. */
export async function steerChatAssignmentInput(inputId: ChatAssignmentInputId): Promise<ChatAssignmentInputRead> {
  return parseChatAssignmentInput(await invoke<unknown>("chat_steer_assignment_input", {
    dbUrl: await ensureDbUrl(), inputId,
  }));
}

/**
 * Reorders the waiting replies of one assignment.
 *
 * @param orderedInputIds Every waiting reply of the assignment, in the new delivery order.
 * @returns The replies addressed to the assignment, in delivery order.
 * @throws When the waiting replies changed before the reorder.
 */
export async function reorderChatAssignmentInputs(
  assignmentId: ChatWorkAssignmentId,
  orderedInputIds: readonly ChatAssignmentInputId[],
): Promise<ChatAssignmentInputRead[]> {
  return parseChatAssignmentInputs(await invoke<unknown>("chat_reorder_assignment_inputs", {
    dbUrl: await ensureDbUrl(), assignmentId, orderedInputIds,
  }));
}

/** Reads an agent's usage per local day from `fromDate` to `toDate` (`YYYY-MM-DD`, both included). */
export async function readChatAgentUsage(
  agentId: ChatParticipantId,
  fromDate: string,
  toDate: string,
): Promise<ChatAgentUsageDayRead[]> {
  const days = await invoke<unknown>("chat_read_agent_usage", {
    dbUrl: await ensureDbUrl(), agentId, fromDate, toDate,
  });
  if (!Array.isArray(days)) throw new Error("Chat agent usage must be an array");
  return days.map((day: unknown, index) => parseChatAgentUsageDay(day, `Chat agent usage day ${index}`));
}
