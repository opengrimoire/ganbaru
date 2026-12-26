import {
  detectDefaultMusicFolder,
  pickMediaFile,
  pickMediaFolder,
  type MediaFolderSelection,
  type MusicTabReadProgress,
  type MusicTabService,
} from "$lib/api/music";
import {
  applyMusicRelinkPlan,
  applyMusicItemRepair,
  applyMusicSpotifyPlaylistSnapshot,
  applyMusicYouTubePlaylistSnapshot,
  cancelMusicRelinkPlan,
  clearLocalRootBinding,
  createMusicLocalRoot,
  createMusicRelinkPlan,
  getLocalRootBindings,
  getMusicLocalRootDevices,
  getMusicLocalRoots,
  getMusicRelinkPlanEntries,
  getMusicSourceCollections,
  getMusicSourceRemovalImpact,
  getMusicSpotifyDuplicateCount,
  getMusicYouTubeDuplicateCount,
  removeMusicSource,
  previewMusicItemRepair,
  setLocalRootBinding,
  upsertMusicSpotifyTrack,
  upsertMusicYouTubeVideo,
  undoMusicItemRepair,
} from "$lib/api/music-library";
import {
  type LocalRootBinding,
  type MusicLocalRootDevices,
  type LocalRootBindingStatus,
  type MusicLocalRoot,
  type MusicItemRepairPreview,
  type MusicRelinkDecision,
  type MusicRelinkPlanEntry,
  type MusicRelinkPlanSummary,
  type MusicSourceCollection,
  type MusicSourceRemovalImpact,
} from "$lib/music/library/contracts";
import {
  musicFolderDisplayName,
  musicFolderRelationship,
  type MusicLocalSourceSelection,
} from "./drafts";
import {
  createMusicSourceRefreshController,
  type MusicOnlineRefreshTarget,
  type MusicSourceRefreshPlan,
  type MusicSourceRefreshController,
  type MusicSourceRefreshStatus,
  type MusicSourceRefreshTarget,
} from "./refresh";
import {
  parseMusicSourceInput,
  spotifyPlaylistSourceFromId,
  type OnlineMusicSource,
  type YouTubePlaylistSource,
  type YouTubeVideoSource,
} from "$lib/music/sources";
import { notifyMusicLibraryChanged } from "$lib/music/library/events";
import { musicErrorMessage, musicSourceInputErrorMessage } from "$lib/music/user-errors";
import { LocalizedError } from "$lib/i18n/user-errors";
import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
import { translate } from "$lib/i18n/translator.svelte";
import {
  resolveMusicYouTubeSource,
  type MusicYouTubeSourcePreview,
} from "./youtube-source-resolver";
import {
  resolveMusicSpotifySource,
  type MusicSpotifyResolutionSource,
  type MusicSpotifySourcePreview,
} from "./spotify-source-resolver";
import { isMusicTabAccessNeeded } from "./tab-read";
import {
  IDLE_ONLINE_RESOLUTION,
  isCurrentOnlineResolution,
  transitionOnlineResolution,
  type MusicOnlineSourcePreview,
  type OnlineResolutionState,
  isYouTubeSourcePreview,
  stoppedReadMessage,
} from "./online-resolution-state";

/**
 * Where the first-use folder preparation stands. `detecting` asks the system for its Music folder, `preparing` adds and
 * scans a detected or chosen folder, and `idle` and `failed` keep the last folder path for the preparing screen.
 */
export type FirstUseFolderState =
  | { phase: "idle"; folderPath: string | null }
  | { phase: "detecting" }
  | { phase: "preparing"; origin: "detected" | "chosen"; folderPath: string }
  | { phase: "failed"; folderPath: string | null; error: string };

const IDLE_FIRST_USE_FOLDER: FirstUseFolderState = { phase: "idle", folderPath: null };

/** A local source this device cannot scan until the user chooses its folder. */
export interface UnlinkedMusicSource {
  collection: MusicSourceCollection;
  /** `unbound` when no folder was chosen on this device, `missing` when the chosen folder is gone. */
  status: Exclude<LocalRootBindingStatus, "available">;
}

export interface MusicSourcesControllerApi {
  roots(offset: number, limit: number): Promise<MusicLocalRoot[]>;
  collections(offset: number, limit: number): Promise<MusicSourceCollection[]>;
  bindings(vaultId: string, rootIds: string[]): Promise<LocalRootBinding[]>;
  rootDevices(vaultId: string): Promise<MusicLocalRootDevices>;
  pickFolder(): Promise<MediaFolderSelection | null>;
  detectDefaultFolder(): Promise<MediaFolderSelection | null>;
  pickFile(): Promise<string | null>;
  createRoot(request: Parameters<typeof createMusicLocalRoot>[0]): ReturnType<typeof createMusicLocalRoot>;
  bindRoot(vaultId: string, rootId: string, folderPath: string): ReturnType<typeof setLocalRootBinding>;
  clearBinding(vaultId: string, rootId: string): ReturnType<typeof clearLocalRootBinding>;
  previewItemRepair(itemId: string, filePath: string): ReturnType<typeof previewMusicItemRepair>;
  applyItemRepair(request: Parameters<typeof applyMusicItemRepair>[0]): ReturnType<typeof applyMusicItemRepair>;
  undoItemRepair(locationId: string, rootId: string): ReturnType<typeof undoMusicItemRepair>;
  resolveYouTube(
    source: YouTubeVideoSource | YouTubePlaylistSource,
    signal: AbortSignal,
    onProgress?: (progress: MusicTabReadProgress) => void,
  ): Promise<MusicYouTubeSourcePreview>;
  youtubeDuplicateCount(videoIds: string[]): Promise<number>;
  saveYouTubeVideo(request: Parameters<typeof upsertMusicYouTubeVideo>[0]): ReturnType<typeof upsertMusicYouTubeVideo>;
  saveYouTubePlaylist(request: Parameters<typeof applyMusicYouTubePlaylistSnapshot>[0]): ReturnType<typeof applyMusicYouTubePlaylistSnapshot>;
  resolveSpotify(
    source: MusicSpotifyResolutionSource,
    signal: AbortSignal,
    onProgress?: (progress: MusicTabReadProgress) => void,
  ): Promise<MusicSpotifySourcePreview>;
  spotifyDuplicateCount(trackIds: string[]): Promise<number>;
  saveSpotifyTrack(request: Parameters<typeof upsertMusicSpotifyTrack>[0]): ReturnType<typeof upsertMusicSpotifyTrack>;
  saveSpotifyPlaylist(request: Parameters<typeof applyMusicSpotifyPlaylistSnapshot>[0]): ReturnType<typeof applyMusicSpotifyPlaylistSnapshot>;
  removalImpact(collectionId: string): Promise<MusicSourceRemovalImpact>;
  removeSource(request: Parameters<typeof removeMusicSource>[0]): ReturnType<typeof removeMusicSource>;
  createRelink(request: Parameters<typeof createMusicRelinkPlan>[0]): Promise<MusicRelinkPlanSummary>;
  relinkEntries(planId: string, offset: number, limit: number): Promise<{ entries: MusicRelinkPlanEntry[]; totalCount: number; offset: number; limit: number }>;
  applyRelink(request: Parameters<typeof applyMusicRelinkPlan>[0]): Promise<MusicRelinkPlanSummary>;
  cancelRelink(planId: string, cancelledAt: number): Promise<MusicRelinkPlanSummary>;
}

const defaultApi: MusicSourcesControllerApi = {
  roots: getMusicLocalRoots,
  collections: getMusicSourceCollections,
  bindings: getLocalRootBindings,
  rootDevices: getMusicLocalRootDevices,
  pickFolder: pickMediaFolder,
  detectDefaultFolder: detectDefaultMusicFolder,
  pickFile: pickMediaFile,
  createRoot: createMusicLocalRoot,
  bindRoot: setLocalRootBinding,
  clearBinding: clearLocalRootBinding,
  previewItemRepair: previewMusicItemRepair,
  applyItemRepair: applyMusicItemRepair,
  undoItemRepair: undoMusicItemRepair,
  resolveYouTube: resolveMusicYouTubeSource,
  youtubeDuplicateCount: getMusicYouTubeDuplicateCount,
  saveYouTubeVideo: upsertMusicYouTubeVideo,
  saveYouTubePlaylist: applyMusicYouTubePlaylistSnapshot,
  resolveSpotify: resolveMusicSpotifySource,
  spotifyDuplicateCount: getMusicSpotifyDuplicateCount,
  saveSpotifyTrack: upsertMusicSpotifyTrack,
  saveSpotifyPlaylist: applyMusicSpotifyPlaylistSnapshot,
  removalImpact: getMusicSourceRemovalImpact,
  removeSource: removeMusicSource,
  createRelink: createMusicRelinkPlan,
  relinkEntries: getMusicRelinkPlanEntries,
  applyRelink: applyMusicRelinkPlan,
  cancelRelink: cancelMusicRelinkPlan,
};

function refreshFailure(statuses: readonly MusicSourceRefreshStatus[]): string | null {
  const failed = statuses.find((status) => status.state === "failed");
  return failed ? translate("music.errors.sourceRefreshFailed", failed.name) : null;
}

export class MusicSourcesController {
  vaultId = $state<string | null>(null);
  roots = $state<MusicLocalRoot[]>([]);
  collections = $state<MusicSourceCollection[]>([]);
  bindings = $state<LocalRootBinding[]>([]);
  /** Devices with a folder linked for each local root, this device included. */
  rootDevices = $state<MusicLocalRootDevices | null>(null);
  refreshStatuses = $state<Record<string, MusicSourceRefreshStatus>>({});
  busy = $state(false);
  loaded = $state(false);
  error = $state<string | null>(null);
  private resolution = $state.raw<OnlineResolutionState>(IDLE_ONLINE_RESOLUTION);
  removalImpact = $state<MusicSourceRemovalImpact | null>(null);
  relinkPlan = $state<MusicRelinkPlanSummary | null>(null);
  relinkEntries = $state<MusicRelinkPlanEntry[]>([]);
  private relinkFolderPath: string | null = null;
  private planningRelinkId: string | null = null;
  itemRepairPreview = $state<MusicItemRepairPreview | null>(null);
  itemRepairApplied = $state<{ locationId: string; rootId: string } | null>(null);
  detectedDefaultFolder = $state<MediaFolderSelection | null>(null);
  addingDefaultFolder = $state(false);
  /** Each async step advances only the variant it started from, so a vault switch or a newer choice drops it. */
  firstUseFolder = $state.raw<FirstUseFolderState>(IDLE_FIRST_USE_FOLDER);
  firstUseSession = $state(false);

  private readonly api: MusicSourcesControllerApi;
  private readonly now: () => number;
  private readonly id: () => string;
  private readonly refresh: MusicSourceRefreshController;
  private loadGeneration = 0;
  private pendingLoad: Promise<boolean> | null = null;
  /** A load asked for while another runs, which starts once that one ends. */
  private queuedLoad: Promise<boolean> | null = null;
  /** Set once detection ran or the person declined, chose, or added a folder, so detection never runs twice. */
  private defaultFolderSettled = false;

  constructor(
    api: MusicSourcesControllerApi = defaultApi,
    now: () => number = Date.now,
    id: () => string = () => crypto.randomUUID(),
    refreshOverride: MusicSourceRefreshController | null = null,
    /** Whether this device has a browser that reads playlists. */
    private readonly readsOnlinePlaylists = platformHasCapability(BUILD_PLATFORM_PROFILE, "music.youtube"),
  ) {
    this.api = api;
    this.now = now;
    this.id = id;
    this.refresh = refreshOverride ?? createMusicSourceRefreshController(
      async (target, signal, onProgress) => {
        try {
          return await this.refreshOnlinePlaylist(target, signal, onProgress);
        } catch (error) {
          if (signal.aborted) throw error;
          throw new LocalizedError(musicErrorMessage(error, translate("music.errors.sourceRefreshFailed", target.name)), { cause: error });
        }
      },
      {
        onStatus: (status) => {
          this.refreshStatuses[status.collectionId] = status;
        },
      },
    );
  }

  /** Whether an online link is being resolved. */
  get resolving(): boolean {
    return this.resolution.phase === "resolving";
  }

  /** How far the read of a playlist in the browser is, or was when it failed; `null` before it reports anything. */
  get resolutionProgress(): MusicTabReadProgress | null {
    return this.resolution.phase === "resolving" || this.resolution.phase === "failed" ? this.resolution.progress : null;
  }

  /** Why the last resolution failed, or `null`. */
  get resolutionError(): string | null {
    return this.resolution.phase === "failed" ? this.resolution.error : null;
  }

  /** Whether the last resolution failed because the browser extension may not use the service yet. */
  get resolutionNeedsAccess(): boolean {
    return this.resolution.phase === "failed" && this.resolution.needsAccess;
  }

  /** The last resolved preview, or `null`. */
  get onlinePreview(): MusicOnlineSourcePreview | null {
    return this.resolution.phase === "resolved" ? this.resolution.preview : null;
  }

  /** Whether the system Music folder is being detected or the detected folder is being added. */
  get detectingDefaultFolder(): boolean {
    const state = this.firstUseFolder;
    return state.phase === "detecting" || (state.phase === "preparing" && state.origin === "detected");
  }

  /** Whether a first-use folder is being detected, added, or scanned. */
  get preparingDefaultFolder(): boolean {
    return this.firstUseFolder.phase === "detecting" || this.firstUseFolder.phase === "preparing";
  }

  /** The folder the preparing screen names, kept after preparation ends. */
  get preparingDefaultFolderPath(): string | null {
    return this.firstUseFolder.phase === "detecting" ? null : this.firstUseFolder.folderPath;
  }

  /** Why the last first-use folder preparation failed, or `null`. */
  get defaultFolderPreparationError(): string | null {
    return this.firstUseFolder.phase === "failed" ? this.firstUseFolder.error : null;
  }

  setVault(vaultId: string | null): void {
    const normalized = vaultId?.trim() || null;
    if (normalized === this.vaultId) return;
    this.vaultId = normalized;
    this.loadGeneration += 1;
    this.pendingLoad = null;
    this.queuedLoad = null;
    this.cancelResolution();
    this.roots = [];
    this.collections = [];
    this.bindings = [];
    this.rootDevices = null;
    this.refreshStatuses = {};
    this.error = null;
    this.loaded = false;
    this.busy = false;
    this.detectedDefaultFolder = null;
    this.addingDefaultFolder = false;
    this.firstUseFolder = IDLE_FIRST_USE_FOLDER;
    this.firstUseSession = false;
    this.defaultFolderSettled = false;
  }

  /**
   * Reloads the sources projection. A load asked for while another runs waits for it and then reads again, since the
   * running one may have read before the change that prompted the request; requests made meanwhile share that load.
   */
  load(): Promise<boolean> {
    const running = this.pendingLoad;
    if (!running) return this.startLoad();
    if (this.queuedLoad) return this.queuedLoad;
    const settled = (): void => undefined;
    const queued = running.then(settled, settled).then(() => {
      if (this.queuedLoad !== queued) return false;
      this.queuedLoad = null;
      return this.startLoad();
    });
    this.queuedLoad = queued;
    return queued;
  }

  private startLoad(): Promise<boolean> {
    const task = this.loadProjection();
    this.pendingLoad = task;
    void task.then(() => {
      if (this.pendingLoad === task) this.pendingLoad = null;
    }, () => {
      if (this.pendingLoad === task) this.pendingLoad = null;
    });
    return task;
  }

  private async loadProjection(): Promise<boolean> {
    if (!this.vaultId) return false;
    const generation = ++this.loadGeneration;
    const vaultId = this.vaultId;
    this.busy = true;
    this.error = null;
    try {
      const [roots, collections] = await Promise.all([
        this.api.roots(0, 500),
        this.api.collections(0, 500),
      ]);
      const [bindings, rootDevices] = await Promise.all([
        this.api.bindings(vaultId, roots.map((root) => root.id)),
        this.api.rootDevices(vaultId),
      ]);
      if (generation !== this.loadGeneration || vaultId !== this.vaultId) return false;
      this.roots = roots;
      this.collections = collections;
      this.bindings = bindings;
      this.rootDevices = rootDevices;
      if (roots.length === 0 && !this.defaultFolderSettled) {
        this.firstUseSession = true;
        await this.detectSystemMusicFolder();
      } else if (roots.length > 0) {
        this.detectedDefaultFolder = null;
      }
      return true;
    } catch (error) {
      if (generation !== this.loadGeneration || vaultId !== this.vaultId) return false;
      this.error = musicErrorMessage(error, translate("music.errors.sourcesLoadFailed"));
      return false;
    } finally {
      if (generation === this.loadGeneration) {
        this.busy = false;
        this.loaded = true;
      }
    }
  }

  async detectSystemMusicFolder(): Promise<MediaFolderSelection | null> {
    if (!this.vaultId || this.defaultFolderSettled || this.roots.length > 0) return null;
    this.defaultFolderSettled = true;
    const detecting: FirstUseFolderState = { phase: "detecting" };
    this.firstUseFolder = detecting;
    let preparing: FirstUseFolderState | null = null;
    try {
      const selection = await this.api.detectDefaultFolder();
      if (this.firstUseFolder !== detecting) return null;
      this.detectedDefaultFolder = selection;
      if (!selection) {
        this.firstUseFolder = IDLE_FIRST_USE_FOLDER;
        return null;
      }
      preparing = { phase: "preparing", origin: "detected", folderPath: selection.folderPath };
      this.firstUseFolder = preparing;
      await this.addDetectedDefaultFolder(true);
      if (this.firstUseFolder === preparing) this.firstUseFolder = { phase: "idle", folderPath: selection.folderPath };
      return selection;
    } catch (error) {
      const current = this.firstUseFolder;
      if (current === detecting || current === preparing) {
        this.firstUseFolder = {
          phase: "failed",
          folderPath: current.phase === "preparing" ? current.folderPath : null,
          error: musicErrorMessage(error, translate("music.errors.folderPrepareFailed")),
        };
      }
      return null;
    }
  }

  dismissDefaultMusicFolder(): void {
    this.defaultFolderSettled = true;
    this.detectedDefaultFolder = null;
    if (this.firstUseFolder.phase === "detecting") this.firstUseFolder = IDLE_FIRST_USE_FOLDER;
  }

  /** Ends the one-time Builder-first presentation after its library is fully ready. */
  completeFirstUseSession(): void {
    this.firstUseSession = false;
  }

  async addDetectedDefaultFolder(waitForRefresh = false): Promise<string | null> {
    const selection = this.detectedDefaultFolder;
    if (!selection || this.addingDefaultFolder) return null;
    this.addingDefaultFolder = true;
    this.defaultFolderSettled = true;
    try {
      const collectionId = await this.addLocalFolder(
        selection,
        selection.displayName ?? musicFolderDisplayName(selection.folderPath),
        waitForRefresh,
      );
      this.detectedDefaultFolder = null;
      return collectionId;
    } finally {
      this.addingDefaultFolder = false;
    }
  }

  /**
   * Adds a folder the person chose during first use and reports it through the same preparation state as a detected
   * default folder, so the Builder opens on its preparing screen. The preparing state is set before any await.
   */
  async prepareFirstUseFolder(selection: MediaFolderSelection, name: string): Promise<string | null> {
    if (this.preparingDefaultFolder) return null;
    this.defaultFolderSettled = true;
    const preparing: FirstUseFolderState = { phase: "preparing", origin: "chosen", folderPath: selection.folderPath };
    this.firstUseFolder = preparing;
    try {
      const collectionId = await this.addLocalFolder(selection, name, true);
      if (this.firstUseFolder === preparing) this.firstUseFolder = { phase: "idle", folderPath: selection.folderPath };
      return collectionId;
    } catch (error) {
      if (this.firstUseFolder === preparing) {
        this.firstUseFolder = {
          phase: "failed",
          folderPath: selection.folderPath,
          error: musicErrorMessage(error, translate("music.errors.folderPrepareFailed")),
        };
      }
      return null;
    }
  }

  async chooseLocalFolder(): Promise<MusicLocalSourceSelection | null> {
    const selection = await this.api.pickFolder();
    if (!selection) return null;
    const existingPaths = this.bindings.flatMap((binding) => binding.folderPath ? [binding.folderPath] : []);
    return {
      selection,
      name: selection.displayName ?? musicFolderDisplayName(selection.folderPath),
      relationship: musicFolderRelationship(selection.folderPath, existingPaths),
    };
  }

  async addLocalFolder(selection: MediaFolderSelection, name: string, waitForRefresh = false): Promise<string> {
    const vaultId = this.vaultId;
    if (!vaultId) throw new LocalizedError(translate("music.errors.vaultUnavailable"));
    const trimmedName = name.trim();
    if (!trimmedName) throw new LocalizedError(translate("music.errors.sourceNameRequired"));
    const rootId = this.id();
    const createdAtMs = this.now();
    const { id: collectionId } = await this.api.createRoot({
      rootId,
      name: trimmedName,
      createdAtMs,
    });
    await this.api.bindRoot(vaultId, rootId, selection.folderPath);
    await this.loadProjection();
    const target = this.localTarget(collectionId, rootId, trimmedName, selection.folderPath, createdAtMs);
    const plan = this.refresh.prepare([target]);
    if (waitForRefresh) {
      const failure = refreshFailure(await this.runRefresh(plan, true));
      if (failure) {
        this.reportVaultError(vaultId, failure);
        throw new LocalizedError(failure);
      }
      notifyMusicLibraryChanged();
    } else {
      void this.runRefresh(plan, true)
        .then((statuses) => {
          const failure = refreshFailure(statuses);
          if (failure) this.reportVaultError(vaultId, failure);
          else notifyMusicLibraryChanged();
        })
        .catch((error: unknown) => { this.reportVaultError(vaultId, musicErrorMessage(error, translate("music.errors.sourceRefreshFailed", trimmedName))); });
    }
    return collectionId;
  }

  /** Reads a link to one service; a link to anything else explains what the service takes. */
  parseOnlineInput(service: MusicTabService, input: string):
    | { source: OnlineMusicSource; error: null }
    | { source: null; error: string } {
    const parsed = parseMusicSourceInput(input);
    if (!parsed.source || parsed.error) return { source: null, error: musicSourceInputErrorMessage(parsed.error ?? "empty") };
    const { source } = parsed;
    if (service === "youtube") {
      return source.kind === "youtube-video" || source.kind === "youtube-playlist"
        ? { source, error: null }
        : { source: null, error: translate("music.errors.youtubeLinkRequired") };
    }
    return source.kind === "spotify-track" || source.kind === "spotify-playlist"
      ? { source, error: null }
      : { source: null, error: translate("music.errors.spotifyLinkUnsupported") };
  }

  /** Resolves a link into a preview, or null when it fails or a newer link replaces it. */
  async resolveOnline(source: OnlineMusicSource): Promise<MusicOnlineSourcePreview | null> {
    this.cancelResolution();
    const controller = new AbortController();
    this.resolution = transitionOnlineResolution(this.resolution, { type: "started", controller });
    try {
      const preview = await this.resolvePreview(source, controller.signal, (progress) => {
        this.resolution = transitionOnlineResolution(this.resolution, { type: "progressed", controller, progress });
      });
      if (!isCurrentOnlineResolution(this.resolution, controller)) return null;
      this.resolution = transitionOnlineResolution(this.resolution, { type: "resolved", controller, preview });
      return preview;
    } catch (error) {
      if (!isCurrentOnlineResolution(this.resolution, controller) || controller.signal.aborted) return null;
      const spotify = source.kind === "spotify-track" || source.kind === "spotify-playlist";
      const fallback = translate(spotify ? "music.errors.spotifyResolveFailed" : "music.errors.youtubeResolveFailed");
      this.resolution = transitionOnlineResolution(this.resolution, {
        type: "failed",
        controller,
        error: musicErrorMessage(error, fallback),
        needsAccess: isMusicTabAccessNeeded(error),
      });
      return null;
    } finally {
      this.resolution = transitionOnlineResolution(this.resolution, { type: "settled", controller });
    }
  }

  private async resolvePreview(
    source: OnlineMusicSource,
    signal: AbortSignal,
    onProgress: (progress: MusicTabReadProgress) => void,
  ): Promise<MusicOnlineSourcePreview> {
    if (source.kind === "youtube-video" || source.kind === "youtube-playlist") {
      const resolved = await this.api.resolveYouTube(source, signal, onProgress);
      return { ...resolved, duplicateCount: signal.aborted ? 0 : await this.api.youtubeDuplicateCount(resolved.videoIds) };
    }
    const resolved = await this.api.resolveSpotify(source, signal, onProgress);
    const trackIds = resolved.tracks.map((track) => track.trackId);
    return { ...resolved, duplicateCount: signal.aborted ? 0 : await this.api.spotifyDuplicateCount(trackIds) };
  }

  cancelResolution(): void {
    if (this.resolution.phase === "resolving") this.resolution.controller.abort();
    this.resolution = transitionOnlineResolution(this.resolution, { type: "cancelled" });
  }

  /** Saves a preview in the library. A playlist takes `name`, and a single item keeps its own title. */
  addOnline(preview: MusicOnlineSourcePreview, name: string): Promise<string> {
    return isYouTubeSourcePreview(preview)
      ? this.addYouTube(preview, name)
      : this.addSpotify(preview, name);
  }

  private async addSpotify(preview: MusicSpotifySourcePreview, name: string): Promise<string> {
    const resolvedAtMs = this.now();
    const [track] = preview.tracks;
    if (!track) throw new LocalizedError(translate("music.errors.spotifyPlaylistEmpty"));
    if (!preview.playlistId) {
      await this.api.saveSpotifyTrack({
        trackId: track.trackId,
        title: track.metadataResolved ? track.title : "",
        artist: track.artist,
        imageId: track.imageId,
        durationMs: track.durationMs,
        resolutionState: track.metadataResolved ? "ready" : "resolving",
        resolvedAtMs,
      });
      return track.trackId;
    }
    const { collectionId } = await this.saveSpotifyPlaylist(
      preview,
      preview.playlistId,
      name.trim() || preview.title || preview.playlistId,
    );
    await this.load();
    return collectionId;
  }

  /** Saves the songs of a playlist; a song without a title keeps the one that the library may have. */
  private saveSpotifyPlaylist(
    preview: MusicSpotifySourcePreview,
    playlistId: string,
    name: string,
  ): ReturnType<MusicSourcesControllerApi["saveSpotifyPlaylist"]> {
    return this.api.saveSpotifyPlaylist({
      playlistId,
      name,
      tracks: preview.tracks.map(({ trackId, title, artist, imageId, durationMs, metadataResolved }) => ({
        trackId, title: metadataResolved ? title : "", artist, imageId, durationMs,
      })),
      partial: preview.partial,
      resolvedAtMs: this.now(),
    });
  }

  /** Reads a saved playlist again, stores what changed, and returns why the read stopped early, if it did. */
  private async refreshOnlinePlaylist(
    target: MusicOnlineRefreshTarget,
    signal: AbortSignal,
    onProgress: (progress: MusicTabReadProgress) => void,
  ): Promise<string | null> {
    const collection = this.collections.find((entry) => entry.id === target.collectionId);
    if (target.kind === "spotify-playlist") {
      if (!collection?.spotifyPlaylistId) throw new Error("The Spotify collection is unavailable.");
      const preview = await this.api.resolveSpotify(spotifyPlaylistSourceFromId(collection.spotifyPlaylistId), signal, onProgress);
      await this.saveSpotifyPlaylist(preview, collection.spotifyPlaylistId, collection.name);
      return stoppedReadMessage(preview);
    }
    if (!collection?.youtubePlaylistId) throw new Error("The YouTube collection is unavailable.");
    const source: YouTubePlaylistSource = {
      kind: "youtube-playlist",
      originalInput: `https://www.youtube.com/playlist?list=${encodeURIComponent(collection.youtubePlaylistId)}`,
      identity: `youtube:playlist:${collection.youtubePlaylistId}`,
      title: collection.name,
      playlistId: collection.youtubePlaylistId,
      videoId: null,
      startMs: null,
      endMs: null,
    };
    const preview = await this.api.resolveYouTube(source, signal, onProgress);
    await this.api.saveYouTubePlaylist({
      playlistId: collection.youtubePlaylistId,
      name: collection.name,
      videoIds: preview.videoIds,
      videos: preview.videos
        .filter((video) => video.metadataResolved)
        .map(({ videoId, title, channel, durationMs }) => ({ videoId, title, channel, durationMs })),
      partial: preview.partial,
      resolvedAtMs: this.now(),
    });
    return null;
  }

  private async addYouTube(preview: MusicYouTubeSourcePreview, name: string): Promise<string> {
    const resolvedAtMs = this.now();
    if (preview.kind === "youtube-video" && preview.videoId) {
      await this.api.saveYouTubeVideo({
        videoId: preview.videoId,
        title: preview.videos[0]?.metadataResolved ? preview.title : "",
        channel: preview.channel,
        durationMs: preview.durationMs,
        resolutionState: preview.videos[0]?.metadataResolved ? "ready" : "resolving",
        resolvedAtMs,
      });
      return preview.videoId;
    }
    if (!preview.playlistId || preview.videoIds.length === 0) throw new LocalizedError(translate("music.errors.playlistHasNoVideos"));
    const { collectionId } = await this.api.saveYouTubePlaylist({
      playlistId: preview.playlistId,
      name: name.trim() || preview.title || preview.playlistId,
      videoIds: preview.videoIds,
      videos: preview.videos
        .filter((video) => video.metadataResolved)
        .map(({ videoId, title, channel, durationMs }) => ({ videoId, title, channel, durationMs })),
      partial: preview.partial,
      resolvedAtMs,
    });
    await this.load();
    return collectionId;
  }

  prepareRefresh(collectionIds?: readonly string[]): MusicSourceRefreshPlan {
    const selected = collectionIds ? new Set(collectionIds) : null;
    const bindings = new Map(this.bindings.map((binding) => [binding.rootId, binding]));
    const targets: MusicSourceRefreshTarget[] = [];
    for (const collection of this.collections) {
      if (selected && !selected.has(collection.id)) continue;
      if (collection.kind === "local-root" && collection.localRootId) {
        const binding = bindings.get(collection.localRootId);
        if (!binding?.folderPath) continue;
        targets.push(this.localTarget(collection.id, collection.localRootId, collection.name, binding.folderPath, this.now()));
      } else if (collection.kind !== "local-root" && this.readsOnlinePlaylists) {
        targets.push({ collectionId: collection.id, kind: collection.kind, name: collection.name });
      }
    }
    return this.refresh.prepare(targets);
  }

  /** Lists the local sources among `collectionIds` (all when omitted) whose folder is unavailable on this device. */
  unlinkedLocalSources(collectionIds?: readonly string[]): UnlinkedMusicSource[] {
    const selected = collectionIds ? new Set(collectionIds) : null;
    const bindings = new Map(this.bindings.map((binding) => [binding.rootId, binding]));
    return this.collections.flatMap((collection) => {
      if (collection.kind !== "local-root" || !collection.localRootId) return [];
      if (selected && !selected.has(collection.id)) return [];
      const status = bindings.get(collection.localRootId)?.status;
      return status && status !== "available" ? [{ collection, status }] : [];
    });
  }

  prepareUninitializedLocalRefresh(): MusicSourceRefreshPlan {
    const availableRootIds = new Set(this.bindings.flatMap((binding) =>
      binding.status === "available" && binding.folderPath ? [binding.rootId] : []));
    return this.prepareRefresh(this.collections.flatMap((collection) =>
      collection.kind === "local-root"
        && collection.localRootId
        && collection.discoveryEnabled
        && collection.snapshotGeneration === 0
        && availableRootIds.has(collection.localRootId)
        ? [collection.id]
        : []));
  }

  async runRefresh(plan: MusicSourceRefreshPlan, allowNetwork: boolean): Promise<MusicSourceRefreshStatus[]> {
    const vaultId = this.vaultId;
    this.refreshStatuses = {};
    const statuses = await this.refresh.run(plan, { allowNetwork });
    const failure = refreshFailure(statuses);
    await this.loadProjection();
    if (failure) this.reportVaultError(vaultId, failure);
    return statuses;
  }

  cancelRefresh(collectionId?: string): Promise<void> { return this.refresh.cancel(collectionId); }

  async inspectRemoval(collectionId: string): Promise<MusicSourceRemovalImpact> {
    this.removalImpact = await this.api.removalImpact(collectionId);
    return this.removalImpact;
  }

  async forgetBinding(rootId: string): Promise<void> {
    if (!this.vaultId) throw new LocalizedError(translate("music.errors.vaultUnavailable"));
    await this.api.clearBinding(this.vaultId, rootId);
    await this.load();
  }

  /**
   * Chooses the folder for a local source on this device, then scans it, preserving the logical source identity.
   *
   * Covers an Android document-tree grant replacement and a desktop source that has no folder on this device yet.
   */
  async reselectLocalRoot(collection: MusicSourceCollection): Promise<boolean> {
    if (!this.vaultId) throw new LocalizedError(translate("music.errors.vaultUnavailable"));
    if (collection.kind !== "local-root" || !collection.localRootId) {
      throw new LocalizedError(translate("music.errors.sourceUnavailable"));
    }
    const selection = await this.api.pickFolder();
    if (!selection) return false;
    await this.bindLocalRoot(collection.localRootId, selection.folderPath);
    await this.refreshLocalRoot(collection, collection.localRootId, selection.folderPath);
    return true;
  }

  async chooseItemRepair(itemId: string): Promise<MusicItemRepairPreview | null> {
    const filePath = await this.api.pickFile();
    if (!filePath) return null;
    this.itemRepairPreview = await this.api.previewItemRepair(itemId, filePath);
    this.itemRepairApplied = null;
    return this.itemRepairPreview;
  }

  async applyItemRepair(acceptWeakMismatch: boolean): Promise<void> {
    if (!this.vaultId || !this.itemRepairPreview) throw new Error("No item repair preview is ready.");
    const preview = this.itemRepairPreview;
    const rootId = this.id();
    const rootName = musicFolderDisplayName(preview.folderPath);
    const { id: locationId } = await this.api.applyItemRepair({
      itemId: preview.itemId,
      rootId,
      rootName,
      folderPath: preview.folderPath,
      relativePath: preview.relativePath,
      expectedStrongFingerprint: preview.strongFingerprint,
      acceptWeakMismatch,
      appliedAt: this.now(),
    });
    await this.api.bindRoot(this.vaultId, rootId, preview.folderPath);
    this.itemRepairApplied = { locationId, rootId };
  }

  async undoItemRepair(): Promise<void> {
    if (!this.vaultId || !this.itemRepairApplied) return;
    const applied = this.itemRepairApplied;
    await this.api.undoItemRepair(applied.locationId, applied.rootId);
    await this.api.clearBinding(this.vaultId, applied.rootId);
    this.itemRepairApplied = null;
  }

  clearItemRepair(): void {
    this.itemRepairPreview = null;
    this.itemRepairApplied = null;
  }

  async confirmRemoval(collection: MusicSourceCollection, removeOrphanedItems: boolean): Promise<void> {
    const impact = this.removalImpact?.collectionId === collection.id
      ? this.removalImpact
      : await this.inspectRemoval(collection.id);
    await this.api.removeSource({
      collectionId: collection.id,
      expectedVersion: collection.version,
      expectedImpact: impact,
      removeOrphanedItems,
      removedAtMs: this.now(),
    });
    this.removalImpact = null;
    await this.load();
  }

  /**
   * Scans the replacement folder into a relink plan. A plan cancelled while it scans resolves in the `cancelled` state and is not opened for review.
   */
  async planRelink(rootId: string, replacementFolderPath: string): Promise<MusicRelinkPlanSummary> {
    const planId = this.id();
    this.planningRelinkId = planId;
    let plan: MusicRelinkPlanSummary;
    try {
      plan = await this.api.createRelink({
        planId,
        rootId,
        replacementFolderPath,
        createdAtMs: this.now(),
      });
    } finally {
      if (this.planningRelinkId === planId) this.planningRelinkId = null;
    }
    if (plan.state !== "ready") return plan;
    const entries = await this.api.relinkEntries(plan.id, 0, 500);
    this.relinkPlan = plan;
    this.relinkEntries = entries.entries;
    this.relinkFolderPath = replacementFolderPath;
    return plan;
  }

  /**
   * Applies the ready relink plan and points this device at its replacement folder.
   *
   * The plan only moves known tracks, so a background refresh then adds new files and settles availability.
   */
  async applyRelink(decisions: MusicRelinkDecision[]): Promise<void> {
    const vaultId = this.vaultId;
    const plan = this.relinkPlan;
    const folderPath = this.relinkFolderPath;
    if (!plan || !folderPath) throw new LocalizedError(translate("music.errors.relinkNotReady"));
    this.relinkPlan = await this.api.applyRelink({
      planId: plan.id,
      decisions,
      appliedAt: this.now(),
    });
    this.relinkFolderPath = null;
    await this.bindLocalRoot(plan.rootId, folderPath);
    const collection = this.collections.find((entry) => entry.kind === "local-root" && entry.localRootId === plan.rootId);
    if (!collection) return;
    void this.refreshLocalRoot(collection, plan.rootId, folderPath).catch((error: unknown) => {
      this.reportVaultError(vaultId, musicErrorMessage(error, translate("music.errors.sourceRefreshFailed", collection.name)));
    });
  }

  /** Whether a relink plan is ready for review or still scanning, so closing the relink surface should cancel it. */
  get relinkCancellable(): boolean {
    return this.relinkPlan?.state === "ready" || this.planningRelinkId !== null;
  }

  /** Cancels the relink plan under review, or stops the scan of a plan that is still being built. */
  async cancelRelink(): Promise<void> {
    const planId = this.relinkPlan?.id ?? this.planningRelinkId;
    if (!planId) return;
    this.planningRelinkId = null;
    await this.api.cancelRelink(planId, this.now());
    this.relinkPlan = null;
    this.relinkEntries = [];
    this.relinkFolderPath = null;
  }

  private async bindLocalRoot(rootId: string, folderPath: string): Promise<void> {
    if (!this.vaultId) throw new LocalizedError(translate("music.errors.vaultUnavailable"));
    await this.api.bindRoot(this.vaultId, rootId, folderPath);
    await this.load();
  }

  private async refreshLocalRoot(collection: MusicSourceCollection, rootId: string, folderPath: string): Promise<void> {
    const vaultId = this.vaultId;
    const target = this.localTarget(collection.id, rootId, collection.name, folderPath, this.now());
    const failure = refreshFailure(await this.runRefresh(this.refresh.prepare([target]), true));
    if (failure) {
      this.reportVaultError(vaultId, failure);
      throw new LocalizedError(failure);
    }
    notifyMusicLibraryChanged();
  }

  /** Shows `error` only while `vaultId` is still the active vault, so a late failure never lands on another vault. */
  private reportVaultError(vaultId: string | null, error: string): void {
    if (vaultId === this.vaultId) this.error = error;
  }

  private localTarget(
    collectionId: string,
    rootId: string,
    name: string,
    folderPath: string,
    requestedAtMs: number,
  ): Extract<MusicSourceRefreshTarget, { kind: "local-root" }> {
    return {
      collectionId,
      kind: "local-root",
      name,
      request: {
        jobId: this.id(),
        rootId,
        collectionId,
        folderPath,
        availableRoots: this.bindings.flatMap((binding) => binding.folderPath
          ? [{ rootId: binding.rootId, folderPath: binding.folderPath }]
          : []),
        requestedAtMs,
      },
    };
  }
}

export function createMusicSourcesController(
  api: MusicSourcesControllerApi = defaultApi,
  now: () => number = Date.now,
  id: () => string = () => crypto.randomUUID(),
  refreshOverride: MusicSourceRefreshController | null = null,
  readsOnlinePlaylists?: boolean,
): MusicSourcesController {
  return new MusicSourcesController(api, now, id, refreshOverride, readsOnlinePlaylists);
}

let sharedMusicSourcesController: MusicSourcesController | null = null;

/** Returns the process-wide source controller shared by startup discovery and the builder. */
export function getMusicSourcesController(): MusicSourcesController {
  sharedMusicSourcesController ??= createMusicSourcesController();
  return sharedMusicSourcesController;
}
