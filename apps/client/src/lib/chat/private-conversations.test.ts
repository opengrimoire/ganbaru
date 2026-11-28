import { describe, expect, it } from "vitest";
import type { PrivateConversation, ScopeMember } from "$lib/api/collaboration";
import {
  notAddedCounts,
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
    expect(privateConversationRow(direct, UNKNOWN).title).toBe("Bob");
    const unnamed = conversation({ kind: "direct", channelId: null, name: null, people: [{ personKey: "bob", name: "  ", admitted: true }] });
    expect(privateConversationRow(unnamed, UNKNOWN).title).toBe(UNKNOWN);
    const empty = conversation({ kind: "direct", channelId: null, name: null, people: [] });
    expect(privateConversationRow(empty, UNKNOWN).title).toBe(UNKNOWN);
  });

  it("offers finishing to the creator while the space or an admission is unfinished", () => {
    const done = privateConversationRow(conversation(), UNKNOWN);
    expect([done.canFinish, done.canDiscard, done.waiting]).toEqual([false, false, []]);
    const waiting = privateConversationRow(
      conversation({ people: [{ personKey: "bob", name: "Bob", admitted: false }] }),
      UNKNOWN,
    );
    expect([waiting.canFinish, waiting.canDiscard]).toEqual([true, false]);
    expect(waiting.waiting.map((person) => person.name)).toEqual(["Bob"]);
    const pending = privateConversationRow(conversation({ state: "pending" }), UNKNOWN);
    expect([pending.canFinish, pending.canDiscard]).toEqual([true, false]);
  });

  it("offers discarding only a held conversation, and nothing to someone who did not create it", () => {
    const held = privateConversationRow(conversation({ state: "held" }), UNKNOWN);
    expect([held.canFinish, held.canDiscard]).toEqual([true, true]);
    const foreign = privateConversationRow(conversation({ state: "held", createdBySelf: false }), UNKNOWN);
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
    ).toEqual({ founding: 0, refused: 2, not_member: 1 });
  });
});
