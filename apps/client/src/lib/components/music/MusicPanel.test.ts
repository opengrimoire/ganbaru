// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { localFileSourceFromPath } from "$lib/music/sources";
import { emptyMusicSkipBreakdown } from "$lib/music/playlists/playback";
import { getMusicPlayer } from "$lib/stores/music-player.svelte";
import { getMusicSourcesController } from "$lib/music/sources/controller.svelte";
import type { NativeMusicCommand, NativeMusicSnapshot } from "$lib/music/session/native-session";

const sessionApi = vi.hoisted(() => ({
  command: vi.fn(), start: vi.fn(), subscribe: vi.fn().mockResolvedValue(undefined),
  host: vi.fn().mockResolvedValue(undefined), acknowledge: vi.fn().mockResolvedValue(undefined),
  unsubscribe: vi.fn().mockResolvedValue(undefined), readFrame: vi.fn(), observe: vi.fn(),
}));

vi.mock("$lib/api/music-session", () => ({
  musicSessionCommand: sessionApi.command, musicSessionStart: sessionApi.start,
  musicSessionSubscribe: sessionApi.subscribe, musicSessionHost: sessionApi.host,
  musicSessionAcknowledge: sessionApi.acknowledge, musicSessionUnsubscribe: sessionApi.unsubscribe,
  musicSessionReadFrame: sessionApi.readFrame, musicSessionObserve: sessionApi.observe,
}));

vi.mock("@tauri-apps/api/core", async (importOriginal) => ({
  ...await importOriginal<typeof import("@tauri-apps/api/core")>(),
  Channel: class {
    constructor(public onmessage: (value: unknown) => void) {}
  },
}));

let nativeRevision = 0;
function nativeSnapshot(patch: Partial<NativeMusicSnapshot> = {}): NativeMusicSnapshot {
  nativeRevision += 1;
  return { sessionId: "panel-session", revision: nativeRevision, generation: 1, queueRevision: nativeRevision,
    currentIndex: null, currentSource: null, backend: null, status: "idle", positionMs: 0, durationMs: null,
    volume: 0.8, muted: false, rate: 1, order: "shuffle", repeatMode: "off", owner: "manual", context: null,
    playlistId: null, queueName: "", canPrevious: false, canNext: false, issue: null, error: null,
    reviewCheckpointId: null, queue: [], ...patch };
}

sessionApi.command.mockImplementation(async (request: NativeMusicCommand) => nativeSnapshot({
  order: request.intent.kind === "order" ? request.intent.order : "shuffle",
}));

const pane = vi.hoisted((): { scope: "primary" | "secondary" } => ({ scope: "primary" }));

vi.mock("$lib/workspace-tabs/pane-scope", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/workspace-tabs/pane-scope")>(),
  getWorkspacePaneScope: () => pane.scope,
}));

const snoozeApi = vi.hoisted(() => ({
  getMusicInspectorDetail: vi.fn(),
  removeMusicSnooze: vi.fn().mockResolvedValue(undefined),
}));

vi.mock("$lib/api/music-library", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/music-library")>(),
  ...snoozeApi,
}));

const resizeObserverCallbacks = new Set<() => void>();

class ResizeObserverStub {
  constructor(private readonly callback: () => void) {
    resizeObserverCallbacks.add(callback);
  }
  observe(): void {}
  disconnect(): void { resizeObserverCallbacks.delete(this.callback); }
}

function matchMediaStub(query: string): MediaQueryList {
  return {
    matches: false,
    media: query,
    onchange: null,
    addListener: () => undefined,
    removeListener: () => undefined,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
    dispatchEvent: () => true,
  };
}

describe("MusicPanel", () => {
  let target: HTMLDivElement | undefined;
  let component: ReturnType<typeof mount> | undefined;

  afterEach(async () => {
    if (component) await unmount(component);
    target?.remove();
    component = undefined;
    target = undefined;
    vi.unstubAllGlobals();
    resizeObserverCallbacks.clear();
    pane.scope = "primary";
    Object.assign(getMusicSourcesController(), { firstUseSession: false, firstUseFolder: { phase: "idle", folderPath: null }, loaded: false });
    const player = getMusicPlayer();
    player.setPlaylistVisible(false);
    player.currentSource = null;
    player.queue = [];
    player.activeQueueItemIds = [];
    player.sourceQueueSnoozedItemIds = [];
    player.savedQueueEntries = [];
    player.activePlaylistId = null;
    player.activePlaylistName = null;
    player.activeSourceQueueId = null;
    player.savedQueueSkipBreakdown = emptyMusicSkipBreakdown();
    player.shuffleEnabled = true;
    player.mixEnabled = false;
    vi.restoreAllMocks();
    vi.clearAllMocks();
  });

  it("mounts an interactive dialog above its persistent media layer and closes with Escape", async () => {
    vi.stubGlobal("ResizeObserver", ResizeObserverStub);
    target = document.createElement("div");
    document.body.append(target);
    const onClose = vi.fn();
    const { default: MusicPanel } = await import("./MusicPanel.svelte");

    component = mount(MusicPanel, { target, props: { onClose } });
    await tick();

    const dialog = target.querySelector<HTMLElement>("[role='dialog']");
    expect(dialog).not.toBeNull();
    expect(dialog?.classList.contains("z-70")).toBe(true);

    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("keeps view shortcuts behind it inactive only while it is visible", async () => {
    vi.stubGlobal("ResizeObserver", ResizeObserverStub);
    target = document.createElement("div");
    document.body.append(target);
    const { default: MusicPanel } = await import("./MusicPanel.svelte");
    const { isAppKeyboardIsolated } = await import("$lib/modal-focus");

    component = mount(MusicPanel, { target, props: { onClose: vi.fn() } });
    await tick();
    expect(isAppKeyboardIsolated()).toBe(true);

    await unmount(component);
    component = mount(MusicPanel, { target, props: { onClose: vi.fn(), visible: false } });
    await tick();
    expect(isAppKeyboardIsolated()).toBe(false);
  });

  it("turns clear only the tab surface the playback host follows", async () => {
    vi.stubGlobal("ResizeObserver", ResizeObserverStub);
    target = document.createElement("div");
    const otherTarget = document.createElement("div");
    document.body.append(target, otherTarget);
    const { default: MusicPanel } = await import("./MusicPanel.svelte");
    const player = getMusicPlayer();
    vi.spyOn(player, "playsInOtherWindow", "get").mockReturnValue(false);
    vi.spyOn(player, "isYouTubeActive", "get").mockReturnValue(true);
    player.currentSource = localFileSourceFromPath("/music/video.mp4");
    const painted = (root: HTMLElement): boolean =>
      root.querySelector<HTMLElement>("[data-music-surface-layer='workspace']")
        ?.getAttribute("style")?.includes("background-color") === true;

    component = mount(MusicPanel, { target, props: { presentation: "tab", onClose: vi.fn() } });
    pane.scope = "secondary";
    const other = mount(MusicPanel, { target: otherTarget, props: { presentation: "tab", onClose: vi.fn() } });
    await tick();
    expect([painted(target), painted(otherTarget)]).toEqual([true, false]);

    await unmount(other);
    await tick();
    expect(painted(target)).toBe(false);
    otherTarget.remove();
  });

  it("fills a tab without isolating the app, and claims only player keys typed in it", async () => {
    vi.stubGlobal("ResizeObserver", ResizeObserverStub);
    target = document.createElement("div");
    const outside = document.createElement("button");
    document.body.append(target, outside);
    const { default: MusicPanel } = await import("./MusicPanel.svelte");
    const { isAppKeyboardIsolated } = await import("$lib/modal-focus");
    const player = getMusicPlayer();
    const toggle = vi.spyOn(player, "togglePlay").mockResolvedValue(undefined);
    const onClose = vi.fn();
    const app = vi.fn();

    component = mount(MusicPanel, { target, props: { presentation: "tab", onClose } });
    await tick();
    window.addEventListener("keydown", app, true);

    const region = target.querySelector<HTMLElement>(".music-panel-root");
    expect(region?.getAttribute("role")).toBe("region");
    expect(region?.hasAttribute("aria-modal")).toBe(false);
    expect(region?.style.height).toBe("");
    expect(target.querySelector("[data-music-surface-layer='workspace']")).not.toBeNull();
    expect(isAppKeyboardIsolated()).toBe(false);

    const press = (from: HTMLElement, key: string) =>
      from.dispatchEvent(new KeyboardEvent("keydown", { key, code: key === " " ? "Space" : "", bubbles: true, cancelable: true }));
    press(document.body, "Escape");
    press(outside, " ");
    expect(onClose).not.toHaveBeenCalled();
    expect(toggle).not.toHaveBeenCalled();
    expect(app).toHaveBeenCalledTimes(2);

    press(document.body, " ");
    expect(toggle).toHaveBeenCalledOnce();
    expect(app).toHaveBeenCalledTimes(2);
    window.removeEventListener("keydown", app, true);
    outside.remove();
  });

  it("shows the phone player as a page without volume controls or a close button", async () => {
    vi.stubGlobal("ResizeObserver", ResizeObserverStub);
    target = document.createElement("div");
    document.body.append(target);
    const { default: MusicPanel } = await import("./MusicPanel.svelte");

    component = mount(MusicPanel, {
      target,
      props: { onClose: vi.fn(), presentation: "mobile" },
    });
    await tick();

    expect(target.querySelector("[data-music-mobile-sheet]")).not.toBeNull();
    expect(target.querySelector("[data-music-volume-control]")).toBeNull();
    expect(target.querySelector("input[type='range'][aria-label='Volume']")).toBeNull();
    expect(target.querySelector("[data-music-play-toggle]")).not.toBeNull();
    expect(target.querySelector("button[aria-label='Close player']")).toBeNull();
  });

  it("opens the phone queue in place and returns to the player", async () => {
    vi.stubGlobal("ResizeObserver", ResizeObserverStub);
    target = document.createElement("div");
    document.body.append(target);
    const { default: MusicPanel } = await import("./MusicPanel.svelte");

    component = mount(MusicPanel, {
      target,
      props: { onClose: vi.fn(), presentation: "mobile" },
    });
    await tick();

    target.querySelector<HTMLButtonElement>("[data-music-open-queue]")?.click();
    await tick();
    expect(target.querySelector("#music-playlist")).not.toBeNull();
    expect(target.textContent).toContain("The queue is empty");
    expect(target.querySelector("[data-music-play-toggle]")).toBeNull();

    target.querySelector<HTMLButtonElement>("button[aria-label='Return to player']")?.click();
    await tick();
    expect(target.querySelector("#music-playlist")).toBeNull();
    expect(target.querySelector("[data-music-play-toggle]")).not.toBeNull();
  });

  it("unmounts the phone page while the player is closed", async () => {
    vi.stubGlobal("ResizeObserver", ResizeObserverStub);
    target = document.createElement("div");
    document.body.append(target);
    const { default: MusicPanel } = await import("./MusicPanel.svelte");

    component = mount(MusicPanel, {
      target,
      props: { onClose: vi.fn(), presentation: "mobile", visible: false },
    });
    await tick();

    expect(target.querySelector("[data-music-mobile-sheet]")).toBeNull();
  });

  it("replaces the speed control with a disabled track-preferences button until a library track plays", async () => {
    vi.stubGlobal("ResizeObserver", ResizeObserverStub);
    target = document.createElement("div");
    document.body.append(target);
    const { default: MusicPanel } = await import("./MusicPanel.svelte");

    component = mount(MusicPanel, { target, props: { onClose: vi.fn() } });
    await tick();

    const preferences = target.querySelector<HTMLButtonElement>("button[aria-label='Mix and snooze']");
    expect(preferences?.disabled).toBe(true);
    expect(target.querySelector("button[aria-label='Speed']")).toBeNull();
  });

  it("offers one playback-order choice with In order, Shuffle, and Mix", async () => {
    vi.stubGlobal("ResizeObserver", ResizeObserverStub);
    const player = getMusicPlayer();
    player.queue = [
      localFileSourceFromPath("/music/a.flac", "A"),
      localFileSourceFromPath("/music/b.flac", "B"),
    ];
    target = document.createElement("div");
    document.body.append(target);
    const { default: MusicPanel } = await import("./MusicPanel.svelte");
    component = mount(MusicPanel, { target, props: { onClose: vi.fn() } });
    await tick();

    target.querySelector<HTMLButtonElement>(".music-transport-shuffle button")?.click();
    await tick();
    expect([...target.querySelectorAll("[role='menuitemradio']")].map((option) => option.textContent?.trim())).toEqual([
      "In order", "Shuffle", "Mix",
    ]);
    const mixHelp = target.querySelector<HTMLButtonElement>("button[aria-label='Favors your preferred tracks. Recent tracks are less likely, but repeats are possible.']");
    expect(mixHelp).not.toBeNull();
    expect(target.querySelector("button[aria-label='Plays each track once in random order. No repeats until the list ends.']")).not.toBeNull();
    mixHelp?.click();
    expect(player.playbackMode).toBe("shuffle");
    [...target.querySelectorAll<HTMLButtonElement>("[role='menuitemradio']")]
      .find((option) => option.textContent?.includes("Mix"))?.click();
    await vi.waitFor(() => expect(player.playbackMode).toBe("mix"));
    expect(sessionApi.command).toHaveBeenLastCalledWith(expect.objectContaining({ intent: { kind: "order", order: "mix" } }));
  });

  it("places the side playlist summary in the desktop player header", async () => {
    vi.stubGlobal("ResizeObserver", ResizeObserverStub);
    target = document.createElement("div");
    document.body.append(target);
    const player = getMusicPlayer();
    player.setPlaylistVisible(true);
    const { default: MusicPanel } = await import("./MusicPanel.svelte");

    component = mount(MusicPanel, { target, props: { onClose: vi.fn() } });
    await tick();
    const emptyDesktopHeader = target.querySelector<HTMLElement>("[data-music-desktop-playlist-header]");
    expect(emptyDesktopHeader).not.toBeNull();
    expect(emptyDesktopHeader?.textContent?.trim()).toBe("");
    expect(target.querySelector("#music-playlist")).not.toBeNull();
    expect(target.querySelector("[data-music-stacked-playlist-header]")).toBeNull();

    player.queue = [
      localFileSourceFromPath("/music/first.flac", "First"),
      localFileSourceFromPath("/music/second.flac", "Second"),
    ];
    await tick();

    const desktopHeader = target.querySelector<HTMLElement>("[data-music-desktop-playlist-header]");
    const stackedHeader = target.querySelector<HTMLElement>("[data-music-stacked-playlist-header]");
    expect(desktopHeader?.textContent).toContain("Playlist");
    expect(desktopHeader?.textContent).toContain("2 tracks");
    expect(desktopHeader?.classList.contains("@min-[845px]/music-panel:w-80")).toBe(true);
    expect(stackedHeader?.classList.contains("@min-[845px]/music-panel:hidden")).toBe(true);
  });

  it("removes a source queue Snooze without playing its row", async () => {
    vi.stubGlobal("ResizeObserver", ResizeObserverStub);
    const player = getMusicPlayer();
    player.setPlaylistVisible(true);
    player.queue = [localFileSourceFromPath("/music/snoozed.flac", "Snoozed")];
    player.activeQueueItemIds = ["snoozed"];
    player.activeSourceQueueId = "source:music";
    player.sourceQueueSnoozedItemIds = ["snoozed"];
    sessionApi.command.mockResolvedValueOnce(nativeSnapshot({ queue: [{
      itemId: "snoozed", membershipId: null, source: player.queue[0]!, backend: "native-audio",
      availability: "available", enabled: true, weight: "normal", snoozedUntil: null,
      snoozedIndefinitely: false, embeddingBlocked: false, bound: true, phaseAllowed: true,
      skipRanges: [], volume: null, rate: null,
    }] }));
    const play = vi.spyOn(player, "playQueueItem").mockResolvedValue(undefined);
    const now = Date.now();
    snoozeApi.getMusicInspectorDetail.mockResolvedValue({ snoozes: [{
      id: "active-snooze", itemId: "snoozed", scope: "all-playlists", playlistId: null,
      startsAtMs: now - 1_000, endsAtMs: now + 86_400_000, reason: "", createdAtMs: now - 1_000,
    }] });
    target = document.createElement("div");
    document.body.append(target);
    const { default: MusicPanel } = await import("./MusicPanel.svelte");
    component = mount(MusicPanel, { target, props: { onClose: vi.fn() } });
    await tick();

    const button = target.querySelector<HTMLButtonElement>("#music-playlist button[aria-label='Remove snooze']");
    expect(button).not.toBeNull();
    button?.click();
    await vi.waitFor(() => expect(snoozeApi.removeMusicSnooze).toHaveBeenCalledWith("active-snooze"));
    await vi.waitFor(() => expect(player.sourceQueueSnoozedItemIds).toEqual([]));
    expect(sessionApi.command).toHaveBeenLastCalledWith(expect.objectContaining({ intent: { kind: "refresh" } }));
    expect(player.queue.map((source) => source.title)).toEqual(["Snoozed"]);
    expect(play).not.toHaveBeenCalled();
  });

  it("keeps a pending Snooze removal on its own row when the queue window scrolls", async () => {
    vi.stubGlobal("ResizeObserver", ResizeObserverStub);
    const player = getMusicPlayer();
    player.setPlaylistVisible(true);
    const ids = Array.from({ length: 30 }, (_, index) => `item-${index}`);
    player.queue = ids.map((id) => localFileSourceFromPath(`/music/${id}.flac`, id));
    player.activeQueueItemIds = ids;
    player.activeSourceQueueId = "source:music";
    player.sourceQueueSnoozedItemIds = ids;
    const now = Date.now();
    snoozeApi.getMusicInspectorDetail.mockImplementation(async (itemId: string) => ({ snoozes: [{
      id: `snooze-${itemId}`, itemId, scope: "all-playlists", playlistId: null,
      startsAtMs: now - 1_000, endsAtMs: now + 86_400_000, reason: "", createdAtMs: now - 1_000,
    }] }));
    snoozeApi.removeMusicSnooze.mockImplementationOnce(() => new Promise<void>(() => {}));
    target = document.createElement("div");
    document.body.append(target);
    const { default: MusicPanel } = await import("./MusicPanel.svelte");
    component = mount(MusicPanel, { target, props: { onClose: vi.fn() } });
    await tick();

    const buttons = () => [...target!.querySelectorAll<HTMLButtonElement>("#music-playlist .music-snooze-button")];
    buttons()[0]?.click();
    await vi.waitFor(() => expect(snoozeApi.removeMusicSnooze).toHaveBeenCalledWith("snooze-item-0"));
    expect(buttons()[0]?.disabled).toBe(true);

    const scroller = target.querySelector<HTMLElement>("#music-playlist [data-music-scrollable='true']")!;
    Object.defineProperty(scroller, "scrollTop", { configurable: true, value: 36 * 10 });
    scroller.dispatchEvent(new Event("scroll"));
    await tick();

    expect(buttons().every((button) => !button.disabled)).toBe(true);
  });

  it("shows queue title tooltips only when the visible title is cut off", async () => {
    vi.stubGlobal("ResizeObserver", ResizeObserverStub);
    const player = getMusicPlayer();
    player.setPlaylistVisible(true);
    player.queue = [
      localFileSourceFromPath("/music/short.flac", "Short"),
      localFileSourceFromPath("/music/long.flac", "A very long song title"),
    ];
    target = document.createElement("div");
    document.body.append(target);
    const { default: MusicPanel } = await import("./MusicPanel.svelte");
    component = mount(MusicPanel, { target, props: { onClose: vi.fn() } });
    await tick();

    const rows = [...target.querySelectorAll<HTMLElement>("#music-playlist [data-music-queue-title]")];
    const buttons = [...target.querySelectorAll<HTMLButtonElement>("#music-playlist button[data-playlist-index]")];
    expect(rows).toHaveLength(2);
    expect(buttons).toHaveLength(2);
    Object.defineProperties(rows[0]!, { scrollWidth: { value: 45 }, clientWidth: { value: 50 } });
    Object.defineProperties(rows[1]!, { scrollWidth: { value: 160 }, clientWidth: { value: 100, configurable: true } });

    for (const callback of resizeObserverCallbacks) callback();
    expect(buttons[0]?.dataset.appTooltipDisabled).toBe("true");
    expect(buttons[1]?.dataset.appTooltipDisabled).toBe("false");
    expect(buttons[0]?.getAttribute("aria-label")).toBe("Short");
    expect(buttons[1]?.getAttribute("aria-label")).toBe("A very long song title");

    Object.defineProperty(rows[1]!, "clientWidth", { value: 200, configurable: true });
    for (const callback of resizeObserverCallbacks) callback();
    expect(buttons[1]?.dataset.appTooltipDisabled).toBe("true");
  });

  it("shows unavailable playlist recovery inside the media area without chooser actions", async () => {
    vi.stubGlobal("ResizeObserver", ResizeObserverStub);
    target = document.createElement("div");
    document.body.append(target);
    const player = getMusicPlayer();
    player.activePlaylistId = "focus";
    player.activePlaylistName = "Deep focus";
    player.savedQueueSkipBreakdown = {
      ...emptyMusicSkipBreakdown(),
      unavailable: 2,
    };
    const { default: MusicPanel } = await import("./MusicPanel.svelte");

    component = mount(MusicPanel, { target, props: { onClose: vi.fn() } });
    await tick();

    const unavailable = target.querySelector<HTMLElement>("[data-music-playlist-unavailable]");
    expect(unavailable?.closest(".music-media-cell")).not.toBeNull();
    expect(unavailable?.textContent).toContain("Nothing available to play");
    expect(unavailable?.textContent).toContain("Review playlist");
    expect(target.textContent).not.toContain("Choose another playlist");
    expect(target.textContent).not.toContain("Retry");
  });

  it("does not reset persistent playback state when the panel closes", async () => {
    vi.stubGlobal("ResizeObserver", ResizeObserverStub);
    target = document.createElement("div");
    document.body.append(target);
    const player = getMusicPlayer();
    const source = localFileSourceFromPath("/music/persistent.flac", "Persistent");
    player.currentSource = source;
    player.queue = [source];
    const { default: MusicPanel } = await import("./MusicPanel.svelte");

    component = mount(MusicPanel, { target, props: { onClose: vi.fn() } });
    await tick();
    await unmount(component);
    component = undefined;

    expect(getMusicPlayer()).toBe(player);
    expect(player.currentSource).toEqual(source);
    expect(player.queue).toEqual([source]);

    player.currentSource = null;
    player.queue = [];
  });

  it("owns playback arrow shortcuts before the underlying tab can handle them", async () => {
    vi.stubGlobal("ResizeObserver", ResizeObserverStub);
    target = document.createElement("div");
    document.body.append(target);
    const player = getMusicPlayer();
    const adjustVolume = vi.spyOn(player, "adjustVolume").mockResolvedValue();
    const underlyingKeydown = vi.fn();
    const { default: MusicPanel } = await import("./MusicPanel.svelte");

    component = mount(MusicPanel, { target, props: { onClose: vi.fn() } });
    await tick();
    window.addEventListener("keydown", underlyingKeydown);
    const event = new KeyboardEvent("keydown", {
      key: "ArrowUp",
      bubbles: true,
      cancelable: true,
    });

    window.dispatchEvent(event);
    window.removeEventListener("keydown", underlyingKeydown);

    expect(event.defaultPrevented).toBe(true);
    expect(adjustVolume).toHaveBeenCalledWith(0.05);
    expect(underlyingKeydown).not.toHaveBeenCalled();
  });

  it("opens the soundscape controls with S and sends the Spacebar key to the soundscape while they are open", async () => {
    vi.stubGlobal("ResizeObserver", ResizeObserverStub);
    target = document.createElement("div");
    document.body.append(target);
    const player = getMusicPlayer();
    const togglePlay = vi.spyOn(player, "togglePlay").mockResolvedValue();
    const { getSoundscapeStore } = await import("$lib/stores/soundscape.svelte");
    const toggleSoundscape = vi.spyOn(getSoundscapeStore(), "togglePlayback").mockResolvedValue();
    const { default: MusicPanel } = await import("./MusicPanel.svelte");
    const press = async (init: KeyboardEventInit) => {
      window.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }));
      await tick();
    };

    component = mount(MusicPanel, { target, props: { onClose: vi.fn() } });
    await tick();
    const dialog = () => target?.querySelector("[role='dialog'][aria-label='Soundscape controls']");

    await press({ key: " ", code: "Space" });
    expect(togglePlay).toHaveBeenCalledTimes(1);

    await press({ key: "s", code: "KeyS" });
    await vi.waitFor(() => expect(dialog()).not.toBeNull());
    await press({ key: " ", code: "Space" });
    expect(toggleSoundscape).toHaveBeenCalledTimes(1);
    expect(togglePlay).toHaveBeenCalledTimes(1);

    await press({ key: "s", code: "KeyS" });
    await vi.waitFor(() => expect(dialog()).toBeNull());
    await press({ key: " ", code: "Space" });
    expect(togglePlay).toHaveBeenCalledTimes(2);
    expect(toggleSoundscape).toHaveBeenCalledTimes(1);
  });

  it("lets the playlist chooser close with Escape without closing Music", async () => {
    vi.stubGlobal("ResizeObserver", ResizeObserverStub);
    target = document.createElement("div");
    document.body.append(target);
    const onClose = vi.fn();
    const { default: MusicPanel } = await import("./MusicPanel.svelte");

    component = mount(MusicPanel, { target, props: { onClose } });
    await tick();
    target.querySelector<HTMLButtonElement>("[data-music-playlist-launcher]")?.click();
    await vi.waitFor(() => {
      expect(document.body.querySelector(".playlist-launcher-popover")).not.toBeNull();
    }, { timeout: 5_000 });

    window.dispatchEvent(new KeyboardEvent("keydown", {
      key: "Escape",
      bubbles: true,
      cancelable: true,
    }));
    await tick();

    expect(document.body.querySelector(".playlist-launcher-popover")).toBeNull();
    expect(onClose).not.toHaveBeenCalled();
  });

  it("keeps the initialized builder mounted but inactive while returning to the player", async () => {
    vi.stubGlobal("ResizeObserver", ResizeObserverStub);
    vi.stubGlobal("matchMedia", matchMediaStub);
    target = document.createElement("div");
    document.body.append(target);
    const { default: MusicPanel } = await import("./MusicPanel.svelte");

    component = mount(MusicPanel, { target, props: { onClose: vi.fn() } });
    await tick();
    const playerPage = target.querySelector<HTMLElement>("[data-music-player-page]");
    expect(playerPage).not.toBeNull();
    expect(target.querySelector("#music-source")).toBeNull();
    expect(target.querySelector("button[aria-label='Pick folder']")).toBeNull();
    expect(target.querySelector("button[aria-label='Load source']")).toBeNull();
    expect(target.querySelector("button[aria-label='Reset']")).toBeNull();

    target.querySelector<HTMLButtonElement>("[data-music-playlist-launcher]")?.click();
    await vi.waitFor(() => {
      expect([...document.body.querySelectorAll<HTMLButtonElement>("button")]
        .some((button) => button.textContent?.includes("Open playlist builder"))).toBe(true);
    }, { timeout: 5_000 });
    const firstOpenBuilder = [...document.body.querySelectorAll<HTMLButtonElement>("button")]
      .find((button) => button.textContent?.includes("Open playlist builder"));
    firstOpenBuilder?.click();
    await vi.waitFor(() => {
      expect(target?.querySelector(".builder-root"), target?.textContent ?? "").not.toBeNull();
    }, { timeout: 5_000 });
    expect(target.querySelector("[data-music-player-page]")).toBe(playerPage);
    expect(playerPage?.classList.contains("hidden")).toBe(false);
    expect(playerPage?.closest<HTMLElement>(".music-panel-root")?.inert).toBe(true);
    expect(target.textContent).not.toContain("Everything is reviewed");
    expect(target.textContent).toMatch(/Opening your music library|Preparing your Music folder/);

    window.dispatchEvent(new KeyboardEvent("keydown", {
      key: "Escape",
      bubbles: true,
      cancelable: true,
    }));
    await tick();
    expect(target.querySelector("[data-music-player-page]")).toBe(playerPage);
    expect(playerPage?.closest<HTMLElement>(".music-panel-root")?.inert).toBe(false);
    expect(target.querySelector(".builder-root")).not.toBeNull();
    expect(target.querySelector(".builder-root")?.closest("[hidden]")).not.toBeNull();

    target.querySelector<HTMLButtonElement>("[data-music-playlist-launcher]")?.click();
    await vi.waitFor(() => {
      expect([...document.body.querySelectorAll<HTMLButtonElement>("button")]
        .some((button) => button.textContent?.includes("Open playlist builder"))).toBe(true);
    }, { timeout: 5_000 });
    const openBuilder = [...document.body.querySelectorAll<HTMLButtonElement>("button")]
      .find((button) => button.textContent?.includes("Open playlist builder"));
    openBuilder?.click();
    await tick();
    expect(target.querySelector(".builder-root")).not.toBeNull();
    expect(target.querySelector("[data-music-player-page]")).toBe(playerPage);
  }, 15_000);

  it("keeps the fitted player height while the builder modal opens over it", async () => {
    vi.stubGlobal("ResizeObserver", ResizeObserverStub);
    vi.stubGlobal("matchMedia", matchMediaStub);
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      if (this.matches("[data-music-player-header]")) return new DOMRect(0, 0, 1_000, 40);
      if (this.matches(".music-media-cell")) return new DOMRect(0, 40, 680, 383);
      if (this.matches("#music-playlist")) return new DOMRect(680, 40, 320, 383);
      return new DOMRect(0, 0, 1_000, 80);
    });
    target = document.createElement("div");
    document.body.append(target);
    const player = getMusicPlayer();
    player.queue = [localFileSourceFromPath("/music/track.flac", "Track")];
    player.setPlaylistVisible(true);
    const { default: MusicPanel } = await import("./MusicPanel.svelte");

    component = mount(MusicPanel, { target, props: { onClose: vi.fn() } });
    await tick();
    const dialog = target.querySelector<HTMLElement>("[role='dialog']");
    expect(dialog?.style.height).toContain("503px");

    target.querySelector<HTMLButtonElement>("[data-music-playlist-launcher]")?.click();
    await vi.waitFor(() => {
      expect([...document.body.querySelectorAll<HTMLButtonElement>("button")]
        .some((button) => button.textContent?.includes("Open playlist builder"))).toBe(true);
    }, { timeout: 5_000 });
    const openBuilder = [...document.body.querySelectorAll<HTMLButtonElement>("button")]
      .find((button) => button.textContent?.includes("Open playlist builder"));
    openBuilder?.click();
    await tick();

    expect(dialog?.style.height).toContain("503px");
    expect(target.querySelector<HTMLElement>("[role='dialog'][aria-label='Playlist builder']")?.style.height).toContain("680px");
    await vi.waitFor(() => {
      expect(target?.querySelector(".builder-root"), target?.textContent ?? "").not.toBeNull();
    }, { timeout: 5_000 });

    window.dispatchEvent(new KeyboardEvent("keydown", {
      key: "Escape",
      bubbles: true,
      cancelable: true,
    }));
    await tick();

    expect(dialog?.style.height).toContain("503px");
  }, 15_000);

  it("keeps first-use preparation pending when the panel closes before completion", async () => {
    vi.stubGlobal("ResizeObserver", ResizeObserverStub);
    vi.stubGlobal("matchMedia", matchMediaStub);
    Object.assign(getMusicSourcesController(), { firstUseSession: true, firstUseFolder: { phase: "preparing", origin: "chosen", folderPath: "/home/user/Music" } });
    target = document.createElement("div");
    document.body.append(target);
    const { default: MusicPanel } = await import("./MusicPanel.svelte");

    component = mount(MusicPanel, { target, props: { onClose: vi.fn() } });

    await vi.waitFor(() => {
      expect(target?.querySelector(".builder-root"), target?.textContent ?? "").not.toBeNull();
    }, { timeout: 5_000 });
    expect(target.querySelector<HTMLElement>(".music-panel-root")?.inert).toBe(true);

    await unmount(component);
    component = undefined;

    expect(getMusicSourcesController().firstUseSession).toBe(true);
  }, 15_000);

  it("asks for the first Music folder from the player instead of opening the Builder", async () => {
    vi.stubGlobal("ResizeObserver", ResizeObserverStub);
    vi.stubGlobal("matchMedia", matchMediaStub);
    const sources = getMusicSourcesController();
    Object.assign(sources, { firstUseSession: true, loaded: true, roots: [], collections: [] });
    const choose = vi.spyOn(sources, "chooseLocalFolder").mockResolvedValue(null);
    target = document.createElement("div");
    document.body.append(target);
    const { default: MusicPanel } = await import("./MusicPanel.svelte");

    component = mount(MusicPanel, { target, props: { onClose: vi.fn() } });
    await tick();

    const prompt = target.querySelector<HTMLButtonElement>("[data-music-first-use-folder] button");
    expect(prompt).not.toBeNull();
    expect(target.querySelector(".builder-root")).toBeNull();
    expect(target.querySelector("[data-music-player-page]")?.classList.contains("hidden")).toBe(false);

    prompt?.click();
    await vi.waitFor(() => expect(choose).toHaveBeenCalledOnce());
    await tick();

    expect(target.querySelector(".builder-root")).toBeNull();
    expect(target.querySelector("[data-music-first-use-folder]")).not.toBeNull();
    choose.mockRestore();
  });
});
