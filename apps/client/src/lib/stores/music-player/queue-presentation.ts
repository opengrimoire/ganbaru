import { emptyMusicSkipBreakdown, type MusicPlaylistSkipReason } from "$lib/music/playlists/playback";
import type { NativeMusicQueueEntry, NativeMusicTabPlayers } from "$lib/music/session/native-session";
import type { MusicSource } from "$lib/music/sources";

/** What the queue rows and the skipped notice show about the native queue, read once per queue rather than per frame. */
export interface MusicQueuePresentation {
  /** Item ids whose snooze is still running. */
  snoozedItemIds: ReadonlySet<string>;
  /** How many entries playback skips, by reason. */
  skipBreakdown: Record<MusicPlaylistSkipReason, number>;
  /** The earliest time a running snooze ends, when the presentation changes with no new queue, or null. */
  nextSnoozeEnd: number | null;
}

function snoozedAt(entry: NativeMusicQueueEntry, now: number): boolean {
  return entry.snoozedIndefinitely || (entry.snoozedUntil ?? 0) > now;
}

function skipReason(entry: NativeMusicQueueEntry, online: boolean, tabPlayers: NativeMusicTabPlayers, now: number): MusicPlaylistSkipReason | null {
  if (!entry.enabled) return "disabled";
  if (!entry.phaseAllowed) return "phase-constraint";
  if (snoozedAt(entry, now)) return "snoozed";
  if (!entry.bound) return "unbound-root";
  if (!online && entry.source.kind !== "local-file") return "offline";
  if (entry.availability !== "available") return "unavailable";
  if (entry.backend === "youtube-tab" && tabPlayers.youtube !== "connected") return "youtube-player-unavailable";
  return entry.backend === "spotify-tab" && tabPlayers.spotify !== "connected" ? "spotify-player-unavailable" : null;
}

/**
 * Reads the snoozed items and skip counts of a native queue at `now`.
 *
 * @param entries - The queue as the native session sent it.
 * @param online - Whether the device is online, since streamed entries are skipped offline.
 * @param tabPlayers - What the browser tabs can do, since the entries of a service are skipped unless its tab is connected.
 * @param now - The time snoozes are compared with, in Unix milliseconds.
 */
export function presentMusicQueue(
  entries: readonly NativeMusicQueueEntry[],
  online: boolean,
  tabPlayers: NativeMusicTabPlayers,
  now: number,
): MusicQueuePresentation {
  const snoozedItemIds = new Set<string>();
  const skipBreakdown = emptyMusicSkipBreakdown();
  let nextSnoozeEnd: number | null = null;
  for (const entry of entries) {
    if (snoozedAt(entry, now)) {
      if (entry.itemId) snoozedItemIds.add(entry.itemId);
      const end = entry.snoozedIndefinitely ? null : entry.snoozedUntil;
      if (end !== null && (nextSnoozeEnd === null || end < nextSnoozeEnd)) nextSnoozeEnd = end;
    }
    const reason = skipReason(entry, online, tabPlayers, now);
    if (reason) skipBreakdown[reason] += 1;
  }
  return { snoozedItemIds, skipBreakdown, nextSnoozeEnd };
}

/** Whether two id sets hold the same ids. */
export function sameIdSet(left: ReadonlySet<string>, right: ReadonlySet<string>): boolean {
  if (left.size !== right.size) return false;
  for (const id of left) if (!right.has(id)) return false;
  return true;
}

/** Whether two skip breakdowns count the same entries for every reason. */
export function sameSkipBreakdown(
  left: Readonly<Record<MusicPlaylistSkipReason, number>>,
  right: Readonly<Record<MusicPlaylistSkipReason, number>>,
): boolean {
  return (Object.keys(left) as MusicPlaylistSkipReason[]).every((reason) => left[reason] === right[reason]);
}

/** Whether two sources have the same fields, so a frame that repeats the current source keeps its identity. */
export function sameMusicSource(left: MusicSource | null, right: MusicSource | null): boolean {
  if (left === right) return true;
  if (left === null || right === null) return false;
  const leftFields = left as unknown as Record<string, unknown>;
  const rightFields = right as unknown as Record<string, unknown>;
  const keys = Object.keys(leftFields);
  return keys.length === Object.keys(rightFields).length && keys.every((key) => leftFields[key] === rightFields[key]);
}
