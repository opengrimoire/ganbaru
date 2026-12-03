// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { PrivateConversations, PrivateSettled, PrivateStartAnswer, ScopeMember } from "$lib/api/collaboration";
import * as contactsApi from "$lib/api/contacts";
import type { Contact } from "$lib/api/contacts";
import type { ChatDirectConversationTarget } from "$lib/stores/chat.svelte";
import { getContacts } from "$lib/stores/contacts.svelte";
import type { PrivateSetupReport } from "$lib/chat/private-conversations";
import { getPrivateConversations } from "$lib/stores/private-conversations.svelte";
import ChatPrivateConversationsSectionHarness from "./ChatPrivateConversationsSectionHarness.test.svelte";

const api = vi.hoisted(() => ({
  listPrivateConversations: vi.fn<(projectId: string) => Promise<PrivateConversations>>(),
  openDirectConversation: vi.fn<(projectId: string, personKey: string) => Promise<PrivateSettled>>(),
  discardPrivateConversation: vi.fn<(projectId: string, conversationId: string) => Promise<void>>(),
  startDirectConversation: vi.fn<(projectId: string, personKey: string) => Promise<PrivateStartAnswer>>(),
  retryPrivateStart: vi.fn<(projectId: string, startId: string) => Promise<PrivateStartAnswer>>(),
  discardPrivateStart: vi.fn<(projectId: string, startId: string) => Promise<void>>(),
}));
vi.mock("$lib/api/collaboration", async (importOriginal) => ({
  ...(await importOriginal<typeof import("$lib/api/collaboration")>()),
  listPrivateConversations: api.listPrivateConversations,
  openDirectConversation: api.openDirectConversation,
  discardPrivateConversation: api.discardPrivateConversation,
  startDirectConversation: api.startDirectConversation,
  retryPrivateStart: api.retryPrivateStart,
  discardPrivateStart: api.discardPrivateStart,
  onCollaborationChanged: () => Promise.resolve(() => undefined),
}));
vi.mock("$lib/api/sync", () => ({ listenSyncApplied: () => Promise.resolve(() => undefined) }));

const carol: ScopeMember = {
  personKey: "carol",
  personId: "person:carol",
  name: "Carol",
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
};
vi.mock("$lib/stores/project-people.svelte", () => ({
  getProjectPeople: () => ({
    read: () => ({ phase: "loaded", access: { members: [carol] } }),
    ensure: () => undefined,
    reload: () => undefined,
  }),
}));

const view: PrivateConversations = {
  projectShared: true,
  block: null,
  route: "here",
  starts: [],
  conversations: [{
    kind: "direct",
    conversationId: "conversation:bob",
    channelId: null,
    name: null,
    state: "active",
    createdBySelf: true,
    people: [{ personKey: "bob", name: "Bob", admitted: true }],
    unreadCount: 0,
    partnerLeft: false,
  }],
};

describe("ChatPrivateConversationsSection", () => {
  let target: HTMLDivElement;
  let component: ReturnType<typeof mount> | undefined;
  const onOpenDirect = vi.fn<(target: ChatDirectConversationTarget) => void>();

  beforeEach(() => {
    api.listPrivateConversations.mockReset().mockResolvedValue(view);
    api.openDirectConversation.mockReset();
    api.startDirectConversation.mockReset();
    api.retryPrivateStart.mockReset();
    api.discardPrivateStart.mockReset();
    onOpenDirect.mockReset();
    target = document.createElement("div");
    document.body.append(target);
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = undefined;
    target.remove();
  });

  async function settle(): Promise<void> {
    await tick();
    await Promise.resolve();
    flushSync();
  }

  async function mountSection(options: {
    part?: "channels" | "direct";
    selectedDirectConversationId?: string | null;
    pickerOpen?: boolean;
    setupReport?: PrivateSetupReport;
    onSetupReportUsed?: () => void;
  } = {}): Promise<void> {
    if (component) await unmount(component);
    getPrivateConversations().reload("project:alpha");
    component = mount(ChatPrivateConversationsSectionHarness, {
      target,
      props: {
        part: options.part ?? "direct",
        projectId: "project:alpha",
        selectedChannelId: null,
        selectedDirectConversationId: options.selectedDirectConversationId ?? null,
        pickerOpen: options.pickerOpen ?? false,
        setupReport: options.setupReport ?? null,
        onSetupReportUsed: options.onSetupReportUsed,
        onOpenChannel: () => undefined,
        onOpenDirect,
        onDiscarded: () => undefined,
      },
    });
    await settle();
  }

  function pickCarol(): void {
    const person = [...target.querySelectorAll<HTMLButtonElement>(".private-picker .menu-item")].find((button) => button.textContent?.includes("Carol"));
    if (!person) throw new Error("The picker lists Carol");
    person.click();
  }

  it("opens a direct conversation from its row and marks the one the timeline shows", async () => {
    await mountSection({ selectedDirectConversationId: "conversation:bob" });
    const row = target.querySelector<HTMLButtonElement>('[data-private-conversation-id="conversation:bob"] button.test-row');
    if (!row) throw new Error("The direct conversation row is a button");
    expect(row.getAttribute("aria-current")).toBe("page");

    row.click();
    expect(onOpenDirect).toHaveBeenCalledWith({
      conversationId: "conversation:bob",
      projectId: "project:alpha",
      title: "Bob",
      standing: { state: "active", partnerAdmitted: true, canFinish: false, partnerKey: "bob", partnerLeft: false },
    });
  });

  it("lists direct conversations only under direct messages and private channels only among the channels", async () => {
    api.listPrivateConversations.mockResolvedValue({
      ...view,
      conversations: [...view.conversations, {
        kind: "channel",
        conversationId: "conversation:design",
        channelId: "channel:design",
        name: "design",
        state: "active",
        createdBySelf: true,
        people: [],
        unreadCount: 0,
        partnerLeft: false,
      }],
    });
    await mountSection({ part: "direct" });
    expect(target.querySelector('[data-private-conversation-id="conversation:bob"]')).not.toBeNull();
    expect(target.querySelector('[data-private-conversation-id="conversation:design"]')).toBeNull();

    await mountSection({ part: "channels" });
    expect(target.querySelector('[data-private-conversation-id="conversation:bob"]')).toBeNull();
    expect(target.querySelector('[data-private-conversation-id="conversation:design"]')).not.toBeNull();
  });

  it("counts unread messages on a direct conversation the timeline does not show", async () => {
    api.listPrivateConversations.mockResolvedValue({
      ...view,
      conversations: view.conversations.map((conversation) => ({ ...conversation, unreadCount: 3 })),
    });
    await mountSection();
    expect(target.querySelector("[data-direct-unread]")?.textContent?.trim()).toBe("3");

    await mountSection({ selectedDirectConversationId: "conversation:bob" });
    expect(target.querySelector("[data-direct-unread]")).toBeNull();
  });

  it("offers blocking the other person from a direct conversation's actions and confirms first", async () => {
    await mountSection();
    const block = target.querySelector<HTMLButtonElement>('[data-private-conversation-id="conversation:bob"] [data-action="block"]');
    if (!block) throw new Error("The row offers Block");
    block.click();
    flushSync();
    expect(document.body.textContent).toContain("Block person");
    expect(document.body.textContent).toContain("is not told");
  });

  it("keeps a direct conversation with a blocked person listed and openable, marked blocked with Unblock offered", async () => {
    const bob: Contact = {
      id: "contact-bob",
      publicKey: "bob",
      displayName: "Bob",
      fullName: null,
      color: 4,
      state: "blocked",
      inviteTrust: "not_allowed",
      inviteTrustExpiresAt: null,
      messageTrust: "not_allowed",
      messageTrustExpiresAt: null,
      acceptedAt: null,
      blockedAt: "2026-12-01T10:00:00Z",
      revision: 1,
      createdAt: "2026-12-01T10:00:00Z",
      updatedAt: "2026-12-01T10:00:00Z",
    };
    const listContacts = vi.spyOn(contactsApi, "listContacts").mockResolvedValue({ identity: null, contacts: [bob], requests: [] });
    try {
      await getContacts().refresh();
      api.listPrivateConversations.mockResolvedValue({
        ...view,
        conversations: view.conversations.map((conversation) => ({ ...conversation, unreadCount: 3 })),
      });
      await mountSection();
      const item = target.querySelector('[data-private-conversation-id="conversation:bob"]');
      expect(item?.querySelector("[data-direct-blocked]")).not.toBeNull();
      expect(item?.querySelector("[data-direct-unread]")).toBeNull();
      expect(item?.querySelector('[data-action="unblock"]')).not.toBeNull();
      expect(item?.querySelector('[data-action="block"]')).toBeNull();

      item?.querySelector<HTMLButtonElement>("button.test-row")?.click();
      expect(onOpenDirect).toHaveBeenCalledWith(expect.objectContaining({ conversationId: "conversation:bob", standing: expect.objectContaining({ partnerKey: "bob" }) }));
    } finally {
      listContacts.mockResolvedValue({ identity: null, contacts: [], requests: [] });
      await getContacts().refresh();
      listContacts.mockRestore();
    }
  });

  it("opens the conversation that messaging a project member creates or finds", async () => {
    api.openDirectConversation.mockResolvedValue({ conversationId: "conversation:carol", state: "active", notAdded: [], stopped: null });
    await mountSection({ pickerOpen: true });
    pickCarol();
    await settle();

    expect(api.openDirectConversation).toHaveBeenCalledWith("project:alpha", "carol");
    expect(onOpenDirect).toHaveBeenCalledWith({
      conversationId: "conversation:carol",
      projectId: "project:alpha",
      title: "Carol",
      standing: { state: "active", partnerAdmitted: true, canFinish: false, partnerLeft: false, partnerKey: "carol" },
    });
    expect(target.querySelector(".private-picker")).toBeNull();
  });

  it("asks a linked computer to start the conversation where this phone cannot found one, and opens nothing yet", async () => {
    api.listPrivateConversations.mockResolvedValue({ ...view, route: "linked_desktop" });
    api.startDirectConversation.mockResolvedValue({ kind: "starting", startId: "ab".repeat(16) });
    await mountSection({ pickerOpen: true });
    pickCarol();
    await settle();

    expect(api.startDirectConversation).toHaveBeenCalledWith("project:alpha", "carol");
    expect(api.openDirectConversation).not.toHaveBeenCalled();
    expect(onOpenDirect).not.toHaveBeenCalled();
    expect(target.querySelector(".private-picker")).toBeNull();
  });

  it("shows each start with its kind: a waiting direct start under direct messages, a failed channel start among channels", async () => {
    const waitingId = "ab".repeat(16);
    const failedId = "cd".repeat(16);
    api.listPrivateConversations.mockResolvedValue({
      ...view,
      route: "linked_desktop",
      starts: [
        { startId: waitingId, kind: "direct", name: null, people: [{ personKey: "carol", name: "Carol", admitted: false }], founded: false, failure: null },
        { startId: failedId, kind: "channel", name: "design", people: [], founded: false, failure: "key_unavailable" },
      ],
    });
    api.retryPrivateStart.mockResolvedValue({ kind: "starting", startId: "ef".repeat(16) });
    api.discardPrivateStart.mockResolvedValue();

    await mountSection({ part: "direct" });
    const waiting = target.querySelector(`[data-private-start-id="${waitingId}"]`);
    expect(target.querySelector(`[data-private-start-id="${failedId}"]`)).toBeNull();
    expect(waiting?.textContent).toContain("Carol");
    expect(waiting?.textContent).toContain("Starting on your computer");
    expect(waiting?.querySelector('[aria-label^="Try again"]')).toBeNull();
    waiting?.querySelector<HTMLButtonElement>('[data-action="discard"]')?.click();
    await settle();
    expect(api.discardPrivateStart).toHaveBeenCalledWith("project:alpha", waitingId);

    await mountSection({ part: "channels" });
    const failed = target.querySelector(`[data-private-start-id="${failedId}"]`);
    expect(target.querySelector(`[data-private-start-id="${waitingId}"]`)).toBeNull();
    expect(failed?.parentElement?.querySelector('[role="alert"]')?.textContent).toBeTruthy();
    failed?.querySelector<HTMLButtonElement>('[aria-label^="Try again"]')?.click();
    await settle();
    expect(api.retryPrivateStart).toHaveBeenCalledWith("project:alpha", failedId);
  });

  it("shows a founded start as created with Retry to sync and Dismiss", async () => {
    const foundedId = "ef".repeat(16);
    api.listPrivateConversations.mockResolvedValue({
      ...view,
      route: "linked_desktop",
      starts: [{ startId: foundedId, kind: "channel", name: "design", people: [], founded: true, failure: null }],
    });
    api.retryPrivateStart.mockResolvedValue({ kind: "starting", startId: foundedId });
    api.discardPrivateStart.mockResolvedValue();
    await mountSection({ part: "channels" });

    const founded = target.querySelector(`[data-private-start-id="${foundedId}"]`);
    expect(founded?.textContent).toContain("Created on your computer, waiting to sync");
    expect(founded?.querySelector('[data-action="discard"]')).toBeNull();
    expect(founded?.parentElement?.querySelector('[role="alert"]')).toBeNull();

    founded?.querySelector<HTMLButtonElement>('[aria-label^="Try again"]')?.click();
    await settle();
    expect(api.retryPrivateStart).toHaveBeenCalledWith("project:alpha", foundedId);

    target.querySelector<HTMLButtonElement>(`[data-private-start-id="${foundedId}"] [data-action="dismiss"]`)?.click();
    await settle();
    expect(api.discardPrivateStart).toHaveBeenCalledWith("project:alpha", foundedId);
  });

  it("names who the setup left out and why, and takes the report once so a later mount never shows it again", async () => {
    api.listPrivateConversations.mockResolvedValue({
      ...view,
      conversations: [{
        kind: "channel",
        conversationId: "conversation:design",
        channelId: "channel:design",
        name: "design",
        state: "held",
        createdBySelf: true,
        people: [{ personKey: "bob", name: "Bob", admitted: false }],
        unreadCount: 0,
        partnerLeft: false,
      }],
    });
    const onSetupReportUsed = vi.fn<() => void>();
    await mountSection({
      part: "channels",
      setupReport: { conversationId: "conversation:design", notAdded: [{ personKey: "bob", reason: "held" }], stopped: "relay_unavailable" },
      onSetupReportUsed,
    });

    expect(onSetupReportUsed).toHaveBeenCalledTimes(1);
    const details = [...target.querySelectorAll(".private-detail")].map((detail) => detail.textContent ?? "");
    expect(details.some((detail) => detail.startsWith("Bob: "))).toBe(true);
    expect(target.textContent).toContain("Couldn't reach your sync server");
  });
});
