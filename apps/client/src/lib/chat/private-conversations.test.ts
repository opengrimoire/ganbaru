import { describe, expect, it } from "vitest";
import type { PrivateConversation, ScopeMember } from "$lib/api/collaboration";
import type { ChatMessageRead } from "$lib/chat/contracts";
import {
  listedNames,
  listsAmongProjectChannels,
  mergeDirectConversationPage,
  notAddedCounts,
  prependDirectConversationPage,
  privateCandidates,
  privateConversationRow,
  privateConversationRows,
  setupUnfinished,
  togglePicked,
} from "./private-conversations";

const UNKNOWN = "Someone";

function conversation(overrides: Partial<PrivateConversation> = {}): PrivateConversation {
  return {
    kind: "channel",
    conversationId: "conversation:one",
    channelId: "channel:one",
    name: "design",
    state: "active",
    createdBySelf: true,
    people: [{ personKey: "bob", name: "Bob", admitted: true }],
    ...overrides,
  };
}

function member(overrides: Partial<ScopeMember>): ScopeMember {
  return {
    personKey: "key",
    personId: "id",
    name: null,
    hue: 0,
    nameSource: "member",
    status: "active",
    source: "direct",
    parentTitle: null,
    level: "can_comment",
    capabilities: ["comment"],
    accessEndsAt: null,
    isSelf: false,
    ...overrides,
  };
}

describe("private conversation rows", () => {
  it("names a direct conversation after the other person, or the unknown person text", () => {
    const direct = conversation({ kind: "direct", channelId: null, name: null });
    expect(privateConversationRow(direct, UNKNOWN, true).title).toBe("Bob");
    const unnamed = conversation({ kind: "direct", channelId: null, name: null, people: [{ personKey: "bob", name: "  ", admitted: true }] });
    expect(privateConversationRow(unnamed, UNKNOWN, true).title).toBe(UNKNOWN);
    const empty = conversation({ kind: "direct", channelId: null, name: null, people: [] });
    expect(privateConversationRow(empty, UNKNOWN, true).title).toBe(UNKNOWN);
  });

  it("offers finishing to the creator while the space or an admission is unfinished", () => {
    const done = privateConversationRow(conversation(), UNKNOWN, true);
    expect([done.canFinish, done.canDiscard, done.waiting]).toEqual([false, false, []]);
    const waiting = privateConversationRow(
      conversation({ people: [{ personKey: "bob", name: "Bob", admitted: false }] }),
      UNKNOWN,
      true,
    );
    expect([waiting.canFinish, waiting.canDiscard]).toEqual([true, false]);
    expect(waiting.waiting.map((person) => person.name)).toEqual(["Bob"]);
  });

  it("offers finishing only where it can succeed: not while a founding waits for its bind, nor where setup is blocked", () => {
    const pending = privateConversationRow(conversation({ state: "pending" }), UNKNOWN, true);
    expect([pending.canFinish, pending.canDiscard]).toEqual([false, false]);
    const blocked = privateConversationRow(conversation({ state: "held" }), UNKNOWN, false);
    expect([blocked.canFinish, blocked.canDiscard]).toEqual([false, true]);
  });

  it("lists names up to a limit and counts the rest", () => {
    const people = ["Ana", "Bob", "Cy", "Di"].map((name) => ({ personKey: name, name, admitted: false }));
    const more = (count: number) => `${count} more`;
    expect(listedNames(people, 2, more, "en")).toBe("Ana, Bob, and 2 more");
    expect(listedNames(people.slice(0, 2), 3, more, "en")).toBe("Ana and Bob");
    expect(listedNames(people.slice(0, 1), 0, more, "en")).toBe("Ana");
  });

  it("offers discarding only a held conversation, and nothing to someone who did not create it", () => {
    const held = privateConversationRow(conversation({ state: "held" }), UNKNOWN, true);
    expect([held.canFinish, held.canDiscard]).toEqual([true, true]);
    const foreign = privateConversationRow(conversation({ state: "held", createdBySelf: false }), UNKNOWN, true);
    expect([foreign.canFinish, foreign.canDiscard]).toEqual([false, false]);
    expect(setupUnfinished(foreign.conversation)).toBe(true);
  });

  it("lists channels before direct conversations, each by title", () => {
    const rows = privateConversationRows(
      {
        projectShared: true,
        block: null,
        conversations: [
          conversation({ kind: "direct", conversationId: "d1", channelId: null, name: null, people: [{ personKey: "z", name: "Zoe", admitted: true }] }),
          conversation({ conversationId: "c2", channelId: "channel:two", name: "ops" }),
          conversation({ kind: "direct", conversationId: "d2", channelId: null, name: null, people: [{ personKey: "a", name: "ana", admitted: true }] }),
          conversation({ conversationId: "c1", name: "Design" }),
        ],
      },
      UNKNOWN,
      "en",
    );
    expect(rows.map((row) => row.title)).toEqual(["Design", "ops", "ana", "Zoe"]);
  });
});

describe("private candidates", () => {
  it("keeps active members other than the reader, ordered by name", () => {
    const candidates = privateCandidates(
      [
        member({ personKey: "self", name: "Me", isSelf: true }),
        member({ personKey: "gone", name: "Gone", status: "removed" }),
        member({ personKey: "late", name: "Late", status: "pending" }),
        member({ personKey: "zed", name: "Zed" }),
        member({ personKey: "nameless", name: null }),
        member({ personKey: "amy", name: "amy" }),
      ],
      UNKNOWN,
      "en",
    );
    expect(candidates.map((person) => [person.personKey, person.name])).toEqual([
      ["amy", "amy"],
      ["nameless", UNKNOWN],
      ["zed", "Zed"],
    ]);
  });
});

describe("picking people", () => {
  it("toggles a person and refuses to pass the bound", () => {
    const one = togglePicked(new Set(), "a", 2);
    const two = togglePicked(one, "b", 2);
    expect([...togglePicked(two, "c", 2)]).toEqual(["a", "b"]);
    expect([...togglePicked(two, "a", 2)]).toEqual(["b"]);
  });

  it("counts the people not added by reason", () => {
    expect(
      notAddedCounts([
        { personKey: "a", reason: "refused" },
        { personKey: "b", reason: "refused" },
        { personKey: "c", reason: "not_member" },
      ]),
    ).toEqual({ held: 0, founding: 0, refused: 2, not_member: 1 });
  });
});

describe("listsAmongProjectChannels", () => {
  it("lists a project channel and leaves private and held channels to their own section", () => {
    expect(listsAmongProjectChannels({ audience: "project" })).toBe(true);
    expect(listsAmongProjectChannels({ audience: "private" })).toBe(false);
    expect(listsAmongProjectChannels({ audience: "held" })).toBe(false);
  });
});

function directMessage(itemId: string): ChatMessageRead {
  return {
    itemId,
    conversationId: "conversation:direct",
    replyThreadId: null,
    revisionId: `revision:${itemId}`,
    revision: 1,
    author: null,
    authorLabelSnapshot: "Bob",
    normalizedMarkdown: itemId,
    richContent: { schemaVersion: 1, value: {} },
    attachmentIds: [],
    references: [],
    replyThread: null,
    orderKey: itemId,
    awaitingDelivery: false,
    editedAt: null,
    createdAt: "2026-08-04T19:00:00.000Z",
  };
}

function ids(messages: readonly ChatMessageRead[]): string[] {
  return messages.map((message) => message.itemId);
}

describe("direct conversation pages", () => {
  const earlier = { messages: ["m1", "m2", "m3"].map(directMessage), previousCursor: "cursor:m1" };

  it("keeps the earlier messages when the newest page overlaps them", () => {
    const merged = mergeDirectConversationPage(earlier, {
      messages: ["m3", "m4"].map(directMessage),
      previousCursor: "cursor:m3",
    });
    expect(ids(merged.messages)).toEqual(["m1", "m2", "m3", "m4"]);
    expect(merged.previousCursor).toBe("cursor:m1");
  });

  it("drops the earlier messages when new messages left a gap before the newest page", () => {
    const merged = mergeDirectConversationPage(earlier, {
      messages: ["m8", "m9"].map(directMessage),
      previousCursor: "cursor:m8",
    });
    expect(ids(merged.messages)).toEqual(["m8", "m9"]);
    expect(merged.previousCursor).toBe("cursor:m8");
  });

  it("shows only the newest page when it holds the whole conversation", () => {
    const merged = mergeDirectConversationPage(earlier, {
      messages: ["m2", "m3"].map(directMessage),
      previousCursor: null,
    });
    expect(ids(merged.messages)).toEqual(["m2", "m3"]);
    expect(merged.previousCursor).toBeNull();
  });

  it("puts an older page before the shown messages once", () => {
    const shown = prependDirectConversationPage(earlier, {
      messages: ["m0", "m1"].map(directMessage),
      previousCursor: null,
    });
    expect(ids(shown.messages)).toEqual(["m0", "m1", "m2", "m3"]);
    expect(shown.previousCursor).toBeNull();
  });
});
