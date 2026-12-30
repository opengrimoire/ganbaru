// @vitest-environment jsdom

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as chatApi from "$lib/api/chat";
import * as workingFolderApi from "$lib/api/project-working-folders";
import type { ChatChannelRead, ChatMessageRead, ChatMessageSearchResultRead, ChatSettingsRead } from "$lib/chat/contracts";
import { readLastChatChannelId } from "$lib/chat/channel-sections";
import { setActiveVaultIdentity } from "$lib/vault/active-vault";
import { getChat, getChatStore, resetChatForVault } from "./chat.svelte";
import { ChatConfigurationController } from "$lib/stores/chat/configuration-controller.svelte";
import { multiProviderSettings } from "$lib/components/chat/composer/composer-test-store";
import { publishChatChanges } from "$lib/chat/window-sync";

const projects = vi.hoisted(() => ({
  selectedProjectId: "project",
  projects: [],
  ensureLoaded: vi.fn(async () => undefined),
  selectProject: vi.fn(async () => undefined),
}));
vi.mock("$lib/stores/projects.svelte", () => ({ getProjects: () => projects, getProjectsStore: () => projects }));
vi.mock("$lib/chat/window-sync", () => ({
  listenForChatChanges: vi.fn(async () => () => undefined),
  publishChatChanges: vi.fn(),
}));

/** Creates a controllable external request without timeouts or real provider processes. */
function deferred<T>() {
  let resolve: (value: T) => void = () => undefined;
  let reject: (error: unknown) => void = () => undefined;
  const promise = new Promise<T>((res, rej) => { resolve = res; reject = rej; });
  return { promise, resolve, reject };
}

/** Builds cached settings with no installed providers, as on a new vault. */
function settings(sendKey: "enter" | "mod_enter" = "enter"): ChatSettingsRead {
  return {
    configuration: {
      providers: [], automaticProviderSetupDisabled: [], rememberedSelections: [],
      workingFolderProviderPreferences: {}, panels: { inspectorWidthPx: 320, replyThreadWidthPx: 440 },
      behavior: {
        sendKey, restoreLastSelectedThread: true, showReasoningSummaries: true,
        automaticallyFoldSettledWork: true, timelineDensity: "comfortable", terminalScrollbackLines: 1_000,
        idleSessionTimeoutSeconds: 600, confirmMultilineTerminalPaste: true, notifyWaitingForYou: true,
        notifyReviewReady: true, notifyFailures: true, announceBackgroundWork: true, notificationIncludeContent: false,
      },
    },
    providerFamilies: [], providerInstances: [], installedExecutables: {}, ownerOnlyFamilies: [], credentialStoreAvailability: "available",
    lastSelectedThreadId: null,
  };
}

/** Builds navigation for local history that is independent of provider availability. */
function channel(id = "general", projectId = "project"): ChatChannelRead {
  return {
    id, conversationId: `conversation-${id}`, projectId, name: id, topic: "",
    isDefault: id === "general", memberships: [], messageCount: 0, unreadCount: 0, unreadReplyCount: 0, unseenFailure: false, audience: "project",
    latestPreview: null, lastActivityAt: "2026-09-22T12:00:00Z", attentionState: null,
    revision: 1, archivedAt: null, createdAt: "2026-09-22T12:00:00Z", updatedAt: "2026-09-22T12:00:00Z",
  };
}

/** Represents a saved message that is readable without a provider. */
function message(channelId: string): ChatMessageRead {
  return {
    itemId: `message-${channelId}`, conversationId: `conversation-${channelId}`,
    replyThreadId: null, revisionId: "revision", revision: 1,
    author: {
      id: "local-user", kind: "local_user", displayName: "User",
      avatar: { schemaVersion: 1, value: {} }, revision: 1, archivedAt: null,
    },
    authorLabelSnapshot: "User", sharedAuthor: null, normalizedMarkdown: "Saved local history",
    richContent: { schemaVersion: 1, value: {} }, attachmentIds: [], references: [],
    replyThread: null, orderKey: "c001", awaitingDelivery: false, reactions: [], referenceTargets: [], editedAt: null, deletedAt: null,
    createdAt: "2026-09-22T12:00:00Z",
  };
}

const chat = getChat();
let discovery: ReturnType<typeof deferred<ChatSettingsRead>>;

beforeEach(() => {
  discovery = deferred<ChatSettingsRead>();
  resetChatForVault();
  vi.spyOn(chatApi, "readChatSettings").mockResolvedValue(settings());
  vi.spyOn(chatApi, "discoverDefaultChatProviders").mockReturnValue(discovery.promise);
  vi.spyOn(chatApi, "recoverInterruptedChatTurns").mockResolvedValue();
  vi.spyOn(chatApi, "recoverChatAssignmentDispatchJobs").mockResolvedValue(0);
  vi.spyOn(chatApi, "listChatNavigationChannels").mockResolvedValue([channel(), channel("other")]);
  vi.spyOn(chatApi, "readLocalChatParticipantId").mockResolvedValue("person:S7Bvjk46dxXSAdVz0KpCN2LlXavWGiwC");
  vi.spyOn(chatApi, "listChatAgents").mockResolvedValue([]);
  vi.spyOn(chatApi, "listChatReviewQueue").mockResolvedValue({ items: [], total: 0, failureCount: 0, truncated: false });
  vi.spyOn(chatApi, "readChatProjectPrimaryWorkingFolder").mockRejectedValue(new Error("no working folder"));
  vi.spyOn(chatApi, "readChatChannelPage").mockImplementation(async (channelId) => ({
    channelId, messages: [message(channelId)], previousCursor: null, revision: 1,
  }));
  vi.spyOn(workingFolderApi, "listCachedProjectWorkingFolders").mockResolvedValue([]);
  vi.spyOn(workingFolderApi, "listProjectWorkingFolders").mockResolvedValue([]);
  vi.spyOn(workingFolderApi, "lastProjectWorkingFolder").mockResolvedValue(null);
});

afterEach(() => {
  resetChatForVault();
  vi.restoreAllMocks();
});

describe("Chat startup", () => {
  it("discovers providers once as startup prewarms cached history, without waiting for them", async () => {
    await chat.prewarmForProject("project");
    expect(chat.loaded).toBe(true);
    expect(chat.channelMessages).toEqual([message("general")]);
    expect(chatApi.discoverDefaultChatProviders).toHaveBeenCalledOnce();
    await Promise.all([chat.ensureLoaded(), chat.ensureLoaded()]);
    expect(chatApi.discoverDefaultChatProviders).toHaveBeenCalledOnce();
    expect(chat.providerDiscoveryLoading).toBe(true);
  });

  it("rereads the agents when discovery finds a provider no agent covers, so it can be mentioned", async () => {
    await chat.prewarmForProject("project");
    const found = multiProviderSettings();
    const discovered = found.providerInstances.map((provider) => ({
      participant: { id: `agent-${provider.configuration.familyId}` },
      providerFamilyId: provider.configuration.familyId,
    })) as unknown as Awaited<ReturnType<typeof chatApi.listChatAgents>>;
    vi.mocked(chatApi.listChatAgents).mockImplementation(async (archived) => (archived ? [] : discovered));
    discovery.resolve(found);
    await vi.waitFor(() => expect(chat.agents).toEqual(discovered));
    const reads = vi.mocked(chatApi.listChatAgents).mock.calls.length;
    vi.mocked(chatApi.readChatSettings).mockResolvedValue(found);
    await chat.refreshSettings();
    expect(chatApi.listChatAgents).toHaveBeenCalledTimes(reads);
  });

  it("keeps the newest agent list when an earlier agent read finishes last, and drops one from a previous vault", async () => {
    await chat.prewarmForProject("project");
    vi.spyOn(chatApi, "readChatChannel").mockImplementation(async (channelId) => channel(channelId));
    type Agents = Awaited<ReturnType<typeof chatApi.listChatAgents>>;
    const stale = [{ participant: { id: "agent-stale" }, providerFamilyId: "codex" }] as unknown as Agents;
    const fresh = [{ participant: { id: "agent-fresh" }, providerFamilyId: "codex" }] as unknown as Agents;
    const earlier = deferred<Agents>();
    vi.mocked(chatApi.listChatAgents)
      .mockImplementationOnce(() => earlier.promise)
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce(fresh)
      .mockResolvedValueOnce([]);

    const first = chat.refreshAgents();
    await chat.refreshAgents();
    earlier.resolve(stale);
    await first;
    expect(chat.agents).toEqual(fresh);

    const previousVault = deferred<Agents>();
    vi.mocked(chatApi.listChatAgents).mockImplementationOnce(() => previousVault.promise).mockResolvedValueOnce([]);
    const late = chat.refreshAgents();
    resetChatForVault();
    previousVault.resolve(stale);
    await late;
    expect(chat.agents).toEqual([]);
  });

  it("keeps the first load's agent list when an agent read that started earlier finishes last", async () => {
    vi.spyOn(chatApi, "readChatChannel").mockImplementation(async (channelId) => channel(channelId));
    type Agents = Awaited<ReturnType<typeof chatApi.listChatAgents>>;
    const stale = [{ participant: { id: "agent-stale" }, providerFamilyId: "codex" }] as unknown as Agents;
    const fresh = [{ participant: { id: "agent-fresh" }, providerFamilyId: "codex" }] as unknown as Agents;
    const earlier = deferred<Agents>();
    vi.mocked(chatApi.listChatAgents)
      .mockImplementationOnce(() => earlier.promise)
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce(fresh)
      .mockResolvedValueOnce([]);

    const first = chat.refreshAgents();
    await chat.prewarmForProject("project");
    expect(chat.agents).toEqual(fresh);
    earlier.resolve(stale);
    await first;
    expect(chat.agents).toEqual(fresh);
  });

  it("discovers providers again for a vault activated after startup", async () => {
    await chat.prewarmForProject("project");
    resetChatForVault();
    await chat.prewarmForProject("project");
    expect(chatApi.discoverDefaultChatProviders).toHaveBeenCalledTimes(2);
  });

  it("loads the selected channel while provider discovery remains unresolved", async () => {
    await chat.ensureLoaded();
    expect(chat.loaded).toBe(true);
    expect(chat.loading).toBe(false);
    expect(chat.providerDiscoveryLoading).toBe(true);
    expect(chat.selectedChannelId).toBe("general");
    expect(chat.channelMessages).toEqual([message("general")]);
    expect(chatApi.recoverInterruptedChatTurns).toHaveBeenCalledOnce();
    expect(chatApi.recoverChatAssignmentDispatchJobs).toHaveBeenCalledOnce();
  });

  it("shows no conversation once the only channel is archived, and returns to it when the archive restored it", async () => {
    vi.mocked(chatApi.listChatNavigationChannels).mockResolvedValue([channel()]);
    const archived = { ...channel(), archivedAt: "2026-09-23T12:00:00Z", revision: 2 };
    vi.spyOn(chatApi, "archiveChatChannel").mockResolvedValue(archived);
    vi.spyOn(chatApi, "listChatChannels").mockImplementation(async (_projectId, listsArchived) => listsArchived ? [archived] : []);
    vi.spyOn(chatApi, "restoreChatChannel").mockResolvedValue({ ...channel(), revision: 3 });
    await chat.ensureLoaded();
    expect(chat.selectedProjectHasNoChannels).toBe(false);

    await chat.archiveChannel(chat.selectedChannel!);
    expect(chat.selectedChannelId).toBeNull();
    expect(chat.selectedProjectHasNoChannels).toBe(true);

    chat.openChannelArchive();
    await vi.waitFor(() => expect(chat.archivedChannels).toHaveLength(1));
    await chat.restoreChannel(chat.archivedChannels[0]!);
    expect(chat.selectedChannelId).toBeNull();
    await chat.closeChannelArchive();
    expect(chat.selectedChannelId).toBe("general");
    expect(chat.selectedProjectHasNoChannels).toBe(false);
  });

  it("leaves the previous project's channel when the next project has no active channel", async () => {
    await chat.ensureLoaded();
    vi.spyOn(chatApi, "listChatChannels").mockResolvedValue([]);
    projects.selectedProjectId = "empty";
    try {
      await chat.syncProjectSelection("empty");
      expect(chat.selectedChannelId).toBeNull();
      expect(chat.selectedProjectHasNoChannels).toBe(true);
    } finally {
      projects.selectedProjectId = "project";
    }
  });

  it("keeps one draft thread per working folder so a channel's terminal has a scope", async () => {
    await chat.ensureLoaded();
    expect(chat.selectedWorkingFolderId).toBe(null);
    expect(chat.draftThreadId).toBe(null);
    vi.mocked(chatApi.readChatProjectPrimaryWorkingFolder).mockResolvedValue({
      projectId: "project", workingFolderId: "folder", revision: 1,
    });
    await chat.selectChannel("other");
    expect(chat.selectedWorkingFolderId).toBe("folder");
    const draftThreadId = chat.draftThreadId;
    expect(draftThreadId).toEqual(expect.any(String));
    await chat.selectChannel("general");
    expect(chat.draftThreadId).toBe(draftThreadId);
  });

  it("applies later provider settings without resetting a user's channel or draft", async () => {
    await chat.ensureLoaded();
    await chat.selectChannel("other");
    const draft = { ...chat.organizationalDraft("other"), normalizedMarkdown: "Keep this draft" };
    chat.setOrganizationalDraft("other", draft);
    const discovered = settings("mod_enter");
    discovered.providerInstances.push({
      configuration: {
        schemaVersion: 1, instanceId: "provider", familyId: "codex", label: "Codex",
        enabled: true, executable: "codex", providerHome: null, launchArguments: [],
        environment: {}, credentialReferences: {},
        providerConfig: { schemaVersion: 1, value: {} },
      },
      lastProbe: null, lastSuccessfulProbeAt: null, modelCatalog: null, runtimeReview: [], usageLimits: null, lastUsedAt: null, duplicateOf: null,
    });
    discovery.resolve(discovered);
    await vi.waitFor(() => expect(chat.settings?.configuration.behavior.sendKey).toBe("mod_enter"));
    expect(chat.selectedChannelId).toBe("other");
    expect(chat.settings?.providerInstances).toEqual(discovered.providerInstances);
    expect(chat.organizationalDraft("other")).toEqual(draft);
    expect(chat.providerDiscoveryLoading).toBe(false);
  });

  it("reports discovery and fallback failures while keeping local history usable", async () => {
    const report = vi.spyOn(console, "error").mockImplementation(() => undefined);
    await chat.ensureLoaded();
    const failure = new Error("provider unavailable");
    const refreshFailure = new Error("settings unavailable");
    vi.mocked(chatApi.readChatSettings).mockRejectedValueOnce(refreshFailure);
    discovery.reject(failure);
    await vi.waitFor(() => expect(report).toHaveBeenCalledWith(
      "Chat settings refresh after discovery failed", refreshFailure,
    ));
    expect(report).toHaveBeenCalledWith("Automatic Chat provider discovery failed", failure);
    expect(chat.loaded).toBe(true);
    expect(chat.error).toBeNull();
    expect(chat.selectedChannelId).toBe("general");
    expect(chat.channelPages).toHaveLength(1);
  });

  it("does not start fallback reads for a discovery failure from a previous vault", async () => {
    const report = vi.spyOn(console, "error").mockImplementation(() => undefined);
    await chat.ensureLoaded();
    resetChatForVault();
    discovery.reject(new Error("old discovery failed"));
    await discovery.promise.catch(() => undefined);
    await Promise.resolve();
    expect(chatApi.readChatSettings).toHaveBeenCalledOnce();
    expect(chat.settings).toBeNull();
    expect(report).not.toHaveBeenCalled();
  });

  it("does not apply a fallback settings read after switching vaults", async () => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    await chat.ensureLoaded();
    const fallback = deferred<ChatSettingsRead>();
    vi.mocked(chatApi.readChatSettings).mockReturnValueOnce(fallback.promise);
    discovery.reject(new Error("provider failed"));
    await vi.waitFor(() => expect(chatApi.readChatSettings).toHaveBeenCalledTimes(2));
    resetChatForVault();
    chat.settings = settings();
    fallback.resolve(settings("mod_enter"));
    await fallback.promise;
    await Promise.resolve();
    expect(chat.settings?.configuration.behavior.sendKey).toBe("enter");
  });
});

describe("Chat configuration startup requests", () => {
  it("shares discovery and applies its result only for the latest load", async () => {
    const changed = vi.fn();
    const controller = new ChatConfigurationController({ onSettingsChanged: changed });
    let current = 1;
    const first = controller.discoverProviders(() => current === 1);
    current = 2;
    controller.hydrate(settings(), []);
    changed.mockClear();
    const second = controller.discoverProviders(() => current === 2);
    expect(chatApi.discoverDefaultChatProviders).toHaveBeenCalledOnce();
    discovery.resolve(settings("mod_enter"));
    await Promise.all([first, second]);
    expect(changed).toHaveBeenCalledOnce();
    expect(controller.settings?.configuration.behavior.sendKey).toBe("mod_enter");
    expect(controller.providerDiscoveryLoading).toBe(false);
  });

  it("ignores superseded discovery before the next load has hydrated", async () => {
    const controller = new ChatConfigurationController({ onSettingsChanged: vi.fn() });
    controller.hydrate(settings(), []);
    let current = true;
    const first = controller.discoverProviders(() => current);
    current = false;
    discovery.resolve(settings("mod_enter"));
    await first;
    expect(controller.settings?.configuration.behavior.sendKey).toBe("enter");
  });

  it("does not replace newer settings with an earlier discovery result", async () => {
    const controller = new ChatConfigurationController({ onSettingsChanged: vi.fn() });
    const pending = controller.discoverProviders();
    controller.setSettings(settings("mod_enter"));
    discovery.resolve(settings());
    await pending;
    expect(controller.settings?.configuration.behavior.sendKey).toBe("mod_enter");
  });

  it("keeps a new vault's discovery active when old discovery finishes", async () => {
    const controller = new ChatConfigurationController({ onSettingsChanged: vi.fn() });
    const first = controller.discoverProviders();
    controller.reset();
    const next = deferred<ChatSettingsRead>();
    vi.mocked(chatApi.discoverDefaultChatProviders).mockReturnValueOnce(next.promise);
    const second = controller.discoverProviders();
    discovery.resolve(settings("mod_enter"));
    await first;
    expect(controller.settings).toBeNull();
    expect(controller.providerDiscoveryLoading).toBe(true);
    next.resolve(settings());
    await second;
    expect(controller.settings?.configuration.behavior.sendKey).toBe("enter");
    expect(controller.providerDiscoveryLoading).toBe(false);
  });

  it("allows an explicit retry after discovery failure", async () => {
    const controller = new ChatConfigurationController({ onSettingsChanged: vi.fn() });
    const first = controller.discoverProviders();
    discovery.reject(new Error("probe failed"));
    await expect(first).rejects.toThrow("probe failed");
    expect(controller.providerDiscoveryLoading).toBe(false);
    vi.mocked(chatApi.discoverDefaultChatProviders).mockResolvedValueOnce(settings());
    await controller.discoverProviders();
    expect(chatApi.discoverDefaultChatProviders).toHaveBeenCalledTimes(2);
    expect(controller.settings).toEqual(settings());
  });

  it("ignores fallback settings when its load is superseded", async () => {
    const controller = new ChatConfigurationController({ onSettingsChanged: vi.fn() });
    controller.hydrate(settings(), []);
    const fallback = deferred<ChatSettingsRead>();
    vi.mocked(chatApi.readChatSettings).mockReturnValueOnce(fallback.promise);
    let current = true;
    const pending = controller.refreshSettings(() => current);
    current = false;
    fallback.resolve(settings("mod_enter"));
    await pending;
    expect(controller.settings?.configuration.behavior.sendKey).toBe("enter");
  });
});

describe("Chat stores of split panes", () => {
  const secondary = getChatStore("secondary");

  beforeEach(() => {
    localStorage.clear();
    setActiveVaultIdentity("vault-a");
  });

  afterEach(() => {
    setActiveVaultIdentity(null);
  });

  it("loads the secondary pane after the primary without loading shared state twice", async () => {
    await secondary.ensureLoaded();
    expect(chat.loaded).toBe(true);
    expect(secondary.loaded).toBe(true);
    expect(secondary.selectedChannelId).toBe("general");
    expect(secondary.settings).toBe(chat.settings);
    expect(chatApi.readChatSettings).toHaveBeenCalledOnce();
    expect(chatApi.recoverInterruptedChatTurns).toHaveBeenCalledOnce();
    expect(chatApi.recoverChatAssignmentDispatchJobs).toHaveBeenCalledOnce();
    await chat.ensureLoaded();
    expect(chatApi.discoverDefaultChatProviders).toHaveBeenCalledOnce();
  });

  it("keeps each pane's channel and remembers only the primary pane's for the next launch", async () => {
    await secondary.ensureLoaded();
    await secondary.selectChannel("other");
    expect(secondary.selectedChannelId).toBe("other");
    expect(chat.selectedChannelId).toBe("general");
    expect(readLastChatChannelId("project")).not.toBe("other");
    await chat.selectChannel("other");
    expect(readLastChatChannelId("project")).toBe("other");
  });

  it("rereads a channel in the other pane after a change through one pane", async () => {
    await secondary.ensureLoaded();
    vi.spyOn(chatApi, "setChatChannelRead").mockResolvedValue(channel());
    vi.spyOn(chatApi, "readChatChannel").mockResolvedValue(channel());
    const pageReads = vi.mocked(chatApi.readChatChannelPage).mock.calls.length;
    const scheduledVersion = chat.scheduledMessagesVersion;
    secondary.activeChannels = [{ ...channel(), unreadCount: 1 }, channel("other")];
    await secondary.markSelectedChannelRead();
    expect(chatApi.readChatChannel).toHaveBeenCalledWith("general");
    await vi.waitFor(() => expect(chat.scheduledMessagesVersion).toBe(scheduledVersion + 1));
    await vi.waitFor(() => expect(chatApi.readChatChannelPage).toHaveBeenCalledTimes(pageReads + 1));
    expect(secondary.scheduledMessagesVersion).toBe(scheduledVersion);
  });

  it("tells open push request cards to reread after a native organization change", async () => {
    await chat.ensureLoaded();
    const pushVersion = chat.pushRequestsVersion;
    const pageReads = vi.mocked(chatApi.readChatChannelPage).mock.calls.length;
    await chat.handleOrganizationChange();
    expect(chat.pushRequestsVersion).toBe(pushVersion + 1);
    expect(chatApi.readChatChannelPage).toHaveBeenCalledTimes(pageReads + 1);
  });

  it("applies changed shared settings to every pane's composer defaults", async () => {
    await secondary.ensureLoaded();
    const primaryDefaults = vi.spyOn(chat, "scheduleComposerDefaults");
    const secondaryDefaults = vi.spyOn(secondary, "scheduleComposerDefaults");
    chat.settings = settings("mod_enter");
    expect(primaryDefaults).toHaveBeenCalledOnce();
    expect(secondaryDefaults).toHaveBeenCalledOnce();
    expect(secondary.settings?.configuration.behavior.sendKey).toBe("mod_enter");
  });

  it("resets every pane and the shared state for another vault", async () => {
    await secondary.ensureLoaded();
    resetChatForVault();
    expect(chat.loaded).toBe(false);
    expect(secondary.loaded).toBe(false);
    expect(secondary.selectedChannelId).toBeNull();
    expect(secondary.settings).toBeNull();
  });
});

describe("Chat reply thread tabs", () => {
  beforeEach(() => {
    vi.mocked(chatApi.listChatNavigationChannels).mockResolvedValue([
      channel(), channel("other"), channel("elsewhere", "other-project"),
    ]);
    vi.spyOn(chatApi, "listChatChannels").mockImplementation(async (projectId) => (
      projectId === "project" ? [channel(), channel("other")] : [channel("elsewhere", "other-project")]
    ));
    vi.spyOn(chatApi, "readChatReplyThreadPage").mockRejectedValue(new Error("no reply thread"));
    vi.spyOn(chatApi, "setChatChannelRead").mockImplementation(async (channelId) => channel(channelId));
    vi.spyOn(chatApi, "readChatChannel").mockImplementation(async (channelId) => (
      channelId === "elsewhere" ? channel(channelId, "other-project") : channel(channelId)
    ));
    vi.spyOn(console, "error").mockImplementation(() => undefined);
  });

  it("keeps a restored reply thread tab when its project selection finishes after it", async () => {
    await chat.ensureLoaded();
    await chat.selectChannel("elsewhere");
    const projectSelection = chat.syncProjectSelection("project");
    const threadTab = chat.showReplyThreadTab("general", "reply-thread");
    await Promise.all([projectSelection, threadTab]);
    expect(chat.selectedChannelId).toBe("general");
    expect(chat.replyThreadTabId).toBe("reply-thread");
    expect(chat.openReplyThreadId).toBe("reply-thread");
  });

  it("keeps the shown channel of a project that is selected after it, and still lists the project's channels", async () => {
    vi.mocked(chatApi.listChatNavigationChannels).mockResolvedValue([
      channel(), channel("default-elsewhere", "other-project"), channel("elsewhere", "other-project"),
    ]);
    await chat.ensureLoaded();
    await chat.selectChannel("elsewhere");
    projects.selectedProjectId = "other-project";
    try {
      await chat.syncProjectSelection("other-project");
      expect(chat.selectedChannelId).toBe("elsewhere");
      const listed = chat.activeChannels;
      expect(listed.map(({ id }) => id).sort()).toEqual(["default-elsewhere", "elsewhere"]);

      await chat.syncProjectSelection("other-project");
      expect(chat.activeChannels).toBe(listed);
    } finally {
      projects.selectedProjectId = "project";
    }
  });

  it("reports a selection in the step that shows its channel, and never one that a later selection replaced", async () => {
    await chat.ensureLoaded();
    const shown: Array<string | null> = [];
    await chat.selectChannel("other", () => shown.push(chat.selectedChannelId));
    expect(shown).toEqual(["other"]);

    const replaced = vi.fn();
    vi.mocked(chatApi.listChatNavigationChannels).mockResolvedValue([]);
    const first = chat.selectChannel("unlisted", replaced);
    const second = chat.selectChannel("general", () => shown.push(chat.selectedChannelId));
    await Promise.all([first, second]);
    expect(replaced).not.toHaveBeenCalled();
    expect(shown).toEqual(["other", "general"]);
  });

  it("switches between a channel and its reply thread tab at once without rereading the channel", async () => {
    await chat.ensureLoaded();
    await chat.showReplyThreadTab("general", "reply-thread");
    const pageReads = vi.mocked(chatApi.readChatChannelPage).mock.calls.length;
    const toChannel = chat.selectChannel("general");
    expect(chat.replyThreadTabId).toBeNull();
    await toChannel;
    const toThread = chat.showReplyThreadTab("general", "reply-thread");
    expect(chat.replyThreadTabId).toBe("reply-thread");
    expect(chat.openReplyThreadId).toBe("reply-thread");
    await toThread;
    expect(chatApi.readChatChannelPage).toHaveBeenCalledTimes(pageReads);
  });

  it("opens the newest search result when an earlier one finishes its project selection after it", async () => {
    await chat.ensureLoaded();
    const searchResult = (channelId: string, projectId: string) => ({
      projectId, channelId, channelName: channelId, conversationId: `conversation-${channelId}`, replyThreadId: null,
      messageItemId: `message-${channelId}`, anchorCursor: "c001", authorParticipantId: null, authorKind: null,
      authorDisplayName: "User", excerpt: "Saved", createdAt: "2026-09-22T12:00:00Z",
    }) as ChatMessageSearchResultRead;
    const earlierProject = deferred<undefined>();
    projects.selectProject.mockImplementationOnce(() => earlierProject.promise);

    const earlier = chat.openMessageSearchResult(searchResult("elsewhere", "other-project"));
    await chat.openMessageSearchResult(searchResult("other", "project"));
    earlierProject.resolve(undefined);
    await earlier;

    expect(chat.selectedChannelId).toBe("other");
    expect(chat.messageAnchorId).toBe("message-other");
  });

  it("tells other windows about the channel an assignment was cancelled in after the person moved on", async () => {
    await chat.ensureLoaded();
    await chat.selectChannel("general");
    const communication = (chat as unknown as { communicationController: { replyThread: unknown } }).communicationController;
    communication.replyThread = { assignment: { id: "assignment", revision: 1 } };
    const cancelled = deferred<Awaited<ReturnType<typeof chatApi.cancelChatAssignment>>>();
    vi.spyOn(chatApi, "cancelChatAssignment").mockImplementationOnce(() => cancelled.promise);

    const cancelling = chat.cancelAssignment("assignment").catch(() => undefined);
    await chat.selectChannel("other");
    vi.mocked(publishChatChanges).mockClear();
    cancelled.resolve({} as Awaited<ReturnType<typeof chatApi.cancelChatAssignment>>);
    await cancelling;

    const published = vi.mocked(publishChatChanges).mock.calls.flatMap(([changes]) => [...(changes.channelIds ?? [])]);
    expect(published).toEqual(["general"]);
  });

  /** Shows the general channel with a working folder and a provider thread of its project selected. */
  async function showGeneralWithFolder(): Promise<void> {
    vi.mocked(chatApi.readChatProjectPrimaryWorkingFolder).mockResolvedValue({
      projectId: "project", workingFolderId: "folder", revision: 1,
    });
    await chat.ensureLoaded();
    await chat.selectChannel("general");
    chat.selectedThreadId = "thread-of-general";
    expect(chat.selectedWorkingFolderId).toBe("folder");
  }

  it("drops the previous project's folder and thread as soon as another project's channel shows", async () => {
    await showGeneralWithFolder();
    const primary = deferred<Awaited<ReturnType<typeof chatApi.readChatProjectPrimaryWorkingFolder>>>();
    vi.mocked(chatApi.readChatProjectPrimaryWorkingFolder).mockReturnValueOnce(primary.promise);

    const selection = chat.selectChannel("elsewhere");
    await vi.waitFor(() => expect(chat.selectedChannelId).toBe("elsewhere"));

    expect(chat.selectedWorkingFolderId).toBeNull();
    expect(chat.primaryWorkingFolder).toBeNull();
    expect(chat.selectedThreadId).toBeNull();
    expect(chat.draftThreadId).toBeNull();
    primary.resolve({ projectId: "other-project", workingFolderId: "other-folder", revision: 1 });
    await selection;
    expect(chat.selectedWorkingFolderId).toBe("other-folder");
  });

  it("leaves no previous project's folder selected when loading another project's channel fails", async () => {
    await showGeneralWithFolder();
    vi.mocked(chatApi.readChatProjectPrimaryWorkingFolder).mockRejectedValueOnce(new Error("no working folder"));
    vi.mocked(workingFolderApi.lastProjectWorkingFolder).mockRejectedValueOnce(new Error("device state unreadable"));

    await expect(chat.selectChannel("elsewhere")).rejects.toThrow("device state unreadable");

    expect(chat.selectedChannelId).toBe("elsewhere");
    expect(chat.selectedWorkingFolderId).toBeNull();
    expect(chat.selectedThreadId).toBeNull();
  });

  it("keeps the folder but drops the thread while another channel of the same project loads", async () => {
    await showGeneralWithFolder();
    const primary = deferred<Awaited<ReturnType<typeof chatApi.readChatProjectPrimaryWorkingFolder>>>();
    vi.mocked(chatApi.readChatProjectPrimaryWorkingFolder).mockReturnValueOnce(primary.promise);

    const selection = chat.selectChannel("other");
    await vi.waitFor(() => expect(chat.selectedChannelId).toBe("other"));

    expect(chat.selectedWorkingFolderId).toBe("folder");
    expect(chat.selectedThreadId).toBeNull();
    primary.resolve({ projectId: "project", workingFolderId: "folder", revision: 1 });
    await selection;
  });
});
