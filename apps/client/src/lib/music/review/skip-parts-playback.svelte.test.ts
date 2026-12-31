// @vitest-environment jsdom

import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { getMusicPlayer } from "$lib/stores/music-player.svelte";
import { MUSIC_SKIP_TO_END_MS } from "$lib/music/builder/skip-parts";
import type { MusicSkipRange } from "$lib/music/library/contracts";
import { followMusicSkipParts, type MusicSkipSeeker } from "./skip-parts-playback.svelte";

const middle = { startMs: 60_000, endMs: 90_000 };
const ending = { startMs: 180_000, endMs: MUSIC_SKIP_TO_END_MS };

describe("followMusicSkipParts", () => {
  let stop: () => void = () => undefined;

  beforeEach(() => { vi.useFakeTimers(); });
  afterEach(() => {
    stop();
    vi.useRealTimers();
  });

  function follow(startMs: number, rate = 1, parts: readonly MusicSkipRange[] = [middle, ending]) {
    const player = $state({ isPlaying: true, snapshot: { positionMs: startMs, durationMs: 200_000, rate } });
    const seekToMs = vi.fn(async (positionMs: number) => { player.snapshot = { ...player.snapshot, positionMs }; });
    const pausePlayback = vi.fn(async () => { player.isPlaying = false; });
    const fake = Object.assign(player, { seekToMs, pausePlayback }) as unknown as ReturnType<typeof getMusicPlayer>;
    const playback = $state<{ active: boolean; parts: readonly MusicSkipRange[] }>({ active: true, parts });
    let seeker!: MusicSkipSeeker;
    stop = $effect.root(() => { seeker = followMusicSkipParts(() => fake, () => playback); });
    flushSync();
    const moveTo = (positionMs: number): void => {
      player.snapshot = { ...player.snapshot, positionMs };
      flushSync();
    };
    return { player, playback, seeker, seekToMs, pausePlayback, moveTo };
  }

  it("jumps over a part the moment playback reaches it", async () => {
    const { seekToMs } = follow(59_000);
    await vi.advanceTimersByTimeAsync(990);
    expect(seekToMs).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(20);
    expect(seekToMs.mock.calls).toEqual([[90_000]]);
  });

  it("reaches a part sooner at a higher speed", async () => {
    const { seekToMs } = follow(59_000, 2);
    await vi.advanceTimersByTimeAsync(510);
    expect(seekToMs).toHaveBeenCalledWith(90_000);
  });

  it("leaves a part that playback is found in", async () => {
    const { seekToMs, moveTo } = follow(30_000);
    moveTo(70_000);
    await vi.advanceTimersByTimeAsync(10);
    expect(seekToMs.mock.calls).toEqual([[90_000]]);
  });

  it("seeks to the nearest position that plays, and by the time that plays", async () => {
    const { seeker, seekToMs } = follow(30_000);
    seeker.seekTo(70_000);
    seeker.seekTo(80_000);
    seeker.seekBy(-5_000);
    await vi.advanceTimersByTimeAsync(10);
    expect(seekToMs.mock.calls).toEqual([[59_000], [90_000], [55_000]]);
  });

  it("goes back to the end of a new cut, whose skipped part a late position does not jump over", async () => {
    const { playback, seeker, seekToMs, moveTo } = follow(60_020, 1, []);
    playback.parts = [middle];
    seeker.leaveSkippedPart();
    flushSync();
    await vi.advanceTimersByTimeAsync(10);
    moveTo(60_100);
    await vi.advanceTimersByTimeAsync(10);
    expect(seekToMs.mock.calls).toEqual([[59_000]]);
    moveTo(59_100);
    await vi.advanceTimersByTimeAsync(910);
    expect(seekToMs.mock.calls).toEqual([[59_000], [90_000]]);
  });

  it("stops where a skipped ending begins and returns to the first part that plays", async () => {
    const { player, pausePlayback } = follow(179_500, 1, [{ startMs: 0, endMs: 12_000 }, ending]);
    await vi.advanceTimersByTimeAsync(600);
    expect(pausePlayback).toHaveBeenCalledOnce();
    expect(player.snapshot.positionMs).toBe(12_000);
  });
});
