import { untrack } from "svelte";
import type { MusicSkipRange } from "$lib/music/library/contracts";
import {
  musicPlaybackRanOn,
  musicSkipReachesEnd,
  nextMusicSkipJump,
  type MusicSkipObservation,
} from "$lib/music/builder/skip-parts";
import type { getMusicPlayer } from "$lib/stores/music-player.svelte";

type MusicPlayer = ReturnType<typeof getMusicPlayer>;

export interface MusicSkipPlayback {
  /** Whether the player holds the track of these parts and no part is being marked. */
  active: boolean;
  parts: readonly MusicSkipRange[];
  /** Whether the parts are being edited, so the opening part can be heard and a cut at the end stays in place. */
  editing: boolean;
}

/**
 * Jumps over the skipped parts of the track that Review plays. The native session plays Review tracks whole, so a
 * person can seek into a skipped part and hear it while choosing where it begins and ends.
 *
 * Call it while a component initializes.
 */
export function followMusicSkipParts(player: () => MusicPlayer, playback: () => MusicSkipPlayback): void {
  let last: MusicSkipObservation | null = null;
  /** Whether a jump is on its way, so positions from before it do not jump again. */
  let jumping = false;

  async function jumpOver(part: MusicSkipRange, durationMs: number, editing: boolean): Promise<void> {
    last = null;
    jumping = true;
    try {
      if (!musicSkipReachesEnd(part, durationMs)) {
        await player().seekToMs(part.endMs);
        return;
      }
      await player().pausePlayback();
      await player().seekToMs(editing ? part.startMs : 0);
    } finally {
      jumping = false;
    }
  }

  $effect(() => {
    const { active, parts, editing } = playback();
    if (!active || parts.length === 0 || !player().isPlaying) {
      last = null;
      return;
    }
    const { positionMs, durationMs, rate } = player().snapshot;
    const speed = rate > 0 ? rate : 1;
    const nowMs = performance.now();
    const seen: MusicSkipObservation = last?.positionMs === positionMs ? last : { positionMs, atMs: nowMs };
    const ranFromMs = last && musicPlaybackRanOn(last, seen, speed) ? last.positionMs : null;
    last = seen;
    const jump = nextMusicSkipJump(parts, ranFromMs, positionMs, !editing);
    if (!jump || jumping) return;
    const run = (): void => { void jumpOver(jump.part, durationMs ?? 0, editing); };
    if (jump.aheadMs === 0) {
      untrack(run);
      return;
    }
    const timer = setTimeout(run, Math.max(0, jump.aheadMs / speed - (nowMs - seen.atMs)));
    return () => clearTimeout(timer);
  });
}
