// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as collaborationApi from "$lib/api/collaboration";
import * as contactsApi from "$lib/api/contacts";
import type { Contact, ContactsSnapshot } from "$lib/api/contacts";
import type { ChatChannelRead } from "$lib/chat/contracts";
import type { ChatPersonCardSubject } from "$lib/chat/timeline/person-card";
import { getChat } from "$lib/stores/chat.svelte";
import { getContacts } from "$lib/stores/contacts.svelte";
import ChatPersonIdentityButton from "./ChatPersonIdentityButton.svelte";

const ANA_KEY = "a".repeat(43);

const ana: ChatPersonCardSubject = {
  kind: "person",
  name: "Ana",
  publishedName: "Ana",
  fullName: null,
  personKey: ANA_KEY,
  hue: 210,
  standing: "member",
};

function channel(): ChatChannelRead {
  return {
    id: "channel:general",
    conversationId: "conversation:general",
    projectId: "project:atlas",
    name: "general",
    topic: "",
    isDefault: true,
    memberships: [],
    messageCount: 0,
    unreadCount: 0,
    unreadReplyCount: 0,
    unseenFailure: false,
    audience: "project",
    latestPreview: null,
    lastActivityAt: "2026-12-01T10:00:00.000Z",
    attentionState: null,
    revision: 1,
    archivedAt: null,
    createdAt: "2026-12-01T10:00:00.000Z",
    updatedAt: "2026-12-01T10:00:00.000Z",
  };
}

function blockedAna(): Contact {
  return {
    id: `contact-${ANA_KEY}`,
    publicKey: ANA_KEY,
    displayName: "Ana",
    fullName: null,
    color: 18,
    state: "blocked",
    inviteTrust: "not_allowed",
    inviteTrustExpiresAt: null,
    messageTrust: "not_allowed",
    messageTrustExpiresAt: null,
    acceptedAt: null,
    blockedAt: "2026-12-01T10:00:00Z",
    revision: 2,
    createdAt: "2026-12-01T10:00:00Z",
    updatedAt: "2026-12-01T10:00:00Z",
  };
}

function snapshot(contacts: Contact[]): ContactsSnapshot {
  return { identity: null, contacts, requests: [] };
}

describe("ChatPersonIdentityButton", () => {
  let target: HTMLDivElement | undefined;
  let component: ReturnType<typeof mount> | undefined;
  const chat = getChat();
  const contacts = getContacts();
  const originalActiveChannels = chat.activeChannels;
  const originalSelectedChannelId = chat.selectedChannelId;

  beforeEach(() => {
    vi.stubGlobal("ResizeObserver", class {
      observe(): void {}
      disconnect(): void {}
    });
    chat.activeChannels = [channel()];
    chat.selectedChannelId = "channel:general";
    vi.spyOn(collaborationApi, "listPrivateConversations")
      .mockResolvedValue({ projectShared: true, block: null, route: "here", starts: [], conversations: [] });
  });

  afterEach(async () => {
    if (component) await unmount(component);
    target?.remove();
    document.body.innerHTML = "";
    component = undefined;
    target = undefined;
    chat.activeChannels = originalActiveChannels;
    chat.selectedChannelId = originalSelectedChannelId;
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  async function openCard(): Promise<HTMLElement> {
    target = document.createElement("div");
    document.body.append(target);
    component = mount(ChatPersonIdentityButton, { target, props: { subject: ana, presentation: "name" } });
    target.querySelector<HTMLButtonElement>(".identity-trigger")?.click();
    await vi.waitFor(() => expect(document.body.querySelector(".identity-card footer")).not.toBeNull());
    const card = document.body.querySelector<HTMLElement>(".identity-card");
    if (!card) throw new Error("the card did not open");
    return card;
  }

  function footerLabels(card: HTMLElement): string[] {
    return [...card.querySelectorAll("footer button")].map((button) => button.textContent?.trim() ?? "");
  }

  it("offers to add, message, and block a member, and blocks after confirming", async () => {
    vi.spyOn(contactsApi, "listContacts").mockResolvedValue(snapshot([]));
    const block = vi.spyOn(contactsApi, "blockPerson").mockResolvedValue(snapshot([blockedAna()]));
    await contacts.refresh();

    const card = await openCard();
    await vi.waitFor(() => expect(footerLabels(card)).toEqual(["Add contact", "Message", "Block"]));
    [...card.querySelectorAll<HTMLButtonElement>("footer button")].find((button) => button.textContent?.includes("Block"))?.click();
    await tick();
    const confirm = [...document.body.querySelectorAll<HTMLButtonElement>("button")]
      .filter((button) => button.textContent?.trim().startsWith("Block"))
      .at(-1);
    expect(document.body.textContent).toContain("is not told");
    confirm?.click();
    flushSync();
    await vi.waitFor(() => expect(block).toHaveBeenCalledWith(ANA_KEY));
    await vi.waitFor(() => expect(contacts.blocked.map((contact) => contact.publicKey)).toEqual([ANA_KEY]));
  });

  it("offers only to unblock a blocked person", async () => {
    vi.spyOn(contactsApi, "listContacts").mockResolvedValue(snapshot([blockedAna()]));
    const unblock = vi.spyOn(contactsApi, "unblockPerson").mockResolvedValue(snapshot([]));
    await contacts.refresh();

    const card = await openCard();
    await tick();
    expect(footerLabels(card)).toEqual(["Unblock"]);
    card.querySelector<HTMLButtonElement>("footer button")?.click();
    await vi.waitFor(() => expect(unblock).toHaveBeenCalledWith({ id: `contact-${ANA_KEY}`, expectedRevision: 2 }));
  });
});
