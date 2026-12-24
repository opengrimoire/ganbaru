import { describe, expect, it } from "vitest";
import type { PrivateConversation, PrivateStart, ScopeMember } from "$lib/api/collaboration";
import type { ChatMessageRead } from "$lib/chat/contracts";
import {
  directReadWait,
  directConversationReach,
  directConversationStanding,
  directPartnerBlocked,
  directPartnerKey,
  listedNames,
  listsAmongProjectChannels,
  mergeDirectConversationPage,
  notAddedGroups,
  prependDirectConversationPage,
  privateCandidates,
  privateConversationRow,
  privateConversationRows,
  privateStartRows,
  setupUnfinished,
  startsOnEnrolledDesktop,
  directStartWaiting,
  canStartPrivateConversation,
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
    unreadCount: 0,
    partnerLeft: false,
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
    channelAdmin: false,
    foundedPrivateChannels: 0,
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
        route: "here",
        starts: [],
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
      new Set(),
    );
    expect(candidates.map((person) => [person.personKey, person.name])).toEqual([
      ["amy", "amy"],
      ["nameless", UNKNOWN],
      ["zed", "Zed"],
    ]);
  });

  it("leaves out the people the reader blocked", () => {
    const candidates = privateCandidates(
      [member({ personKey: "zed", name: "Zed" }), member({ personKey: "amy", name: "Amy" })],
      UNKNOWN,
      "en",
      new Set(["zed"]),
    );
    expect(candidates.map((person) => person.personKey)).toEqual(["amy"]);
  });
});

describe("canStartPrivateConversation", () => {
  it("allows a start only in a shared project whose device has no block", () => {
    expect(canStartPrivateConversation({ projectShared: true, block: null })).toBe(true);
    expect(canStartPrivateConversation({ projectShared: false, block: null })).toBe(false);
    expect(canStartPrivateConversation({ projectShared: true, block: "desktop_only" })).toBe(false);
  });
});

describe("notAddedGroups", () => {
  const waiting = [
    { personKey: "a", name: "Ann", admitted: false },
    { personKey: "b", name: "Ben", admitted: false },
    { personKey: "c", name: "Cid", admitted: false },
  ];

  it("groups the people left out by reason in the order the step named the reasons", () => {
    expect(
      notAddedGroups(
        [
          { personKey: "c", reason: "not_member" },
          { personKey: "a", reason: "refused" },
          { personKey: "b", reason: "not_member" },
        ],
        waiting,
      ),
    ).toEqual([
      { reason: "not_member", people: [waiting[2], waiting[1]] },
      { reason: "refused", people: [waiting[0]] },
    ]);
  });

  it("names only people the conversation still lists as waiting, once each", () => {
    expect(
      notAddedGroups(
        [
          { personKey: "a", reason: "refused" },
          { personKey: "a", reason: "refused" },
          { personKey: "gone", reason: "held" },
        ],
        waiting,
      ),
    ).toEqual([{ reason: "refused", people: [waiting[0]] }]);
    expect(notAddedGroups([{ personKey: "a", reason: "refused" }], [])).toEqual([]);
  });
});

describe("direct conversation reach", () => {
  it("says nothing once the conversation reaches the other person", () => {
    expect(directConversationReach({ state: "active", partnerAdmitted: true, canFinish: false, partnerKey: "bob", partnerLeft: false })).toBeNull();
  });

  it("names a held, pending, or unadmitted conversation before anyone types into it", () => {
    expect(directConversationReach({ state: "held", partnerAdmitted: true, canFinish: true, partnerKey: "bob", partnerLeft: false })).toBe("only_this_device");
    expect(directConversationReach({ state: "pending", partnerAdmitted: false, canFinish: true, partnerKey: "bob", partnerLeft: false })).toBe("setting_up");
    expect(directConversationReach({ state: "active", partnerAdmitted: false, canFinish: true, partnerKey: "bob", partnerLeft: false })).toBe("not_added");
  });

  it("reads the standing from a direct row, waiting on a person who is not admitted", () => {
    const row = privateConversationRow(
      conversation({ kind: "direct", channelId: null, name: null, people: [{ personKey: "bob", name: "Bob", admitted: false }] }),
      UNKNOWN,
      true,
    );
    expect(directConversationStanding(row)).toEqual({
      state: "active",
      partnerAdmitted: false,
      canFinish: row.canFinish,
      partnerKey: "bob",
      partnerLeft: false,
    });
    expect(directConversationReach(directConversationStanding(row))).toBe("not_added");
  });

  it("reads a direct conversation whose other person left the project as such", () => {
    const row = privateConversationRow(
      conversation({ kind: "direct", channelId: null, name: null, partnerLeft: true }),
      UNKNOWN,
      true,
    );
    expect(directConversationStanding(row)).toMatchObject({ partnerKey: "bob", partnerLeft: true });
    expect(row.title).toBe("Bob");
  });

  it("names the other person of a direct conversation only, and whether the reader blocked them", () => {
    const direct = { kind: "direct" as const, people: [{ personKey: "bob", name: "Bob", admitted: true }] };
    const channel = { kind: "channel" as const, people: direct.people };
    expect(directPartnerKey(direct)).toBe("bob");
    expect(directPartnerKey(channel)).toBeNull();
    expect(directPartnerKey({ kind: "direct", people: [] })).toBeNull();
    expect(directPartnerBlocked(direct, new Set(["bob"]))).toBe(true);
    expect(directPartnerBlocked(direct, new Set(["eve"]))).toBe(false);
    expect(directPartnerBlocked(channel, new Set(["bob"]))).toBe(false);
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
    reactions: [],
    referenceTargets: [],
    editedAt: null,
    deletedAt: null,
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

describe("direct conversation read", () => {
  it("marks the newest message read only when it is in view in a focused window", () => {
    expect(directReadWait({ focused: true, latestInView: true })).toBe("none");
  });

  it("waits for focus to return when the message arrived while the window was away", () => {
    expect(directReadWait({ focused: false, latestInView: true })).toBe("focus");
  });

  it("waits for the reader to reach the end when they scrolled up, focused or not", () => {
    expect(directReadWait({ focused: true, latestInView: false })).toBe("end");
    expect(directReadWait({ focused: false, latestInView: false })).toBe("end");
  });
});

describe("private starts", () => {
  function start(overrides: Partial<PrivateStart> = {}): PrivateStart {
    return {
      startId: "0".repeat(32),
      kind: "direct",
      name: null,
      people: [{ personKey: "bob", name: "Bob", admitted: false }],
      founded: false,
      failure: null,
      ...overrides,
    };
  }

  it("names a start after its channel or the other person, keeping the list order", () => {
    const rows = privateStartRows(
      {
        starts: [
          start(),
          start({ startId: "1".repeat(32), kind: "channel", name: "design", failure: "key_unavailable" }),
          start({ startId: "2".repeat(32), people: [{ personKey: "cy", name: " ", admitted: false }] }),
          start({ startId: "3".repeat(32), kind: "channel", name: "", people: [] }),
        ],
      },
      UNKNOWN,
    );
    expect(rows.map((row) => row.title)).toEqual(["Bob", "design", UNKNOWN, UNKNOWN]);
    expect(rows[1]?.start.failure).toBe("key_unavailable");
  });

  it("starts through an enrolled computer only where the list routes there", () => {
    expect(startsOnEnrolledDesktop({ route: "enrolled_desktop" })).toBe(true);
    expect(startsOnEnrolledDesktop({ route: "here" })).toBe(false);
    expect(startsOnEnrolledDesktop({ route: null })).toBe(false);
  });

  it("finds a waiting or founded direct start for one person, ignoring failed starts and channels", () => {
    const starts = [
      start(),
      start({ startId: "4".repeat(32), people: [{ personKey: "ed", name: "Ed", admitted: false }], founded: true }),
      start({ startId: "1".repeat(32), people: [{ personKey: "cy", name: "Cy", admitted: false }], failure: "failed" }),
      start({ startId: "2".repeat(32), kind: "channel", name: "design", people: [{ personKey: "di", name: "Di", admitted: false }] }),
    ];
    expect(directStartWaiting({ starts }, "bob")).toBe(true);
    expect(directStartWaiting({ starts }, "cy")).toBe(false);
    expect(directStartWaiting({ starts }, "di")).toBe(false);
    expect(directStartWaiting({ starts }, "ed")).toBe(true);
  });
});
