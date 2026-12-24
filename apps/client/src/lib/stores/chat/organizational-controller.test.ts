import { describe, expect, it, vi } from "vitest";
import type {
  ChatChannelRead,
  ChatMessageRead,
  ChatParticipantRead,
  PostChatMessageResult,
} from "$lib/chat/contracts";
import { ChatOrganizationalController } from "./organizational-controller.svelte";

const api = vi.hoisted(() => ({
  postMessage: vi.fn<() => Promise<PostChatMessageResult>>(),
  deleteMessage: vi.fn<(itemId: string) => Promise<ChatMessageRead>>(),
  readChannel: vi.fn<(channelId: string) => Promise<ChatChannelRead>>(),
}));

vi.mock("$lib/api/chat", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/chat")>(),
  postChatMessage: api.postMessage,
  deleteChatMessage: api.deleteMessage,
  readChatChannel: api.readChannel,
}));

const REPLY_THREAD_ID = "reply-thread:a";

describe("ChatOrganizationalController posting", () => {
  it("keeps the posted reply thread out of a channel selected while the reply posted", async () => {
    let selectedChannelId = "channel:a";
    const openReplyThread = vi.fn(async () => undefined);
    const controller = new ChatOrganizationalController({
      selectedChannel: () => channel(selectedChannelId),
      selectedChannelId: () => selectedChannelId,
      openReplyThreadId: () => null,
      upsertChannel: () => undefined,
      loadChannelMessages: async () => undefined,
      applyChannelMessage: () => undefined,
      loadReplyThread: async () => undefined,
      openReplyThread,
    });
    let resolvePost: (result: PostChatMessageResult) => void = () => undefined;
    api.postMessage.mockReturnValueOnce(new Promise((resolve) => { resolvePost = resolve; }));
    api.readChannel.mockImplementation(async (channelId) => channel(channelId));
    const destination = `reply-thread:${REPLY_THREAD_ID}`;
    controller.setDraft(destination, { ...controller.draft(destination), normalizedMarkdown: "Ship it" });

    const posting = controller.post(destination);
    selectedChannelId = "channel:b";
    resolvePost(postResult());
    await posting;

    expect(openReplyThread).not.toHaveBeenCalled();
  });

  it("opens the posted reply thread while its channel stays selected", async () => {
    const openReplyThread = vi.fn(async () => undefined);
    const controller = new ChatOrganizationalController({
      selectedChannel: () => channel("channel:a"),
      selectedChannelId: () => "channel:a",
      openReplyThreadId: () => null,
      upsertChannel: () => undefined,
      loadChannelMessages: async () => undefined,
      applyChannelMessage: () => undefined,
      loadReplyThread: async () => undefined,
      openReplyThread,
    });
    api.postMessage.mockResolvedValueOnce(postResult());
    api.readChannel.mockImplementation(async (channelId) => channel(channelId));
    const destination = `reply-thread:${REPLY_THREAD_ID}`;
    controller.setDraft(destination, { ...controller.draft(destination), normalizedMarkdown: "Ship it" });

    await controller.post(destination);

    expect(openReplyThread).toHaveBeenCalledWith(REPLY_THREAD_ID);
  });
});

describe("ChatOrganizationalController posted message edits", () => {
  it("hands each edit request to its composer once and keeps a newer request when an older one settles", () => {
    const controller = new ChatOrganizationalController(controllerOptions());
    const message = postResult().message;
    controller.requestPostedEdit("channel:channel:a", message);
    const first = controller.postedEditRequest;
    controller.requestPostedEdit("channel:channel:a", { ...message, normalizedMarkdown: "Newer" });
    const second = controller.postedEditRequest;

    expect(second?.token).not.toBe(first?.token);
    controller.settlePostedEdit(first?.token ?? -1);
    expect(controller.postedEditRequest).toBe(second);
    controller.settlePostedEdit(second?.token ?? -1);
    expect(controller.postedEditRequest).toBeNull();
  });

  it("shows the deleted message in place, then rereads the selected channel and the open reply thread", async () => {
    const loadChannelMessages = vi.fn(async () => undefined);
    const loadReplyThread = vi.fn(async () => undefined);
    const applyChannelMessage = vi.fn<(message: ChatMessageRead) => void>();
    const controller = new ChatOrganizationalController({
      ...controllerOptions(),
      openReplyThreadId: () => REPLY_THREAD_ID,
      loadChannelMessages,
      applyChannelMessage,
      loadReplyThread,
    });
    const deleted = { ...postResult().message, normalizedMarkdown: "", deletedAt: "2026-08-12T21:00:00.000Z" };
    api.deleteMessage.mockResolvedValueOnce(deleted);

    await expect(controller.deletePosted(deleted.itemId)).resolves.toBe(deleted);

    expect(api.deleteMessage).toHaveBeenCalledWith(deleted.itemId);
    expect(applyChannelMessage).toHaveBeenCalledWith(deleted);
    expect(loadChannelMessages).toHaveBeenCalledWith("channel:a", true);
    expect(loadReplyThread).toHaveBeenCalledWith(REPLY_THREAD_ID, true);
  });
});

function controllerOptions(): ConstructorParameters<typeof ChatOrganizationalController>[0] {
  return {
    selectedChannel: () => channel("channel:a"),
    selectedChannelId: () => "channel:a",
    openReplyThreadId: () => null,
    upsertChannel: () => undefined,
    loadChannelMessages: async () => undefined,
    applyChannelMessage: () => undefined,
    loadReplyThread: async () => undefined,
    openReplyThread: async () => undefined,
  };
}

const author: ChatParticipantRead = {
  id: "person:S7Bvjk46dxXSAdVz0KpCN2LlXavWGiwC",
  kind: "local_user",
  displayName: "You",
  avatar: { schemaVersion: 1, value: {} },
  revision: 1,
  archivedAt: null,
};

function channel(id: string): ChatChannelRead {
  return {
    id,
    conversationId: `conversation-${id}`,
    projectId: "project-1",
    name: id,
    topic: "",
    isDefault: false,
    memberships: [],
    messageCount: 0,
    unreadCount: 0,
    unreadReplyCount: 0,
    unseenFailure: false,
    audience: "project",
    latestPreview: null,
    lastActivityAt: "2026-01-01T00:00:00Z",
    attentionState: null,
    revision: 1,
    archivedAt: null,
    createdAt: "2026-01-01T00:00:00Z",
    updatedAt: "2026-01-01T00:00:00Z",
  };
}

function postResult(): PostChatMessageResult {
  const message: ChatMessageRead = {
    itemId: "item:reply",
    conversationId: "conversation-channel:a",
    replyThreadId: REPLY_THREAD_ID,
    revisionId: "revision:reply",
    revision: 1,
    author,
    authorLabelSnapshot: author.displayName,
    normalizedMarkdown: "Ship it",
    richContent: { schemaVersion: 1, value: { type: "message", content: [{ type: "text", text: "Ship it" }] } },
    attachmentIds: [],
    references: [],
    replyThread: null,
    orderKey: "c001",
    awaitingDelivery: false,
    reactions: [],
    referenceTargets: [],
    editedAt: null,
    deletedAt: null,
    createdAt: "2026-01-01T00:00:00Z",
  };
  return { message, replyThreadId: REPLY_THREAD_ID, assignment: null, assignmentInputQueued: false, routedAs: null };
}
