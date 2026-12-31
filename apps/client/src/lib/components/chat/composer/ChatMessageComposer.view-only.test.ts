// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { CollaborationCapability, ScopeAccess, ScopeRef } from "$lib/api/collaboration";
import type { ChatChannelRead, ChatScheduledMessageRead } from "$lib/chat/contracts";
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
    invitationsReady: true,
    shareBlock: null,
    privateBlock: null,
    channelPrivacy: null,
    earlierShares: [],
    channelFrozen: false,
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

function scheduledMessage(channelId: string): ChatScheduledMessageRead {
  return {
    id: "scheduled-1",
    channelId,
    directConversationId: null,
    replyThreadId: null,
    normalizedMarkdown: "Ship the notes",
    richContent: { schemaVersion: 1, value: {} },
    attachmentIds: [],
    references: [],
    alsoSendToChannel: false,
    state: "scheduled",
    scheduledFor: "2026-12-01T15:30:00.000Z",
    lastError: null,
    createdAt: "2026-11-14T10:00:00.000Z",
    recurrence: null,
  };
}

/** Drops plain text on an element the way a drag from another application does. */
function dropText(element: Element, text: string): void {
  const event = new Event("drop", { bubbles: true, cancelable: true });
  Object.defineProperty(event, "dataTransfer", { value: { files: [], getData: (type: string) => (type === "text/plain" ? text : "") } });
  element.dispatchEvent(event);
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

  function mountComposer(channelId: string, threadComposer = false): HTMLDivElement {
    chat.activeChannels = [channel(channelId)];
    chat.selectedChannelId = channelId;
    const host = document.createElement("div");
    document.body.append(host);
    target = host;
    component = mount(ChatMessageComposer, { target: host, props: { destination: `channel:${channelId}`, placeholder: "Message", threadComposer } });
    return host;
  }

  async function mountFor(channelId: string, project: ScopeAccess, threadComposer = false): Promise<HTMLDivElement> {
    collaboration.loadScopeAccess.mockImplementation((scope) => Promise.resolve(
      scope.kind === "project" ? project : access("private", []),
    ));
    const host = mountComposer(channelId, threadComposer);
    await settle();
    return host;
  }

  function button(host: HTMLElement, label: string): HTMLButtonElement | null {
    return host.querySelector<HTMLButtonElement>(`button[aria-label="${label}"]`);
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

  it("locks the emoji picker and the reply sharing toggle for a viewer of a thread", async () => {
    const host = await mountFor("channel-thread", access("shared", []), true);

    expect(button(host, en.chat.composer.insertEmoji)?.disabled).toBe(true);
    expect(button(host, en.chat.organization.shareReplyToChannel("general"))?.disabled).toBe(true);
  });

  it("keeps the emoji picker and the reply sharing toggle for a person who may comment in a thread", async () => {
    const host = await mountFor("channel-thread-comment", access("shared", ["comment"]), true);

    expect(button(host, en.chat.composer.insertEmoji)?.disabled).toBe(false);
    expect(button(host, en.chat.organization.shareReplyToChannel("general"))?.disabled).toBe(false);
  });

  it("takes no dropped text while read-only and shows the lock line without a separate error", async () => {
    const host = await mountFor("channel-drop", access("shared", []));
    const container = host.querySelector("[data-chat-composer-container]");
    expect(container).not.toBeNull();

    dropText(container as Element, "dropped words");
    await settle();

    expect(host.querySelector("[data-chat-composer]")?.textContent).not.toContain("dropped words");
    expect(host.querySelectorAll('[role="alert"]')).toHaveLength(0);
    expect(host.textContent).toContain(en.chat.composer.viewOnly);
  });

  it("takes dropped text for a person who may comment", async () => {
    const host = await mountFor("channel-drop-comment", access("shared", ["comment"]));

    dropText(host.querySelector("[data-chat-composer-container]") as Element, "dropped words");
    await settle();

    expect(host.querySelector("[data-chat-composer]")?.textContent).toContain("dropped words");
  });

  it("hides send now for a scheduled message while read-only", async () => {
    vi.spyOn(chat, "listScheduledOrganizationalMessages").mockResolvedValue([scheduledMessage("channel-scheduled")]);
    const host = await mountFor("channel-scheduled", access("shared", []));

    const view = [...host.querySelectorAll<HTMLButtonElement>(".scheduled-summary button")].find((candidate) => candidate.textContent === en.chat.organization.viewScheduledMessages(1));
    expect(view).toBeDefined();
    view?.click();
    await vi.waitFor(() => expect(host.querySelector('[data-message-action="cancel"]')).not.toBeNull());

    expect(host.querySelector('[data-message-action="send-now"]')).toBeNull();
    expect(host.querySelector('[data-message-action="edit"]')).toBeNull();
  });

  it("switches from editable to read-only once the access reads resolve", async () => {
    let resolveProject: (value: ScopeAccess) => void = () => undefined;
    collaboration.loadScopeAccess.mockImplementation((scope) => (scope.kind === "project"
      ? new Promise<ScopeAccess>((resolve) => { resolveProject = resolve; })
      : Promise.resolve(access("private", []))));
    const host = mountComposer("channel-switch");
    await settle();

    expect(host.querySelector("[data-chat-composer]")?.getAttribute("contenteditable")).toBe("true");
    expect(host.textContent).not.toContain(en.chat.composer.viewOnly);

    resolveProject(access("shared", []));
    await settle();

    expect(host.querySelector("[data-chat-composer]")?.getAttribute("contenteditable")).toBe("false");
    expect(button(host, en.chat.composer.insertEmoji)?.disabled).toBe(true);
    expect(host.textContent).toContain(en.chat.composer.viewOnly);
  });
});
