import { describe, expect, it } from "vitest";
import type { ChatPersonalNotice } from "$lib/api/chat/notices";
import type { PendingApproval, ReceivedInvitation, TransferOffer } from "$lib/api/collaboration";
import type { RecentNotesMention } from "$lib/api/notes/collaboration";
import type { SyncLateChange } from "$lib/api/sync";
import type { ChatAttentionSignal } from "$lib/chat/notifications/gate";
import { translateFromPartialCatalog, type Translate } from "$lib/i18n/translator.svelte";
import {
  MAX_NOTIFICATION_KEY_LENGTH,
  agentModelItems,
  agentModelKey,
  appUpdateItems,
  assignmentItems,
  authorityItems,
  backupItems,
  conflictItems,
  invitationItems,
  isUnread,
  messageItems,
  noteMentionItems,
  orderNotifications,
  type NotificationItem,
} from "./model";

const t: Translate = ((key, ...args) => translateFromPartialCatalog({}, key, ...args)) as Translate;
const NOW = Date.parse("2026-06-15T12:00:00Z");
/** Titles isolate names for right-to-left text; the marks are invisible and only get in the way here. */
const plain = (text: string) => text.replace(/[⁨⁩]/g, "");

function invitation(overrides: Partial<ReceivedInvitation> = {}): ReceivedInvitation {
  return {
    id: "one",
    title: "Trip",
    inviterKey: "key",
    inviterName: "Alice",
    scopeKind: "project",
    capabilities: [],
    accessEndsAt: null,
    expiresAt: "2026-06-20T00:00:00Z",
    state: "pending",
    held: false,
    verificationCode: null,
    join: null,
    ...overrides,
  } as ReceivedInvitation;
}

function approval(overrides: Partial<PendingApproval> = {}): PendingApproval {
  return { codeId: "code", state: "redeemed", redeemerName: "Bob", title: "Trip", ...overrides } as PendingApproval;
}

function transfer(overrides: Partial<TransferOffer> = {}): TransferOffer {
  return {
    offerId: "offer",
    direction: "received",
    state: "open",
    title: null,
    scopeKind: null,
    otherName: "Alice",
    offeredAt: "2026-06-14T00:00:00Z",
    expiresAt: null,
    ...overrides,
  } as TransferOffer;
}

function notice(overrides: Partial<ChatPersonalNotice> = {}): ChatPersonalNotice {
  return {
    itemId: "item",
    conversationId: "conversation",
    kind: "mention",
    projectId: "project",
    projectName: "Project",
    channelId: "channel",
    channelName: "general",
    replyThreadId: null,
    authorName: "Alice",
    preview: "Hello",
    createdAt: "2026-06-15T10:00:00Z",
    unreadCount: 1,
    ...overrides,
  };
}

function item(key: string, atMs: number | null): NotificationItem {
  return { key, source: "note", title: key, detail: key, person: null, agent: null, project: null, atMs, target: { kind: "contacts" }, keys: [key] };
}

describe("invitation notifications", () => {
  const data = (parts: Partial<Parameters<typeof invitationItems>[1]>) =>
    invitationItems(t, { invitations: [], approvals: [], transfers: [], ...parts }, NOW);

  it("lists only what still waits for an answer", () => {
    const items = data({
      invitations: [
        invitation(),
        invitation({ id: "declined", state: "declined" }),
        invitation({ id: "expired", expiresAt: "2026-06-15T11:00:00Z" as ReceivedInvitation["expiresAt"] }),
      ],
      approvals: [approval(), approval({ codeId: "done", state: "approved" as PendingApproval["state"] })],
      transfers: [transfer(), transfer({ offerId: "sent", direction: "sent" })],
    });
    expect(items.map(({ key }) => key)).toEqual(["invitation:one", "approval:code", "transfer:offer"]);
  });

  it("opens the invitation it is about and names the person", () => {
    const [row] = data({ invitations: [invitation()] });
    expect(plain(row!.title)).toBe("Alice invited you");
    expect(row!.detail).toBe("Trip");
    expect(row!.person).toEqual({ key: "key", name: "Alice", color: null });
    expect(row!.target).toEqual({ kind: "invitations", invitationId: "one" });
  });

  it("dates an invitation by when it was signed and a join request by when it arrived", () => {
    const items = data({
      invitations: [invitation({ createdAt: "2026-06-15T09:00:00Z" as ReceivedInvitation["createdAt"] })],
      approvals: [approval({ redeemedAt: "2026-06-15T11:00:00Z" as PendingApproval["redeemedAt"] })],
    });
    expect(items.map(({ atMs }) => atMs)).toEqual([Date.parse("2026-06-15T09:00:00Z"), Date.parse("2026-06-15T11:00:00Z")]);
    expect(data({ invitations: [invitation()] })[0]!.atMs).toBeNull();
  });

  it("stays readable when the person is unknown", () => {
    const items = data({
      invitations: [invitation({ inviterName: null, title: "  " })],
      approvals: [approval({ redeemerName: null })],
      transfers: [transfer({ otherName: null })],
    });
    expect(items.map(({ title }) => title)).toEqual(["New invitation", "Someone wants to join", "Ownership offer"]);
    expect(items.map(({ detail }) => detail)).toEqual(["Project", "Trip", "Shared item"]);
    expect(items.map(({ person }) => person)).toEqual([null, null, null]);
  });
});

describe("Chat notifications", () => {
  it("keeps one row per conversation that opens its newest message and reads them all", () => {
    const rows = messageItems(t, [
      notice({ itemId: "old", preview: "First" }),
      notice({ itemId: "new", preview: "Second", createdAt: "2026-06-15T11:00:00Z" }),
    ]);
    expect(rows).toHaveLength(1);
    expect(rows[0]!.detail).toBe("Second");
    expect(rows[0]!.person).toEqual({ key: null, name: "Alice", color: null });
    expect(rows[0]!.target).toMatchObject({ kind: "chat", target: { kind: "message", itemId: "new" } });
    expect([...rows[0]!.keys].sort()).toEqual(["message:new", "message:old"]);
  });

  it("counts the messages a conversation holds and names their author when there is one", () => {
    const later = { createdAt: "2026-06-15T11:00:00Z" };
    const [mentions] = messageItems(t, [notice({ itemId: "a" }), notice({ itemId: "b", ...later })]);
    expect(plain(mentions!.title)).toBe("Alice mentioned you 2 times in #general (Project)");
    const [mixed] = messageItems(t, [notice({ itemId: "a" }), notice({ itemId: "b", authorName: "Bob", authorKey: "bob", ...later })]);
    expect(plain(mixed!.title)).toBe("2 mentions in #general (Project)");
    const direct = { kind: "direct" as const, channelId: null, channelName: null };
    const [messages] = messageItems(t, [notice({ itemId: "a", ...direct }), notice({ itemId: "b", ...direct, ...later })]);
    expect(plain(messages!.title)).toBe("Alice sent you 2 messages (Project)");
  });

  it("counts the unread messages a read only counted, without naming one author", () => {
    const notices = [notice({ itemId: "a", unreadCount: 70 }), notice({ itemId: "b", unreadCount: 70 })];
    expect(plain(messageItems(t, notices)[0]!.title)).toBe("70 mentions in #general (Project)");
  });

  it("is unread again when a conversation gets another message", () => {
    const [before] = messageItems(t, [notice({ itemId: "old" })]);
    const read = new Set(before!.keys);
    const [after] = messageItems(t, [notice({ itemId: "old" }), notice({ itemId: "new" })]);
    expect(isUnread(before!, read)).toBe(false);
    expect(isUnread(after!, read)).toBe(true);
  });

  it("names the project after the channel a mention is in", () => {
    expect(plain(messageItems(t, [notice({ projectName: "Garden" })])[0]!.title)).toBe("Alice mentioned you in #general (Garden)");
    expect(plain(messageItems(t, [notice({ projectName: null })])[0]!.title)).toBe("Alice mentioned you in #general");
  });

  it("leaves out a message that has no place to open", () => {
    expect(messageItems(t, [notice({ projectId: null })])).toEqual([]);
  });

  it("badges a message with its conversation's project", () => {
    const picture = { color: 5, iconName: "sprout", iconShown: true, image: null };
    const [row] = messageItems(t, [notice({ projectName: "Garden", projectPicture: picture })]);
    expect(row!.project).toEqual({ name: "Garden", color: 5, image: undefined, icon: { name: "sprout", shown: true } });
    expect(messageItems(t, [notice()])[0]!.project).toBeNull();
  });

  it("badges join approvals and ownership offers with the project the item belongs to", () => {
    const garden = { name: "Garden", picture: { color: 4, iconName: null, iconShown: false, image: null } };
    const items = invitationItems(t, {
      invitations: [invitation()],
      approvals: [approval({ title: "Plans", scopeKind: "notes_folder", project: garden })],
      transfers: [transfer({ title: "Garden", scopeKind: "project", project: garden })],
    }, NOW);
    const [received, joining, offered] = items;
    expect(received!.project).toBeNull();
    expect(plain(joining!.detail)).toBe("Plans (Garden)");
    expect(joining!.project).toEqual({ name: "Garden", color: 4, image: undefined, icon: undefined });
    expect(offered!.detail).toBe("Garden");
    expect(offered!.project).toEqual(joining!.project);
  });

  it("names the project after the person who wrote a direct message", () => {
    const [row] = messageItems(t, [notice({ kind: "direct", channelId: null, channelName: null, projectName: "Garden" })]);
    expect(plain(row!.title)).toBe("Alice wrote to you (Garden)");
  });

  it("titles a direct message by its author and keeps no reply thread", () => {
    const [row] = messageItems(t, [notice({ kind: "direct", channelId: null, channelName: null, replyThreadId: "thread", preview: "" })]);
    expect(plain(row!.title)).toContain("Alice");
    expect(row!.detail).toBe("Open Chat to read the message");
    expect(row!.target).toMatchObject({ target: { channelId: null, replyThreadId: null, title: "Alice" } });
  });

  const signal = {
    assignmentId: "work",
    revision: 1,
    kind: "approval",
    projectId: "project",
    projectName: "Garden",
    projectPicture: { color: 4, iconName: "sprout", iconShown: true, image: null },
    channelId: "channel",
    replyThreadId: "thread",
    agentParticipantId: "agent-sol",
    agentName: "Sol",
    channelName: "general",
    stateReason: null,
    updatedAt: "2026-06-15T10:00:00Z",
  } as ChatAttentionSignal;

  it("makes agent work unread again at its next revision", () => {
    const [first] = assignmentItems(t, [signal]);
    const [second] = assignmentItems(t, [{ ...signal, revision: 2 }]);
    expect(isUnread(second!, new Set(first!.keys))).toBe(true);
    expect(plain(first!.detail)).toBe("In #general (Garden)");
    expect(plain(assignmentItems(t, [{ ...signal, stateReason: "Needs a review" }])[0]!.detail)).toBe("In #general (Garden): Needs a review");
  });

  it("draws agent work with the agent's own avatar once this device knows the agent, badged with its project", () => {
    const [known] = assignmentItems(t, [signal], (agentId) => (agentId === "agent-sol" ? "codex" : null));
    const [unknown] = assignmentItems(t, [signal]);
    const project = { name: "Garden", color: 4, image: undefined, icon: { name: "sprout", shown: true } };
    expect(known!.agent).toEqual({ name: "Sol", iconFamilyId: "codex" });
    expect(unknown!.agent).toEqual({ name: "Sol", iconFamilyId: null });
    expect(known!.project).toEqual(project);
    expect(known!.person).toBeNull();
  });
});

describe("agents whose model is gone", () => {
  it("names the agent, opens Settings > Agents, and keeps one key per agent", () => {
    const [row] = agentModelItems(t, [{ agentId: "agent-catalog:1", name: "Argon 4", iconFamilyId: "google" }]);
    expect(plain(row!.title)).toBe("Argon 4 isn't available on your account");
    expect(row).toMatchObject({
      source: "agentModel",
      agent: { name: "Argon 4", iconFamilyId: "google" },
      target: { kind: "settings", section: "agents" },
      keys: [agentModelKey("agent-catalog:1")],
    });
  });
});

describe("Notes mentions", () => {
  const mention: RecentNotesMention = {
    id: "m",
    pageId: "page",
    pageTitle: "Plan",
    projectName: null,
    projectPicture: null,
    blockId: "block",
    authorPersonId: "alice",
    authorKey: "alice-key",
    authorName: "Alice",
    createdTime: "2026-06-15T10:00:00Z",
  };

  it("names the author whenever this device knows them, contact or not", () => {
    const [known] = noteMentionItems(t, [mention]);
    const [unknown] = noteMentionItems(t, [{ ...mention, authorName: null }]);
    expect(plain(known!.title)).toBe("Alice mentioned you");
    expect(known!.person).toEqual({ key: "alice-key", name: "Alice", color: null });
    expect(known!.detail).toBe("Plan");
    expect(unknown!.title).toBe("Someone mentioned you");
    expect(unknown!.person).toBeNull();
    expect(known!.target).toEqual({ kind: "notes", pageId: "page", blockId: "block" });
  });

  it("names a page without a title", () => {
    expect(noteMentionItems(t, [{ ...mention, pageTitle: " " }])[0]!.detail).toBe(t("notes.untitled"));
  });

  it("names the page's project after the page", () => {
    expect(plain(noteMentionItems(t, [{ ...mention, projectName: "Thesis" }])[0]!.detail)).toBe("Plan (Thesis)");
  });

  it("badges a mention with the page's project", () => {
    const picture = { color: 2, iconName: null, iconShown: false, image: null };
    const [row] = noteMentionItems(t, [{ ...mention, projectName: "Thesis", projectPicture: picture }]);
    expect(row!.project).toEqual({ name: "Thesis", color: 2, image: undefined, icon: undefined });
    expect(noteMentionItems(t, [mention])[0]!.project).toBeNull();
  });
});

describe("vault notifications", () => {
  const lateChange = (rowKey: string, changedAtMs: number | null = null) =>
    ({
      removalRevision: 4,
      device: { deviceId: "old-phone", deviceLabel: "Old phone" },
      table: "notes_pages",
      rowKey,
      changedAtMs,
    }) as SyncLateChange;
  const quiet = { kitPending: false, contests: [], lateChanges: [], lateTotal: 0 };

  it("gives every standing condition a second line", () => {
    const rows = [
      ...authorityItems(t, { ...quiet, kitPending: true, contests: [{ rootHash: "root" }] }),
      ...appUpdateItems(t, "1.2.0"),
    ];
    expect(rows.map(({ detail }) => detail)).toEqual([
      "You need it to restore this vault",
      "Device changes wait until it's settled",
      "Version 1.2.0",
    ]);
    expect(rows.every(({ atMs, person }) => atMs === null && person === null)).toBe(true);
  });

  it("has nothing to say about a healthy vault", () => {
    expect(authorityItems(t, quiet)).toEqual([]);
    expect(backupItems(t, null)).toEqual([]);
    expect(appUpdateItems(t, null)).toEqual([]);
    expect(conflictItems(t, [])).toEqual([]);
  });

  it("joins late changes in one row that only a new change makes unread", () => {
    const state = { ...quiet, lateChanges: [lateChange("a", 10), lateChange("b", 20)], lateTotal: 2 };
    const [row] = authorityItems(t, state);
    expect(row!.title).toBe("2 late changes to review");
    expect(row!.atMs).toBe(20);
    expect(plain(row!.detail)).toBe("Made by Old phone after it was removed");
    expect(plain(authorityItems(t, { ...state, lateTotal: 3 })[0]!.detail)).toBe("Made by removed devices");
    const read = new Set(row!.keys);
    const [fewer] = authorityItems(t, { ...quiet, lateChanges: [lateChange("a")], lateTotal: 1 });
    const [more] = authorityItems(t, { ...quiet, lateChanges: [lateChange("a"), lateChange("c")], lateTotal: 2 });
    expect(isUnread(fewer!, read)).toBe(false);
    expect(isUnread(more!, read)).toBe(true);
  });

  it("bounds the key of a late change, whose row key another device chose", () => {
    const [row] = authorityItems(t, { ...quiet, lateChanges: [lateChange("x".repeat(500))], lateTotal: 1 });
    expect(row!.keys[0]).toHaveLength(MAX_NOTIFICATION_KEY_LENGTH);
  });

  it("repeats a backup failure only when the reason changes, and an update only for another version", () => {
    const at = "2026-06-15T10:00:00Z";
    const [first] = backupItems(t, { kind: "failed", at });
    const [later] = backupItems(t, { kind: "failed", at: "2026-06-16T10:00:00Z" });
    const [other] = backupItems(t, { kind: "folderUnavailable", at });
    expect(later!.keys).toEqual(first!.keys);
    expect(other!.keys).not.toEqual(first!.keys);
    expect(appUpdateItems(t, "1.1.0")[0]!.keys).not.toEqual(appUpdateItems(t, "1.2.0")[0]!.keys);
    expect(appUpdateItems(t, "1.2.0")[0]!.target).toEqual({ kind: "appUpdate" });
  });
});

describe("orderNotifications", () => {
  it("puts unread rows first, newest first, with rows that wait without a time leading", () => {
    const items = [item("old", 1), item("read", 9), item("new", 5), item("waiting", null), item("also waiting", null)];
    expect(orderNotifications(items, new Set(["read"])).map(({ key }) => key))
      .toEqual(["waiting", "also waiting", "new", "old", "read"]);
  });
});
