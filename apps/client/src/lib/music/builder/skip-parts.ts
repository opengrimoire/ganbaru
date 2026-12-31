import type { MusicSkipRange } from "$lib/music/library/contracts";
import { formatPlaybackTime } from "$lib/music/playback";

/** End of a part that runs to the end of its track. Mirrors `SKIP_TO_END_MS` of the native session policy. */
export const MUSIC_SKIP_TO_END_MS = 86_400_000;
/** Most parts of one track that a person can keep. */
export const MUSIC_KEPT_PART_LIMIT = 3;
/** How far one arrow key press moves an edge. */
export const MUSIC_SKIP_NUDGE_MS = 500;

/** Shortest part that a track keeps, so it never becomes silent. */
const KEPT_PART_MIN_MS = 1_000;
/** Shortest sound worth skipping. */
const SKIP_PART_MIN_MS = 500;
/** How far ahead a jump is planned, since playback positions arrive a few times each second. */
const JUMP_LOOKAHEAD_MS = 1_500;
/** How far a position can be ahead of the clock and still come from playback. */
const OBSERVATION_SLACK_MS = 250;
/** Edges keep tenths of a second, as they are shown. */
const EDGE_STEP_MS = 100;
/** How much of a part plays before its end when the end is chosen. Mirrors `KEPT_END_CUE_MS` of the native policy. */
const END_CUE_MS = 1_000;

export type MusicPartEdge = "start" | "end";

/** A part of a track that plays, between two skipped parts or an end of the track. */
export interface MusicKeptPart {
  startMs: number;
  /** `MUSIC_SKIP_TO_END_MS` when the part runs to the end of the track. */
  endMs: number;
}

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
export function musicPartEdgeMs(part: MusicSkipRange | MusicKeptPart, edge: MusicPartEdge, durationMs: number): number {
  return Math.min(edge === "start" ? part.startMs : part.endMs, durationMs);
}

/** The parts that play when `skipped` is skipped. */
export function keptMusicParts(skipped: readonly MusicSkipRange[], durationMs: number): readonly MusicKeptPart[] {
  const kept: MusicKeptPart[] = [];
  let startMs = 0;
  for (const part of skipped) {
    if (part.startMs > startMs) kept.push({ startMs, endMs: part.startMs });
    startMs = Math.max(startMs, part.endMs);
  }
  if (startMs < (durationMs > 0 ? durationMs : MUSIC_SKIP_TO_END_MS)) kept.push({ startMs, endMs: MUSIC_SKIP_TO_END_MS });
  return kept;
}

/** The parts to skip so that only `kept` plays. Nothing is skipped when `kept` is empty. */
export function skippedMusicParts(kept: readonly MusicKeptPart[]): readonly MusicSkipRange[] {
  if (kept.length === 0) return [];
  const skipped: MusicSkipRange[] = [];
  let startMs = 0;
  for (const part of kept) {
    if (part.startMs > startMs) skipped.push({ startMs, endMs: part.startMs });
    startMs = part.endMs;
  }
  if (startMs < MUSIC_SKIP_TO_END_MS) skipped.push({ startMs, endMs: MUSIC_SKIP_TO_END_MS });
  return skipped;
}

/** Whether the kept parts are the whole track. */
export function keepsWholeMusicTrack(kept: readonly MusicKeptPart[]): boolean {
  return kept.length === 1 && kept[0].startMs === 0 && kept[0].endMs >= MUSIC_SKIP_TO_END_MS;
}

function storedStart(startMs: number): number {
  return startMs < SKIP_PART_MIN_MS ? 0 : roundEdge(startMs);
}

function storedEnd(endMs: number, durationMs: number): number {
  return endMs > durationMs - SKIP_PART_MIN_MS ? MUSIC_SKIP_TO_END_MS : roundEdge(endMs);
}

/** Joins the parts with too little sound between them to skip. */
export function joinKeptParts(kept: readonly MusicKeptPart[]): readonly MusicKeptPart[] {
  const joined: MusicKeptPart[] = [];
  for (const part of kept) {
    const previous = joined.at(-1);
    if (previous && part.startMs - previous.endMs < SKIP_PART_MIN_MS) joined[joined.length - 1] = { ...previous, endMs: part.endMs };
    else joined.push(part);
  }
  return joined.length === kept.length ? kept : joined;
}

function replaceKeptPart(kept: readonly MusicKeptPart[], index: number, part: MusicKeptPart): readonly MusicKeptPart[] {
  if (part.startMs === kept[index].startMs && part.endMs === kept[index].endMs) return kept;
  return kept.map((entry, position) => position === index ? part : entry);
}

/**
 * Sets the beginning of a kept part to a position: of the part that plays there, or else of the next part.
 *
 * @returns The same parts when the position cannot begin a part.
 */
export function beginMusicPartAt(
  kept: readonly MusicKeptPart[],
  positionMs: number,
  durationMs: number,
): readonly MusicKeptPart[] {
  const startMs = storedStart(positionMs);
  const index = kept.findIndex((part) => positionMs < musicPartEdgeMs(part, "end", durationMs));
  if (index < 0 || musicPartEdgeMs(kept[index], "end", durationMs) - startMs < KEPT_PART_MIN_MS) return kept;
  return joinKeptParts(replaceKeptPart(kept, index, { ...kept[index], startMs }));
}

/**
 * Sets the end of a kept part to a position: of the part that plays there, or else of the part before it.
 *
 * @returns The same parts when no part begins far enough before the position.
 */
export function endMusicPartAt(
  kept: readonly MusicKeptPart[],
  positionMs: number,
  durationMs: number,
): readonly MusicKeptPart[] {
  const index = kept.findLastIndex((part) => part.startMs < positionMs);
  if (index < 0 || positionMs - kept[index].startMs < KEPT_PART_MIN_MS) return kept;
  return joinKeptParts(replaceKeptPart(kept, index, { ...kept[index], endMs: storedEnd(positionMs, durationMs) }));
}

/**
 * Moves one edge of a kept part as far as its other edge, the parts beside it, and the track allow. An edge that reaches
 * the part beside it touches it, and `joinKeptParts` makes one part of both.
 */
export function moveMusicPartEdge(
  kept: readonly MusicKeptPart[],
  index: number,
  edge: MusicPartEdge,
  targetMs: number,
  durationMs: number,
): readonly MusicKeptPart[] {
  const part = kept[index];
  if (!part) return kept;
  if (edge === "start") {
    const minimumMs = index > 0 ? kept[index - 1].endMs : 0;
    const maximumMs = Math.max(minimumMs, musicPartEdgeMs(part, "end", durationMs) - KEPT_PART_MIN_MS);
    return replaceKeptPart(kept, index, { ...part, startMs: storedStart(clamp(targetMs, minimumMs, maximumMs)) });
  }
  const maximumMs = index < kept.length - 1 ? kept[index + 1].startMs : durationMs;
  const minimumMs = Math.min(part.startMs + KEPT_PART_MIN_MS, maximumMs);
  return replaceKeptPart(kept, index, { ...part, endMs: storedEnd(clamp(targetMs, minimumMs, maximumMs), durationMs) });
}

/** A kept part that was added, among the others. */
export interface MusicPartAddition {
  kept: readonly MusicKeptPart[];
  added: MusicKeptPart;
}

/**
 * Keeps the skipped sound after a position as one more part, or the first skipped sound when none follows. The new part
 * stays apart from the parts beside it, so a person can trim it.
 *
 * @returns Null when no skipped sound is long enough to keep.
 */
export function addMusicPart(
  kept: readonly MusicKeptPart[],
  positionMs: number,
  durationMs: number,
): MusicPartAddition | null {
  const candidates = skippedMusicParts(kept)
    .map((gap): MusicKeptPart => ({
      startMs: gap.startMs === 0 ? 0 : gap.startMs + SKIP_PART_MIN_MS,
      endMs: musicSkipReachesEnd(gap, durationMs) ? MUSIC_SKIP_TO_END_MS : gap.endMs - SKIP_PART_MIN_MS,
    }))
    .filter((part) => musicPartEdgeMs(part, "end", durationMs) - part.startMs >= KEPT_PART_MIN_MS);
  const added = candidates.find((part) => part.startMs > positionMs) ?? candidates[0];
  if (!added) return null;
  return { kept: [...kept, added].sort((left, right) => left.startMs - right.startMs), added };
}

/** Where to play from to hear the end of a part. */
function endCueMs(part: MusicKeptPart, durationMs: number): number {
  return Math.max(part.startMs, musicPartEdgeMs(part, "end", durationMs) - END_CUE_MS);
}

/**
 * Moves a position in a skipped part to the nearest edge that plays, and keeps every other position. A position at an
 * edge counts as that edge, since edges are rounded.
 */
export function nearestKeptMusicMs(kept: readonly MusicKeptPart[], positionMs: number): number {
  let nearestMs = positionMs;
  let distanceMs = Number.POSITIVE_INFINITY;
  for (const part of kept) {
    if (positionMs >= part.startMs - EDGE_STEP_MS && positionMs < part.endMs - EDGE_STEP_MS) return positionMs;
    const before = positionMs < part.startMs;
    const partDistanceMs = Math.abs(positionMs - (before ? part.startMs : part.endMs));
    if (partDistanceMs >= distanceMs) continue;
    distanceMs = partDistanceMs;
    nearestMs = before ? part.startMs : endCueMs(part, MUSIC_SKIP_TO_END_MS);
  }
  return nearestMs;
}

/** Moves a position by an amount of time that plays, as if the skipped parts were not in the track. */
export function movedKeptMusicMs(
  kept: readonly MusicKeptPart[],
  positionMs: number,
  deltaMs: number,
  durationMs: number,
): number {
  const fromMs = nearestKeptMusicMs(kept, positionMs);
  const lengthOf = (part: MusicKeptPart): number => Math.max(0, musicPartEdgeMs(part, "end", durationMs) - part.startMs);
  const playedMs = kept.reduce((total, part) => total + clamp(fromMs - part.startMs, 0, lengthOf(part)), 0);
  let leftMs = Math.max(0, playedMs + deltaMs);
  for (const part of kept) {
    if (leftMs < lengthOf(part)) return part.startMs + leftMs;
    leftMs -= lengthOf(part);
  }
  const last = kept.at(-1);
  return last ? Math.max(fromMs, endCueMs(last, durationMs)) : positionMs;
}

/** A jump over a part that playback is about to run into, or is in. */
export interface MusicSkipJump {
  /** Track time left before the part. */
  aheadMs: number;
  part: MusicSkipRange;
  /** Whether playback runs into the part, instead of having been moved into it. */
  ranInto: boolean;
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
 * Finds the jump that playback needs next.
 *
 * @param ranFromMs Where playback ran from without a seek or a pause, or null when it did not.
 */
export function nextMusicSkipJump(
  parts: readonly MusicSkipRange[],
  ranFromMs: number | null,
  positionMs: number,
): MusicSkipJump | null {
  for (const part of parts) {
    const aheadMs = part.startMs - positionMs;
    if (aheadMs > JUMP_LOOKAHEAD_MS) return null;
    if (aheadMs > 0) return { aheadMs, part, ranInto: true };
    if (positionMs >= part.endMs - EDGE_STEP_MS) continue;
    return { aheadMs: 0, part, ranInto: ranFromMs !== null && ranFromMs < part.startMs };
  }
  return null;
}
