// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { CollaborationError, type PrivateConversations, type PrivateSettled, type ScopeAccess, type ScopeMember } from "$lib/api/collaboration";
import type { ChatChannelRead } from "$lib/chat/contracts";
import type { PrivateSetupReport } from "$lib/chat/private-conversations";
import { getPreferences } from "$lib/stores/preferences.svelte";
import ChatChannelSetupDialog from "./ChatChannelSetupDialog.svelte";

const chat = vi.hoisted(() => ({
  agents: [],
  agentsWithoutModel: new Set<string>(),
  settings: null,
  activeChannels: [] as ChatChannelRead[],
  createChannel: vi.fn<(request: { id: string; projectId: string; name: string; topic: string }) => Promise<ChatChannelRead>>(),
  channelAgentsChanged: vi.fn<(channelId: string) => Promise<void>>(),
}));
vi.mock("$lib/stores/chat.svelte", () => ({ useChat: () => chat }));
vi.mock("$lib/stores/projects.svelte", () => ({ useProjects: () => ({ selectedProjectId: "project:alpha" }) }));

const people = vi.hoisted(() => ({
  read: vi.fn<(projectId: string) => unknown>(),
  ensure: vi.fn<(projectId: string) => void>(),
  reload: vi.fn<(projectId: string) => Promise<boolean>>(),
}));
vi.mock("$lib/stores/project-people.svelte", () => ({ getProjectPeople: () => people }));

const loadScopeAccess = vi.hoisted(() => vi.fn<(scope: unknown) => Promise<ScopeAccess>>());
const makeChannelPrivate = vi.hoisted(() => vi.fn<(projectId: string, channelId: string, memberKeys: readonly string[]) => Promise<PrivateSettled>>());
const makeChannelOpen = vi.hoisted(() => vi.fn<(projectId: string, channelId: string) => Promise<boolean>>());
vi.mock("$lib/api/collaboration", async (importOriginal) => ({
  ...(await importOriginal<typeof import("$lib/api/collaboration")>()),
  loadScopeAccess,
  makeChannelPrivate,
  makeChannelOpen,
}));
const requestConfirmation = vi.hoisted(() => vi.fn<(request: { title: string; message: string }) => Promise<boolean>>());
vi.mock("$lib/components/ui/confirmation.svelte", async (importOriginal) => ({
  ...(await importOriginal<typeof import("$lib/components/ui/confirmation.svelte")>()),
  requestConfirmation,
}));
vi.mock("$lib/stores/invitations.svelte", () => ({
  getInvitations: () => ({ data: null, start: () => undefined }),
}));
vi.mock("$lib/stores/scope-codes.svelte", () => ({
  getScopeCodes: () => ({ state: { phase: "closed" }, codes: [], open: () => undefined, close: () => undefined, refresh: () => undefined }),
}));

const privateReads = vi.hoisted(() => ({
  read: vi.fn<(projectId: string) => unknown>(),
  ensure: vi.fn<(projectId: string) => void>(),
  reload: vi.fn<(projectId: string) => void>(),
}));
vi.mock("$lib/stores/private-conversations.svelte", async (importOriginal) => ({
  ...(await importOriginal<typeof import("$lib/stores/private-conversations.svelte")>()),
  getPrivateConversations: () => privateReads,
}));

const agentReads = vi.hoisted(() => ({
  readChatChannelAgentSettings: vi.fn<(channelId: string) => Promise<unknown>>(),
  listChatRememberedApprovals: vi.fn<(channelId: string) => Promise<unknown[]>>(),
}));
vi.mock("$lib/api/chat", async (importOriginal) => ({
  ...(await importOriginal<typeof import("$lib/api/chat")>()),
  ...agentReads,
}));

const timestamp = "2026-11-12T12:00:00.000Z";
const created: ChatChannelRead = {
  id: "channel:design",
  conversationId: "conversation:design",
  projectId: "project:alpha",
  name: "design",
  topic: "",
  isDefault: false,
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

function member(name: string, overrides: Partial<ScopeMember> = {}): ScopeMember {
  return {
    personKey: `key:${name}`,
    personId: `person:${name}`,
    name,
    hue: 0,
    nameSource: "member",
    status: "active",
    source: "direct",
    parentTitle: null,
    level: "can_edit",
    capabilities: ["comment", "edit_tasks", "edit_notes"],
    accessEndsAt: null,
    isSelf: false,
    channelAdmin: false,
    foundedPrivateChannels: 0,
    ...overrides,
  };
}

function loadedMembers(members: ScopeMember[]): unknown {
  return { phase: "loaded", scope: { kind: "project", rootKey: "project:alpha" }, access: { members } };
}

const privateAccess: ScopeAccess = {
  sharing: "private",
  ownCapabilities: [],
  isOwner: false,
  members: [],
  invitations: [],
  restricted: false,
  anchoredHere: true,
  isChild: false,
  childSpacesOpen: true,
  invitationsReady: true,
  shareBlock: null,
  privateBlock: null,
  channelPrivacy: null,
  earlierShares: [],
  channelFrozen: false,
};

const openView: PrivateConversations = { projectShared: true, block: null, route: "here", starts: [], conversations: [] };

describe("ChatChannelSetupDialog", () => {
  let target: HTMLDivElement | undefined;
  let component: ReturnType<typeof mount> | undefined;
  const preferences = getPreferences();
  const originalDisplayName = preferences.profileDisplayName;

  beforeEach(() => {
    vi.stubGlobal("__GANBARU_BUILD_PLATFORM__", "linux");
    chat.createChannel.mockReset();
    chat.activeChannels = [];
    chat.channelAgentsChanged.mockReset();
    people.read.mockReset().mockReturnValue(loadedMembers([]));
    people.ensure.mockReset();
    people.reload.mockReset().mockResolvedValue(true);
    loadScopeAccess.mockReset().mockResolvedValue(privateAccess);
    makeChannelPrivate.mockReset();
    makeChannelOpen.mockReset();
    requestConfirmation.mockReset().mockResolvedValue(true);
    privateReads.read.mockReset().mockReturnValue({ phase: "loaded", view: { ...openView, projectShared: false } });
    privateReads.ensure.mockReset();
    privateReads.reload.mockReset();
    agentReads.readChatChannelAgentSettings.mockReset().mockRejectedValue(new Error("unavailable"));
    agentReads.listChatRememberedApprovals.mockReset().mockResolvedValue([]);
  });

  afterEach(async () => {
    if (component) await unmount(component);
    vi.unstubAllGlobals();
    target?.remove();
    component = undefined;
    target = undefined;
    preferences.setProfileDisplayName(originalDisplayName);
  });

  async function settle(): Promise<void> {
    for (let index = 0; index < 4; index += 1) await tick();
    flushSync();
  }

  async function mountDialog(channel: ChatChannelRead | null = null, membersOnly = false): Promise<HTMLDivElement> {
    target = document.createElement("div");
    document.body.append(target);
    component = mount(ChatChannelSetupDialog, { target, props: { channel, membersOnly, sections: [], onSaved: () => undefined, onCancel: () => undefined } });
    await settle();
    return target;
  }

  function section(host: HTMLElement, heading: string): HTMLElement {
    const found = [...host.querySelectorAll<HTMLElement>("section")].find((entry) => entry.querySelector(".field-label")?.textContent === heading);
    if (!found) throw new Error(`The dialog has a ${heading} section`);
    return found;
  }

  function rowNames(list: ParentNode): string[] {
    return [...list.querySelectorAll(".member-name")].map((name) => name.textContent ?? "");
  }

  it("stays open while a save runs, so the save's report cannot close a dialog opened after it", async () => {
    let finishCreate: (channel: ChatChannelRead) => void = () => undefined;
    chat.createChannel.mockReturnValue(new Promise((resolve) => { finishCreate = resolve; }));
    const onSaved = vi.fn<(channel: ChatChannelRead, sectionId: string | null, setup: PrivateSetupReport | null) => void>();
    const onCancel = vi.fn<() => void>();
    target = document.createElement("div");
    document.body.append(target);
    component = mount(ChatChannelSetupDialog, { target, props: { sections: [], onSaved, onCancel } });
    await tick();

    const name = target.querySelector<HTMLInputElement>("input[aria-required]");
    if (!name) throw new Error("The dialog shows a name field");
    name.value = "design";
    name.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    target.querySelector<HTMLButtonElement>('button[type="submit"]')?.click();
    flushSync();
    expect(chat.createChannel).toHaveBeenCalledOnce();

    target.querySelector<HTMLButtonElement>(".chat-secondary-button")?.click();
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    target.querySelector<HTMLElement>(".fixed.inset-0")?.click();
    flushSync();
    expect(onCancel).not.toHaveBeenCalled();

    finishCreate(created);
    for (let index = 0; index < 4; index += 1) await tick();
    expect(onSaved).toHaveBeenCalledWith(created, null, null);

    target.querySelector<HTMLButtonElement>(".chat-secondary-button")?.click();
    expect(onCancel).toHaveBeenCalledOnce();
  });

  function typeName(host: HTMLElement, value: string): HTMLInputElement {
    const name = host.querySelector<HTMLInputElement>("input[aria-required]");
    if (!name) throw new Error("The dialog shows a name field");
    name.value = value;
    name.setSelectionRange(value.length, value.length);
    name.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    return name;
  }

  it("writes the name in lowercase with dashes for spaces as it is typed, and creates the channel under that name", async () => {
    chat.createChannel.mockResolvedValue(created);
    const host = await mountDialog();
    const name = typeName(host, "Test channel ");
    expect(name.value).toBe("test-channel-");

    host.querySelector<HTMLButtonElement>('button[type="submit"]')?.click();
    flushSync();
    expect(chat.createChannel).toHaveBeenCalledWith(expect.objectContaining({ name: "test-channel" }));
  });

  async function pressCreate(host: HTMLElement): Promise<void> {
    host.querySelector<HTMLButtonElement>('button[type="submit"]')?.click();
    await settle();
  }

  it("marks Name as required and shows an example name", async () => {
    const host = await mountDialog();
    const area = host.querySelector("[data-channel-name-area]");
    expect(area?.querySelector(".field-label")?.textContent).toBe("Name*");
    expect(host.querySelector<HTMLInputElement>("input[aria-required]")?.placeholder).toBe("e.g. weekly-planning");
  });

  it("flashes the Name area and focuses its field when Create is pressed without a name", async () => {
    const host = await mountDialog();
    expect(host.querySelector("[data-channel-name-area]")?.classList.contains("attention-flash")).toBe(false);
    typeName(host, " - ");

    await pressCreate(host);
    const area = host.querySelector("[data-channel-name-area]");
    expect(area?.classList.contains("attention-flash")).toBe(true);
    expect(document.activeElement).toBe(host.querySelector("input[aria-required]"));
    expect(chat.createChannel).not.toHaveBeenCalled();

    await pressCreate(host);
    expect(host.querySelector("[data-channel-name-area]")).not.toBe(area);
  });

  it("says a name another channel of the project holds is taken and flashes it instead of creating", async () => {
    chat.activeChannels = [created];
    const host = await mountDialog();
    const name = typeName(host, "Design");
    expect(host.querySelector('[role="alert"]')?.textContent).toBe("A channel with this name already exists");
    expect(name.getAttribute("aria-invalid")).toBe("true");

    await pressCreate(host);
    expect(host.querySelector("[data-channel-name-area]")?.classList.contains("attention-flash")).toBe(true);
    expect(chat.createChannel).not.toHaveBeenCalled();

    typeName(host, "Design review");
    expect(host.querySelector('[role="alert"]')).toBeNull();
  });

  it("gives People and Agents their own heading and add button, and opens the agent picker without a title or group rows and with New agent beside its buttons", async () => {
    const host = await mountDialog();
    expect(host.textContent).not.toContain("Members");
    expect(section(host, "People").querySelector("[data-add-people]")?.textContent).toContain("Add people");
    const addAgents = section(host, "Agents").querySelector<HTMLButtonElement>("[data-add-agents]");
    expect(addAgents?.textContent).toContain("Add agents");
    expect(section(host, "Agents").textContent).toContain("Agents can't read or answer in this channel");

    addAgents?.click();
    flushSync();
    const picker = document.querySelector<HTMLElement>('[role="dialog"][aria-label="Add agents"]');
    if (!picker) throw new Error("Add agents opens the agent picker");
    expect(picker.querySelector("h2")).toBeNull();
    expect(picker.querySelector(".picker-group-label")).toBeNull();
    expect(picker.querySelector("[data-picker-create]")?.textContent).toContain("New agent");
    expect(picker.querySelector("[data-picker-create]")?.parentElement?.textContent).toContain("Cancel");
  });

  it("keeps Add people visible but unavailable in a channel open to the whole project, and says why", async () => {
    const host = await mountDialog();
    const addPeople = host.querySelector<HTMLButtonElement>("[data-add-people]");
    expect(addPeople?.getAttribute("aria-disabled")).toBe("true");
    expect(addPeople?.dataset.appTooltip).toBe("Everyone in the project is in this channel");

    addPeople?.click();
    flushSync();
    expect(document.querySelector('[aria-label="Add people"][role="dialog"]')).toBeNull();
  });

  it("keeps Add people unavailable in an existing private channel, which keeps the people it started with", async () => {
    loadScopeAccess.mockResolvedValue({
      ...privateAccess,
      sharing: "shared",
      restricted: true,
      isChild: true,
      members: [member("Me", { isSelf: true, channelAdmin: true }), member("Bea")],
    });
    const host = await mountDialog({ ...created, audience: "private" });
    await vi.waitFor(() => expect(rowNames(section(host, "People"))).toHaveLength(2));
    const addPeople = host.querySelector<HTMLButtonElement>("[data-add-people]");
    expect(addPeople?.getAttribute("aria-disabled")).toBe("true");
    expect(addPeople?.dataset.appTooltip).toBe("A private channel keeps the people it started with");
    expect(rowNames(section(host, "People"))[1]).toBe("Bea");
    expect(host.querySelector("[data-leave-channel]")).not.toBeNull();
  });

  it("shows only the people and agents of a channel opened from its members button", async () => {
    const host = await mountDialog(created, true);
    await vi.waitFor(() => expect(host.querySelector("[data-add-people]")).not.toBeNull());
    expect(host.querySelector("#channel-dialog-title")?.textContent).toBe("#design");
    expect(host.querySelector("input")).toBeNull();
    expect(host.querySelector('button[type="submit"]')).toBeNull();
    expect(rowNames(section(host, "People"))).toEqual(["You"]);
    expect(section(host, "Agents").querySelector("[data-add-agents]")).not.toBeNull();
  });

  function isShown(host: HTMLElement): boolean {
    return !host.querySelector(".fixed.inset-0")?.classList.contains("opacity-0");
  }

  it("stays out of sight until the channel's access is read, then shows with every row in place", async () => {
    let answer: (access: ScopeAccess) => void = () => undefined;
    loadScopeAccess.mockReturnValue(new Promise((resolve) => { answer = resolve; }));
    const host = await mountDialog({ ...created, audience: "private" }, true);
    expect(isShown(host)).toBe(false);

    answer({ ...privateAccess, sharing: "shared", isChild: true, members: [member("Me", { isSelf: true, channelAdmin: true }), member("Bea")] });
    await vi.waitFor(() => expect(isShown(host)).toBe(true));
    expect(rowNames(section(host, "People"))).toHaveLength(2);
  });

  it("shows after a short wait when the access read does not answer", async () => {
    loadScopeAccess.mockReturnValue(new Promise(() => undefined));
    const host = await mountDialog(created, true);
    expect(isShown(host)).toBe(false);
    await vi.waitFor(() => expect(isShown(host)).toBe(true), { timeout: 2_000 });
    expect(section(host, "People")).toBeDefined();
  });

  it("shows a failed access read at once", async () => {
    loadScopeAccess.mockRejectedValue(new Error("offline"));
    const host = await mountDialog(created, true);
    expect(isShown(host)).toBe(true);
    expect(section(host, "People").querySelector('[aria-label="Try again"]')).not.toBeNull();
  });

  it("keeps the members on screen until the agent settings are read, and returns to them with Back", async () => {
    let fail: (error: Error) => void = () => undefined;
    agentReads.readChatChannelAgentSettings.mockReturnValue(new Promise((_, reject) => { fail = reject; }));
    const host = await mountDialog(created, true);
    const title = (): string | null | undefined => host.querySelector("#channel-dialog-title")?.textContent;
    host.querySelector<HTMLButtonElement>("[data-agent-settings]")?.click();
    await settle();
    expect(agentReads.readChatChannelAgentSettings).toHaveBeenCalledWith("channel:design");
    expect(title()).toBe("#design");

    fail(new Error("offline"));
    await vi.waitFor(() => expect(title()).toBe("Agent settings"));
    host.querySelector<HTMLButtonElement>('[aria-label="Back"]')?.click();
    flushSync();
    expect(title()).toBe("#design");
  });

  it("edits the name and topic of an existing channel next to its live people and agents", async () => {
    const host = await mountDialog(created);
    expect(host.querySelector<HTMLInputElement>("input[aria-required]")?.value).toBe("design");
    expect(host.querySelector('button[type="submit"]')?.textContent).toContain("Save");
    expect(section(host, "People")).toBeDefined();
    expect(host.querySelector("[data-agent-settings]")).not.toBeNull();
  });

  it("shows whether an existing channel is private, with the reason it can't change", async () => {
    privateReads.read.mockReturnValue({ phase: "loaded", view: openView });
    loadScopeAccess.mockResolvedValue({ ...privateAccess, channelPrivacy: { opened: false, block: "not_admin" } });
    const host = await mountDialog({ ...created, audience: "private" });
    const row = host.querySelector<HTMLElement>("[data-channel-private]");
    const toggle = row?.querySelector<HTMLButtonElement>('[role="switch"]');
    expect(toggle?.getAttribute("aria-checked")).toBe("true");
    expect(toggle?.disabled).toBe(true);
    expect(row?.textContent).toContain("Only an admin of this channel can open it to the project");
  });

  it("keeps #general open and says so", async () => {
    const host = await mountDialog({ ...created, isDefault: true });
    const row = host.querySelector<HTMLElement>("[data-channel-private]");
    expect(row?.querySelector('[role="switch"]')?.getAttribute("aria-checked")).toBe("false");
    expect(row?.textContent).toContain("Everyone in the project can always read this channel");
  });

  it("asks to share the project first in the channel of a project nobody shares", async () => {
    const host = await mountDialog(created);
    expect(host.querySelector("[data-channel-private]")?.textContent).toContain("Share the project first to talk privately in it");
  });

  it("keeps the switch of a shared project's channel off with the reason it can't be made private from here", async () => {
    privateReads.read.mockReturnValue({ phase: "loaded", view: openView });
    loadScopeAccess.mockResolvedValue({ ...privateAccess, privateBlock: "not_parent_owner" });
    const host = await mountDialog(created);
    await vi.waitFor(() => expect(host.querySelector("[data-channel-private]")?.textContent).toContain("Only the project owner can make this channel private"));
    expect(privateSwitch(host).disabled).toBe(true);
  });

  function privateSwitch(host: HTMLElement): HTMLButtonElement {
    const found = host.querySelector<HTMLButtonElement>('[data-channel-private] [role="switch"]');
    if (!found) throw new Error("The dialog shows the private switch");
    return found;
  }

  function dialogTitle(host: HTMLElement): string | null | undefined {
    return host.querySelector("#channel-dialog-title")?.textContent;
  }

  /** Opens the step that makes the `design` channel of a shared project private, with Ana and Bea in the project. */
  async function mountMakePrivate(reports: { onMadePrivate?: (setup: PrivateSetupReport) => void; onCancel?: () => void } = {}): Promise<HTMLElement> {
    privateReads.read.mockReturnValue({ phase: "loaded", view: openView });
    people.read.mockReturnValue(loadedMembers([member("Me", { isSelf: true, source: "owner", level: "owner" }), member("Bea"), member("Ana")]));
    target = document.createElement("div");
    document.body.append(target);
    component = mount(ChatChannelSetupDialog, { target, props: { channel: created, sections: [], onSaved: () => undefined, onCancel: () => undefined, ...reports } });
    const host = target;
    await vi.waitFor(() => expect(privateSwitch(host).disabled).toBe(false));
    typeName(host, "design-review");
    privateSwitch(host).click();
    await settle();
    expect(dialogTitle(host)).toBe("Make #design private");
    return host;
  }

  function step(host: HTMLElement): HTMLElement {
    const found = host.querySelector<HTMLElement>("[data-make-private-step]");
    if (!found) throw new Error("The dialog shows the step that makes the channel private");
    return found;
  }

  async function keepBea(host: HTMLElement): Promise<void> {
    step(host).querySelector<HTMLButtonElement>("[data-add-people]")?.click();
    flushSync();
    document.querySelector<HTMLElement>('[data-picker-person="key:Bea"] input')?.click();
    flushSync();
    [...document.querySelectorAll<HTMLButtonElement>("button")].find((button) => button.textContent?.trim() === "Add 1")?.click();
    await settle();
  }

  it("asks who stays before it makes a channel private, and changes nothing when the reader goes back", async () => {
    const host = await mountMakePrivate();
    expect(rowNames(step(host))).toEqual(["You"]);
    expect(step(host).textContent).toContain("their devices keep the messages they already received");
    expect(step(host).textContent).toContain("Nobody can be added while the channel is private");

    host.querySelector<HTMLButtonElement>('[aria-label="Back"]')?.click();
    flushSync();
    expect(dialogTitle(host)).not.toBe("Make #design private");
    expect(privateSwitch(host).getAttribute("aria-checked")).toBe("false");
    expect(host.querySelector<HTMLInputElement>("input[aria-required]")?.value).toBe("design-review");
    expect(makeChannelPrivate).not.toHaveBeenCalled();
  });

  it("makes the channel private with the people who stay, and stays open until the change ends", async () => {
    let finish: (settled: PrivateSettled) => void = () => undefined;
    makeChannelPrivate.mockReturnValue(new Promise((resolve) => { finish = resolve; }));
    chat.channelAgentsChanged.mockResolvedValue(undefined);
    const onMadePrivate = vi.fn<(setup: PrivateSetupReport) => void>();
    const onCancel = vi.fn<() => void>();
    const host = await mountMakePrivate({ onMadePrivate, onCancel });
    await keepBea(host);
    expect(rowNames(step(host))).toEqual(["You", "Bea"]);

    host.querySelector<HTMLButtonElement>("[data-make-private]")?.click();
    flushSync();
    expect(makeChannelPrivate).toHaveBeenCalledExactlyOnceWith("project:alpha", "channel:design", ["key:Bea"]);
    expect(chat.createChannel).not.toHaveBeenCalled();
    expect(host.querySelector<HTMLButtonElement>('[aria-label="Back"]')?.disabled).toBe(true);
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    flushSync();
    expect(onCancel).not.toHaveBeenCalled();
    expect(dialogTitle(host)).toBe("Make #design private");

    const notAdded: PrivateSettled["notAdded"] = [{ personKey: "key:Bea", reason: "founding" }];
    finish({ conversationId: created.conversationId, state: "pending", notAdded, stopped: null });
    await vi.waitFor(() => expect(onMadePrivate).toHaveBeenCalledExactlyOnceWith({ conversationId: created.conversationId, notAdded, stopped: null }));
    expect(chat.channelAgentsChanged).toHaveBeenCalledWith("channel:design");
    flushSync();
    expect(dialogTitle(host)).not.toBe("Make #design private");
  });

  it("keeps the step open with the reason when the channel can't be made private", async () => {
    makeChannelPrivate.mockRejectedValue(new CollaborationError("not_permitted", "refused"));
    const onMadePrivate = vi.fn<(setup: PrivateSetupReport) => void>();
    const host = await mountMakePrivate({ onMadePrivate });
    host.querySelector<HTMLButtonElement>("[data-make-private]")?.click();
    await vi.waitFor(() => expect(step(host).querySelector('[role="alert"]')).not.toBeNull());
    expect(dialogTitle(host)).toBe("Make #design private");
    expect(host.querySelector<HTMLButtonElement>("[data-make-private]")?.disabled).toBe(false);
    expect(onMadePrivate).not.toHaveBeenCalled();
  });

  const privateChannel: ChatChannelRead = { ...created, audience: "private" };
  const ownPrivateAccess: ScopeAccess = {
    ...privateAccess,
    sharing: "shared",
    isOwner: true,
    isChild: true,
    restricted: true,
    channelPrivacy: { opened: false, block: null },
  };

  async function mountPrivateChannel(): Promise<HTMLElement> {
    privateReads.read.mockReturnValue({ phase: "loaded", view: openView });
    loadScopeAccess.mockResolvedValue(ownPrivateAccess);
    const host = await mountDialog(privateChannel);
    await vi.waitFor(() => expect(privateSwitch(host).disabled).toBe(false));
    expect(privateSwitch(host).getAttribute("aria-checked")).toBe("true");
    return host;
  }

  it("opens a private channel only after the reader confirms that the project reads its whole history", async () => {
    const host = await mountPrivateChannel();
    requestConfirmation.mockResolvedValueOnce(false);
    privateSwitch(host).click();
    await settle();
    expect(requestConfirmation.mock.lastCall?.[0].message).toContain("including those sent while it was private");
    expect(makeChannelOpen).not.toHaveBeenCalled();
    expect(privateSwitch(host).getAttribute("aria-checked")).toBe("true");

    makeChannelOpen.mockResolvedValue(true);
    chat.channelAgentsChanged.mockResolvedValue(undefined);
    privateSwitch(host).click();
    await vi.waitFor(() => expect(chat.channelAgentsChanged).toHaveBeenCalledWith("channel:design"));
    expect(makeChannelOpen).toHaveBeenCalledExactlyOnceWith("project:alpha", "channel:design");
  });

  it("says that the channel opens later when the computer that keeps it is away", async () => {
    const host = await mountPrivateChannel();
    makeChannelOpen.mockResolvedValue(false);
    chat.channelAgentsChanged.mockResolvedValue(undefined);
    privateSwitch(host).click();
    await vi.waitFor(() => expect(host.querySelector("[data-channel-private]")?.textContent).toContain("Opens when the computer that keeps this channel next syncs"));
    expect(privateSwitch(host).getAttribute("aria-checked")).toBe("true");
    expect(privateSwitch(host).disabled).toBe(true);
  });

  it("keeps the channel private with the reason when it can't be opened", async () => {
    const host = await mountPrivateChannel();
    makeChannelOpen.mockRejectedValue(new CollaborationError("not_permitted", "refused"));
    privateSwitch(host).click();
    await vi.waitFor(() => expect(host.querySelector('[role="alert"]')).not.toBeNull());
    expect(privateSwitch(host).getAttribute("aria-checked")).toBe("true");
    expect(privateSwitch(host).disabled).toBe(false);
  });

  it("shows an opened channel as a project channel that its owner can make private again", async () => {
    privateReads.read.mockReturnValue({ phase: "loaded", view: openView });
    people.read.mockReturnValue(loadedMembers([member("Me", { isSelf: true, source: "owner", level: "owner" }), member("Bea")]));
    loadScopeAccess.mockResolvedValue({
      ...ownPrivateAccess,
      restricted: false,
      members: [member("Me", { isSelf: true, source: "owner", level: "owner" })],
      channelPrivacy: { opened: true, block: null },
    });
    const host = await mountDialog(created);
    await vi.waitFor(() => expect(privateSwitch(host).disabled).toBe(false));
    expect(privateSwitch(host).getAttribute("aria-checked")).toBe("false");
    expect(rowNames(section(host, "People"))).toHaveLength(2);
    expect(host.querySelector("[data-leave-channel]")).toBeNull();
    expect(host.querySelector("[data-stop-sharing]")).toBeNull();
    privateSwitch(host).click();
    await settle();
    expect(dialogTitle(host)).toBe("Make #design private");
  });

  it("leaves the private row out of the members view", async () => {
    const host = await mountDialog(created, true);
    expect(host.querySelector("[data-channel-private]")).toBeNull();
  });

  it("lists every active project member by tier and name, with the reader's own row marked as theirs", async () => {
    preferences.setProfileDisplayName("Zed");
    people.read.mockReturnValue(loadedMembers([
      member("Yara"),
      member("Olga", { source: "owner", level: "owner" }),
      member("Zed", { isSelf: true }),
      member("Ana"),
      member("Gone", { status: "removed" }),
    ]));
    const host = await mountDialog();
    expect(rowNames(section(host, "People"))).toEqual(["Olga", "Zed (You)", "Ana", "Yara"]);
  });

  it("shows only the reader in a project nobody else shares", async () => {
    const host = await mountDialog();
    expect(rowNames(section(host, "People"))).toEqual(["You"]);
  });

  it("shows a failed read of the project members with a retry in place", async () => {
    people.read.mockReturnValue({ phase: "failed", scope: { kind: "project", rootKey: "project:alpha" }, code: "io" });
    const host = await mountDialog();
    const retry = section(host, "People").querySelector<HTMLButtonElement>('button[aria-label="Try again"]');
    if (!retry) throw new Error("The failed read offers a retry");
    retry.click();
    expect(people.reload).toHaveBeenCalledWith("project:alpha");
  });

  it("summarizes a long People section and opens every person in a modal that Escape closes", async () => {
    people.read.mockReturnValue(loadedMembers(["Ana", "Bea", "Cy", "Dan", "Eve", "Flo"].map((name) => member(name))));
    const host = await mountDialog();
    const peopleSection = section(host, "People");
    expect(rowNames(peopleSection)).toEqual(["You", "Ana", "Bea", "Cy"]);
    const summary = peopleSection.querySelector("[data-member-summary]");
    expect(summary?.textContent?.replace(/\s+/g, " ").trim()).toBe("+3 Dan and 2 other members");

    summary?.querySelector("button")?.click();
    await settle();
    const fullList = document.querySelector<HTMLElement>("[data-member-full-list]");
    if (!fullList) throw new Error("The summary opens the full list");
    expect(rowNames(fullList)).toEqual(["You", "Ana", "Bea", "Cy", "Dan", "Eve", "Flo"]);

    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    flushSync();
    expect(document.querySelector("[data-member-full-list]")).toBeNull();
    expect(document.querySelector('[aria-labelledby="channel-dialog-title"]')).not.toBeNull();
  });

  it("closes the full list with its close button", async () => {
    people.read.mockReturnValue(loadedMembers(["Ana", "Bea", "Cy", "Dan", "Eve"].map((name) => member(name))));
    const host = await mountDialog();
    expect(section(host, "People").querySelector("[data-member-summary]")?.textContent).toContain("another member");
    section(host, "People").querySelector<HTMLButtonElement>("[data-member-summary] button")?.click();
    await settle();
    document.querySelector<HTMLButtonElement>('[data-member-full-list] button[aria-label="Close"]')?.click();
    flushSync();
    expect(document.querySelector("[data-member-full-list]")).toBeNull();
  });

  it("shows the private choice turned off with the dialog while the project's private conversations are still read", async () => {
    privateReads.read.mockReturnValue({ phase: "loading", token: 1, previous: null });
    const host = await mountDialog();

    const privateSwitch = host.querySelector<HTMLButtonElement>('[role="switch"]');
    expect(privateSwitch).not.toBeNull();
    expect(privateSwitch?.disabled).toBe(true);
    expect(privateReads.ensure).toHaveBeenCalledWith("project:alpha");
  });

  it("picks the people of a new private channel in the people picker, closes it on Add, and lists them with a remove button", async () => {
    privateReads.read.mockReturnValue({ phase: "loaded", view: openView });
    people.read.mockReturnValue(loadedMembers([member("Me", { isSelf: true }), member("Bea"), member("Ana")]));
    const host = await mountDialog();
    host.querySelector<HTMLButtonElement>('[role="switch"]')?.click();
    await settle();

    const addPeople = host.querySelector<HTMLButtonElement>("[data-add-people]");
    expect(addPeople?.getAttribute("aria-disabled")).toBeNull();
    addPeople?.click();
    flushSync();
    const picker = document.querySelector<HTMLElement>('[role="dialog"][aria-label="Add people"]');
    if (!picker) throw new Error("Add people opens the people picker");
    expect([...picker.querySelectorAll("[data-picker-person] span[dir=auto]")].map((name) => name.textContent)).toEqual(["Ana", "Bea"]);
    picker.querySelector<HTMLElement>('[data-picker-person="key:Bea"] input')?.click();
    flushSync();
    const confirm = [...picker.querySelectorAll<HTMLButtonElement>("button")].find((button) => button.textContent?.trim() === "Add 1");
    confirm?.focus();
    confirm?.click();
    await settle();
    expect(document.querySelector('[role="dialog"][aria-label="Add people"]')).toBeNull();
    expect(document.activeElement).toBe(addPeople);

    const peopleSection = section(host, "People");
    expect(rowNames(peopleSection)).toEqual(["You", "Bea"]);
    peopleSection.querySelector<HTMLButtonElement>('[aria-label="Remove Bea from this channel"]')?.click();
    flushSync();
    expect(rowNames(peopleSection)).toEqual(["You"]);
  });
});
