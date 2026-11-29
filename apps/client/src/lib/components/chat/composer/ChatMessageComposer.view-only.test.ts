// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { CollaborationCapability, ScopeAccess, ScopeRef } from "$lib/api/collaboration";
import type { ChatChannelRead } from "$lib/chat/contracts";
import { en } from "$lib/i18n/messages/en";
import { getChat } from "$lib/stores/chat.svelte";
import { setActiveVaultIdentity } from "$lib/vault/active-vault";

const collaboration = vi.hoisted(() => ({
  loadScopeAccess: vi.fn<(scope: ScopeRef) => Promise<ScopeAccess>>(),
}));

vi.mock(import("$lib/api/collaboration"), async (importOriginal) => ({
  ...(await importOriginal()),
  loadScopeAccess: (scope: ScopeRef) => collaboration.loadScopeAccess(scope),
  onCollaborationChanged: () => Promise.resolve(() => undefined),
}));

import ChatMessageComposer from "./ChatMessageComposer.svelte";

function access(sharing: ScopeAccess["sharing"], ownCapabilities: CollaborationCapability[]): ScopeAccess {
  return {
    sharing,
    ownCapabilities,
    isOwner: false,
    members: [],
    invitations: [],
    restricted: false,
    anchoredHere: false,
    isChild: false,
    childSpacesOpen: false,
    shareBlock: null,
    earlierShares: [],
  };
}

function channel(id: string): ChatChannelRead {
  const timestamp = "2026-08-05T12:00:00.000Z";
  return {
    id,
    conversationId: `conversation-${id}`,
    projectId: "project-1",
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
    lastActivityAt: timestamp,
    attentionState: null,
    revision: 1,
    archivedAt: null,
    createdAt: timestamp,
    updatedAt: timestamp,
  };
}

async function settle(): Promise<void> {
  for (let round = 0; round < 4; round += 1) {
    await Promise.resolve();
    await tick();
  }
}

describe("ChatMessageComposer for a viewer", () => {
  const chat = getChat();
  let target: HTMLDivElement | undefined;
  let component: ReturnType<typeof mount> | undefined;
  let vault = 0;

  beforeEach(() => {
    vault += 1;
    setActiveVaultIdentity(`vault-${vault}`);
    collaboration.loadScopeAccess.mockReset();
    vi.spyOn(chat, "listScheduledOrganizationalMessages").mockResolvedValue([]);
  });

  afterEach(async () => {
    if (component) await unmount(component);
    target?.remove();
    component = undefined;
    target = undefined;
    chat.selectedChannelId = null;
    chat.activeChannels = [];
    setActiveVaultIdentity(null);
    vi.restoreAllMocks();
  });

  async function mountFor(channelId: string, project: ScopeAccess): Promise<HTMLDivElement> {
    collaboration.loadScopeAccess.mockImplementation((scope) => Promise.resolve(
      scope.kind === "project" ? project : access("private", []),
    ));
    chat.activeChannels = [channel(channelId)];
    chat.selectedChannelId = channelId;
    const host = document.createElement("div");
    document.body.append(host);
    target = host;
    component = mount(ChatMessageComposer, { target: host, props: { destination: `channel:${channelId}`, placeholder: "Message" } });
    await settle();
    return host;
  }

  it("turns the composer read-only with one line for a person who can only view the project", async () => {
    const host = await mountFor("channel-view", access("shared", []));

    expect(collaboration.loadScopeAccess).toHaveBeenCalledWith({ kind: "chat_channel", rootKey: "channel-view" });
    expect(collaboration.loadScopeAccess).toHaveBeenCalledWith({ kind: "project", rootKey: "project-1" });
    expect(host.querySelector("[data-chat-composer]")?.getAttribute("contenteditable")).toBe("false");
    expect(host.querySelector<HTMLButtonElement>(".send-button")?.disabled).toBe(true);
    expect(host.querySelector<HTMLButtonElement>(`button[aria-label="${en.chat.composer.attachImages}"]`)?.disabled).toBe(true);
    expect(host.querySelector<HTMLButtonElement>(`button[aria-label="${en.chat.organization.scheduleMessage}"]`)?.disabled).toBe(true);
    expect(host.textContent).toContain(en.chat.composer.viewOnly);
  });

  it("keeps the composer editable for a person who may comment", async () => {
    const host = await mountFor("channel-comment", access("shared", ["comment"]));

    expect(host.querySelector("[data-chat-composer]")?.getAttribute("contenteditable")).toBe("true");
    expect(host.querySelector<HTMLButtonElement>(`button[aria-label="${en.chat.composer.attachImages}"]`)?.disabled).toBe(false);
    expect(host.textContent).not.toContain(en.chat.composer.viewOnly);
  });
});
