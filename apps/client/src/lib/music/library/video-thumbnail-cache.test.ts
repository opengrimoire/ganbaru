// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import type { MusicVideoStill } from "$lib/music/review/video-still";

const { loadMusicVideoStill } = vi.hoisted(() => ({
  loadMusicVideoStill: vi.fn<(path: string, hold: unknown, signal: AbortSignal, size: string) => Promise<MusicVideoStill | null>>(),
}));

vi.mock("$lib/music/review/video-still", () => ({ loadMusicVideoStill }));

import { clearMusicVideoThumbnails, musicVideoThumbnail } from "./video-thumbnail-cache";

const hold = async () => ({ url: "http://media/clip", release: () => undefined });

function still(): MusicVideoStill {
  return { picture: document.createElement("canvas"), ratio: 16 / 9 };
}

function read(path: string, signal = new AbortController().signal, revision = 1) {
  return musicVideoThumbnail(path, revision, hold, signal);
}

describe("music video thumbnails", () => {
  afterEach(() => {
    clearMusicVideoThumbnails();
    vi.resetAllMocks();
  });

  it("reads one video at a time and drops a request whose row scrolled away", async () => {
    let finishFirst: (value: MusicVideoStill | null) => void = () => undefined;
    loadMusicVideoStill
      .mockImplementationOnce(() => new Promise((resolve) => { finishFirst = resolve; }))
      .mockImplementation(async () => still());
    const scrolledAway = new AbortController();
    const first = read("/Music/a.webm");
    const second = read("/Music/b.webm", scrolledAway.signal);
    const third = read("/Music/c.webm");
    await vi.waitFor(() => expect(loadMusicVideoStill).toHaveBeenCalledOnce());
    scrolledAway.abort();
    const picture = still();
    finishFirst(picture);

    expect(await first).toBe(picture.picture);
    expect(await second).toBeNull();
    expect(await third).not.toBeNull();
    expect(loadMusicVideoStill.mock.calls.map(([path, , , size]) => [path, size])).toEqual([
      ["/Music/a.webm", "small"], ["/Music/c.webm", "small"],
    ]);
  });

  it("remembers a frame, and a video without one, until the track changes or the cache clears", async () => {
    loadMusicVideoStill.mockImplementation(async (path) => path.endsWith("blank.webm") ? null : still());
    const picture = await read("/Music/a.webm");
    expect(await read("/Music/a.webm")).toBe(picture);
    expect(await read("/Music/blank.webm")).toBeNull();
    expect(await read("/Music/blank.webm")).toBeNull();
    expect(loadMusicVideoStill).toHaveBeenCalledTimes(2);

    expect(await read("/Music/a.webm", undefined, 2)).not.toBe(picture);
    clearMusicVideoThumbnails();
    expect(await read("/Music/a.webm")).not.toBe(picture);
    expect(loadMusicVideoStill).toHaveBeenCalledTimes(4);
  });

  it("tries again after a failed or aborted read", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => undefined);
    const request = new AbortController();
    loadMusicVideoStill
      .mockRejectedValueOnce(new Error("decoder"))
      .mockImplementationOnce(async () => { request.abort(); return null; })
      .mockImplementation(async () => still());

    expect(await read("/Music/a.webm")).toBeNull();
    expect(warn).toHaveBeenCalledOnce();
    expect(await read("/Music/a.webm", request.signal)).toBeNull();
    expect(await read("/Music/a.webm")).not.toBeNull();
  });
});
