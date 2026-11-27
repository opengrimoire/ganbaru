import { describe, expect, it } from "vitest";
import type {
  ChatMessageRead,
  ChatParticipantKind,
  ChatReplyThreadSummaryRead,
} from "$lib/chat/contracts";
import {
  applyReplyThreadSummary,
  isChatMessageReactionValue,
  isTruncatedChatMessage,
  organizationalMessageAuthorName,
  toggleChatMessageReactionParticipant,
  unreadMessageStartIndex,
} from "./organizational-message-model";

function message(itemId: string, kind: ChatParticipantKind): ChatMessageRead {
  return {
    itemId,
    conversationId: "conversation:test",
    replyThreadId: null,
    revisionId: `revision:${itemId}`,
    revision: 1,
    author: {
      id: `participant:${itemId}`,
      kind,
      displayName: itemId,
      avatar: { schemaVersion: 1, value: {} },
      revision: 1,
      archivedAt: null,
    },
    authorLabelSnapshot: itemId,
    normalizedMarkdown: itemId,
    richContent: { schemaVersion: 1, value: {} },
    attachmentIds: [],
    references: [],
    replyThread: null,
    orderKey: "c001",
    awaitingDelivery: false,
    editedAt: null,
    createdAt: "2026-08-04T12:00:00.000Z",
  };
}

describe("organizational unread messages", () => {
  it("places the divider before unread incoming messages rather than later local messages", () => {
    const messages = [
      message("read", "human"),
      message("unread-agent", "ai_agent"),
      message("local-reply", "local_user"),
    ];

    expect(unreadMessageStartIndex(messages, 1)).toBe(1);
  });

  it("returns the loaded-page start when the unread count exceeds loaded incoming messages", () => {
    expect(unreadMessageStartIndex([message("local", "local_user")], 2)).toBe(0);
  });

  it("clears a root message unread dot from a freshly read thread summary", () => {
    const root = message("root", "local_user");
    const summary: ChatReplyThreadSummaryRead = {
      id: "reply-thread:test",
      replyCount: 1,
      lastActivityAt: "2026-08-04T12:00:00.000Z",
      participants: [],
      unread: true,
      unseenFailure: false,
      workState: null,
    };
    root.replyThread = summary;
    const readSummary = { ...summary, unread: false };

    const updated = applyReplyThreadSummary([root, message("other", "human")], readSummary);

    expect(updated[0]?.replyThread).toEqual(readSummary);
    expect(updated[1]?.replyThread).toBeNull();
  });
});

describe("shortened projected messages", () => {
  it("reads the truncation marker only from an object payload set to true", () => {
    const base = message("projected", "ai_agent");
    const withValue = (value: ChatMessageRead["richContent"]["value"]) => ({
      ...base,
      richContent: { schemaVersion: 1, value },
    });

    expect(isTruncatedChatMessage(withValue({ type: "agent_update", truncated: true }))).toBe(true);
    expect(isTruncatedChatMessage(withValue({ type: "agent_update", truncated: "true" }))).toBe(false);
    expect(isTruncatedChatMessage(withValue({ type: "agent_update" }))).toBe(false);
    expect(isTruncatedChatMessage(withValue([true]))).toBe(false);
    expect(isTruncatedChatMessage(withValue(null))).toBe(false);
  });
});

describe("local message reactions", () => {
  const localParticipant = { participantId: "person:S7Bvjk46dxXSAdVz0KpCN2LlXavWGiwC", displayName: "Alice" };
  const agent = { participantId: "participant:agent", displayName: "Atlas" };

  it("accepts only Unicode and custom emoji picker values", () => {
    expect(isChatMessageReactionValue("emoji:✅")).toBe(true);
    expect(isChatMessageReactionValue("custom-emoji:focus")).toBe(true);
    expect(isChatMessageReactionValue("lucide:smile")).toBe(false);
    expect(isChatMessageReactionValue("emoji:  ")).toBe(false);
  });

  it("adds multiple reactions and removes only the local participant when toggled", () => {
    const existing = [{ value: "emoji:✅", participants: [agent] }];
    const selected = toggleChatMessageReactionParticipant(existing, "emoji:✅", localParticipant);
    const withAnother = toggleChatMessageReactionParticipant(selected, "emoji:🙌", localParticipant);

    expect(withAnother).toEqual([
      { value: "emoji:✅", participants: [agent, localParticipant] },
      { value: "emoji:🙌", participants: [localParticipant] },
    ]);
    expect(toggleChatMessageReactionParticipant(withAnother, "emoji:✅", localParticipant)).toEqual([
      { value: "emoji:✅", participants: [agent] },
      { value: "emoji:🙌", participants: [localParticipant] },
    ]);
  });

  it("removes a reaction when its final participant toggles it off", () => {
    const selected = toggleChatMessageReactionParticipant([], "custom-emoji:focus", localParticipant);
    expect(toggleChatMessageReactionParticipant(selected, "custom-emoji:focus", localParticipant)).toEqual([]);
  });
});

describe("organizational message author names", () => {
  const labels = { localProfileDisplayName: "Me", you: "You", unknownAuthor: "Unknown member" };

  function remote(snapshot: string): ChatMessageRead {
    return { ...message("remote", "human"), author: null, authorLabelSnapshot: snapshot };
  }

  it("names the verified author of a shared message, never the name its writer claimed", () => {
    const spoofed = {
      ...remote("Ana"),
      sharedAuthor: { participantId: "person:bob", displayName: "Bob" },
    };
    expect(organizationalMessageAuthorName(spoofed, labels)).toBe("Bob");
  });

  it("shows a neutral label for a shared author this device knows no name for", () => {
    const unknownName = { ...remote("Ana"), sharedAuthor: { participantId: "person:bob", displayName: null } };
    const unknownAuthor = { ...remote("Ana"), sharedAuthor: { participantId: null, displayName: "  " } };
    expect(organizationalMessageAuthorName(unknownName, labels)).toBe("Unknown member");
    expect(organizationalMessageAuthorName(unknownAuthor, labels)).toBe("Unknown member");
  });

  it("keeps the posted name of a personal message whose author left", () => {
    expect(organizationalMessageAuthorName({ ...remote("Former member"), sharedAuthor: null }, labels))
      .toBe("Former member");
    expect(organizationalMessageAuthorName(remote("Former member"), labels)).toBe("Former member");
  });

  it("names a known participant whose message carries no snapshot", () => {
    expect(organizationalMessageAuthorName({ ...message("Atlas", "ai_agent"), authorLabelSnapshot: "" }, labels))
      .toBe("Atlas");
  });
});
