/**
 * Deterministic Music session data for frontend count benches.
 *
 * Builds the native Music session projection the `music-player` store receives through its session stream: a saved
 * playlist queue of local files playing on the native audio backend, as `NativeMusicSnapshot` values that the real
 * frame parser accepts. The stream sends queue rows once per queue revision and leaves them out (`queue: null`) of
 * later frames, so {@link MusicSessionFixture.positionSnapshot} is what a playing track sends on every position tick.
 * Every ID, title, and number is derived from the entry index or the arguments. Nothing here is used by the app; it
 * is imported only by bench files.
 */
import type { NativeMusicQueueEntry, NativeMusicSnapshot } from "$lib/music/session/native-session";
import type { LocalFileSource } from "$lib/music/sources";

/** Shape of the generated session. */
export interface MusicSessionFixtureOptions {
  /** Entries in the playing queue. */
  entryCount: number;
  /** Index of the playing entry. Defaults to 0. */
  currentIndex?: number;
  /** Length of every track. Defaults to four minutes. */
  durationMs?: number;
}

/** A generated session and the snapshots a bench sends. */
export interface MusicSessionFixture {
  sessionId: string;
  playlistId: string;
  /** Queue rows in native order. */
  queue: readonly NativeMusicQueueEntry[];
  /** The first frame of a queue revision: playback state plus every queue row. */
  queueSnapshot(revision: number, positionMs: number): NativeMusicSnapshot;
  /** A position tick: the same playback state at a later position, without queue rows. */
  positionSnapshot(revision: number, positionMs: number): NativeMusicSnapshot;
}

const DEFAULT_DURATION_MS = 240_000;

function fixtureId(kind: number, index: number): string {
  return `00000000-0000-4000-9${kind.toString(16).padStart(3, "0")}-${index.toString(16).padStart(12, "0")}`;
}

function fixtureSource(index: number): LocalFileSource {
  const path = `/music/library/artist-${index % 97}/track-${index}.ogg`;
  return {
    kind: "local-file",
    identity: `local-file:${path}`,
    originalInput: path,
    title: `Track ${index + 1}`,
    artist: `Artist ${(index % 97) + 1}`,
    album: `Album ${(index % 23) + 1}`,
    startMs: null,
    endMs: null,
    path,
    artworkPath: null,
  };
}

function fixtureEntry(index: number): NativeMusicQueueEntry {
  return {
    itemId: fixtureId(2, index),
    membershipId: fixtureId(3, index),
    source: fixtureSource(index),
    backend: "native-audio",
    availability: "available",
    enabled: true,
    weight: "normal",
    snoozedUntil: null,
    snoozedIndefinitely: false,
    bound: true,
    phaseAllowed: true,
    skipRanges: [],
    volume: null,
    rate: null,
  };
}

/**
 * Build a playing Music session over a saved playlist of `entryCount` local files.
 *
 * @param options Queue size, playing entry, and track length.
 * @returns The queue and snapshot builders.
 */
export function createMusicSessionFixture(options: MusicSessionFixtureOptions): MusicSessionFixture {
  const currentIndex = options.currentIndex ?? 0;
  if (options.entryCount < 1 || currentIndex >= options.entryCount) throw new Error("Music fixture needs a playing entry");
  const durationMs = options.durationMs ?? DEFAULT_DURATION_MS;
  const sessionId = fixtureId(1, 0);
  const playlistId = fixtureId(4, 0);
  const queue = Array.from({ length: options.entryCount }, (_, index) => fixtureEntry(index));

  function snapshot(revision: number, positionMs: number, withQueue: boolean): NativeMusicSnapshot {
    return {
      soundscapeVersion: null,
      sessionId,
      revision,
      generation: 1,
      queueRevision: 1,
      currentIndex,
      currentSource: fixtureSource(currentIndex),
      backend: "native-audio",
      status: "playing",
      positionMs: Math.min(positionMs, durationMs),
      durationMs,
      volume: 1,
      muted: false,
      rate: 1,
      order: "in-order",
      repeatMode: "off",
      owner: "manual",
      context: null,
      playlistId,
      queueName: "Bench playlist",
      ad: false,
      tabPlayers: { youtube: "waiting", spotify: "waiting" },
      canPrevious: currentIndex > 0,
      canNext: currentIndex < options.entryCount - 1,
      issue: null,
      error: null,
      reviewCheckpointId: null,
      queue: withQueue ? queue.map((entry) => ({ ...entry, source: { ...entry.source }, skipRanges: [] })) : null,
    };
  }

  return {
    sessionId,
    playlistId,
    queue,
    queueSnapshot: (revision, positionMs) => snapshot(revision, positionMs, true),
    positionSnapshot: (revision, positionMs) => snapshot(revision, positionMs, false),
  };
}
