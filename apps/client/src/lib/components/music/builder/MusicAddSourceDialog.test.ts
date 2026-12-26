// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DistractionsExtensionStatus } from "$lib/api/distractions";
import type { MusicTabService } from "$lib/api/music";
import type { MusicSourcesController } from "$lib/music/sources/controller.svelte";
import type { MusicSpotifySourcePreview } from "$lib/music/sources/spotify-source-resolver";
import type { MusicYouTubeSourcePreview } from "$lib/music/sources/youtube-source-resolver";
import { getDistractionsExtensionConnection } from "$lib/stores/distractions-extension-status.svelte";
import MusicAddSourceDialog from "./MusicAddSourceDialog.svelte";

const native = vi.hoisted(() => ({ youtubeAccess: true, spotifyAccess: true }));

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

/** Build the parts of the sources controller that adding online music reads. */
function sourcesController(overrides: Partial<MusicSourcesController> = {}): MusicSourcesController {
  return {
    busy: false,
    resolving: false,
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

  beforeEach(() => {
    native.youtubeAccess = true;
    native.spotifyAccess = true;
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

  /** Open the dialog for a service with the last status the app already knows. */
  async function openDialog(controller: MusicSourcesController, kind: MusicTabService = "youtube"): Promise<HTMLElement> {
    await getDistractionsExtensionConnection().refresh();
    target = document.createElement("div");
    document.body.append(target);
    component = mount(MusicAddSourceDialog, {
      target,
      props: { controller, kind, onClose: vi.fn(), onSaved: vi.fn() },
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
  });

  it("previews a Spotify playlist with its songs and artists", async () => {
    const preview: MusicSpotifySourcePreview = {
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
      duplicateCount: 0,
    };
    const controller = sourcesController({ resolveOnline: vi.fn(async () => preview) });
    const dialog = await openDialog(controller, "spotify");
    expect(linkInput(dialog)?.placeholder).toContain("open.spotify.com");

    typeLink(dialog, "https://open.spotify.com/playlist/43iW54xalkXoK8jBjTJj65");
    clickButton(dialog, "Preview");
    await vi.waitFor(() => expect(dialog.textContent).toContain("First song"));

    expect(controller.parseOnlineInput).toHaveBeenCalledWith("spotify", expect.any(String));
    expect(dialog.textContent).toContain("Some artist");
    expect(dialog.textContent).toContain("Add to library");
  });
});
