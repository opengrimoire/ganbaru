import { untrack } from "svelte";
import type { MusicSkipRange } from "$lib/music/library/contracts";
import {
  keptMusicParts,
  movedKeptMusicMs,
  musicPlaybackRanOn,
  musicSkipReachesEnd,
  nearestKeptMusicMs,
  nextMusicSkipJump,
  MUSIC_SKIP_TO_END_MS,
  type MusicKeptPart,
  type MusicSkipObservation,
} from "$lib/music/builder/skip-parts";
import type { getMusicPlayer } from "$lib/stores/music-player.svelte";

type MusicPlayer = ReturnType<typeof getMusicPlayer>;

/** How long positions from before a seek can still arrive, since a browser tab takes a moment to move. */
const SEEK_SETTLE_MS = 2_000;

export interface MusicSkipPlayback {
  /** Whether the player holds the track of these parts. */
  active: boolean;
  parts: readonly MusicSkipRange[];
}

/** Moves the player only to positions that play. */
export interface MusicSkipSeeker {
  /** Seeks to a position, or to the nearest one that plays when the position is skipped. */
  seekTo(positionMs: number): void;
  /** Seeks by an amount of time that plays, across skipped parts. */
  seekBy(deltaMs: number): void;
  /** Leaves a part that has just become skipped for the nearest position that plays. */
  leaveSkippedPart(): void;
}

/**
 * Keeps the Review player inside the parts of a track that play. The native session plays Review tracks whole, because
 * the parts can change while the track plays.
 *
 * Call it while a component initializes.
 */
export function followMusicSkipParts(player: () => MusicPlayer, playback: () => MusicSkipPlayback): MusicSkipSeeker {
  let last: MusicSkipObservation | null = null;
  /** The seeks on their way, so positions from before them do not jump again. */
  let seeking = 0;
  let settledAtMs = 0;

  function kept(): readonly MusicKeptPart[] {
    return keptMusicParts(playback().parts, player().snapshot.durationMs ?? 0);
  }

  async function place(move: () => Promise<void>): Promise<void> {
    last = null;
    seeking += 1;
    settledAtMs = performance.now() + SEEK_SETTLE_MS;
    try {
      await move();
    } finally {
      seeking -= 1;
    }
  }

  async function jumpOver(part: MusicSkipRange, durationMs: number): Promise<void> {
    if (!musicSkipReachesEnd(part, durationMs)) {
      await player().seekToMs(part.endMs);
      return;
    }
    await player().pausePlayback();
    await player().seekToMs(kept()[0]?.startMs ?? 0);
  }

  $effect(() => {
    const { active, parts } = playback();
    if (!active) settledAtMs = 0;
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
    const jump = nextMusicSkipJump(parts, ranFromMs, positionMs);
    if (!jump || seeking > 0 || (!jump.ranInto && nowMs < settledAtMs)) return;
    const run = (): void => { void place(() => jumpOver(jump.part, durationMs ?? 0)); };
    if (jump.aheadMs === 0) {
      untrack(run);
      return;
    }
    const timer = setTimeout(run, Math.max(0, jump.aheadMs / speed - (nowMs - seen.atMs)));
    return () => clearTimeout(timer);
  });

  return {
    seekTo: (positionMs) => {
      void place(() => player().seekToMs(nearestKeptMusicMs(kept(), positionMs)));
    },
    seekBy: (deltaMs) => {
      const { positionMs, durationMs } = player().snapshot;
      if (playback().parts.length === 0) void player().seekByMs(deltaMs);
      else void place(() => player().seekToMs(movedKeptMusicMs(kept(), positionMs, deltaMs, durationMs || MUSIC_SKIP_TO_END_MS)));
    },
    leaveSkippedPart: () => {
      const { positionMs } = player().snapshot;
      const nearestMs = nearestKeptMusicMs(kept(), positionMs);
      if (nearestMs !== positionMs) void place(() => player().seekToMs(nearestMs));
    },
  };
}
