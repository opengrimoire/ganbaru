import type {
  LocalRootBinding,
  MusicItemAvailability,
  MusicMembershipSkipRange,
  MusicPlaylistPlaybackEntry,
  MusicWeight,
  MusicYouTubeResolutionState,
} from "$lib/music/library/contracts";
import { resolveLocalMusicPath } from "$lib/music/platform-paths";
import { fromThousandths } from "$lib/music/thousandths";
import { isOnlineMusicSourceKind, onlineResolutionAllowsPlayback } from "$lib/music/online-eligibility";
import { localFileSourceFromPath, receivedFileSource, spotifyTrackSourceFromId, youtubeVideoSourceFromId, type MusicSource } from "$lib/music/sources";
import { compareOrderKeyThenId } from "$lib/utils/order-key";

export type MusicPlaylistSkipReason =
  | "disabled"
  | "snoozed"
  | "offline"
  | "unavailable"
  | "youtube-player-unavailable"
  | "spotify-player-unavailable"
  | "phase-constraint"
  | "unbound-root"
  | "invalid-source";

export interface MusicSavedQueueEntry {
  membershipId: string;
  itemId: string;
  identityKey: string;
  source: MusicSource;
  sourceKind: MusicPlaylistPlaybackEntry["sourceKind"];
  availability: MusicItemAvailability;
  youtubeResolutionState: MusicYouTubeResolutionState | null;
  weight: MusicWeight;
  enabled: boolean;
  snoozedUntil: number | null;
  snoozedIndefinitely: boolean;
  skipRanges: MusicMembershipSkipRange[];
  /** Volume multiplier from 0 to 1, converted from stored thousandths. */
  volume: number | null;
  /** Playback rate multiplier from 0.25 to 2, converted from stored thousandths. */
  rate: number | null;
}

export interface MusicEligibilityContext {
  nowMs: number;
  online: boolean;
  explicitItemId?: string | null;
  phaseAllowedItemIds?: ReadonlySet<string> | null;
}

export interface MusicQueueEligibility {
  eligible: boolean;
  reason: MusicPlaylistSkipReason | null;
}

export interface MusicPlaylistPlaybackProjection {
  entries: MusicSavedQueueEntry[];
  sources: MusicSource[];
  itemIds: string[];
  eligibleIndices: number[];
  skipped: Record<MusicPlaylistSkipReason, number>;
  structuralSkipped: Record<MusicPlaylistSkipReason, number>;
}

/** Relative selection weights shown by the five Mix dice. */
export const MUSIC_MIX_WEIGHT_VALUES: Readonly<Record<MusicWeight, number>> = {
  rarely: 0.5,
  "less-often": 0.75,
  normal: 1,
  "more-often": 1.5,
  "much-more-often": 2,
};

export const emptyMusicSkipBreakdown = (): Record<MusicPlaylistSkipReason, number> => ({
  disabled: 0,
  snoozed: 0,
  offline: 0,
  unavailable: 0,
  "youtube-player-unavailable": 0,
  "spotify-player-unavailable": 0,
  "phase-constraint": 0,
  "unbound-root": 0,
  "invalid-source": 0,
});

export function evaluateMusicQueueEntry(
  entry: MusicSavedQueueEntry,
  context: MusicEligibilityContext,
): MusicQueueEligibility {
  if (!entry.enabled) return { eligible: false, reason: "disabled" };
  if (context.phaseAllowedItemIds && !context.phaseAllowedItemIds.has(entry.itemId)) {
    return { eligible: false, reason: "phase-constraint" };
  }
  const explicit = context.explicitItemId === entry.itemId;
  const activelySnoozed = entry.snoozedIndefinitely
    || (entry.snoozedUntil !== null && entry.snoozedUntil > context.nowMs);
  if (activelySnoozed && !explicit) return { eligible: false, reason: "snoozed" };
  if (isOnlineMusicSourceKind(entry.sourceKind)) {
    if (!context.online) return { eligible: false, reason: "offline" };
    if (!onlineResolutionAllowsPlayback(entry.youtubeResolutionState)) {
      return { eligible: false, reason: "unavailable" };
    }
  } else if (entry.availability !== "available") {
    return { eligible: false, reason: "unavailable" };
  }
  return { eligible: true, reason: null };
}

export function projectMusicPlaylistPlayback(
  entries: readonly MusicPlaylistPlaybackEntry[],
  bindings: readonly LocalRootBinding[],
  context: MusicEligibilityContext,
): MusicPlaylistPlaybackProjection {
  const projected: MusicSavedQueueEntry[] = [];
  const skipped = emptyMusicSkipBreakdown();
  const structuralSkipped = emptyMusicSkipBreakdown();
  const bindingPaths = new Map(bindings.map((binding) => [binding.rootId, binding.folderPath]));
  for (const entry of [...entries].sort((left, right) => compareOrderKeyThenId(left.orderKey, left.membershipId, right.orderKey, right.membershipId))) {
    const sourceResult = playbackSource(entry, bindingPaths);
    if (!sourceResult.source) {
      skipped[sourceResult.reason] += 1;
      structuralSkipped[sourceResult.reason] += 1;
      continue;
    }
    projected.push({
      membershipId: entry.membershipId,
      itemId: entry.itemId,
      identityKey: entry.identityKey,
      source: sourceResult.source,
      sourceKind: entry.sourceKind,
      availability: entry.availability,
      youtubeResolutionState: entry.youtubeResolutionState,
      weight: entry.weight,
      enabled: entry.enabled,
      snoozedUntil: entry.snoozedUntil,
      snoozedIndefinitely: entry.snoozedIndefinitely,
      skipRanges: [...entry.skipRanges].sort((left, right) => left.startMs - right.startMs),
      volume: entry.volumeMilli === null ? null : fromThousandths(entry.volumeMilli),
      rate: entry.rateMilli === null ? null : fromThousandths(entry.rateMilli),
    });
  }
  const eligibleIndices: number[] = [];
  for (const [index, entry] of projected.entries()) {
    const eligibility = evaluateMusicQueueEntry(entry, context);
    if (eligibility.eligible) eligibleIndices.push(index);
    else if (eligibility.reason) skipped[eligibility.reason] += 1;
  }
  return {
    entries: projected,
    sources: projected.map((entry) => entry.source),
    itemIds: projected.map((entry) => entry.itemId),
    eligibleIndices,
    skipped,
    structuralSkipped,
  };
}

function playbackSource(
  entry: MusicPlaylistPlaybackEntry,
  bindingPaths: ReadonlyMap<string, string | null>,
): { source: MusicSource | null; reason: "unbound-root" | "invalid-source" } {
  if (entry.sourceKind === "youtube-video") {
    if (!entry.youtubeVideoId) return { source: null, reason: "invalid-source" };
    return {
      source: {
        ...youtubeVideoSourceFromId(entry.youtubeVideoId, { startMs: entry.startMs, endMs: entry.endMs }),
        title: entry.title,
      },
      reason: "invalid-source",
    };
  }
  if (entry.sourceKind === "spotify-track") {
    if (!entry.spotifyTrackId) return { source: null, reason: "invalid-source" };
    return {
      source: {
        ...spotifyTrackSourceFromId(entry.spotifyTrackId, {
          imageId: entry.spotifyImageId, startMs: entry.startMs, endMs: entry.endMs,
        }),
        title: entry.title,
      },
      reason: "invalid-source",
    };
  }
  const folder = entry.rootId ? bindingPaths.get(entry.rootId) : null;
  if (!folder || !entry.relativePath) {
    if (!entry.fileReceived) return { source: null, reason: "unbound-root" };
    return {
      source: {
        ...receivedFileSource(entry.relativePath, entry.title, entry.artworkOverride),
        startMs: entry.startMs,
        endMs: entry.endMs,
      },
      reason: "invalid-source",
    };
  }
  const path = resolveLocalMusicPath(folder, entry.relativePath);
  const originalSidecar = entry.originalArtworkIdentity?.startsWith("sidecar:")
    ? entry.originalArtworkIdentity.slice("sidecar:".length)
    : null;
  const artworkPath = entry.artworkOverride
    ?? (originalSidecar ? resolveLocalMusicPath(folder, originalSidecar) : null);
  return {
    source: {
      ...localFileSourceFromPath(path, entry.title, artworkPath),
      startMs: entry.startMs,
      endMs: entry.endMs,
    },
    reason: "invalid-source",
  };
}
