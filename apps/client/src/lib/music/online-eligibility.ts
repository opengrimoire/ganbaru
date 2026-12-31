import type { MusicItemAvailability, MusicLibrarySourceKind, MusicYouTubeResolutionState } from "$lib/music/library/contracts";
import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";

/** Whether a library item plays in a browser tab instead of from a local file. */
export function isOnlineMusicSourceKind(kind: MusicLibrarySourceKind): boolean {
  return kind !== "local-file";
}

/**
 * Whether the replicated resolution state allows attempting online playback on this device.
 *
 * Only `unavailable` blocks. `resolving` or no state attempts playback, so a transient state written by one device never blocks
 * another and an item resolved on one device plays on every online device without a refresh.
 */
export function onlineResolutionAllowsPlayback(state: MusicYouTubeResolutionState | null): boolean {
  return state !== "unavailable";
}

/** The fields of a library item that decide whether it can play here. */
export interface MusicPlayableItemFields {
  sourceKind: MusicLibrarySourceKind;
  availability: MusicItemAvailability;
  youtubeResolutionState: MusicYouTubeResolutionState | null;
}

/**
 * Whether an item counts as playable in playlist counts: a local file by this device's availability
 * observation, and an online item by its replicated resolution state, matching the native queue policy.
 */
export function musicItemCountsAsPlayable(item: MusicPlayableItemFields): boolean {
  return isOnlineMusicSourceKind(item.sourceKind) ? onlineResolutionAllowsPlayback(item.youtubeResolutionState) : item.availability === "available";
}

/** Whether an item can play on this device, which has no players for online items on some platforms. */
export function musicItemPlaysHere(item: MusicPlayableItemFields): boolean {
  return musicItemCountsAsPlayable(item)
    && (!isOnlineMusicSourceKind(item.sourceKind) || platformHasCapability(BUILD_PLATFORM_PROFILE, "music.youtube"));
}
