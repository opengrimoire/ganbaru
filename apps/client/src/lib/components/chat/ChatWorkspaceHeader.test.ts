// @vitest-environment jsdom

import { createRawSnippet, flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import type { PrivateConversations } from "$lib/api/collaboration";
import { chatPaneEvents } from "$lib/chat/pane-events";
import { getChat } from "$lib/stores/chat.svelte";
import { getPrivateConversations } from "$lib/stores/private-conversations.svelte";
import MobileTopBarLeading from "$lib/components/mobile/MobileTopBarLeading.svelte";
import { createWorkspaceTab, kindLocation } from "$lib/workspace-tabs/model";
import ChatWorkspaceHeader from "./ChatWorkspaceHeader.svelte";

const projectState = vi.hoisted(() => {
  const group = {
    id: "group-1",
    name: "Work",
    icon: "📁",
    sortOrder: 0,
    collapsed: false,
    createdAt: "2026-07-26T12:00:00.000Z",
    updatedAt: "2026-07-26T12:00:00.000Z",
  };
  const project = {
    id: "project-1",
    groupId: group.id,
    name: "Ganbaru",
    icon: "💬",
    sortOrder: 0,
    status: "active" as const,
    defaultEventName: null,
    defaultEventTimeMode: "timed" as const,
    defaultEventDurationMinutes: null,
    defaultPomodoroMode: "preset" as const,
    defaultIdleSettingsSource: "global" as const,
    defaultIdlePauseEnabled: true,
    defaultIdleThresholdMinutes: 5 as const,
    createdAt: "2026-07-26T12:00:00.000Z",
    updatedAt: "2026-07-26T12:00:00.000Z",
  };
  const secondProject = {
    ...project,
    id: "project-2",
    name: "Website",
    icon: "🌐",
    sortOrder: 1,
  };
  const views = [
    { id: "view-list-1", projectId: project.id, viewType: "list" as const, orderKey: "a", name: "Backlog", createdAt: "", updatedAt: "" },
    { id: "view-chat-1", projectId: project.id, viewType: "chat" as const, orderKey: "b", name: "Talk", createdAt: "", updatedAt: "" },
    { id: "view-list-2", projectId: secondProject.id, viewType: "list" as const, orderKey: "a", name: "Launch plan", createdAt: "", updatedAt: "" },
  ];
  const store = {
    selectedProjectId: project.id as string | null,
    selectedProject: project,
    selectedGroup: group as typeof group | null,
    projects: [project, secondProject],
    groups: [group],
    customEmojis: [],
    loading: false,
    loaded: true,
    loadError: null,
    projectById: (id: string | null | undefined) => (
      [project, secondProject].find((entry) => entry.id === id)
    ),
    groupById: (id: string | null | undefined) => id === group.id ? group : undefined,
    visibleGroups: () => [group],
    projectsForGroup: (groupId: string) => groupId === group.id ? [project, secondProject] : [],
    projectsForGroupIncludingInactive: (groupId: string) => groupId === group.id ? [project, secondProject] : [],
    projectLists: () => [{ key: `group:${group.id}`, group, projects: [project, secondProject] }],
    selectProject: vi.fn(async (_id: string) => undefined),
    addGroup: vi.fn(async () => group),
    addProject: vi.fn(async () => project),
    ensureLoaded: vi.fn(async () => undefined),
    isProjectStarred: () => false,
    views,
    contentViewTypes: ["notes", "chat"],
    activeViewId: "view-chat-1",
    viewsForProject: (projectId: string) => views.filter((entry) => entry.projectId === projectId),
    isViewStarred: () => false,
    selectView: vi.fn(),
    addView: vi.fn(),
  };
  return { store, group };
});

const placeOpener = vi.hoisted(() => ({ openPlaceInTab: vi.fn() }));
const workspaceTabs = vi.hoisted(() => ({ canOpenTabs: false }));

vi.mock("$lib/stores/workspace-tabs.svelte", async (importOriginal) => {
  const original = await importOriginal<typeof import("$lib/stores/workspace-tabs.svelte")>();
  return {
    ...original,
    getWorkspaceTabs: () => Object.defineProperty(original.getWorkspaceTabs(), "canOpenTabs", { get: () => workspaceTabs.canOpenTabs }),
  };
});

vi.mock("$lib/stores/place-opener", async (importOriginal) => ({
  ...(await importOriginal<typeof import("$lib/stores/place-opener")>()),
  openPlaceInTab: placeOpener.openPlaceInTab,
}));

vi.mock("$lib/stores/projects.svelte", () => ({
  getProjects: () => projectState.store,
  useProjects: () => projectState.store,
  getProjectsStore: () => projectState.store,
}));

const privateApi = vi.hoisted(() => ({
  listPrivateConversations: vi.fn<(projectId: string) => Promise<PrivateConversations>>(),
}));

vi.mock("$lib/api/collaboration", async (importOriginal) => ({
  ...(await importOriginal<typeof import("$lib/api/collaboration")>()),
  listPrivateConversations: privateApi.listPrivateConversations,
  onCollaborationChanged: () => Promise.resolve(() => undefined),
}));

vi.mock("$lib/api/sync", async (importOriginal) => ({
  ...(await importOriginal<typeof import("$lib/api/sync")>()),
  listenSyncApplied: () => Promise.resolve(() => undefined),
}));

/** A direct conversation with `name`, active and read. */
function directWith(name: string): PrivateConversations["conversations"][number] {
  const key = name.toLowerCase();
  return {
    kind: "direct",
    conversationId: `conversation:${key}`,
    channelId: null,
    name: null,
    state: "active",
    createdBySelf: true,
    people: [{ personKey: key, name, admitted: true }],
    unreadCount: 0,
    partnerLeft: false,
  };
}

const privateView: PrivateConversations = {
  projectShared: true,
  block: null,
  route: "here",
  starts: [],
  conversations: [directWith("Bob"), directWith("Carol"), {
    kind: "channel",
    conversationId: "conversation:secret",
    channelId: "channel-secret",
    name: "secret",
    state: "active",
    createdBySelf: true,
    people: [],
    unreadCount: 0,
    partnerLeft: false,
  }],
};

class ResizeObserverMock implements ResizeObserver {
  constructor(_callback: ResizeObserverCallback) {}

  observe(): void {}
  unobserve(): void {}
  disconnect(): void {}
}

describe("ChatWorkspaceHeader", () => {
  const mounted: { target: HTMLDivElement; component: ReturnType<typeof mount> }[] = [];

  // The header loads the members dialog lazily; warming the module keeps the cold transform out of the interaction waits.
  beforeAll(async () => {
    await import("$lib/components/chat/channels/ChatChannelSetupDialog.svelte");
  }, 30_000);

  beforeEach(() => {
    vi.stubGlobal("ResizeObserver", ResizeObserverMock);
    vi.stubGlobal("__GANBARU_BUILD_PLATFORM__", "linux");
    const chat = getChat();
    chat.workingFolders = [{
      workingFolder: {
        id: "managed",
        projectId: "project-1",
        displayName: "Ganbaru files",
        kind: "managed",
        managedRelativePath: "projects/project-1",
        sortOrder: 0,
        repositoryKind: "git",
        repositoryIdentity: "git-sha256:ganbaru",
        createdAt: "2026-07-26T12:00:00.000Z",
        updatedAt: "2026-07-26T12:00:00.000Z",
        archivedAt: null,
        revision: 1,
      },
      bindingStatus: "available",
      canonicalPath: "/work/ganbaru",
      lastVerifiedAt: "2026-07-26T12:00:00.000Z",
      currentBranch: "feat/chat-shell",
      trust: "trusted",
    }];
    chat.activeThreads = [];
    chat.archivedThreads = [];
    chat.activeChannels = [{
      id: "channel-general",
      conversationId: "conversation-general",
      projectId: "project-1",
      name: "general",
      topic: "Project coordination",
      isDefault: true,
      memberships: [],
      messageCount: 0,
      unreadCount: 0,
      unreadReplyCount: 0,
      unseenFailure: false,
      audience: "project",
      latestPreview: null,
      lastActivityAt: "2026-07-26T12:00:00.000Z",
      attentionState: null,
      revision: 1,
      archivedAt: null,
      createdAt: "2026-07-26T12:00:00.000Z",
      updatedAt: "2026-07-26T12:00:00.000Z",
    }, {
      id: "channel-design",
      conversationId: "conversation-design",
      projectId: "project-1",
      name: "design",
      topic: "Product design",
      isDefault: false,
      memberships: [],
      messageCount: 0,
      unreadCount: 0,
      unreadReplyCount: 0,
      unseenFailure: false,
      audience: "project",
      latestPreview: null,
      lastActivityAt: "2026-07-26T12:00:00.000Z",
      attentionState: null,
      revision: 1,
      archivedAt: null,
      createdAt: "2026-07-26T12:00:00.000Z",
      updatedAt: "2026-07-26T12:00:00.000Z",
    }, {
      id: "channel-research",
      conversationId: "conversation-research",
      projectId: "project-2",
      name: "research",
      topic: "Website research",
      isDefault: true,
      memberships: [],
      messageCount: 0,
      unreadCount: 0,
      unreadReplyCount: 0,
      unseenFailure: false,
      audience: "project",
      latestPreview: null,
      lastActivityAt: "2026-07-26T12:00:00.000Z",
      attentionState: null,
      revision: 1,
      archivedAt: null,
      createdAt: "2026-07-26T12:00:00.000Z",
      updatedAt: "2026-07-26T12:00:00.000Z",
    }];
    chat.archivedChannels = [];
    chat.selectedChannelId = "channel-general";
    chat.selectedWorkingFolderId = "managed";
    chat.selectedThreadId = null;
    chat.inspectorOpen = false;
    privateApi.listPrivateConversations.mockResolvedValue(privateView);
  });

  afterEach(async () => {
    while (mounted.length > 0) {
      const entry = mounted.pop();
      if (!entry) continue;
      await unmount(entry.component);
      entry.target.remove();
    }
    workspaceTabs.canOpenTabs = false;
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  /** Renders the phone top bar's leading slot, where the header places its context switcher. */
  function mountTopBarLeading(): HTMLDivElement {
    flushSync();
    const target = document.createElement("div");
    document.body.append(target);
    const component = mount(MobileTopBarLeading, {
      target,
      props: { tab: createWorkspaceTab("tab-1", kindLocation("chat")), project: null },
    });
    mounted.push({ target, component });
    flushSync();
    return target;
  }

  function setup(
    explorerExpanded: boolean,
    reserveGlobalActions = true,
    editingTitle = false,
    mobilePresentation = false,
  ): HTMLDivElement {
    const target = document.createElement("div");
    target.className = "chat-workspace";
    document.body.append(target);
    const component = mount(ChatWorkspaceHeader, {
      target,
      props: {
        explorerExpanded,
        showRailButton: false,
        reserveGlobalActions,
        editingTitle,
        mobilePresentation,
        onOpenRail: vi.fn(),
      },
    });
    mounted.push({ target, component });
    return target;
  }

  it("uses the shared project navigation panels from both project identity triggers", async () => {
    const target = setup(true);
    const groupTrigger = target.querySelector<HTMLButtonElement>("[data-chat-group-trigger]");
    const projectTrigger = target.querySelector<HTMLButtonElement>("[data-chat-project-trigger]");

    groupTrigger?.click();
    await tick();
    expect(document.querySelector(".project-picker-panel")).not.toBeNull();
    expect(document.querySelector(".project-picker-panel input")).toBeNull();

    projectTrigger?.click();
    await tick();
    expect(document.querySelector(".project-picker-panel")).not.toBeNull();
    expect(document.querySelector(".project-picker-panel")?.textContent).toContain("Ganbaru");
  });

  it("opens the project and channel crumbs in a new tab on a middle click, without their panels", async () => {
    workspaceTabs.canOpenTabs = true;
    const target = setup(true);
    flushSync();
    for (const [crumb, place] of [
      ["[data-chat-project-trigger]", null],
      ["[data-chat-channel-trigger]", { type: "chat-channel", id: "channel-general" }],
    ] as const) {
      placeOpener.openPlaceInTab.mockClear();
      target.querySelector(crumb)?.dispatchEvent(new MouseEvent("auxclick", { button: 1, bubbles: true, cancelable: true }));
      await tick();
      expect(placeOpener.openPlaceInTab).toHaveBeenCalledExactlyOnceWith("chat", "project-1", place, { background: true });
      expect(document.querySelector(".project-picker-panel")).toBeNull();
    }
  });

  it("drops the group crumb for a project outside every group and opens the groups panel from the project crumb", async () => {
    projectState.store.selectedGroup = null;
    try {
      const target = setup(true);
      expect(target.querySelector("[data-chat-group-trigger]")).toBeNull();
      const projectTrigger = target.querySelector<HTMLButtonElement>("[data-chat-project-trigger]");
      expect(projectTrigger?.textContent).toContain("Ganbaru");

      projectTrigger?.click();
      await tick();
      expect(projectTrigger?.getAttribute("aria-expanded")).toBe("true");
      expect(document.querySelector(".project-picker-panel")?.textContent).toContain("Work");
    } finally {
      projectState.store.selectedGroup = projectState.group;
    }
  });

  it("leaves Chat synchronization to the workspace project observer", async () => {
    const chat = getChat();
    const syncProjectSelection = vi.spyOn(chat, "syncProjectSelection");
    const target = setup(true);
    target.querySelector<HTMLButtonElement>("[data-chat-project-trigger]")?.click();
    await tick();
    const projectButton = [...document.querySelectorAll<HTMLButtonElement>(
      ".project-picker-panel button",
    )].find((button) => button.textContent?.includes("Ganbaru"));

    projectButton?.click();
    await vi.waitFor(() => expect(projectState.store.selectProject).toHaveBeenCalledWith("project-1"));

    expect(syncProjectSelection).not.toHaveBeenCalled();
  });

  it("shows the channel breadcrumb whether the explorer is expanded or collapsed", () => {
    const expanded = setup(true);
    expect(expanded.querySelector("[data-chat-group-trigger]")?.textContent).toContain("Work");
    expect(expanded.querySelector("[data-chat-project-trigger]")?.textContent).toContain("Ganbaru");
    expect(expanded.querySelector("[data-chat-channel-trigger]")?.textContent).toContain("general");
    expect(expanded.querySelector("[data-chat-channel-topic]")).toBeNull();
    expect(expanded.querySelector("[data-chat-context-chevron]")?.closest("button")).toBe(expanded.querySelector("[data-chat-channel-trigger]"));
    expect(expanded.querySelectorAll("[data-chat-context-chevron]")).toHaveLength(1);
    expect(expanded.querySelector("[data-chat-new-channel-button]")).not.toBeNull();

    const collapsed = setup(false);
    expect(collapsed.querySelector("[data-chat-channel-trigger]")?.textContent).toContain("general");
    expect(collapsed.querySelector("[data-chat-channel-topic]")?.textContent).toBe("Project coordination");
    expect(collapsed.querySelector("[data-chat-context-chevron]")?.closest("button")).toBe(collapsed.querySelector("[data-chat-channel-trigger]"));
    expect(collapsed.querySelectorAll("[data-chat-context-chevron]")).toHaveLength(1);
    expect(collapsed.querySelector("[data-chat-new-channel-button]")).not.toBeNull();
  });

  it("marks a private or held channel with a lock and a readable label, and a project channel with neither", () => {
    const project = setup(true);
    expect(project.querySelector("[data-chat-channel-audience]")).toBeNull();

    const chat = getChat();
    chat.activeChannels = chat.activeChannels.map((entry) => entry.id === "channel-general" ? { ...entry, audience: "private" } : entry);
    const privateHeader = setup(true);
    expect(privateHeader.querySelector("[data-chat-channel-audience='private']")?.textContent).toContain("Private");

    chat.activeChannels = chat.activeChannels.map((entry) => entry.id === "channel-general" ? { ...entry, audience: "held" } : entry);
    const held = setup(true);
    expect(held.querySelector("[data-chat-channel-audience='held']")?.textContent).toContain("Only on this device");
  });

  it("titles a direct conversation with the other person's name and leaves out the channel controls", () => {
    getChat().openDirectConversation({ conversationId: "conversation:bob", projectId: "project-1", title: "Bob", standing: null });
    const desktop = setup(true);
    expect(desktop.querySelector("[data-chat-direct-title]")?.textContent).toBe("Bob");
    expect(desktop.querySelector("[data-chat-channel-trigger]")).toBeNull();
    expect(desktop.querySelector("[data-chat-channel-audience]")).toBeNull();

    const mobile = setup(true, false, false, true);
    expect(mobile.querySelector("[data-mobile-direct-name]")?.textContent).toBe("Bob");
    expect(mobile.querySelector("[data-chat-channel-audience]")).toBeNull();
  });

  it("switches from a direct conversation's name to the project's other direct messages or a new one", async () => {
    const chat = getChat();
    chat.openDirectConversation({ conversationId: "conversation:bob", projectId: "project-1", title: "Bob", standing: null });
    getPrivateConversations().reload("project-1");
    const target = setup(true);
    const trigger = target.querySelector<HTMLButtonElement>("[data-chat-direct-trigger]");
    trigger?.click();
    await vi.waitFor(() => expect(document.querySelectorAll("[data-chat-direct-picker] [data-chat-direct-option]")).toHaveLength(2));
    expect(trigger?.getAttribute("aria-expanded")).toBe("true");

    const picker = document.querySelector("[data-chat-direct-picker]");
    const options = [...(picker?.querySelectorAll("[data-chat-direct-option]") ?? [])];
    expect(options.map((option) => option.textContent?.trim())).toEqual(["Bob", "Carol"]);
    expect(options[0]?.getAttribute("aria-current")).toBe("page");
    expect(picker?.textContent).not.toContain("secret");
    expect(picker?.querySelector("[data-chat-direct-create]")?.textContent).toContain("New direct message");

    expect(picker?.querySelector("input")).toBeNull();

    (options[1] as HTMLButtonElement | undefined)?.click();
    await tick();
    expect(chat.directConversation).toMatchObject({
      conversationId: "conversation:carol",
      projectId: "project-1",
      title: "Carol",
      standing: { state: "active", partnerAdmitted: true, canFinish: false, partnerKey: "carol", partnerLeft: false },
    });
    expect(document.querySelector("[data-chat-direct-picker]")).toBeNull();
  });

  it("opens the people picker for a new direct message from the switcher's last entry", async () => {
    getChat().openDirectConversation({ conversationId: "conversation:bob", projectId: "project-1", title: "Bob", standing: null });
    getPrivateConversations().reload("project-1");
    const target = setup(true);
    target.querySelector<HTMLButtonElement>("[data-chat-direct-trigger]")?.click();
    await vi.waitFor(() => expect(document.querySelector("[data-chat-direct-create]")).not.toBeNull());
    document.querySelector<HTMLButtonElement>("[data-chat-direct-create]")?.click();
    await tick();
    expect(document.querySelector("[data-chat-direct-picker]")).toBeNull();
    expect(document.querySelector('[role="dialog"][aria-label="New direct message"]')).not.toBeNull();
  });

  it("makes the breadcrumb's add button start a direct message in one and a channel elsewhere", async () => {
    const channelAsked = vi.fn();
    const events = chatPaneEvents("primary");
    events.addEventListener("ganbaru:chat-new-channel", channelAsked);
    try {
      const inChannel = setup(true).querySelector<HTMLButtonElement>("[data-chat-new-channel-button]");
      expect(inChannel?.getAttribute("aria-label")).toBe("New channel");
      inChannel?.click();
      expect(channelAsked).toHaveBeenCalledTimes(1);
      expect(document.querySelector('[role="dialog"][aria-label="New direct message"]')).toBeNull();

      getChat().openDirectConversation({ conversationId: "conversation:bob", projectId: "project-1", title: "Bob", standing: null });
      getPrivateConversations().reload("project-1");
      const inDirect = setup(true).querySelector<HTMLButtonElement>("[data-chat-new-channel-button]");
      expect(inDirect?.getAttribute("aria-label")).toBe("New direct message");
      await vi.waitFor(() => expect(inDirect?.disabled).toBe(false));
      inDirect?.click();
      await tick();
      expect(document.querySelector('[role="dialog"][aria-label="New direct message"]')).not.toBeNull();
      expect(channelAsked).toHaveBeenCalledTimes(1);
    } finally {
      events.removeEventListener("ganbaru:chat-new-channel", channelAsked);
    }
  });

  it("says when a direct conversation's messages do not reach the other person yet", () => {
    const chat = getChat();
    chat.openDirectConversation({ conversationId: "conversation:bob", projectId: "project-1", title: "Bob", standing: { state: "held", partnerAdmitted: true, canFinish: true, partnerKey: "bob", partnerLeft: false } });
    expect(setup(true).querySelector("[data-chat-channel-audience='held']")?.textContent).toContain("Only on this device");

    chat.updateDirectConversation("conversation:bob", "Bob", { state: "active", partnerAdmitted: false, canFinish: true, partnerKey: "bob", partnerLeft: false });
    expect(setup(true).querySelector("[data-chat-channel-audience='not_added']")?.textContent).toContain("Not added yet");
  });

  it("manages the selected channel's members and sharing from one header button", async () => {
    const target = setup(true);
    const membersTrigger = target.querySelector<HTMLButtonElement>("[data-chat-members-trigger]");

    expect(membersTrigger?.querySelector(".chat-members-count")?.textContent).toBe("1");
    expect(membersTrigger?.querySelector(".chat-members-icon")?.getAttribute("aria-hidden")).toBe("true");
    expect(target.querySelector("[data-share-entry]")).toBeNull();
    expect(membersTrigger?.getAttribute("aria-expanded")).toBe("false");
    expect(document.querySelector("[data-chat-members-panel]")).toBeNull();

    membersTrigger?.click();
    await vi.waitFor(() => {
      expect(document.querySelector("[data-chat-members-panel]")).not.toBeNull();
    });

    const panel = document.querySelector<HTMLElement>("[data-chat-members-panel]");
    expect(membersTrigger?.getAttribute("aria-expanded")).toBe("true");
    expect(panel?.getAttribute("role")).toBe("dialog");
    expect(panel?.textContent).toContain("#general");
    expect(panel?.querySelector("[data-channel-name-area]")).toBeNull();
    expect(panel?.querySelector('button[type="submit"]')).toBeNull();
    expect(panel?.querySelector("[data-add-agents]")).not.toBeNull();

    panel?.querySelector<HTMLButtonElement>('button[aria-label="Close"]')?.click();
    await tick();

    expect(document.querySelector("[data-chat-members-panel]")).toBeNull();
    expect(membersTrigger?.getAttribute("aria-expanded")).toBe("false");
  });

  it("opens the current project's complete channel navigator from the channel segment", async () => {
    const target = setup(false);
    const channelTrigger = target.querySelector("[data-chat-channel-trigger]");

    (channelTrigger as HTMLButtonElement | null)?.click();
    await tick();

    const channelPicker = document.querySelector("[data-chat-channel-picker]");
    expect(channelPicker?.textContent).toContain("general");
    expect(channelPicker?.textContent).toContain("design");
    expect(channelPicker?.querySelectorAll("[data-chat-channel-option]")).toHaveLength(2);
    expect(channelTrigger?.querySelector("svg")?.getAttribute("stroke-width")).toBe("1.5");
    expect(channelPicker?.querySelector("input")).toBeNull();
  });

  it("leaves a private channel out of the project's channel navigator", async () => {
    const chat = getChat();
    chat.activeChannels = chat.activeChannels.map((entry) => entry.id === "channel-design" ? { ...entry, audience: "private" } : entry);
    const target = setup(false);
    (target.querySelector("[data-chat-channel-trigger]") as HTMLButtonElement | null)?.click();
    await tick();

    const options = [...document.querySelectorAll("[data-chat-channel-picker] [data-chat-channel-option]")];
    expect(options).toHaveLength(1);
    expect(options[0]?.textContent).toContain("general");
  });

  it("cascades from a hovered project to that project's views", async () => {
    const target = setup(true);
    target.querySelector<HTMLButtonElement>("[data-chat-project-trigger]")?.click();
    await tick();
    const projectButton = [...document.querySelectorAll<HTMLButtonElement>(
      ".project-picker-panel button",
    )].find((button) => button.textContent?.includes("Website"));

    projectButton?.focus();
    await tick();
    await tick();

    const viewsPanel = document.querySelector('[data-project-navigator-views="project-2"]');
    expect(viewsPanel?.textContent).toContain("Launch plan");
    expect(viewsPanel?.textContent).not.toContain("Backlog");
    expect(target.querySelectorAll('[role="dialog"] input')).toHaveLength(0);
  });

  it("keeps the full group to project to views hover hierarchy, whose Chat view leads to its channels", async () => {
    const target = setup(true);
    target.querySelector<HTMLButtonElement>("[data-chat-group-trigger]")?.click();
    await tick();
    const groupButton = [...document.querySelectorAll<HTMLButtonElement>(
      ".project-picker-panel button",
    )].find((button) => button.textContent?.includes("Work"));

    groupButton?.focus();
    await tick();
    await tick();
    const projectButton = [...document.querySelectorAll<HTMLButtonElement>(
      ".project-picker-panel.fixed button",
    )].find((button) => button.textContent?.includes("Ganbaru"));

    projectButton?.focus();
    await tick();
    await tick();

    const viewsPanel = document.querySelector('[data-project-navigator-views="project-1"]');
    expect(viewsPanel?.textContent).toContain("Backlog");
    expect(viewsPanel?.querySelector('[data-project-view-id="view-chat-1"]')?.getAttribute("aria-haspopup")).toBe("dialog");
    expect(target.querySelectorAll('[role="dialog"] input')).toHaveLength(0);
  });

  it("reveals the chat segment editor when renaming from an expanded explorer", () => {
    const chat = getChat();
    chat.activeChannels = chat.activeChannels.map((channel) => ({
      ...channel,
      id: "channel-shell-redesign",
      name: "shell-redesign",
      isDefault: false,
    }));
    chat.selectedChannelId = "channel-shell-redesign";
    const target = setup(true, true, true);

    expect(target.querySelector("[data-chat-title-editor]")).not.toBeNull();
    expect(target.querySelector("[data-chat-project-trigger]")).not.toBeNull();
  });

  it("names the mobile switcher after the project and opens the project sidebar from it", async () => {
    const target = setup(true, false, false, true);
    const switchers = mountTopBarLeading().querySelectorAll<HTMLButtonElement>("[data-mobile-context-switcher]");

    expect(switchers).toHaveLength(1);
    expect(switchers[0].getAttribute("aria-label")).toContain("Ganbaru");
    expect(switchers[0].getAttribute("aria-label")).not.toContain("general");
    expect(target.querySelector("[data-mobile-context-switcher]")).toBeNull();
    expect(target.textContent).not.toContain("general");
    expect(target.querySelector("[data-chat-channel-trigger]")).toBeNull();
    expect(target.querySelector("[data-chat-group-trigger]")).toBeNull();
    expect(target.querySelector("[data-chat-project-trigger]")).toBeNull();

    switchers[0].click();
    await tick();
    expect(switchers[0].getAttribute("aria-expanded")).toBe("true");
    expect(document.querySelector("[data-project-sidebar]")).not.toBeNull();
    expect(document.querySelector("[data-chat-channel-picker]")).toBeNull();
  });

  it("names the mobile switcher after the project when no channel is selected", () => {
    getChat().selectedChannelId = null;
    const target = setup(true, false, false, true);

    expect(mountTopBarLeading().querySelector("[data-mobile-context-switcher]")?.getAttribute("aria-label")).toContain("Ganbaru");
  });

  it("opens the mobile channel list from the channel action row", () => {
    const onOpenRail = vi.fn();
    const target = document.createElement("div");
    document.body.append(target);
    const component = mount(ChatWorkspaceHeader, {
      target,
      props: {
        explorerExpanded: true,
        showRailButton: true,
        reserveGlobalActions: false,
        editingTitle: false,
        mobilePresentation: true,
        onOpenRail,
      },
    });
    mounted.push({ target, component });

    const railButton = target.querySelector<HTMLButtonElement>("[data-chat-rail-button]");
    expect(railButton?.closest("[data-chat-workspace-header]")).not.toBeNull();
    railButton?.click();

    expect(onOpenRail).toHaveBeenCalledOnce();
  });

  it("keeps the channel list button beside the project view switcher while Chat shows inside a project", () => {
    const target = document.createElement("div");
    document.body.append(target);
    const component = mount(ChatWorkspaceHeader, {
      target,
      props: {
        explorerExpanded: false,
        showRailButton: true,
        reserveGlobalActions: false,
        mobilePresentation: true,
        onOpenRail: vi.fn(),
        projectViewSwitcher: createRawSnippet(() => ({ render: () => "<button data-test-view-switcher>Views</button>" })),
      },
    });
    mounted.push({ target, component });

    const header = target.querySelector("[data-chat-workspace-header]");
    expect(header?.querySelector("[data-chat-rail-button]")).not.toBeNull();
    expect(header?.querySelector("[data-test-view-switcher]")).not.toBeNull();
  });

  it("leaves a failed folder open behind when another working folder is selected", async () => {
    const chat = getChat();
    const [managed] = chat.workingFolders;
    if (!managed) throw new Error("The managed working folder fixture is missing");
    chat.workingFolders = [managed, { ...managed, workingFolder: { ...managed.workingFolder, id: "other" } }];
    vi.spyOn(chat, "openWorkingFolder").mockRejectedValue(new Error("No file manager"));
    const target = setup(true);

    target.querySelector<HTMLButtonElement>("button[aria-label='Open working folder']")?.click();
    await vi.waitFor(() => expect(target.querySelector(".header-action-error")).not.toBeNull());
    chat.selectedWorkingFolderId = "other";
    await tick();

    expect(target.querySelector(".header-action-error")).toBeNull();
  });

});
