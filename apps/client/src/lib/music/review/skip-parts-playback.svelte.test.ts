// @vitest-environment jsdom

import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { getMusicPlayer } from "$lib/stores/music-player.svelte";
import { MUSIC_SKIP_TO_END_MS } from "$lib/music/builder/skip-parts";
import { followMusicSkipParts } from "./skip-parts-playback.svelte";

const middle = { startMs: 60_000, endMs: 90_000 };
const ending = { startMs: 180_000, endMs: MUSIC_SKIP_TO_END_MS };

describe("followMusicSkipParts", () => {
  let stop: () => void = () => undefined;

  beforeEach(() => { vi.useFakeTimers(); });
  afterEach(() => {
    stop();
    vi.useRealTimers();
  });

  function follow(editing: boolean, startMs: number, rate = 1) {
    const player = $state({ isPlaying: true, snapshot: { positionMs: startMs, durationMs: 200_000, rate } });
    const seekToMs = vi.fn(async (positionMs: number) => { player.snapshot = { ...player.snapshot, positionMs }; });
    const pausePlayback = vi.fn(async () => { player.isPlaying = false; });
    const fake = Object.assign(player, { seekToMs, pausePlayback }) as unknown as ReturnType<typeof getMusicPlayer>;
    stop = $effect.root(() => {
      followMusicSkipParts(() => fake, () => ({ active: true, parts: [middle, ending], editing }));
    });
    flushSync();
    const moveTo = (positionMs: number): void => {
      player.snapshot = { ...player.snapshot, positionMs };
      flushSync();
    };
    return { player, seekToMs, pausePlayback, moveTo };
  }

  it("jumps over a part the moment playback reaches it", async () => {
    const { seekToMs } = follow(false, 59_000);
    await vi.advanceTimersByTimeAsync(990);
    expect(seekToMs).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(20);
    expect(seekToMs.mock.calls).toEqual([[90_000]]);
  });

  it("reaches a part sooner at a higher speed", async () => {
    const { seekToMs } = follow(false, 59_000, 2);
    await vi.advanceTimersByTimeAsync(510);
    expect(seekToMs).toHaveBeenCalledWith(90_000);
  });

  it("plays a part after a seek into it, also from right before it", async () => {
    const { seekToMs, moveTo } = follow(false, 59_000);
    moveTo(70_000);
    await vi.advanceTimersByTimeAsync(2_000);
    expect(seekToMs).not.toHaveBeenCalled();
  });

  it("stops where a cut ending begins while it is edited, and rewinds otherwise", async () => {
    const edited = follow(true, 179_500);
    await vi.advanceTimersByTimeAsync(600);
    expect(edited.pausePlayback).toHaveBeenCalledOnce();
    expect(edited.player.snapshot.positionMs).toBe(180_000);
    stop();
    const reviewed = follow(false, 179_500);
    await vi.advanceTimersByTimeAsync(600);
    expect(reviewed.player.snapshot.positionMs).toBe(0);
  });
});
