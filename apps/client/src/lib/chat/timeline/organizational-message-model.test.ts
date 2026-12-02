import { describe, expect, it } from "vitest";
import type {
  ChatMessageRead,
  ChatMessageReference,
  ChatParticipantKind,
  ChatReplyThreadSummaryRead,
  ChatSharedAuthorRead,
} from "$lib/chat/contracts";
import {
  applyReplyThreadSummary,
  inlineReferenceView,
  isChatMessageReactionValue,
  isOwnMessage,
  isTruncatedChatMessage,
  messageAuthorGroupKey,
  organizationalMessageAuthor,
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
    referenceTargets: [],
    editedAt: null,
    deletedAt: null,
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

  function shared(fields: Partial<ChatSharedAuthorRead>): ChatSharedAuthorRead {
    return {
      participantId: "person:bob",
      displayName: "Bob",
      kind: "person",
      personKey: "key-bob",
      hue: 120,
      ownerName: null,
      isSelf: false,
      standing: "member",
      ...fields,
    };
  }

  it("names the verified author of a shared message, never the name its writer claimed", () => {
    const spoofed = {
      ...remote("Ana"),
      sharedAuthor: shared({}),
    };
    expect(organizationalMessageAuthorName(spoofed, labels)).toBe("Bob");
  });

  it("shows a neutral label for a shared author this device knows no name for", () => {
    const unknownName = { ...remote("Ana"), sharedAuthor: shared({ displayName: null }) };
    const unknownAuthor = { ...remote("Ana"), sharedAuthor: shared({ participantId: null, displayName: "  ", kind: "unknown", personKey: null }) };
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

  it("names the reader by the profile when the verified author is the reader", () => {
    const own = { ...remote("Ana"), sharedAuthor: shared({ isSelf: true, displayName: "Old name" }) };
    expect(organizationalMessageAuthor(own, labels)).toEqual({ kind: "self", name: "Me" });
  });

  it("marks a person who left and keeps their hue", () => {
    const left = { ...remote("Ana"), sharedAuthor: shared({ standing: "left" }) };
    expect(organizationalMessageAuthor(left, labels)).toEqual({
      kind: "person", name: "Bob", personKey: "key-bob", hue: 120, left: true,
    });
  });

  it("names a published agent with its owner, the reader's own agent with the profile name", () => {
    const agent = shared({ kind: "published_agent", participantId: "agent:bob", displayName: "Atlas", ownerName: "Bob" });
    expect(organizationalMessageAuthor({ ...remote("Ana"), sharedAuthor: agent }, labels)).toEqual({
      kind: "published_agent", name: "Atlas", ownerName: "Bob", hue: 120, left: false, ownAgent: false,
    });
    const own = { ...remote("Ana"), sharedAuthor: { ...agent, isSelf: true } };
    expect(organizationalMessageAuthor(own, labels)).toMatchObject({ ownerName: "Me", ownAgent: true });
  });

  it("derives a steady hue for an author whose hue is unknown", () => {
    const first = organizationalMessageAuthor({ ...remote("Ana"), sharedAuthor: shared({ hue: null }) }, labels);
    const second = organizationalMessageAuthor({ ...remote("Zoe"), sharedAuthor: shared({ hue: null }) }, labels);
    expect(first.kind === "person" && second.kind === "person" && first.hue === second.hue).toBe(true);
  });
});

describe("shared message ownership and grouping", () => {
  const verified = (fields: Partial<ChatSharedAuthorRead>): ChatSharedAuthorRead => ({
    participantId: "person:bob",
    displayName: "Bob",
    kind: "person",
    personKey: "key-bob",
    hue: 10,
    ownerName: null,
    isSelf: false,
    standing: "member",
    ...fields,
  });

  it("counts a shared message whose row claims the reader as someone else's", () => {
    const forged = { ...message("forged", "local_user"), sharedAuthor: verified({}) };
    expect(isOwnMessage(forged)).toBe(false);
    expect(unreadMessageStartIndex([message("read", "human"), forged], 1)).toBe(1);
  });

  it("counts the reader's verified shared message as their own", () => {
    expect(isOwnMessage({ ...message("own", "human"), sharedAuthor: verified({ isSelf: true }) })).toBe(true);
  });

  it("groups shared messages by verified author, never by the claimed participant row", () => {
    const first = { ...message("one", "human"), sharedAuthor: verified({}) };
    const second = { ...message("one", "human"), itemId: "two", sharedAuthor: verified({ participantId: "person:eve" }) };
    expect(messageAuthorGroupKey(first)).not.toBe(messageAuthorGroupKey(second));
    expect(messageAuthorGroupKey({ ...first, sharedAuthor: verified({ participantId: null }) })).toBeNull();
    expect(messageAuthorGroupKey(message("local", "local_user"))).toBe("participant:participant:local");
  });
});

describe("inline reference views", () => {
  const reference: ChatMessageReference = {
    kind: "channel",
    metadata: {
      referenceId: "reference:release",
      labelSnapshot: "release",
      startOffset: 0,
      endOffset: 8,
      plainTextProjection: "#release",
    },
    channelId: "channel:release",
  };

  it("shows a channel under its current name when this device reads it", () => {
    expect(inlineReferenceView(reference, "#release", [{ referenceId: "reference:release", title: "launch" }]))
      .toEqual({ text: "#launch", available: true });
  });

  it("keeps the posted text and marks the link unavailable when the channel is not on this device", () => {
    expect(inlineReferenceView(reference, "#release", [{ referenceId: "reference:release", title: null }]))
      .toEqual({ text: "#release", available: false });
  });

  it("keeps the posted text for a reference with no listed target", () => {
    expect(inlineReferenceView(reference, "#release", [{ referenceId: "reference:other", title: null }]))
      .toEqual({ text: "#release", available: true });
  });
});

describe("task and page reference views", () => {
  const task: ChatMessageReference = {
    kind: "task",
    metadata: {
      referenceId: "reference:task",
      labelSnapshot: "Ship notes",
      startOffset: 0,
      endOffset: 11,
      plainTextProjection: "#Ship notes",
    },
    taskId: "task:ship",
  };
  const page: ChatMessageReference = {
    kind: "notesPage",
    metadata: { ...task.metadata, referenceId: "reference:page" },
    pageId: "page:plan",
  };

  it("shows a task and a page under their current titles with a hash", () => {
    const targets = [
      { referenceId: "reference:task", title: "Ship notes today" },
      { referenceId: "reference:page", title: "Plan" },
    ];
    expect(inlineReferenceView(task, "#Ship notes", targets)).toEqual({ text: "#Ship notes today", available: true });
    expect(inlineReferenceView(page, "#Plan v1", targets)).toEqual({ text: "#Plan", available: true });
  });

  it("keeps the posted text when the current title is blank", () => {
    expect(inlineReferenceView(page, "#Plan v1", [{ referenceId: "reference:page", title: "  " }]))
      .toEqual({ text: "#Plan v1", available: true });
  });

  it("marks a task that is not on this device unavailable under its posted text", () => {
    expect(inlineReferenceView(task, "#Ship notes", [{ referenceId: "reference:task", title: null }]))
      .toEqual({ text: "#Ship notes", available: false });
  });
});
