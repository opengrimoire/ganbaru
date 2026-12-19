// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { PrivateConversations, PrivateSettled, PrivateStartAnswer, ScopeMember } from "$lib/api/collaboration";
import * as contactsApi from "$lib/api/contacts";
import type { PrivateSetupReport } from "$lib/chat/private-conversations";
import type { ChatDirectConversationTarget } from "$lib/stores/chat.svelte";
import { getPrivateConversations } from "$lib/stores/private-conversations.svelte";
import ChatNewDirectPicker from "./ChatNewDirectPicker.svelte";

const api = vi.hoisted(() => ({
  listPrivateConversations: vi.fn<(projectId: string) => Promise<PrivateConversations>>(),
  openDirectConversation: vi.fn<(projectId: string, personKey: string) => Promise<PrivateSettled>>(),
  startDirectConversation: vi.fn<(projectId: string, personKey: string) => Promise<PrivateStartAnswer>>(),
}));
vi.mock("$lib/api/collaboration", async (importOriginal) => ({
  ...(await importOriginal<typeof import("$lib/api/collaboration")>()),
  listPrivateConversations: api.listPrivateConversations,
  openDirectConversation: api.openDirectConversation,
  startDirectConversation: api.startDirectConversation,
  onCollaborationChanged: () => Promise.resolve(() => undefined),
}));
vi.mock("$lib/api/sync", () => ({ listenSyncApplied: () => Promise.resolve(() => undefined) }));

/** An active project member who is not the reader. */
function member(personKey: string, name: string, isSelf = false): ScopeMember {
  return {
    personKey,
    personId: `person:${personKey}`,
    name,
    hue: 0,
    nameSource: "member",
    status: "active",
    source: "direct",
    parentTitle: null,
    level: "can_comment",
    capabilities: ["comment"],
    accessEndsAt: null,
    isSelf,
    channelAdmin: false,
    foundedPrivateChannels: 0,
  };
}

vi.mock("$lib/stores/project-people.svelte", () => ({
  getProjectPeople: () => ({
    read: () => ({ phase: "loaded", access: { members: [member("me", "Me", true), member("carol", "Carol"), member("dan", "Dan")] } }),
    ensure: () => undefined,
    reload: () => undefined,
  }),
}));

const view: PrivateConversations = { projectShared: true, block: null, route: "here", starts: [], conversations: [] };

describe("ChatNewDirectPicker", () => {
  let anchor: HTMLButtonElement;
  let component: ReturnType<typeof mount> | undefined;
  const onOpened = vi.fn<(target: ChatDirectConversationTarget, report: PrivateSetupReport | null) => void>();
  const onClose = vi.fn<() => void>();

  beforeEach(() => {
    api.listPrivateConversations.mockReset().mockResolvedValue(view);
    api.openDirectConversation.mockReset();
    api.startDirectConversation.mockReset();
    vi.spyOn(contactsApi, "listContacts").mockResolvedValue({ identity: null, contacts: [], requests: [] });
    onOpened.mockReset();
    onClose.mockReset();
    anchor = document.createElement("button");
    document.body.append(anchor);
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = undefined;
    anchor.remove();
    vi.restoreAllMocks();
  });

  async function settle(): Promise<void> {
    await tick();
    await Promise.resolve();
    flushSync();
  }

  async function mountPicker(): Promise<void> {
    getPrivateConversations().reload("project:alpha");
    component = mount(ChatNewDirectPicker, { target: document.body, props: { projectId: "project:alpha", anchor, onOpened, onClose } });
    await vi.waitFor(() => expect(document.querySelector('[data-picker-person="carol"]')).not.toBeNull());
  }

  function row(personKey: string): HTMLButtonElement {
    const button = document.querySelector<HTMLButtonElement>(`button[data-picker-person="${personKey}"]`);
    if (!button) throw new Error(`The picker lists ${personKey} as a button`);
    return button;
  }

  it("lists every other project member as a single-choice row, without checkboxes", async () => {
    await mountPicker();
    expect([...document.querySelectorAll("[data-picker-person]")].map((entry) => entry.getAttribute("data-picker-person"))).toEqual(["carol", "dan"]);
    expect(document.querySelector('[data-picker-person] input[type="checkbox"]')).toBeNull();
  });

  it("opens the conversation a pick creates or finds, with who its setup left out", async () => {
    const settled: PrivateSettled = { conversationId: "conversation:carol", state: "active", notAdded: [], stopped: null };
    api.openDirectConversation.mockResolvedValue(settled);
    await mountPicker();
    row("carol").click();
    await settle();

    expect(api.openDirectConversation).toHaveBeenCalledWith("project:alpha", "carol");
    expect(onOpened).toHaveBeenCalledWith({
      conversationId: "conversation:carol",
      projectId: "project:alpha",
      title: "Carol",
      standing: { state: "active", partnerAdmitted: true, canFinish: false, partnerLeft: false, partnerKey: "carol" },
    }, settled);
  });

  it("marks the row while its start runs, ignores other picks, and shows a failure in place with a retry", async () => {
    let fail: (error: unknown) => void = () => undefined;
    api.openDirectConversation.mockReturnValueOnce(new Promise<PrivateSettled>((_resolve, reject) => { fail = reject; }));
    await mountPicker();
    row("carol").click();
    await settle();
    expect(row("carol").getAttribute("aria-busy")).toBe("true");
    row("dan").click();
    await settle();
    expect(api.openDirectConversation).toHaveBeenCalledTimes(1);

    fail({ code: "network", message: "offline" });
    await vi.waitFor(() => expect(document.querySelector('button[aria-label="Try again"]')).not.toBeNull());
    expect(row("carol").getAttribute("aria-busy")).not.toBe("true");
    expect(onOpened).not.toHaveBeenCalled();

    api.openDirectConversation.mockResolvedValueOnce({ conversationId: "conversation:carol", state: "active", notAdded: [], stopped: null });
    document.querySelector<HTMLButtonElement>('button[aria-label="Try again"]')?.click();
    await vi.waitFor(() => expect(onOpened).toHaveBeenCalledTimes(1));
    expect(api.openDirectConversation).toHaveBeenLastCalledWith("project:alpha", "carol");
    expect(document.querySelector('button[aria-label="Try again"]')).toBeNull();
  });

  it("asks an enrolled computer to start the conversation where this device cannot found one, and closes without opening", async () => {
    api.listPrivateConversations.mockResolvedValue({ ...view, route: "enrolled_desktop" });
    api.startDirectConversation.mockResolvedValue({ kind: "starting", startId: "ab".repeat(16) });
    await mountPicker();
    row("carol").click();
    await settle();

    expect(api.startDirectConversation).toHaveBeenCalledWith("project:alpha", "carol");
    expect(api.openDirectConversation).not.toHaveBeenCalled();
    expect(onOpened).not.toHaveBeenCalled();
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
