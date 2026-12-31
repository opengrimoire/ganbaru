// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { MusicBuilderInspectorController } from "$lib/music/builder/inspector.svelte";
import { MUSIC_SKIP_TO_END_MS } from "$lib/music/builder/skip-parts";
import type { MusicInspectorDetail, MusicItemListEntry, MusicSkipRange } from "$lib/music/library/contracts";
import type { MusicReviewAuditionController } from "$lib/music/review/audition.svelte";

const api = vi.hoisted(() => ({ saveMusicItemSkipRanges: vi.fn() }));

vi.mock("$lib/api/music-library", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/music-library")>(),
  ...api,
}));
vi.mock("$lib/music/review", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/music/review")>(),
  musicReviewArtworkDataUrl: async () => null,
}));

const DURATION_MS = 200_000;
const item: MusicItemListEntry = {
  id: "song", identityKey: "youtube:song", sourceKind: "youtube-video", mediaKind: "video",
  title: "Song", artist: "Artist", album: "", localRootId: null, relativePath: null,
  sourceCollectionIds: [], originalArtworkIdentity: null, artworkOverride: null, youtubeResolutionState: null, spotifyImageId: null, durationMs: DURATION_MS,
  availability: "available", reviewState: "reviewed", discoveredAtMs: 1, updatedAtMs: 1, version: 1,
  playlistCount: 2, activeSnoozeCount: 0, lastPlayedAtMs: null, playCount: 0,
  membershipId: "m1", membershipOrderKey: "a0", membershipWeight: "normal",
  membershipEnabled: true, membershipVersion: 1, fileReceived: false, skipRangeCount: 0,
};

/** A Review player that holds the track as soon as it is previewed. */
function createAudition() {
  const player = $state({
    isPlaying: false, currentSource: null, localHasVideo: false, currentArtworkUrl: null, tabLoading: false, playerError: null,
    snapshot: { positionMs: 0, durationMs: DURATION_MS, rate: 1 },
  });
  const audition = $state<{ itemId: string | null }>({ itemId: null });
  const actions = {
    claimSurface: () => () => undefined,
    seekToMs: vi.fn(async (positionMs: number) => { player.snapshot = { ...player.snapshot, positionMs }; }),
    togglePlay: vi.fn(async () => { player.isPlaying = !player.isPlaying; }),
    pausePlayback: vi.fn(async () => { player.isPlaying = false; }),
  };
  Object.assign(player, actions);
  const controller = {
    musicPlayer: player,
    get ownsPlayback() { return audition.itemId !== null; },
    get reviewItemId() { return audition.itemId; },
    errorFor: () => null,
    preview: vi.fn(async (detail: MusicInspectorDetail) => { audition.itemId = detail.item.id; player.isPlaying = true; return true; }),
    restore: vi.fn(async () => { audition.itemId = null; }),
  };
  return { player, actions, controller, audition: controller as unknown as MusicReviewAuditionController };
}

describe("MusicSkipPartsDialog", () => {
  let component: ReturnType<typeof mount> | null = null;
  const onClose = vi.fn();
  const loadDetail = vi.fn<(itemId: string) => Promise<MusicInspectorDetail>>();

  beforeEach(() => {
    vi.stubGlobal("ResizeObserver", class { observe(): void {} unobserve(): void {} disconnect(): void {} });
    api.saveMusicItemSkipRanges.mockImplementation(async (itemId: string, skipRanges: MusicSkipRange[]) => ({ itemId, skipRanges }));
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = null;
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  function detailWith(skipRanges: MusicSkipRange[]): MusicInspectorDetail {
    return { item, skipRanges, memberships: [] } as unknown as MusicInspectorDetail;
  }

  async function open(startMs = 0, { inReview = false, setup = createAudition() } = {}) {
    const { default: MusicSkipPartsDialog } = await import("./MusicSkipPartsDialog.svelte");
    component = mount(MusicSkipPartsDialog, {
      target: document.body,
      props: { item, startMs, bindings: [], inspector: new MusicBuilderInspectorController({ detail: loadDetail }), audition: setup.audition, inReview, onClose },
    });
    await tick();
    return setup;
  }

  const button = (name: string) => [...document.querySelectorAll<HTMLButtonElement>("button")]
    .find((entry) => (entry.getAttribute("aria-label") ?? entry.textContent?.trim()) === name)!;
  const playAt = async (setup: Awaited<ReturnType<typeof open>>, positionMs: number) => {
    setup.player.snapshot = { ...setup.player.snapshot, positionMs };
    await tick();
  };

  it("keeps the parts between the pointers without stopping the player, and saves on closing", async () => {
    loadDetail.mockResolvedValue(detailWith([]));
    const setup = await open(50_000);
    await vi.waitFor(() => expect(setup.actions.seekToMs).toHaveBeenCalledWith(50_000));
    await playAt(setup, 60_000);
    button("End the part to keep here").click();
    await tick();
    button("Keep another part").click();
    await playAt(setup, 90_000);
    button("Start the part to keep here").click();
    await tick();
    expect(document.querySelectorAll("[data-kept-part]")).toHaveLength(2);
    expect(setup.actions.seekToMs.mock.calls).toEqual([[50_000], [59_000], [60_500]]);
    expect(setup.player.isPlaying).toBe(true);
    button("Close").click();
    await vi.waitFor(() => expect(onClose).toHaveBeenCalledWith(true));
    expect(api.saveMusicItemSkipRanges.mock.calls).toEqual([["song", [{ startMs: 60_000, endMs: 90_000 }]]]);
    await unmount(component!);
    component = null;
    expect(setup.controller.restore).toHaveBeenCalled();
  });

  it("takes the track over from Review where it plays and gives it back playing", async () => {
    loadDetail.mockResolvedValue(detailWith([]));
    const setup = createAudition();
    await setup.controller.preview(detailWith([]));
    setup.player.snapshot = { ...setup.player.snapshot, positionMs: 42_000 };
    await open(40_000, { inReview: true, setup });
    await vi.waitFor(() => expect(button("Start the part to keep here").disabled).toBe(false));
    button("Close").click();
    await vi.waitFor(() => expect(onClose).toHaveBeenCalledWith(false));
    await unmount(component!);
    component = null;

    expect(setup.actions.seekToMs).not.toHaveBeenCalled();
    expect(setup.controller.restore).not.toHaveBeenCalled();
    expect(setup.player.isPlaying).toBe(true);
  });

  it("skips the beginning and the ending around one kept part", async () => {
    loadDetail.mockResolvedValue(detailWith([]));
    const setup = await open();
    await vi.waitFor(() => expect(button("Start the part to keep here").disabled).toBe(false));
    expect(button("Remove part 1")).toBeUndefined();
    await playAt(setup, 12_000);
    button("Start the part to keep here").click();
    await playAt(setup, 180_000);
    button("End the part to keep here").click();
    await tick();
    expect(button("0:12.0 – 3:00.0")).toBeTruthy();
    button("Close").click();
    await vi.waitFor(() => expect(onClose).toHaveBeenCalledWith(true));
    expect(api.saveMusicItemSkipRanges).toHaveBeenLastCalledWith("song", [
      { startMs: 0, endMs: 12_000 }, { startMs: 180_000, endMs: MUSIC_SKIP_TO_END_MS },
    ]);
  });

  it("takes a click on a skipped part to the nearest part that plays", async () => {
    loadDetail.mockResolvedValue(detailWith([{ startMs: 60_000, endMs: 90_000 }]));
    const setup = await open();
    await vi.waitFor(() => expect(button("Start the part to keep here").disabled).toBe(false));
    const timeline = document.querySelector<HTMLInputElement>("input[type='range']")!;
    for (const value of ["70000", "85000"]) {
      timeline.value = value;
      timeline.dispatchEvent(new Event("input", { bubbles: true }));
    }
    expect(setup.actions.seekToMs.mock.calls).toEqual([[59_000], [90_000]]);
  });

  it("moves an edge from the keyboard and plays the track with Space on any button", async () => {
    loadDetail.mockResolvedValue(detailWith([{ startMs: 60_000, endMs: 90_000 }]));
    const setup = await open();
    await vi.waitFor(() => expect(button("End of part 1")).toBeTruthy());
    button("End of part 1").dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", shiftKey: true, bubbles: true }));
    await tick();
    expect(button("End of part 1").getAttribute("aria-valuetext")).toBe("1:05.0");
    setup.actions.togglePlay.mockClear();
    button("Remove part 1").dispatchEvent(new KeyboardEvent("keydown", { key: " ", code: "Space", bubbles: true, cancelable: true }));
    expect(setup.actions.togglePlay).toHaveBeenCalledOnce();
  });

  it("offers a retry when the track cannot load", async () => {
    loadDetail.mockRejectedValueOnce(new Error("offline")).mockResolvedValue(detailWith([]));
    const setup = await open();
    await vi.waitFor(() => expect(document.querySelector("[role='alert']")).not.toBeNull());
    expect(setup.controller.preview).not.toHaveBeenCalled();
    button("Close").click();
    await vi.waitFor(() => expect(onClose).toHaveBeenCalledWith(false));
  });
});
