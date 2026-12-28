// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DistractionsExtensionStatus } from "$lib/api/distractions";
import {
  spotifyPlaylistSourceFromId,
  spotifyTrackSourceFromId,
  youtubePlaylistSourceFromId,
  youtubeVideoSourceFromId,
  type OnlineMusicSource,
} from "$lib/music/sources";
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

/** Names each picture in its address, and fails for one id. */
vi.mock("$lib/music/library/artwork-cache", () => ({
  musicSpotifyCoverDataUrl: async (id: string) => id === "missing" ? null : `data:cover,${id}`,
  musicYouTubeThumbnailDataUrl: async (id: string) => `data:thumbnail,${id}`,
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

const PLAYLIST_LINK = "https://open.spotify.com/playlist/5kQz7WmVb2TnRx9LpGc3Yd";
const SONG_LINK = "https://open.spotify.com/track/4PTG3Z6ehGkBFwjybzWkR8";
const SHORT_LINK = "https://spotify.link/hRkBrwub9xb";
const VIDEO_LINK = "https://www.youtube.com/watch?v=abcDEF_1234";
const YOUTUBE_PLAYLIST_LINK = "https://www.youtube.com/playlist?list=PLabcdef12345";
const EDITED_VIDEO_LINK = "https://www.youtube.com/watch?v=newDEF_1234";

/** The answers of the native link reader for the links that these tests type. */
const LINK_SOURCES: Readonly<Record<string, OnlineMusicSource>> = {
  [PLAYLIST_LINK]: spotifyPlaylistSourceFromId("5kQz7WmVb2TnRx9LpGc3Yd"),
  [SONG_LINK]: spotifyTrackSourceFromId("4PTG3Z6ehGkBFwjybzWkR8"),
  [SHORT_LINK]: { kind: "spotify-short-link", originalInput: SHORT_LINK, code: "hRkBrwub9xb" },
  [VIDEO_LINK]: youtubeVideoSourceFromId("abcDEF_1234"),
  [EDITED_VIDEO_LINK]: youtubeVideoSourceFromId("newDEF_1234"),
  [YOUTUBE_PLAYLIST_LINK]: youtubePlaylistSourceFromId("PLabcdef12345"),
};

/** Build a preview of a Spotify playlist with one song. */
function playlistPreview(overrides: Partial<MusicSpotifySourcePreview> = {}): MusicSpotifySourcePreview {
  return {
    kind: "spotify-playlist",
    playlistId: "5kQz7WmVb2TnRx9LpGc3Yd",
    title: "Quiet songs",
    artist: "",
    imageId: null,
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

/** Build the parts of the sources controller that adding online music reads. */
function sourcesController(overrides: Partial<MusicSourcesController> = {}): MusicSourcesController {
  return {
    busy: false,
    resolving: false,
    resolutionProgress: null,
    resolutionError: null,
    resolutionNeedsAccess: false,
    cancelResolution: vi.fn(),
    parseOnlineInput: async (input: string) => {
      const source = LINK_SOURCES[input];
      return source ? { source, error: null } : { source: null, error: "Not a link" };
    },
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

  /** Open the dialog for links as the builder does, once the browser access is read. */
  async function openDialog(controller: MusicSourcesController): Promise<HTMLElement> {
    await readMusicTabAccess();
    target = document.createElement("div");
    document.body.append(target);
    component = mount(MusicAddSourceDialog, {
      target,
      props: { controller, kind: "online", onClose, onSaved: vi.fn() },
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

  function linkGuide(dialog: HTMLElement): HTMLElement | null {
    return dialog.querySelector<HTMLElement>("[data-link-guide]");
  }

  function previewButton(dialog: HTMLElement): HTMLButtonElement | undefined {
    return [...dialog.querySelectorAll<HTMLButtonElement>("button")].find((button) => button.textContent?.includes("Preview"));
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

  /** Types a link and waits until the dialog shows what it leads to. */
  async function typeLink(dialog: HTMLElement, value: string): Promise<void> {
    const input = linkInput(dialog);
    if (!input) throw new Error("missing link input");
    input.value = value;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    await tick();
    await tick();
    flushSync();
  }

  it("ignores a link preview that resolves after the link was edited", async () => {
    let finishResolution: (preview: MusicYouTubeSourcePreview | null) => void = () => undefined;
    const controller = sourcesController({
      resolveOnline: vi.fn(() => new Promise<MusicYouTubeSourcePreview | null>((resolve) => { finishResolution = resolve; })),
    });
    const dialog = await openDialog(controller);

    await typeLink(dialog, VIDEO_LINK);
    clickButton(dialog, "Preview");
    await vi.waitFor(() => expect(controller.resolveOnline).toHaveBeenCalledOnce());
    await typeLink(dialog, EDITED_VIDEO_LINK);
    expect(controller.cancelResolution).toHaveBeenCalled();

    finishResolution(videoPreview("old", "Old video"));
    await tick();
    await tick();

    expect(dialog.textContent).not.toContain("Old video");
    expect(dialog.textContent).not.toContain("Add to library");
  });

  it("shows how the music plays before there is a link, with the link focused", async () => {
    const dialog = await openDialog(sourcesController());

    expect(guide(dialog)).toBeNull();
    expect(linkGuide(dialog)?.dataset.linkGuide).toBe("playback");
    expect(dialog.querySelector("[data-link-guide] figure")).not.toBeNull();
    expect(dialog.textContent).not.toContain("Add to library");
    expect(document.activeElement).toBe(linkInput(dialog));
    expect(previewButton(dialog)?.disabled).toBe(true);
  });

  it("keeps that scene for a YouTube link and shows the read for a Spotify one", async () => {
    const dialog = await openDialog(sourcesController());
    const figure = dialog.querySelector("[data-link-guide] figure");

    for (const link of ["no link", VIDEO_LINK, YOUTUBE_PLAYLIST_LINK]) {
      await typeLink(dialog, link);
      expect(dialog.querySelector("[data-link-guide='playback'] figure")).toBe(figure);
    }
    await typeLink(dialog, PLAYLIST_LINK);
    expect(linkGuide(dialog)?.dataset.linkGuide).toBe("playlist-read");
    expect(dialog.textContent).toContain("then closes it by itself");
    expect(dialog.querySelector("[role='progressbar']")).toBeNull();
  });

  it("keeps the scene under the preview of a single video", async () => {
    const dialog = await openDialog(sourcesController({ resolveOnline: vi.fn(async () => videoPreview("abcDEF_1234", "Some video")) }));
    await typeLink(dialog, VIDEO_LINK);
    clickButton(dialog, "Preview");
    await vi.waitFor(() => expect(dialog.textContent).toContain("Some video"));
    expect(linkGuide(dialog)?.dataset.linkGuide).toBe("playback");
    expect(dialog.textContent).toContain("Add to library");
  });

  it("explains how to turn on the music while the browser may play neither service", async () => {
    native.youtubeAccess = false;
    native.spotifyAccess = false;
    const dialog = await openDialog(sourcesController());
    await vi.waitFor(() => expect(guide(dialog)?.dataset.musicTabAccess).toBe("turn-on"));
    expect(linkGuide(dialog)).toBeNull();
    await typeLink(dialog, "half a link");

    native.spotifyAccess = true;
    window.dispatchEvent(new Event("focus"));

    await vi.waitFor(() => expect(linkGuide(dialog)?.dataset.linkGuide).toBe("playback"));
    expect(guide(dialog)).toBeNull();
    expect(linkInput(dialog)?.value).toBe("half a link");
  });

  it.each([
    [PLAYLIST_LINK, true],
    [SONG_LINK, true],
    [SHORT_LINK, true],
    [YOUTUBE_PLAYLIST_LINK, true],
    [VIDEO_LINK, false],
  ])("asks for the access of the service of %s, and waits for it: %s", async (link, waits) => {
    const spotify = link.includes("spotify");
    native.spotifyAccess = !spotify;
    native.youtubeAccess = spotify;
    const dialog = await openDialog(sourcesController());
    expect(guide(dialog)).toBeNull();

    await typeLink(dialog, link);
    await vi.waitFor(() => expect(guide(dialog)?.dataset.musicTabAccess).toBe("turn-on"));
    expect(guide(dialog)?.textContent).toContain(spotify ? "Spotify" : "YouTube");
    expect(previewButton(dialog)?.disabled).toBe(waits);
  });

  it("shows the guide instead of the error when the access was turned off meanwhile", async () => {
    const dialog = await openDialog(sourcesController({ resolutionError: "Turn it on", resolutionNeedsAccess: true }));
    native.spotifyAccess = false;
    await typeLink(dialog, PLAYLIST_LINK);
    clickButton(dialog, "Preview");
    await vi.waitFor(() => expect(guide(dialog)).not.toBeNull());
    expect(dialog.textContent).not.toContain("Turn it on");
    expect(linkInput(dialog)?.value).toBe(PLAYLIST_LINK);
  });

  it("shows the error when the browser refuses the access that the extension reports", async () => {
    const dialog = await openDialog(sourcesController({ resolutionError: "Turn it on", resolutionNeedsAccess: true }));
    await typeLink(dialog, PLAYLIST_LINK);
    clickButton(dialog, "Preview");
    await vi.waitFor(() => expect(linkGuide(dialog)?.textContent).toContain("Turn it on"));
  });

  it("explains a link that the library does not take", async () => {
    const dialog = await openDialog(sourcesController());
    await typeLink(dialog, "https://example.com/song");
    clickButton(dialog, "Preview");
    await vi.waitFor(() => expect(linkGuide(dialog)?.textContent).toContain("Not a link"));
  });

  it("ignores the answer for a link that was edited before it arrived", async () => {
    const answers = new Map<string, () => void>();
    const controller = sourcesController({
      parseOnlineInput: (input: string) => new Promise((resolve) => {
        const source = LINK_SOURCES[input];
        answers.set(input, () => { resolve(source ? { source, error: null } : { source: null, error: "Not a link" }); });
      }),
    });
    const dialog = await openDialog(controller);
    await typeLink(dialog, PLAYLIST_LINK);
    clickButton(dialog, "Preview");
    await typeLink(dialog, VIDEO_LINK);

    answers.get(VIDEO_LINK)?.();
    await tick();
    answers.get(PLAYLIST_LINK)?.();
    await tick();
    await tick();

    expect(linkGuide(dialog)?.dataset.linkGuide).toBe("playback");
    expect(controller.resolveOnline).not.toHaveBeenCalled();
  });

  it("previews a Spotify playlist with its songs and artists", async () => {
    const controller = sourcesController({ resolveOnline: vi.fn(async () => playlistPreview()) });
    const dialog = await openDialog(controller);

    await typeLink(dialog, PLAYLIST_LINK);
    clickButton(dialog, "Preview");
    await vi.waitFor(() => expect(dialog.textContent).toContain("First song"));
    expect(native.focusMusicWindow).toHaveBeenCalledOnce();

    expect(dialog.textContent).toContain("Some artist");
    expect(dialog.textContent).toContain("Add to library");
  });

  it("shows the picture of every song in view and the number of songs under the name", async () => {
    const [first] = playlistPreview().tracks;
    if (!first) throw new Error("missing song");
    const tracks = Array.from({ length: 200 }, (_, index) => ({ ...first, trackId: `song-${index}`, imageId: index === 1 ? null : `cover-${index}` }));
    const dialog = await openDialog(sourcesController({ resolveOnline: vi.fn(async () => playlistPreview({ tracks })) }));
    await typeLink(dialog, PLAYLIST_LINK);
    clickButton(dialog, "Preview");
    await vi.waitFor(() => expect(dialog.querySelector(".online-track img")).not.toBeNull());

    expect(dialog.querySelector("[data-preview-details]")?.textContent).toBe("200 tracks");
    expect(dialog.querySelector(".online-summary img")?.getAttribute("src")).toBe("data:cover,cover-0");
    const rows = [...dialog.querySelectorAll(".online-track")];
    expect(rows.length).toBeLessThan(20);
    expect(rows.slice(0, 3).map((row) => row.querySelector("img")?.getAttribute("src") ?? null))
      .toEqual(["data:cover,cover-0", null, "data:cover,cover-2"]);
    expect(rows[1]?.querySelector("[data-online-picture] svg")).not.toBeNull();
  });

  it.each([
    ["the cover of the playlist", "playlist-cover", "data:cover,playlist-cover"],
    ["the cover of the first song when the one of the playlist does not load", "missing", "data:cover,song-cover"],
  ])("shows %s", async (_, imageId, shown) => {
    const tracks = playlistPreview().tracks.map((track) => ({ ...track, imageId: "song-cover" }));
    const dialog = await openDialog(sourcesController({ resolveOnline: vi.fn(async () => playlistPreview({ imageId, tracks })) }));
    await typeLink(dialog, PLAYLIST_LINK);
    clickButton(dialog, "Preview");
    await vi.waitFor(() => expect(dialog.querySelector(".online-summary img")?.getAttribute("src")).toBe(shown));
  });

  it("opens on the final content, never on a check of the browser", async () => {
    native.youtubeAccess = false;
    native.spotifyAccess = false;
    await readMusicTabAccess();
    native.youtubeAccess = true;
    const dialog = await openDialog(sourcesController());
    expect(guide(dialog)).toBeNull();
    expect(dialog.querySelector("[data-link-guide] figure")).not.toBeNull();
  });

  it("follows no playlist while it reads a single song", async () => {
    const dialog = await openDialog(sourcesController({ resolving: true }));
    await typeLink(dialog, SONG_LINK);
    expect(linkGuide(dialog)?.dataset.linkGuide).toBe("playlist-read");
    expect(dialog.querySelector("[role='progressbar']")).toBeNull();
  });

  it.each([[null, false], [{ phase: "connecting" }, true]] as const)("follows a short link as a playlist once a read reports %j", async (resolutionProgress, follows) => {
    const dialog = await openDialog(sourcesController({ resolving: true, resolutionProgress }));
    await typeLink(dialog, SHORT_LINK);
    expect(linkGuide(dialog)?.dataset.linkGuide).toBe("playlist-read");
    expect(dialog.querySelector("[role='progressbar']") !== null).toBe(follows);
  });

  it("follows the read of a YouTube playlist without leaving its scene", async () => {
    const dialog = await openDialog(sourcesController({ resolving: true }));
    await typeLink(dialog, YOUTUBE_PLAYLIST_LINK);
    expect(linkGuide(dialog)?.dataset.linkGuide).toBe("playback");
    expect(dialog.querySelector("[role='progressbar']")).not.toBeNull();
  });

  it.each([
    [{ phase: "connecting" }, "Waiting for a browser", null],
    [{ phase: "reading", read: 0, total: null, hidden: false }, "Opening the playlist", null],
    [{ phase: "reading", read: 30, total: 60, hidden: false }, "30 of 60 songs read", "50"],
    [{ phase: "reading", read: 30, total: 60, hidden: true }, "leave the Spotify page visible", "50"],
    [{ phase: "reading", read: 0, total: null, hidden: true }, "leave the Spotify page visible", "0"],
  ] as const)("follows the read at %j", async (resolutionProgress, text, value) => {
    const controller = sourcesController({ resolving: true, resolutionProgress });
    const dialog = await openDialog(controller);
    await typeLink(dialog, PLAYLIST_LINK);
    expect(dialog.querySelector("[data-playlist-read-progress] [role='status']")?.textContent).toContain(text);
    expect(dialog.querySelector("[role='progressbar']")?.getAttribute("aria-valuenow")).toBe(value);
  });

  it("stops a running read when it is closed", async () => {
    const controller = sourcesController({ resolving: true });
    const dialog = await openDialog(controller);
    closeButton(dialog).click();
    expect(controller.cancelResolution).toHaveBeenCalled();
    expect(onClose).toHaveBeenCalledOnce();
  });

  it.each([
    [PLAYLIST_LINK, false, 1],
    [PLAYLIST_LINK, true, 0],
    [SHORT_LINK, false, 1],
  ])("comes back to the front after a failed read of %s, unless the page was hidden: %s", async (link, hidden, times) => {
    const controller = sourcesController({
      resolveOnline: vi.fn(async () => null),
      resolutionError: "Not read",
      resolutionProgress: { phase: "reading", read: 0, total: null, hidden },
    });
    const dialog = await openDialog(controller);
    await typeLink(dialog, link);
    clickButton(dialog, "Preview");
    await vi.waitFor(() => expect(dialog.textContent).toContain("Not read"));
    expect(linkGuide(dialog)?.textContent).toContain("Not read");
    expect(native.focusMusicWindow).toHaveBeenCalledTimes(times);
  });

  it("says why a read stopped early and reads again on request", async () => {
    const partial = playlistPreview({ partial: true, total: 47, readEnd: "hidden" });
    const resolveOnline = vi.fn(async () => partial).mockResolvedValueOnce(partial).mockResolvedValueOnce(playlistPreview());
    const dialog = await openDialog(sourcesController({ resolveOnline }));
    await typeLink(dialog, PLAYLIST_LINK);
    clickButton(dialog, "Preview");
    await vi.waitFor(() => expect(dialog.textContent).toContain("Only 1 of 47 songs were read"));
    expect(native.focusMusicWindow).not.toHaveBeenCalled();

    dialog.querySelector<HTMLButtonElement>("[data-notice-retry]")?.click();
    await vi.waitFor(() => expect(dialog.textContent).not.toContain("Only 1 of 47"));
    expect(resolveOnline).toHaveBeenCalledTimes(2);
  });
});
