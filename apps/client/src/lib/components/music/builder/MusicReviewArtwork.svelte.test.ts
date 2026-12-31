// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { MusicItemListEntry } from "$lib/music/library/contracts";
import type { getMusicPlayer } from "$lib/stores/music-player.svelte";
import MusicReviewArtwork from "./MusicReviewArtwork.svelte";

const { loadMusicVideoStill } = vi.hoisted(() => ({ loadMusicVideoStill: vi.fn() }));

vi.mock("$lib/music/review/video-still", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/music/review/video-still")>(),
  loadMusicVideoStill,
}));

function trackOf(sourceKind: MusicItemListEntry["sourceKind"], mediaKind: MusicItemListEntry["mediaKind"]): MusicItemListEntry {
  return { id: "track", sourceKind, mediaKind } as unknown as MusicItemListEntry;
}

describe("MusicReviewArtwork", () => {
  let component: ReturnType<typeof mount> | null = null;

  afterEach(async () => {
    if (component) await unmount(component);
    component = null;
    document.body.replaceChildren();
    vi.clearAllMocks();
  });

  async function show(item: MusicItemListEntry, videoPath: string | null, artworkUrl: string | null = null) {
    const claimSurface = vi.fn(() => () => undefined);
    const player = $state({
      localVideoReady: false, localHasVideo: false, localMediaElement: null as HTMLVideoElement | null, currentArtworkUrl: null,
      claimSurface, holdLocalFile: vi.fn(), handleArtworkLoaded: vi.fn(), handleArtworkError: vi.fn(),
    });
    const props = $state({
      item, videoPath, artworkUrl, ready: false, surfaceOwner: "review", surfacePriority: 100,
      player: player as unknown as ReturnType<typeof getMusicPlayer>,
    });
    component = mount(MusicReviewArtwork, { target: document.body, props });
    await tick();
    const picture = document.querySelector<HTMLElement>("[data-music-review-picture]");
    if (!picture) throw new Error("The picture is missing.");
    return { player, props, picture, claimSurface, ratio: () => Number(picture.style.getPropertyValue("--media-ratio")) };
  }

  it("shows a frame of a local video, then the shape of the video that plays", async () => {
    const still = document.createElement("canvas");
    let finish: (loaded: { picture: HTMLCanvasElement; ratio: number }) => void = () => undefined;
    loadMusicVideoStill.mockReturnValueOnce(new Promise((resolve) => { finish = resolve; }));
    const view = await show(trackOf("local-file", "video"), "/Music/clip.mp4");
    expect(view.ratio()).toBeCloseTo(16 / 9);
    finish({ picture: still, ratio: 4 / 3 });
    await vi.waitFor(() => expect(view.picture.contains(still)).toBe(true));
    expect(view.ratio()).toBeCloseTo(4 / 3);
    expect(view.claimSurface).toHaveBeenLastCalledWith("review", null, 100);

    const video = document.createElement("video");
    Object.defineProperties(video, { videoWidth: { value: 2000 }, videoHeight: { value: 1000 } });
    view.props.ready = true;
    view.player.localMediaElement = video;
    view.player.localVideoReady = true;
    await tick();
    expect(view.claimSurface).toHaveBeenLastCalledWith("review", view.picture, 100);
    expect(view.ratio()).toBe(2);
    expect(loadMusicVideoStill).toHaveBeenCalledOnce();
  });

  it("drops the frame of a track that is not shown anymore", async () => {
    let finish: (still: { picture: HTMLCanvasElement; ratio: number }) => void = () => undefined;
    loadMusicVideoStill.mockReturnValueOnce(new Promise((resolve) => { finish = resolve; })).mockResolvedValue(null);
    const view = await show(trackOf("local-file", "video"), "/Music/first.mp4");
    view.props.videoPath = "/Music/second.mp4";
    await tick();
    expect(loadMusicVideoStill.mock.calls[0][2].aborted).toBe(true);
    finish({ picture: document.createElement("canvas"), ratio: 1 });
    await tick();
    expect(view.picture.querySelector("canvas")).toBeNull();
  });

  it("uses the thumbnail of a YouTube video and keeps other tracks square", async () => {
    const online = await show(trackOf("youtube-video", "video"), null, "data:image/png;base64,");
    expect(online.ratio()).toBeCloseTo(16 / 9);
    expect(online.picture.querySelector("img")).not.toBeNull();
    if (component) await unmount(component);
    const song = await show(trackOf("local-file", "audio"), null);
    expect(song.ratio()).toBe(1);
    expect(loadMusicVideoStill).not.toHaveBeenCalled();
  });
});
