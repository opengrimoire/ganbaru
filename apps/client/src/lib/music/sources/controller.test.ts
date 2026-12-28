import { describe, expect, it, vi } from "vitest";
import { LocalizedError } from "$lib/i18n/user-errors";
import type { MusicRelinkPlanSummary,MusicSourceCollection } from "$lib/music/library/contracts";
import {
  spotifyPlaylistSourceFromId,
  spotifyTrackSourceFromId,
  youtubePlaylistSourceFromId,
  youtubeVideoSourceFromId,
} from "$lib/music/sources";
import type { MusicSourceRefreshController } from "./refresh";
import {
  createMusicSourcesController,
  type MusicSourcesControllerApi,
} from "./controller.svelte";

function refreshStub(): MusicSourceRefreshController {
  return {
    prepare: (targets) => ({
      id: 1,
      targets,
      localCount: targets.filter((target) => target.kind === "local-root").length,
      onlineCount: targets.filter((target) => target.kind !== "local-root").length,
      requiresNetworkConfirmation: targets.some((target) => target.kind !== "local-root"),
    }),
    run: vi.fn(async () => []),
    cancel: vi.fn(async () => undefined),
    statuses: () => [],
  };
}

/** Mirror the native derivation of a local root collection key closely enough for controller assertions. */
function rootCollectionId(rootId: string): string {
  return rootId.replace(/^root-/, "collection-");
}

function api(overrides: Partial<MusicSourcesControllerApi> = {}): MusicSourcesControllerApi {
  return {
    roots: vi.fn(async () => []),
    collections: vi.fn(async () => []),
    bindings: vi.fn(async () => []),
    rootDevices: vi.fn(async () => ({ thisDevice: { deviceId: "device-own", deviceLabel: null, ownDevice: true }, links: [] })),
    pickFolder: vi.fn(async () => null),
    detectDefaultFolder: vi.fn(async () => null),
    pickFile: vi.fn(async () => null),
    createRoot: vi.fn(async (request) => ({ id: rootCollectionId(request.rootId), version: 1 })),
    bindRoot: vi.fn(async (_vaultId, rootId, folderPath) => ({ rootId, folderPath, status: "available" as const })),
    clearBinding: vi.fn(async (_vaultId, rootId) => ({ rootId, folderPath: null, status: "unbound" as const })),
    previewItemRepair: vi.fn(async (itemId, filePath) => ({
      itemId, folderPath: filePath, relativePath: "track.flac", title: "Track", artist: "", album: "",
      durationMs: 1, fileSizeBytes: 1, lightweightFingerprint: "sample:1", strongFingerprint: "sha256:1",
      matchStrength: "exact" as const, reasons: ["match"],
    })),
    applyItemRepair: vi.fn(async (request) => ({ id: "repair-location", version: 1 })),
    undoItemRepair: vi.fn(async () => undefined),
    readLink: vi.fn(async () => ({ source: null, error: "unsupported" as const })),
    resolveYouTube: vi.fn(async (source) => ({
      kind: source.kind,
      videoId: source.kind === "youtube-video" ? source.videoId : source.videoId,
      playlistId: source.kind === "youtube-playlist" ? source.playlistId : null,
      title: source.title,
      channel: "Channel",
      durationMs: 120_000,
      videoIds: source.kind === "youtube-video" ? [source.videoId] : ["video-1", "video-2"],
      videos: (source.kind === "youtube-video" ? [source.videoId] : ["video-1", "video-2"]).map((videoId) => ({
        videoId,
        title: videoId,
        channel: "Channel",
        durationMs: source.kind === "youtube-video" ? 120_000 : null,
        metadataResolved: true,
      })),
      partial: false,
      duplicateCount: 0,
    })),
    youtubeDuplicateCount: vi.fn(async () => 0),
    resolveSpotify: vi.fn(async (source) => {
      const trackIds = source.kind === "spotify-track" ? [source.trackId] : ["track-1", "track-2"];
      return {
        kind: source.kind,
        playlistId: source.kind === "spotify-playlist" ? source.playlistId : null,
        title: "Spotify title",
        artist: "Artist",
        imageId: "playlist-cover",
        tracks: trackIds.map((trackId) => ({
          trackId, title: trackId, artist: "Artist", imageId: "cover", durationMs: 120_000, metadataResolved: true,
        })),
        partial: false,
        total: trackIds.length,
        readEnd: "complete" as const,
        duplicateCount: 0,
      };
    }),
    spotifyDuplicateCount: vi.fn(async () => 0),
    saveSpotifyTrack: vi.fn(async (request) => ({ id: request.trackId, version: 1 })),
    saveSpotifyPlaylist: vi.fn(async (request) => ({
      collectionId: `collection-${request.playlistId}`,
      canonicalItemCount: request.tracks.length,
      newlyDiscoveredCount: request.tracks.length,
      repeatedTrackCount: 0,
      generation: 1,
    })),
    saveYouTubeVideo: vi.fn(async (request) => ({ id: request.videoId, version: 1 })),
    saveYouTubePlaylist: vi.fn(async (request) => ({
      collectionId: `collection-${request.playlistId}`,
      canonicalItemCount: request.videoIds.length,
      newlyDiscoveredCount: request.videoIds.length,
      repeatedVideoCount: 0,
      generation: 1,
    })),
    removalImpact: vi.fn(async (collectionId) => ({
      collectionId, itemCount: 0, membershipCount: 0, sharedItemCount: 0,
      orphanedItemCount: 0, activeRefreshCount: 0,
    })),
    removeSource: vi.fn(async (request) => request.expectedImpact),
    createRelink: vi.fn(async (request) => ({
      id: request.planId, rootId: request.rootId, state: "ready" as const, exactCount: 0,
      likelyCount: 0, ambiguousCount: 0, missingCount: 0, newCount: 0,
      createdAtMs: request.createdAtMs, updatedAtMs: request.createdAtMs,
    })),
    relinkEntries: vi.fn(async (_planId, offset, limit) => ({ entries: [], totalCount: 0, offset, limit })),
    applyRelink: vi.fn(async (request) => ({
      id: request.planId, rootId: "root-1", state: "applied" as const, exactCount: 0,
      likelyCount: 0, ambiguousCount: 0, missingCount: 0, newCount: 0,
      createdAtMs: request.appliedAt, updatedAtMs: request.appliedAt,
    })),
    cancelRelink: vi.fn(async (planId, cancelledAt) => ({
      id: planId, rootId: "root-1", state: "cancelled" as const, exactCount: 0,
      likelyCount: 0, ambiguousCount: 0, missingCount: 0, newCount: 0,
      createdAtMs: cancelledAt, updatedAtMs: cancelledAt,
    })),
    ...overrides,
  };
}

function localCollection(id: string, localRootId: string): MusicSourceCollection {
  return {
    id,
    kind: "local-root",
    identityKey: `local-root:${localRootId}`,
    name: id,
    localRootId,
    youtubePlaylistId: null, spotifyPlaylistId: null, spotifyImageId: null, firstItemPictureId: null,
    discoveryEnabled: true,
    refreshState: "idle",
    lastSuccessfulRefreshAtMs: null,
    previousSuccessfulRefreshAtMs: null,
    lastRefreshErrorCode: null,
    snapshotGeneration: 0,
    createdAtMs: 1,
    updatedAtMs: 1,
    version: 1,
    removedAtMs: null,
  };
}

describe("MusicSourcesController", () => {
  it("loads roots, collections, and device bindings as one vault projection", async () => {
    const controller = createMusicSourcesController(api({
      roots: vi.fn(async () => [{ id: "root-1", name: "OST", createdAtMs: 1, updatedAtMs: 1, version: 1 }]),
      bindings: vi.fn(async () => [{ rootId: "root-1", folderPath: "/music/ost", status: "available" as const }]),
    }), () => 10, () => "id", refreshStub());
    controller.setVault("vault-1");
    expect(await controller.load()).toBe(true);
    expect(controller.loaded).toBe(true);
    expect(controller.roots[0]?.name).toBe("OST");
    expect(controller.bindings[0]?.folderPath).toBe("/music/ost");
  });

  it("preserves folder preview and reports duplicate relationships before writing", async () => {
    const createRoot = vi.fn(async (request: Parameters<MusicSourcesControllerApi["createRoot"]>[0]) => ({ id: rootCollectionId(request.rootId), version: 1 }));
    const controller = createMusicSourcesController(api({
      pickFolder: vi.fn(async () => ({ folderPath: "/music/ost", tracks: [], truncated: false })),
      createRoot,
    }), () => 10, () => "id", refreshStub());
    controller.setVault("vault-1");
    controller.bindings = [{ rootId: "root-1", folderPath: "/music/ost/", status: "available" }];
    const draft = await controller.chooseLocalFolder();
    expect(draft).toMatchObject({ name: "ost", relationship: "duplicate" });
    expect(createRoot).not.toHaveBeenCalled();
  });

  it("reselects an Android document tree without replacing the logical source", async () => {
    const collection = {
      id: "collection-1",
      kind: "local-root" as const,
      identityKey: "local-root:root-1",
      name: "Music",
      localRootId: "root-1",
      youtubePlaylistId: null, spotifyPlaylistId: null, spotifyImageId: null, firstItemPictureId: null,
      discoveryEnabled: true,
      refreshState: "idle" as const,
      lastSuccessfulRefreshAtMs: null,
      previousSuccessfulRefreshAtMs: null,
      lastRefreshErrorCode: null,
      snapshotGeneration: 0,
      createdAtMs: 1,
      updatedAtMs: 1,
      version: 1,
      removedAtMs: null,
    };
    const bindRoot = vi.fn(async (_vaultId: string, rootId: string, folderPath: string) => ({
      rootId,
      folderPath,
      status: "available" as const,
    }));
    const refresh = refreshStub();
    const controller = createMusicSourcesController(api({
      roots: vi.fn(async () => [{ id: "root-1", name: "Music", createdAtMs: 1, updatedAtMs: 1, version: 1 }]),
      collections: vi.fn(async () => [collection]),
      bindings: vi.fn(async () => [{ rootId: "root-1", folderPath: "content://new-tree", status: "available" as const }]),
      pickFolder: vi.fn(async () => ({ folderPath: "content://new-tree", tracks: [], truncated: false })),
      bindRoot,
    }), () => 20, () => "job-1", refresh);
    controller.setVault("vault-1");

    expect(await controller.reselectLocalRoot(collection)).toBe(true);
    expect(bindRoot).toHaveBeenCalledWith("vault-1", "root-1", "content://new-tree");
    expect(refresh.run).toHaveBeenCalledOnce();
    expect(refresh.prepare).toBeDefined();
  });

  it("lists only local sources whose folder is unusable on this device", () => {
    const controller = createMusicSourcesController(api(), () => 20, () => "id", refreshStub());
    controller.collections = [
      localCollection("never-linked", "never-root"),
      localCollection("moved", "moved-root"),
      localCollection("ready", "ready-root"),
      localCollection("loading", "loading-root"),
    ];
    controller.bindings = [
      { rootId: "never-root", folderPath: null, status: "unbound" },
      { rootId: "moved-root", folderPath: "/music/old", status: "missing" },
      { rootId: "ready-root", folderPath: "/music/ready", status: "available" },
    ];

    expect(controller.unlinkedLocalSources().map(({ collection, status }) => [collection.id, status])).toEqual([
      ["never-linked", "unbound"],
      ["moved", "missing"],
    ]);
    expect(controller.unlinkedLocalSources(["moved", "ready"]).map(({ collection }) => collection.id)).toEqual(["moved"]);
    expect(controller.prepareRefresh(["never-linked"]).targets).toEqual([]);
  });

  it("refreshes online playlists only on a device whose browser can read them", () => {
    const playlist = {
      ...localCollection("list-1", "unused"),
      kind: "youtube-playlist" as const,
      localRootId: null,
      youtubePlaylistId: "PL1", spotifyPlaylistId: null,
    };
    const songs = {
      ...localCollection("list-2", "unused"),
      kind: "spotify-playlist" as const,
      localRootId: null,
      spotifyPlaylistId: "5kQz7WmVb2TnRx9LpGc3Yd",
    };
    const targets = (readsOnlinePlaylists: boolean) => {
      const controller = createMusicSourcesController(api(), () => 20, () => "id", refreshStub(), readsOnlinePlaylists);
      controller.collections = [playlist, songs];
      return controller.prepareRefresh().targets.map((target) => target.collectionId);
    };

    expect(targets(true)).toEqual(["list-1", "list-2"]);
    expect(targets(false)).toEqual([]);
  });

  it("points this device at the relinked folder and scans it after applying the plan", async () => {
    const collection = localCollection("collection-1", "root-1");
    const bindRoot = vi.fn(async (_vaultId: string, rootId: string, folderPath: string) => ({
      rootId,
      folderPath,
      status: "available" as const,
    }));
    const refresh = refreshStub();
    const controller = createMusicSourcesController(api({
      collections: vi.fn(async () => [collection]),
      bindRoot,
    }), () => 20, () => "plan-1", refresh);
    controller.setVault("vault-1");

    await controller.planRelink("root-1", "/music/moved");
    await controller.applyRelink([]);

    expect(bindRoot).toHaveBeenCalledWith("vault-1", "root-1", "/music/moved");
    await vi.waitFor(() => expect(refresh.run).toHaveBeenCalledOnce());
    const [plan] = vi.mocked(refresh.run).mock.calls[0];
    expect(plan.targets).toEqual([expect.objectContaining({
      collectionId: "collection-1",
      request: expect.objectContaining({ rootId: "root-1", folderPath: "/music/moved" }),
    })]);
  });

  it("does not bind a folder when the relink plan was cancelled", async () => {
    const bindRoot = vi.fn();
    const controller = createMusicSourcesController(api({ bindRoot }), () => 20, () => "plan-1", refreshStub());
    controller.setVault("vault-1");

    await controller.planRelink("root-1", "/music/moved");
    await controller.cancelRelink();

    await expect(controller.applyRelink([])).rejects.toThrow("Choose the replacement folder again before applying the relink.");
    expect(bindRoot).not.toHaveBeenCalled();
  });

  it("cancels a relink plan that is still scanning and does not open it for review", async () => {
    let finishScan: (state: "ready" | "cancelled") => void = () => undefined;
    const createRelink = vi.fn((request: { planId: string; rootId: string; createdAtMs: number }) => new Promise<MusicRelinkPlanSummary>((resolve) => {
      finishScan = (state) => resolve({
        id: request.planId, rootId: request.rootId, state, exactCount: 0,
        likelyCount: 0, ambiguousCount: 0, missingCount: 0, newCount: 0,
        createdAtMs: request.createdAtMs, updatedAtMs: request.createdAtMs,
      });
    }));
    const cancelRelink = vi.fn(async (planId: string, cancelledAt: number) => ({
      id: planId, rootId: "root-1", state: "cancelled" as const, exactCount: 0,
      likelyCount: 0, ambiguousCount: 0, missingCount: 0, newCount: 0,
      createdAtMs: cancelledAt, updatedAtMs: cancelledAt,
    }));
    const relinkEntries = vi.fn(async (_planId: string, offset: number, limit: number) => ({ entries: [], totalCount: 0, offset, limit }));
    const controller = createMusicSourcesController(api({ createRelink, cancelRelink, relinkEntries }), () => 20, () => "plan-1", refreshStub());

    const planning = controller.planRelink("root-1", "/music/moved");
    expect(controller.relinkCancellable).toBe(true);
    await controller.cancelRelink();
    finishScan("cancelled");
    const plan = await planning;

    expect(cancelRelink).toHaveBeenCalledWith("plan-1", 20);
    expect(plan.state).toBe("cancelled");
    expect(relinkEntries).not.toHaveBeenCalled();
    expect(controller.relinkPlan).toBeNull();
    expect(controller.relinkCancellable).toBe(false);
  });

  it("surfaces a failed initial folder refresh instead of opening an empty review", async () => {
    const refresh = refreshStub();
    refresh.run = vi.fn(async (plan) => [{
      collectionId: plan.targets[0]?.collectionId ?? "collection-1",
      kind: "local-root" as const,
      name: "Music",
      state: "failed" as const,
      progress: null,
      tabProgress: null,
      error: "The Android music refresh could not be saved.",
    }]);
    const ids = ["root-1", "job-1"];
    const controller = createMusicSourcesController(
      api(),
      () => 20,
      () => ids.shift() ?? "id",
      refresh,
    );
    controller.setVault("vault-1");

    await expect(controller.addLocalFolder({
      folderPath: "content://music",
      tracks: [],
      truncated: false,
    }, "Music", true)).rejects.toThrow("Music could not be refreshed, so check that its folder or link is still available.");
    expect(controller.error).toBe("Music could not be refreshed, so check that its folder or link is still available.");
  });

  it("recovers only uninitialized local sources with an available folder grant", async () => {
    const controller = createMusicSourcesController(api(), () => 20, () => "job-1", refreshStub());
    controller.collections = [
      {
        id: "recover",
        kind: "local-root",
        identityKey: "local-root:recover-root",
        name: "Music",
        localRootId: "recover-root",
        youtubePlaylistId: null, spotifyPlaylistId: null, spotifyImageId: null, firstItemPictureId: null,
        discoveryEnabled: true,
        refreshState: "idle",
        lastSuccessfulRefreshAtMs: null,
        previousSuccessfulRefreshAtMs: null,
        lastRefreshErrorCode: null,
        snapshotGeneration: 0,
        createdAtMs: 1,
        updatedAtMs: 1,
        version: 1,
        removedAtMs: null,
      },
      {
        id: "ready",
        kind: "local-root",
        identityKey: "local-root:ready-root",
        name: "Ready",
        localRootId: "ready-root",
        youtubePlaylistId: null, spotifyPlaylistId: null, spotifyImageId: null, firstItemPictureId: null,
        discoveryEnabled: true,
        refreshState: "idle",
        lastSuccessfulRefreshAtMs: 10,
        previousSuccessfulRefreshAtMs: null,
        lastRefreshErrorCode: null,
        snapshotGeneration: 1,
        createdAtMs: 1,
        updatedAtMs: 10,
        version: 2,
        removedAtMs: null,
      },
    ];
    controller.bindings = [
      { rootId: "recover-root", folderPath: "content://music", status: "available" },
      { rootId: "ready-root", folderPath: "content://ready", status: "available" },
    ];

    const plan = controller.prepareUninitializedLocalRefresh();

    expect(plan.targets.map((target) => target.collectionId)).toEqual(["recover"]);
  });

  it("reads again after a running load when another is asked for meanwhile, so a sync change is not missed", async () => {
    const collection = localCollection("collection-1", "root-1");
    let releaseFirst!: () => void;
    const collections = vi.fn()
      .mockImplementationOnce(() => new Promise<MusicSourceCollection[]>((resolve) => { releaseFirst = () => resolve([]); }))
      .mockResolvedValue([collection]);
    const controller = createMusicSourcesController(api({ collections }), () => 10, () => "id", refreshStub());
    controller.setVault("vault-1");

    const first = controller.load();
    const second = controller.load();
    const third = controller.load();
    expect(second).toBe(third);
    releaseFirst();

    expect(await first).toBe(true);
    expect(await second).toBe(true);
    expect(collections).toHaveBeenCalledTimes(2);
    expect(controller.collections).toEqual([collection]);
  });

  it("does not finish loading sources before first-use folder detection finishes", async () => {
    let releaseDetection!: () => void;
    const detectDefaultFolder = vi.fn(() => new Promise<null>((resolve) => {
      releaseDetection = () => resolve(null);
    }));
    const controller = createMusicSourcesController(api({ detectDefaultFolder }), () => 10, () => "id", refreshStub());
    controller.setVault("vault-1");
    let settled = false;

    const loading = controller.load().then((result) => {
      settled = true;
      return result;
    });
    const concurrentLoad = controller.load();
    await vi.waitFor(() => expect(controller.preparingDefaultFolder).toBe(true));

    expect(settled).toBe(false);
    releaseDetection();
    expect(await loading).toBe(true);
    expect(await concurrentLoad).toBe(true);
    expect(controller.preparingDefaultFolder).toBe(false);
    expect(detectDefaultFolder).toHaveBeenCalledOnce();
  });

  it("automatically adopts and scans the system Music folder once when no local root exists", async () => {
    const detectDefaultFolder = vi.fn(async () => ({
      folderPath: "/home/user/Music",
      tracks: [{ path: "/home/user/Music/focus.flac", title: "focus", artworkPath: null }],
      truncated: false,
    }));
    const createRoot = vi.fn(async (request: Parameters<MusicSourcesControllerApi["createRoot"]>[0]) => ({ id: rootCollectionId(request.rootId), version: 1 }));
    const bindRoot = vi.fn(async (_vaultId: string, rootId: string, folderPath: string) => ({ rootId, folderPath, status: "available" as const }));
    const refresh = refreshStub();
    const ids = ["root-1", "job-1"];
    const controller = createMusicSourcesController(api({ detectDefaultFolder, createRoot, bindRoot }), () => 10, () => ids.shift() ?? "id", refresh);
    controller.setVault("vault-1");

    await controller.load();
    await vi.waitFor(() => expect(refresh.run).toHaveBeenCalledOnce());
    await controller.load();

    expect(detectDefaultFolder).toHaveBeenCalledOnce();
    expect(bindRoot).toHaveBeenCalledWith("vault-1", "root-1", "/home/user/Music");
    expect(createRoot).toHaveBeenCalledOnce();
    expect(controller.detectedDefaultFolder).toBeNull();
    expect(controller.preparingDefaultFolder).toBe(false);
    expect(controller.preparingDefaultFolderPath).toBe("/home/user/Music");
    expect(controller.firstUseSession).toBe(true);

    controller.completeFirstUseSession();

    expect(controller.firstUseSession).toBe(false);
  });

  it("does not detect a default folder when a local root already exists", async () => {
    const detectDefaultFolder = vi.fn(async () => null);
    const controller = createMusicSourcesController(api({
      roots: vi.fn(async () => [{ id: "root-1", name: "OST", createdAtMs: 1, updatedAtMs: 1, version: 1 }]),
      detectDefaultFolder,
    }), () => 10, () => "id", refreshStub());
    controller.setVault("vault-1");

    await controller.load();

    expect(detectDefaultFolder).not.toHaveBeenCalled();
    expect(controller.firstUseSession).toBe(false);
  });

  it("adds the detected Music folder with one confirmed action", async () => {
    const createRoot = vi.fn(async (request: Parameters<MusicSourcesControllerApi["createRoot"]>[0]) => ({ id: rootCollectionId(request.rootId), version: 1 }));
    const bindRoot = vi.fn(async (_vaultId: string, rootId: string, folderPath: string) => ({ rootId, folderPath, status: "available" as const }));
    const ids = ["root-1"];
    const controller = createMusicSourcesController(api({ createRoot, bindRoot }), () => 20, () => ids.shift()!, refreshStub());
    controller.setVault("vault-1");
    controller.detectedDefaultFolder = {
      folderPath: "/home/user/Music",
      tracks: [{ path: "/home/user/Music/focus.flac", title: "focus", artworkPath: null }],
      truncated: false,
    };

    expect(await controller.addDetectedDefaultFolder()).toBe("collection-1");
    expect(createRoot).toHaveBeenCalledWith(expect.objectContaining({
      rootId: "root-1",
      name: "Music",
    }));
    expect(bindRoot).toHaveBeenCalledWith("vault-1", "root-1", "/home/user/Music");
    expect(controller.detectedDefaultFolder).toBeNull();
  });

  it("prepares a chosen first-use folder through the default folder preparation state", async () => {
    const refresh = refreshStub();
    let finishRefresh: () => void = () => undefined;
    refresh.run = vi.fn(() => new Promise<[]>((resolve) => { finishRefresh = () => resolve([]); }));
    const ids = ["root-1", "job-1"];
    const controller = createMusicSourcesController(api(), () => 20, () => ids.shift() ?? "id", refresh);
    controller.setVault("vault-1");
    const selection = { folderPath: "content://music", tracks: [], truncated: false };

    const prepared = controller.prepareFirstUseFolder(selection, "Music");

    expect(controller.preparingDefaultFolder).toBe(true);
    expect(controller.preparingDefaultFolderPath).toBe("content://music");
    expect(await controller.prepareFirstUseFolder(selection, "Music")).toBeNull();
    await vi.waitFor(() => expect(refresh.run).toHaveBeenCalledOnce());
    finishRefresh();

    expect(await prepared).toBe("collection-1");
    expect(controller.preparingDefaultFolder).toBe(false);
    expect(controller.defaultFolderPreparationError).toBeNull();
  });

  it("reports a failed first-use folder preparation without rejecting", async () => {
    const controller = createMusicSourcesController(api({
      bindRoot: vi.fn(async () => { throw new Error("The folder grant was revoked."); }),
    }), () => 20, () => "id", refreshStub());
    controller.setVault("vault-1");

    expect(await controller.prepareFirstUseFolder({ folderPath: "content://music", tracks: [], truncated: false }, "Music")).toBeNull();
    expect(controller.preparingDefaultFolder).toBe(false);
    expect(controller.defaultFolderPreparationError).toBe("Your music folder could not be prepared, so try again or choose another folder.");
  });

  it("drops a detection failure from before a vault round trip so the newer detection stays in progress", async () => {
    const detections: Array<{ reject: (error: Error) => void }> = [];
    const detectDefaultFolder = vi.fn(() => new Promise<null>((_resolve, reject) => { detections.push({ reject }); }));
    const controller = createMusicSourcesController(api({ detectDefaultFolder }), () => 10, () => "id", refreshStub());
    controller.setVault("vault-1");
    void controller.load();
    await vi.waitFor(() => expect(detections).toHaveLength(1));

    controller.setVault("vault-2");
    controller.setVault("vault-1");
    void controller.load();
    await vi.waitFor(() => expect(detections).toHaveLength(2));
    detections[0]?.reject(new Error("late"));
    await Promise.resolve();
    await Promise.resolve();

    expect(controller.preparingDefaultFolder).toBe(true);
    expect(controller.defaultFolderPreparationError).toBeNull();
  });

  it("distinguishes videos from playlists and saves a resolved video", async () => {
    const saveYouTubeVideo = vi.fn(async (request: Parameters<MusicSourcesControllerApi["saveYouTubeVideo"]>[0]) => ({ id: request.videoId, version: 1 }));
    const controller = createMusicSourcesController(api({ saveYouTubeVideo }), () => 20, () => "id", refreshStub());
    const source = youtubeVideoSourceFromId("abcDEF_1234");
    const preview = await controller.resolveOnline(source);
    await controller.addOnline(preview!, "");
    expect(saveYouTubeVideo).toHaveBeenCalledWith(expect.objectContaining({
      videoId: "abcDEF_1234",
      resolutionState: "ready",
    }));
  });

  it("saves resolved playlist metadata with the playlist snapshot", async () => {
    const saveYouTubePlaylist = vi.fn(async (request: Parameters<MusicSourcesControllerApi["saveYouTubePlaylist"]>[0]) => ({
      collectionId: `collection-${request.playlistId}`,
      canonicalItemCount: request.videoIds.length,
      newlyDiscoveredCount: request.videoIds.length,
      repeatedVideoCount: 0,
      generation: 1,
    }));
    const controller = createMusicSourcesController(api({ saveYouTubePlaylist }), () => 20, () => "id", refreshStub());
    const source = youtubePlaylistSourceFromId("PLabcdef12345");
    const preview = await controller.resolveOnline(source);
    await controller.addOnline(preview!, "Focus soundtrack");

    expect(saveYouTubePlaylist).toHaveBeenCalledWith(expect.objectContaining({
      playlistId: "PLabcdef12345",
      name: "Focus soundtrack",
      videoIds: ["video-1", "video-2"],
      videos: [
        { videoId: "video-1", title: "video-1", channel: "Channel", durationMs: null },
        { videoId: "video-2", title: "video-2", channel: "Channel", durationMs: null },
      ],
    }));
  });

  it("saves a Spotify song, and one that could not be read without a made up name", async () => {
    const saveSpotifyTrack = vi.fn<MusicSourcesControllerApi["saveSpotifyTrack"]>(async (request) => ({ id: request.trackId, version: 1 }));
    const spotifyDuplicateCount = vi.fn(async () => 1);
    const controller = createMusicSourcesController(api({ saveSpotifyTrack, spotifyDuplicateCount }), () => 20, () => "id", refreshStub());
    const source = spotifyTrackSourceFromId("4PTG3Z6ehGkBFwjybzWkR8");
    const preview = await controller.resolveOnline(source);
    if (!preview || !("tracks" in preview)) throw new Error("expected a Spotify preview");
    expect(preview.duplicateCount).toBe(1);

    await controller.addOnline(preview, "");
    expect(saveSpotifyTrack).toHaveBeenLastCalledWith({
      trackId: "4PTG3Z6ehGkBFwjybzWkR8",
      title: "4PTG3Z6ehGkBFwjybzWkR8",
      artist: "Artist",
      imageId: "cover",
      durationMs: 120_000,
      resolutionState: "ready",
      resolvedAtMs: 20,
    });

    const unread = preview.tracks.map((track) => ({ ...track, metadataResolved: false }));
    await controller.addOnline({ ...preview, tracks: unread }, "");
    expect(saveSpotifyTrack).toHaveBeenLastCalledWith(expect.objectContaining({ title: "", resolutionState: "resolving" }));
  });

  it("saves a Spotify playlist under the chosen name with its songs in order", async () => {
    const calls: Parameters<MusicSourcesControllerApi["saveSpotifyPlaylist"]>[0][] = [];
    const base = api();
    const saveSpotifyPlaylist: MusicSourcesControllerApi["saveSpotifyPlaylist"] = (request) => {
      calls.push(request);
      return base.saveSpotifyPlaylist(request);
    };
    const controller = createMusicSourcesController(api({ saveSpotifyPlaylist }), () => 20, () => "id", refreshStub());
    const source = spotifyPlaylistSourceFromId("5kQz7WmVb2TnRx9LpGc3Yd");
    const preview = await controller.resolveOnline(source);
    await controller.addOnline(preview!, " Quiet songs ");

    expect(calls).toHaveLength(1);
    expect(calls[0]).toMatchObject({ playlistId: "5kQz7WmVb2TnRx9LpGc3Yd", name: "Quiet songs", imageId: "playlist-cover", partial: false });
    expect(calls[0]!.tracks.map((track) => track.trackId)).toEqual(["track-1", "track-2"]);
  });

  it("shows how far a playlist is read only while it is read", async () => {
    const seen: unknown[] = [];
    const base = api();
    const resolveSpotify = vi.fn<MusicSourcesControllerApi["resolveSpotify"]>(async (source, signal, onProgress) => {
      seen.push(controller.resolutionProgress);
      onProgress?.({ phase: "reading", read: 30, total: 47, hidden: false });
      seen.push(controller.resolutionProgress);
      return base.resolveSpotify(source, signal);
    });
    const controller = createMusicSourcesController(api({ resolveSpotify }), () => 20, () => "id", refreshStub());
    const source = spotifyPlaylistSourceFromId("5kQz7WmVb2TnRx9LpGc3Yd");
    await controller.resolveOnline(source);

    expect(seen).toEqual([null, { phase: "reading", read: 30, total: 47, hidden: false }]);
    expect(controller.resolutionProgress).toBeNull();
  });

  it("reads a typed link and explains one that leads to nothing", async () => {
    const source = youtubeVideoSourceFromId("abcDEF_1234");
    const readLink = vi.fn<MusicSourcesControllerApi["readLink"]>()
      .mockResolvedValueOnce({ source, error: null })
      .mockResolvedValueOnce({ source: null, error: "unsupported" })
      .mockResolvedValueOnce({ source: null, error: "unsupported-spotify-link" })
      .mockRejectedValueOnce(new Error("no answer"));
    const controller = createMusicSourcesController(api({ readLink }), () => 20, () => "id", refreshStub());

    expect(await controller.parseOnlineInput("https://youtu.be/abcDEF_1234")).toEqual({ source, error: null });
    expect(readLink).toHaveBeenLastCalledWith("https://youtu.be/abcDEF_1234");
    expect(await controller.parseOnlineInput("music")).toEqual({ source: null, error: "Enter a YouTube or Spotify link." });
    expect((await controller.parseOnlineInput("spotify:artist:1")).error).toContain("Spotify");
    expect(await controller.parseOnlineInput("https://youtu.be/abcDEF_1234"))
      .toEqual({ source: null, error: "The link could not be read, so try again." });
  });

  it("cancels an obsolete YouTube resolution without exposing its result", async () => {
    let release!: () => void;
    const resolveYouTube = vi.fn(async (source: Parameters<MusicSourcesControllerApi["resolveYouTube"]>[0], signal: AbortSignal) => {
      await new Promise<void>((resolve, reject) => {
        release = resolve;
        signal.addEventListener("abort", () => reject(new DOMException("cancelled", "AbortError")), { once: true });
      });
      return {
        kind: source.kind,
        videoId: null,
        playlistId: null,
        title: "Late",
        channel: "",
        durationMs: null,
        videoIds: [],
        videos: [],
        partial: false,
        duplicateCount: 0,
      };
    });
    const controller = createMusicSourcesController(api({ resolveYouTube }), () => 20, () => "id", refreshStub());
    const source = youtubeVideoSourceFromId("abcDEF_1234");
    const pending = controller.resolveOnline(source);
    controller.cancelResolution();
    release();
    expect(await pending).toBeNull();
    expect(controller.onlinePreview).toBeNull();
  });

  it("reports resolving until the newest YouTube resolution settles and exposes only its result", async () => {
    const releases: Array<() => void> = [];
    const resolveYouTube = vi.fn(async (source: Parameters<MusicSourcesControllerApi["resolveYouTube"]>[0]) => {
      await new Promise<void>((resolve) => { releases.push(resolve); });
      return {
        kind: source.kind, videoId: null, playlistId: null, title: `Title ${releases.length}`, channel: "",
        durationMs: null, videoIds: [], videos: [], partial: false, duplicateCount: 0,
      };
    });
    const controller = createMusicSourcesController(api({ resolveYouTube }), () => 20, () => "id", refreshStub());
    const source = youtubeVideoSourceFromId("abcDEF_1234");

    const first = controller.resolveOnline(source);
    expect(controller.resolving).toBe(true);
    const second = controller.resolveOnline(source);
    releases[0]!();
    expect(await first).toBeNull();
    expect(controller.resolving).toBe(true);
    expect(controller.onlinePreview).toBeNull();

    releases[1]!();
    const preview = await second;
    expect(preview?.title).toBe("Title 2");
    expect(controller.onlinePreview).toEqual(preview);
    expect(controller.resolving).toBe(false);
  });

  it("surfaces a failed YouTube resolution and clears it when the next one starts", async () => {
    const resolveYouTube = vi.fn<MusicSourcesControllerApi["resolveYouTube"]>()
      .mockRejectedValueOnce(new Error("offline"));
    const controller = createMusicSourcesController(api({ resolveYouTube }), () => 20, () => "id", refreshStub());
    const source = youtubeVideoSourceFromId("abcDEF_1234");

    expect(await controller.resolveOnline(source)).toBeNull();
    expect(controller.resolving).toBe(false);
    expect(controller.resolutionError).not.toBeNull();
    expect(controller.onlinePreview).toBeNull();

    const pending = controller.resolveOnline(source);
    expect(controller.resolutionError).toBeNull();
    controller.cancelResolution();
    expect(controller.resolving).toBe(false);
    await pending;
    expect(controller.resolutionError).toBeNull();
  });

  it("tells a playlist that needs YouTube access apart from other failures", async () => {
    const resolveYouTube = vi.fn<MusicSourcesControllerApi["resolveYouTube"]>()
      .mockRejectedValueOnce(new LocalizedError("Turn it on", { cause: "access-needed" }))
      .mockRejectedValueOnce(new Error("offline"));
    const controller = createMusicSourcesController(api({ resolveYouTube }), () => 20, () => "id", refreshStub());
    const source = youtubeVideoSourceFromId("abcDEF_1234");
    expect(controller.resolutionNeedsAccess).toBe(false);

    await controller.resolveOnline(source);
    expect(controller.resolutionNeedsAccess).toBe(true);

    await controller.resolveOnline(source);
    expect(controller.resolutionError).not.toBeNull();
    expect(controller.resolutionNeedsAccess).toBe(false);
  });

  it("keeps a resolved preview when a later cancel finds nothing running", async () => {
    const controller = createMusicSourcesController(api(), () => 20, () => "id", refreshStub());
    const source = youtubeVideoSourceFromId("abcDEF_1234");
    const preview = await controller.resolveOnline(source);

    controller.cancelResolution();

    expect(preview).not.toBeNull();
    expect(controller.onlinePreview).toEqual(preview);
    expect(controller.resolving).toBe(false);
  });

  it("applies a confirmed item repair as another location and can undo it", async () => {
    const applyItemRepair = vi.fn(async (request: Parameters<MusicSourcesControllerApi["applyItemRepair"]>[0]) => ({ id: "repair-location", version: 1 }));
    const bindRoot = vi.fn(async (_vaultId: string, rootId: string, folderPath: string) => ({ rootId, folderPath, status: "available" as const }));
    const undoItemRepair = vi.fn(async () => undefined);
    const clearBinding = vi.fn(async (_vaultId: string, rootId: string) => ({ rootId, folderPath: null, status: "unbound" as const }));
    const ids = ["repair-root"];
    const controller = createMusicSourcesController(api({ applyItemRepair, bindRoot, undoItemRepair, clearBinding }), () => 30, () => ids.shift()!, refreshStub());
    controller.setVault("vault-1");
    controller.itemRepairPreview = {
      itemId: "item-1", folderPath: "/music/recovered", relativePath: "track.flac",
      title: "Track", artist: "", album: "", durationMs: 1, fileSizeBytes: 1,
      lightweightFingerprint: "sample:1", strongFingerprint: "sha256:1",
      matchStrength: "weak", reasons: ["weak"],
    };

    await controller.applyItemRepair(true);
    expect(applyItemRepair).toHaveBeenCalledWith(expect.objectContaining({
      itemId: "item-1",
      acceptWeakMismatch: true,
    }));
    expect(bindRoot).toHaveBeenCalledWith("vault-1", "repair-root", "/music/recovered");
    await controller.undoItemRepair();
    expect(undoItemRepair).toHaveBeenCalledWith("repair-location", "repair-root");
    expect(clearBinding).toHaveBeenCalledWith("vault-1", "repair-root");
  });

  it("ends a source load that a vault switch supersedes", async () => {
    let resolveRoots!: (roots: []) => void;
    const controller = createMusicSourcesController(api({
      roots: vi.fn(() => new Promise<[]>((resolve) => { resolveRoots = resolve; })),
    }), () => 10, () => "id", refreshStub());
    controller.setVault("vault-1");
    const loading = controller.load();
    expect(controller.busy).toBe(true);

    controller.setVault("vault-2");
    expect(controller.busy).toBe(false);
    resolveRoots([]);
    expect(await loading).toBe(false);
    expect(controller.busy).toBe(false);
    expect(controller.loaded).toBe(false);
  });

  it("keeps a refresh failure from the previous vault off the next vault", async () => {
    const refresh = refreshStub();
    let resolveRun!: (statuses: Awaited<ReturnType<MusicSourceRefreshController["run"]>>) => void;
    refresh.run = vi.fn(() => new Promise<Awaited<ReturnType<MusicSourceRefreshController["run"]>>>((resolve) => { resolveRun = resolve; }));
    const controller = createMusicSourcesController(api(), () => 20, () => "id", refresh);
    controller.setVault("vault-1");
    const running = controller.runRefresh(refresh.prepare([]), true);

    controller.setVault("vault-2");
    resolveRun([{
      collectionId: "collection-1",
      kind: "local-root",
      name: "Music",
      state: "failed",
      progress: null,
      tabProgress: null,
      error: "The refresh failed.",
    }]);
    await running;
    expect(controller.error).toBeNull();
  });
});
