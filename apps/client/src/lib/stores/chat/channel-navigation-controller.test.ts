import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ChatChannelRead } from "$lib/chat/contracts";
import { ChatChannelNavigationController } from "./channel-navigation-controller.svelte";

vi.mock("$lib/vault/config", () => ({ getConfigKey: () => undefined, setConfigKey: () => undefined }));

const api = vi.hoisted(() => ({
  deleteChatChannel: vi.fn(),
  listChatChannels: vi.fn(),
  listChatNavigationChannels: vi.fn(),
}));

vi.mock("$lib/api/chat", () => ({
  deleteChatChannel: api.deleteChatChannel,
  listChatChannels: api.listChatChannels,
  listChatNavigationChannels: api.listChatNavigationChannels,
}));

function channel(id: string, projectId: string, name: string, archivedAt: string | null = null): ChatChannelRead {
  return {
    id,
    conversationId: `conversation-${id}`,
    projectId,
    name,
    topic: "",
    isDefault: false,
    memberships: [],
    messageCount: 0,
    unreadCount: 0,
    unreadReplyCount: 0,
    unseenFailure: false,
    audience: "project",
    latestPreview: null,
    lastActivityAt: "2026-01-01T00:00:00Z",
    attentionState: null,
    revision: 1,
    archivedAt,
    createdAt: "2026-01-01T00:00:00Z",
    updatedAt: "2026-01-01T00:00:00Z",
  };
}

function createController(currentProjectId: string | null): ChatChannelNavigationController {
  return new ChatChannelNavigationController({
    currentProjectId: () => currentProjectId,
    selectedChannelId: () => null,
    selectChannel: () => Promise.resolve(),
    clearSelection: () => undefined,
    onChanged: () => undefined,
  });
}

describe("ChatChannelNavigationController navigation refresh", () => {
  it("drops channels missing from a fresh listing and keeps the current project's channels sorted", () => {
    const controller = createController("project-a");
    controller.upsert(channel("general", "project-a", "general"));
    controller.upsert(channel("deleted", "project-a", "design"));

    controller.refreshNavigation([
      channel("general", "project-a", "general"),
      channel("added", "project-a", "backend"),
      channel("other", "project-b", "notes"),
    ]);

    expect(controller.activeChannels.map(({ id }) => id)).toEqual(["added", "general"]);
    expect(controller.find("deleted")).toBeNull();
  });

  it("finds an active channel of a project other than the current one, until a fresh listing drops it", () => {
    const controller = createController("project-a");
    controller.upsert(channel("other", "project-b", "notes"));

    expect(controller.activeChannels).toEqual([]);
    expect(controller.find("other")?.projectId).toBe("project-b");

    controller.refreshNavigation([channel("general", "project-a", "general")]);

    expect(controller.find("other")).toBeNull();
  });

  it("keeps loaded archived channels, which the active listing never includes, unless a listing shows them active again", () => {
    const controller = createController("project-a");
    controller.upsert(channel("old", "project-a", "old", "2026-01-02T00:00:00Z"));
    controller.upsert(channel("restored", "project-a", "restored", "2026-01-02T00:00:00Z"));

    controller.refreshNavigation([channel("restored", "project-a", "restored")]);

    expect(controller.archivedChannels.map(({ id }) => id)).toEqual(["old"]);
    expect(controller.activeChannels.map(({ id }) => id)).toEqual(["restored"]);
  });

  it("shows no active channels once the current project is gone", () => {
    const controller = createController(null);

    controller.refreshNavigation([channel("general", "project-a", "general")]);

    expect(controller.activeChannels).toEqual([]);
  });
});

describe("ChatChannelNavigationController archive loading", () => {
  let currentProjectId: string | null = "project-a";

  function controllerFollowingProject(): ChatChannelNavigationController {
    return new ChatChannelNavigationController({
      currentProjectId: () => currentProjectId,
      selectedChannelId: () => null,
      selectChannel: () => Promise.resolve(),
      clearSelection: () => undefined,
      onChanged: () => undefined,
    });
  }

  function deferredListing() {
    let resolve: (channels: ChatChannelRead[]) => void = () => undefined;
    const promise = new Promise<ChatChannelRead[]>((settle) => { resolve = settle; });
    return { promise, resolve };
  }

  beforeEach(() => {
    currentProjectId = "project-a";
    api.listChatChannels.mockReset();
  });

  it("stops showing archive loading once another project loads", async () => {
    const archived = deferredListing();
    api.listChatChannels.mockReturnValueOnce(archived.promise).mockResolvedValueOnce([]);
    const controller = controllerFollowingProject();

    const loading = controller.loadArchived("project-a");
    currentProjectId = "project-b";
    await controller.loadProject("project-b");
    archived.resolve([channel("old", "project-a", "old", "2026-01-02T00:00:00Z")]);
    await loading;

    expect(controller.archivedChannelsLoading).toBe(false);
    expect(controller.archivedChannels).toEqual([]);
  });

  it("keeps the latest archive listing when an earlier one finishes after it", async () => {
    const earlier = deferredListing();
    const later = deferredListing();
    api.listChatChannels.mockReturnValueOnce(earlier.promise).mockReturnValueOnce(later.promise);
    const controller = controllerFollowingProject();

    const first = controller.loadArchived("project-a");
    const second = controller.loadArchived("project-a");
    earlier.resolve([]);
    await first;
    expect(controller.archivedChannelsLoading).toBe(true);
    later.resolve([channel("old", "project-a", "old", "2026-01-02T00:00:00Z")]);
    await second;

    expect(controller.archivedChannelsLoading).toBe(false);
    expect(controller.archivedChannels.map(({ id }) => id)).toEqual(["old"]);
  });
});

describe("ChatChannelNavigationController open archive", () => {
  it("lists the loaded project's archive when the archive is open", async () => {
    const archivedChannel = channel("old", "project-a", "old", "2026-01-02T00:00:00Z");
    api.listChatChannels.mockReset();
    api.listChatChannels.mockImplementation(async (_projectId: string, archived: boolean) => archived ? [archivedChannel] : []);
    const controller = createController("project-a");
    controller.archiveOpen = true;

    await controller.loadProject("project-a");
    await Promise.resolve();

    expect(controller.archivedChannels.map(({ id }) => id)).toEqual(["old"]);
    expect(controller.archivedChannelsLoading).toBe(false);
  });
});

describe("ChatChannelNavigationController archive loading for another project", () => {
  it("ends archive loading when the listed project is no longer shown", async () => {
    let currentProjectId = "project-a";
    let resolve: (channels: ChatChannelRead[]) => void = () => undefined;
    api.listChatChannels.mockReset();
    api.listChatChannels.mockReturnValueOnce(new Promise<ChatChannelRead[]>((settle) => { resolve = settle; }));
    const controller = new ChatChannelNavigationController({
      currentProjectId: () => currentProjectId,
      selectedChannelId: () => null,
      selectChannel: () => Promise.resolve(),
      clearSelection: () => undefined,
      onChanged: () => undefined,
    });

    const loading = controller.loadArchived("project-a");
    currentProjectId = "project-b";
    resolve([]);
    await loading;

    expect(controller.archivedChannelsLoading).toBe(false);
    expect(controller.archivedChannels).toEqual([]);
  });
});

describe("ChatChannelNavigationController projects created after loading", () => {
  const general = (projectId: string) => channel(`general-${projectId}`, projectId, "general");

  beforeEach(() => {
    api.listChatNavigationChannels.mockReset();
  });

  it("reads the channels of a project navigation does not know, once for every caller", async () => {
    const controller = createController("project-a");
    controller.hydrateNavigation([general("project-a")]);
    api.listChatNavigationChannels.mockResolvedValue([general("project-a"), general("project-b")]);

    await controller.ensureProjects(["project-a"]);
    expect(api.listChatNavigationChannels).not.toHaveBeenCalled();

    await Promise.all([
      controller.ensureProjects(["project-a", "project-b"]),
      controller.ensureProjects(["project-a", "project-b"]),
    ]);

    expect(api.listChatNavigationChannels).toHaveBeenCalledTimes(1);
    expect(controller.channelsForProject("project-b").map(({ id }) => id)).toEqual(["general-project-b"]);
  });

  it("does not read a project with no active channel again", async () => {
    const controller = createController("project-a");
    controller.hydrateNavigation([general("project-a")]);
    api.listChatNavigationChannels.mockResolvedValue([general("project-a")]);

    await controller.ensureProjects(["project-a", "project-b"]);
    await controller.ensureProjects(["project-a", "project-b"]);

    expect(api.listChatNavigationChannels).toHaveBeenCalledTimes(1);
  });

  it("drops a read the vault left behind and reads again after a failure", async () => {
    const controller = createController(null);
    let resolve: (channels: ChatChannelRead[]) => void = () => undefined;
    api.listChatNavigationChannels.mockReturnValueOnce(new Promise<ChatChannelRead[]>((settle) => { resolve = settle; }));
    const late = controller.ensureProjects(["project-a"]);
    await Promise.resolve();
    controller.reset();
    resolve([general("project-a")]);
    await late;
    expect(controller.channelsForProject("project-a")).toEqual([]);

    api.listChatNavigationChannels.mockRejectedValueOnce(new Error("offline")).mockResolvedValueOnce([general("project-a")]);
    await expect(controller.ensureProjects(["project-a"])).rejects.toThrow("offline");
    await controller.ensureProjects(["project-a"]);
    expect(controller.channelsForProject("project-a")).toHaveLength(1);
  });
});

describe("ChatChannelNavigationController deleted channels", () => {
  const ARCHIVED_AT = "2026-01-02T00:00:00Z";
  const old = channel("old", "project-a", "old", ARCHIVED_AT);

  beforeEach(() => {
    api.deleteChatChannel.mockReset();
    api.listChatChannels.mockReset();
  });

  /** A controller showing `old`, with the archive of its project loaded for the view and for pickers. */
  async function controllerShowingOld() {
    const selected: string[] = [];
    const changed: string[] = [];
    const controller = new ChatChannelNavigationController({
      currentProjectId: () => "project-a",
      selectedChannelId: () => "old",
      selectChannel: (channelId) => {
        selected.push(channelId);
        return Promise.resolve();
      },
      clearSelection: () => undefined,
      onChanged: (channelId) => changed.push(channelId),
    });
    controller.upsert(channel("general", "project-a", "general"));
    api.listChatChannels.mockResolvedValue([old]);
    await controller.loadArchived("project-a");
    await controller.loadArchivedForPicker("project-a");
    return { controller, selected, changed };
  }

  it("leaves every listing, tells other windows, and moves the selection once deleted", async () => {
    const { controller, selected, changed } = await controllerShowingOld();

    await controller.delete(old);

    expect(api.deleteChatChannel).toHaveBeenCalledWith("old", 1);
    expect(controller.find("old")).toBeNull();
    expect(controller.archivedChannelsForProject("project-a")).toEqual([]);
    expect(changed).toEqual(["old"]);
    expect(selected).toEqual(["general"]);
  });

  it("stays listed when the delete fails", async () => {
    const { controller, selected, changed } = await controllerShowingOld();
    api.deleteChatChannel.mockRejectedValue(new Error("offline"));

    await expect(controller.delete(old)).rejects.toThrow("offline");

    expect(controller.find("old")).not.toBeNull();
    expect([...selected, ...changed]).toEqual([]);
  });

  it("drops a channel another device deleted from the loaded archives", async () => {
    const { controller } = await controllerShowingOld();
    api.listChatChannels.mockResolvedValue([]);

    await controller.refreshArchived();

    expect(controller.archivedChannels).toEqual([]);
    expect(controller.archivedChannelsForProject("project-a")).toEqual([]);
  });

  it("reads no archive nobody opened", async () => {
    await createController("project-a").refreshArchived();

    expect(api.listChatChannels).not.toHaveBeenCalled();
  });
});
