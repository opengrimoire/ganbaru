// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DistractionsExtensionStatus } from "$lib/api/distractions";
import type { MusicTabService } from "$lib/api/music";
import type { MusicSourcesController } from "$lib/music/sources/controller.svelte";
import type { MusicSpotifySourcePreview } from "$lib/music/sources/spotify-source-resolver";
import type { MusicYouTubeSourcePreview } from "$lib/music/sources/youtube-source-resolver";
import { readMusicTabAccess } from "$lib/components/music/MusicTabAccessGuide.svelte";
import MusicAddSourceDialog from "./MusicAddSourceDialog.svelte";

const native = vi.hoisted(() => ({ youtubeAccess: true, spotifyAccess: true, focusMusicWindow: vi.fn() }));

vi.mock("$lib/music/session/platform-controls", () => ({ focusMusicWindow: native.focusMusicWindow }));

vi.mock("$lib/api/distractions", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/distractions")>(),
  getDistractionsExtensionStatus: vi.fn(async (): Promise<DistractionsExtensionStatus> => ({
    connected: true,
    lastSeenAt: "2026-12-25T12:00:00Z",
    lastMessageType: "get_state",
    youtubeAccess: native.youtubeAccess,
    spotifyAccess: native.spotifyAccess,
    checkedAt: "2026-12-25T12:00:01Z",
    staleSeconds: 120,
    reason: null,
  })),
}));

/** An observer that never reports, for the scene that jsdom cannot lay out. */
class InertObserver {
  observe(): void {}
  unobserve(): void {}
  disconnect(): void {}
}

/** Build a single video preview with the given title. */
function videoPreview(videoId: string, title: string): MusicYouTubeSourcePreview {
  return {
    kind: "youtube-video",
    videoId,
    playlistId: null,
    title,
    channel: "Channel",
    durationMs: 1_000,
    videoIds: [videoId],
    videos: [],
    partial: false,
    duplicateCount: 0,
  };
}

const PLAYLIST_LINK = "https://open.spotify.com/playlist/43iW54xalkXoK8jBjTJj65";

/** Build a preview of a Spotify playlist with one song. */
function playlistPreview(overrides: Partial<MusicSpotifySourcePreview> = {}): MusicSpotifySourcePreview {
  return {
    kind: "spotify-playlist",
    playlistId: "43iW54xalkXoK8jBjTJj65",
    title: "Quiet songs",
    artist: "",
    tracks: [{
      trackId: "4PTG3Z6ehGkBFwjybzWkR8",
      title: "First song",
      artist: "Some artist",
      imageId: null,
      durationMs: 1_000,
      metadataResolved: true,
    }],
    partial: false,
    total: 1,
    readEnd: "complete",
    duplicateCount: 0,
    ...overrides,
  };
}

/** Parse every link as the same Spotify playlist. */
const parsesPlaylist = (): Partial<MusicSourcesController> => ({
  parseOnlineInput: vi.fn(() => ({ source: { kind: "spotify-playlist", playlistId: "p" }, error: null })) as unknown as
    MusicSourcesController["parseOnlineInput"],
});

/** Build the parts of the sources controller that adding online music reads. */
function sourcesController(overrides: Partial<MusicSourcesController> = {}): MusicSourcesController {
  return {
    busy: false,
    resolving: false,
    resolutionProgress: null,
    resolutionError: null,
    resolutionNeedsAccess: false,
    cancelResolution: vi.fn(),
    parseOnlineInput: vi.fn(() => ({ source: { kind: "youtube-video", videoId: "old" }, error: null })),
    resolveOnline: vi.fn(async () => null),
    ...overrides,
  } as unknown as MusicSourcesController;
}

describe("MusicAddSourceDialog", () => {
  let target: HTMLDivElement | undefined;
  let component: ReturnType<typeof mount> | undefined;
  const onClose = vi.fn();

  beforeEach(() => {
    onClose.mockClear();
    native.youtubeAccess = true;
    native.spotifyAccess = true;
    native.focusMusicWindow.mockClear();
    vi.stubGlobal("ResizeObserver", InertObserver);
    vi.stubGlobal("IntersectionObserver", InertObserver);
    vi.stubGlobal("matchMedia", vi.fn(() => ({ matches: true })));
  });

  afterEach(async () => {
    if (component) await unmount(component);
    vi.unstubAllGlobals();
    target?.remove();
    component = undefined;
    target = undefined;
  });

  /** Open the dialog for a service as the builder does, once the browser access is read. */
  async function openDialog(controller: MusicSourcesController, kind: MusicTabService = "youtube"): Promise<HTMLElement> {
    await readMusicTabAccess();
    target = document.createElement("div");
    document.body.append(target);
    component = mount(MusicAddSourceDialog, {
      target,
      props: { controller, kind, onClose, onSaved: vi.fn() },
    });
    await tick();
    const dialog = document.body.querySelector<HTMLElement>("[role='dialog']");
    if (!dialog) throw new Error("missing dialog");
    return dialog;
  }

  function linkInput(dialog: HTMLElement): HTMLInputElement | null {
    return dialog.querySelector<HTMLInputElement>(".source-input");
  }

  function guide(dialog: HTMLElement): HTMLElement | null {
    return dialog.querySelector<HTMLElement>("[data-music-tab-access]");
  }

  function closeButton(dialog: HTMLElement): HTMLButtonElement {
    const button = dialog.querySelector<HTMLButtonElement>("[data-dialog-close]");
    if (!button) throw new Error("missing close button");
    return button;
  }

  function clickButton(dialog: HTMLElement, text: string): void {
    const button = [...dialog.querySelectorAll<HTMLButtonElement>("button")]
      .find((candidate) => candidate.textContent?.includes(text));
    if (!button) throw new Error(`missing button ${text}`);
    button.click();
    flushSync();
  }

  function typeLink(dialog: HTMLElement, value: string): void {
    const input = linkInput(dialog);
    if (!input) throw new Error("missing link input");
    input.value = value;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  }

  it("ignores a link preview that resolves after the link was edited", async () => {
    let finishResolution: (preview: MusicYouTubeSourcePreview | null) => void = () => undefined;
    const controller = sourcesController({
      resolveOnline: vi.fn(() => new Promise<MusicYouTubeSourcePreview | null>((resolve) => { finishResolution = resolve; })),
    });
    const dialog = await openDialog(controller);

    typeLink(dialog, "https://www.youtube.com/watch?v=old");
    clickButton(dialog, "Preview");
    typeLink(dialog, "https://www.youtube.com/watch?v=new");
    expect(controller.cancelResolution).toHaveBeenCalled();

    finishResolution(videoPreview("old", "Old video"));
    await tick();
    await tick();

    expect(dialog.textContent).not.toContain("Old video");
    expect(dialog.textContent).not.toContain("Add to library");
  });

  it("starts at the link without redundant guidance when the extension may already play YouTube", async () => {
    const dialog = await openDialog(sourcesController());
    const previewButton = [...dialog.querySelectorAll<HTMLButtonElement>("button")]
      .find((button) => button.textContent?.includes("Preview"));

    expect(guide(dialog)).toBeNull();
    expect(dialog.textContent).toContain("YouTube");
    expect(dialog.textContent).not.toContain("Add to library");
    expect(linkInput(dialog)?.classList.contains("field")).toBe(true);
    expect(previewButton?.classList.contains("h-(--control-height)")).toBe(true);
  });

  it("explains how to turn on YouTube music before it asks for a link", async () => {
    native.youtubeAccess = false;
    const dialog = await openDialog(sourcesController());

    await vi.waitFor(() => expect(guide(dialog)?.dataset.musicTabAccess).toBe("turn-on"));
    expect(linkInput(dialog)).toBeNull();

    clickButton(dialog, "Continue without it");
    expect(linkInput(dialog)).not.toBeNull();
    expect(guide(dialog)).toBeNull();
  });

  it("moves on to the link by itself once YouTube music is on", async () => {
    native.youtubeAccess = false;
    const dialog = await openDialog(sourcesController());
    await vi.waitFor(() => expect(guide(dialog)?.dataset.musicTabAccess).toBe("turn-on"));

    native.youtubeAccess = true;
    window.dispatchEvent(new Event("focus"));

    await vi.waitFor(() => expect(linkInput(dialog)).not.toBeNull());
    await vi.waitFor(() => expect(document.activeElement).toBe(linkInput(dialog)));
  });

  it("returns to the guide and keeps the link when a playlist needs the access", async () => {
    native.youtubeAccess = false;
    const controller = sourcesController({ resolutionError: "Turn it on", resolutionNeedsAccess: true });
    const dialog = await openDialog(controller);
    clickButton(dialog, "Continue without it");

    typeLink(dialog, "https://www.youtube.com/playlist?list=PL1");
    clickButton(dialog, "Preview");
    await vi.waitFor(() => expect(guide(dialog)).not.toBeNull());
    expect(dialog.textContent).not.toContain("Turn it on");

    clickButton(dialog, "Continue without it");
    expect(linkInput(dialog)?.value).toBe("https://www.youtube.com/playlist?list=PL1");
  });

  it("asks for Spotify by its own access and offers no way around it", async () => {
    native.spotifyAccess = false;
    const dialog = await openDialog(sourcesController(), "spotify");

    await vi.waitFor(() => expect(guide(dialog)?.dataset.musicTabAccess).toBe("turn-on"));
    expect(dialog.textContent).toContain("Turn on Spotify music");
    expect(dialog.textContent).not.toContain("Continue without it");
    expect(linkInput(dialog)).toBeNull();
    expect(dialog.querySelector("footer")).toBeNull();
    closeButton(dialog).click();
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("keeps the focus inside when a Spotify read needs the access again", async () => {
    const controller = sourcesController({ ...parsesPlaylist(), resolutionNeedsAccess: true });
    const dialog = await openDialog(controller, "spotify");
    native.spotifyAccess = false;
    typeLink(dialog, PLAYLIST_LINK);
    clickButton(dialog, "Preview");
    await vi.waitFor(() => expect(guide(dialog)).not.toBeNull());
    await vi.waitFor(() => expect(dialog.contains(document.activeElement)).toBe(true));
  });

  it("previews a Spotify playlist with its songs and artists", async () => {
    const controller = sourcesController({ resolveOnline: vi.fn(async () => playlistPreview()) });
    const dialog = await openDialog(controller, "spotify");
    expect(linkInput(dialog)?.placeholder).toContain("open.spotify.com");

    typeLink(dialog, PLAYLIST_LINK);
    clickButton(dialog, "Preview");
    await vi.waitFor(() => expect(dialog.textContent).toContain("First song"));
    expect(native.focusMusicWindow).toHaveBeenCalledOnce();

    expect(controller.parseOnlineInput).toHaveBeenCalledWith("spotify", expect.any(String));
    expect(dialog.textContent).toContain("Some artist");
    expect(dialog.textContent).toContain("Add to library");
  });

  it("explains that a Spotify playlist opens in the browser before a link is typed, with the link focused", async () => {
    const dialog = await openDialog(sourcesController(parsesPlaylist()), "spotify");
    const explained = dialog.querySelector<HTMLElement>("[data-playlist-read]");
    expect(explained?.dataset.playlistRead).toBe("explained");
    expect(dialog.textContent).toContain("then closes it by itself");
    expect(dialog.querySelector("[role='progressbar']")).toBeNull();
    expect(document.activeElement).toBe(linkInput(dialog));

    typeLink(dialog, PLAYLIST_LINK);
    expect(dialog.querySelector("[data-playlist-read]")).toBe(explained);
  });

  it("opens on the final content, never on a check of the browser", async () => {
    native.spotifyAccess = false;
    await readMusicTabAccess();
    native.spotifyAccess = true;
    const dialog = await openDialog(sourcesController(), "spotify");
    expect(guide(dialog)).toBeNull();
    expect(linkInput(dialog)).not.toBeNull();
    expect(dialog.querySelector("[data-playlist-read='explained'] figure")).not.toBeNull();
  });

  it("follows no playlist while it reads a single song", async () => {
    const dialog = await openDialog(sourcesController({ resolving: true }), "spotify");
    typeLink(dialog, "https://open.spotify.com/track/4PTG3Z6ehGkBFwjybzWkR8");
    expect(dialog.querySelector<HTMLElement>("[data-playlist-read]")?.dataset.playlistRead).toBe("explained");
  });

  it("explains nothing for YouTube, whose playlists open nothing in front", async () => {
    const dialog = await openDialog(sourcesController(parsesPlaylist()));
    typeLink(dialog, "https://www.youtube.com/playlist?list=PL1");
    expect(dialog.querySelector("[data-playlist-read]")).toBeNull();
  });

  it.each([
    [{ phase: "connecting" }, "Waiting for a browser", null],
    [{ phase: "reading", read: 0, total: null, hidden: false }, "Opening the playlist", null],
    [{ phase: "reading", read: 30, total: 60, hidden: false }, "30 of 60 songs read", "50"],
    [{ phase: "reading", read: 30, total: 60, hidden: true }, "Keep the Spotify page in view", "50"],
  ] as const)("follows the read at %j", async (resolutionProgress, text, value) => {
    const controller = sourcesController({ ...parsesPlaylist(), resolving: true, resolutionProgress });
    const dialog = await openDialog(controller, "spotify");
    typeLink(dialog, PLAYLIST_LINK);
    expect(dialog.querySelector("[data-playlist-read] [role='status']")?.textContent).toContain(text);
    expect(dialog.querySelector("[role='progressbar']")?.getAttribute("aria-valuenow")).toBe(value);
  });

  it("stops a running read when it is closed", async () => {
    const controller = sourcesController({ ...parsesPlaylist(), resolving: true });
    const dialog = await openDialog(controller, "spotify");
    closeButton(dialog).click();
    expect(controller.cancelResolution).toHaveBeenCalled();
    expect(onClose).toHaveBeenCalledOnce();
  });

  it.each([[false, 1], [true, 0]])("comes back to the front after a failed read, unless the page was hidden: %s", async (hidden, times) => {
    const controller = sourcesController({
      ...parsesPlaylist(),
      resolveOnline: vi.fn(async () => null),
      resolutionError: "Not read",
      resolutionProgress: { phase: "reading", read: 0, total: null, hidden },
    });
    const dialog = await openDialog(controller, "spotify");
    typeLink(dialog, PLAYLIST_LINK);
    clickButton(dialog, "Preview");
    await vi.waitFor(() => expect(dialog.textContent).toContain("Not read"));
    expect(dialog.textContent?.indexOf("Not read")).toBeLessThan(dialog.textContent?.indexOf("then closes it by itself") ?? 0);
    expect(native.focusMusicWindow).toHaveBeenCalledTimes(times);
  });

  it("says why a read stopped early and reads again on request", async () => {
    const partial = playlistPreview({ partial: true, total: 47, readEnd: "hidden" });
    const resolveOnline = vi.fn(async () => partial).mockResolvedValueOnce(partial).mockResolvedValueOnce(playlistPreview());
    const dialog = await openDialog(sourcesController({ ...parsesPlaylist(), resolveOnline }), "spotify");
    typeLink(dialog, PLAYLIST_LINK);
    clickButton(dialog, "Preview");
    await vi.waitFor(() => expect(dialog.textContent).toContain("Only 1 of 47 songs were read"));
    expect(native.focusMusicWindow).not.toHaveBeenCalled();

    dialog.querySelector<HTMLButtonElement>("[data-notice-retry]")?.click();
    await vi.waitFor(() => expect(dialog.textContent).not.toContain("Only 1 of 47"));
    expect(resolveOnline).toHaveBeenCalledTimes(2);
  });
});
