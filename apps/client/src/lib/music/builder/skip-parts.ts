import type { MusicSkipRange } from "$lib/music/library/contracts";
import { formatPlaybackTime } from "$lib/music/playback";

/** End of a part that runs to the end of its track. Mirrors `SKIP_TO_END_MS` of the native session policy. */
export const MUSIC_SKIP_TO_END_MS = 86_400_000;
/** Most parts one track can skip, as the native write accepts. */
export const MUSIC_SKIP_PART_LIMIT = 64;
/** Shortest part, and the shortest sound left between two parts. */
export const MUSIC_SKIP_PART_MIN_MS = 500;
/** How far one press moves an edge. */
export const MUSIC_SKIP_NUDGE_MS = 500;

/** Least sound that a track keeps, so it never becomes silent. */
const MIN_PLAYED_MS = 1_000;
/** How much of the track plays before a cut that a person listens to. */
const LEAD_IN_MS = 2_000;
/** How far ahead a jump is planned, since playback positions arrive a few times each second. */
const JUMP_LOOKAHEAD_MS = 1_500;
/** How far a position can be ahead of the clock and still come from playback. */
const OBSERVATION_SLACK_MS = 250;
/** Edges keep tenths of a second, as they are shown. */
const EDGE_STEP_MS = 100;

export type MusicSkipEdge = "start" | "end";
export type MusicSkipAddResult =
  | { kind: "added"; parts: MusicSkipRange[]; index: number }
  | { kind: "too-short" | "whole-track" | "full" };

function clamp(value: number, minimum: number, maximum: number): number {
  return Math.max(minimum, Math.min(value, maximum));
}

function roundEdge(ms: number): number {
  return Math.round(ms / EDGE_STEP_MS) * EDGE_STEP_MS;
}

/** Shows an edge with tenths of a second, such as `1:30.5`. */
export function formatMusicSkipTime(ms: number): string {
  const rounded = roundEdge(ms);
  return `${formatPlaybackTime(rounded)}.${Math.floor((rounded % 1_000) / EDGE_STEP_MS)}`;
}

/** Whether a part runs to the end of its track. */
export function musicSkipReachesEnd(part: MusicSkipRange, durationMs: number): boolean {
  return part.endMs >= MUSIC_SKIP_TO_END_MS || (durationMs > 0 && part.endMs >= durationMs);
}

/** Where an edge is on a track of `durationMs`. */
export function musicSkipEdgeMs(part: MusicSkipRange, edge: MusicSkipEdge, durationMs: number): number {
  return Math.min(edge === "start" ? part.startMs : part.endMs, durationMs);
}

function storedEnd(endMs: number, durationMs: number): number {
  return endMs >= durationMs - MUSIC_SKIP_PART_MIN_MS ? MUSIC_SKIP_TO_END_MS : roundEdge(endMs);
}

function leavesSound(parts: readonly MusicSkipRange[], durationMs: number): boolean {
  const skipped = parts.reduce((sum, part) =>
    sum + musicSkipEdgeMs(part, "end", durationMs) - musicSkipEdgeMs(part, "start", durationMs), 0);
  return durationMs - skipped >= MIN_PLAYED_MS;
}

/**
 * Skips the sound between two positions, in either order, joining the parts it meets.
 *
 * @returns The parts in the order they are reached, with the index of the one that covers both positions.
 */
export function addMusicSkipPart(
  parts: readonly MusicSkipRange[],
  fromMs: number,
  toMs: number,
  durationMs: number,
): MusicSkipAddResult {
  let startMs = roundEdge(Math.max(0, Math.min(fromMs, toMs)));
  let endMs = storedEnd(Math.max(fromMs, toMs), durationMs);
  if (Math.min(endMs, durationMs) - startMs < MUSIC_SKIP_PART_MIN_MS) return { kind: "too-short" };
  const kept: MusicSkipRange[] = [];
  for (const part of parts) {
    if (part.endMs + MUSIC_SKIP_PART_MIN_MS <= startMs || part.startMs - MUSIC_SKIP_PART_MIN_MS >= endMs) {
      kept.push(part);
      continue;
    }
    startMs = Math.min(startMs, part.startMs);
    endMs = Math.max(endMs, part.endMs);
  }
  const added = { startMs, endMs };
  const next = [...kept, added].sort((left, right) => left.startMs - right.startMs);
  if (next.length > MUSIC_SKIP_PART_LIMIT) return { kind: "full" };
  return leavesSound(next, durationMs) ? { kind: "added", parts: next, index: next.indexOf(added) } : { kind: "whole-track" };
}

/** Moves one edge as far as its own part, the parts beside it, and the track allow. */
export function moveMusicSkipEdge(
  parts: readonly MusicSkipRange[],
  index: number,
  edge: MusicSkipEdge,
  targetMs: number,
  durationMs: number,
): readonly MusicSkipRange[] {
  const part = parts[index];
  if (!part) return parts;
  const previousEndMs = index > 0 ? parts[index - 1].endMs + MUSIC_SKIP_PART_MIN_MS : 0;
  const nextStartMs = index < parts.length - 1 ? parts[index + 1].startMs - MUSIC_SKIP_PART_MIN_MS : durationMs;
  const moved = edge === "start"
    ? { ...part, startMs: roundEdge(clamp(targetMs, previousEndMs, Math.max(previousEndMs, Math.min(part.endMs, durationMs) - MUSIC_SKIP_PART_MIN_MS))) }
    : { ...part, endMs: storedEnd(clamp(targetMs, Math.min(part.startMs + MUSIC_SKIP_PART_MIN_MS, nextStartMs), nextStartMs), durationMs) };
  if (moved.startMs === part.startMs && moved.endMs === part.endMs) return parts;
  const next = parts.map((entry, position) => position === index ? moved : entry);
  return leavesSound(next, durationMs) ? next : parts;
}

/** Where to start playback to hear the cut of a part, which is its end when nothing plays before it. */
export function musicSkipLeadInMs(parts: readonly MusicSkipRange[], index: number): number {
  const part = parts[index];
  const leadInMs = Math.max(index > 0 ? parts[index - 1].endMs : 0, part.startMs - LEAD_IN_MS);
  return part.startMs - leadInMs < EDGE_STEP_MS ? part.endMs : leadInMs;
}

/** A jump over a part that playback is about to run into, or has just run into. */
export interface MusicSkipJump {
  /** Track time left before the part. */
  aheadMs: number;
  part: MusicSkipRange;
}

/** One playback position and when it was seen. */
export interface MusicSkipObservation {
  positionMs: number;
  atMs: number;
}

/** Whether playback ran from one observation to the next, instead of being moved there by a seek. */
export function musicPlaybackRanOn(before: MusicSkipObservation, after: MusicSkipObservation, rate: number): boolean {
  const movedMs = after.positionMs - before.positionMs;
  return movedMs >= 0 && movedMs <= (after.atMs - before.atMs) * rate + OBSERVATION_SLACK_MS;
}

/**
 * Finds the jump that playback needs next. Only running into a part from before it jumps, so a person who
 * seeks inside a part hears it.
 *
 * @param ranFromMs Where playback ran from without a seek or a pause, or null when it did not.
 * @param skipsOpening Whether playback that starts at the first moment of a track also jumps over its opening part.
 */
export function nextMusicSkipJump(
  parts: readonly MusicSkipRange[],
  ranFromMs: number | null,
  positionMs: number,
  skipsOpening: boolean,
): MusicSkipJump | null {
  for (const part of parts) {
    const aheadMs = part.startMs - positionMs;
    if (aheadMs > JUMP_LOOKAHEAD_MS) return null;
    if (aheadMs > 0) return { aheadMs, part };
    if (positionMs >= part.endMs) continue;
    const ranInto = ranFromMs !== null && ranFromMs < part.startMs;
    const opening = skipsOpening && part.startMs === 0 && positionMs < MUSIC_SKIP_PART_MIN_MS;
    return ranInto || opening ? { aheadMs: 0, part } : null;
  }
  return null;
}
