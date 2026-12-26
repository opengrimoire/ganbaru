import type { MusicTabReadProgress } from "$lib/api/music";
import type { MusicSpotifySourcePreview } from "./spotify-source-resolver";
import type { MusicYouTubeSourcePreview } from "./youtube-source-resolver";

/** What a link to an online service would add to the library. */
export type MusicOnlineSourcePreview = MusicYouTubeSourcePreview | MusicSpotifySourcePreview;

/** Whether a preview comes from YouTube rather than from Spotify. */
export function isYouTubeSourcePreview(preview: MusicOnlineSourcePreview): preview is MusicYouTubeSourcePreview {
  return preview.kind === "youtube-video" || preview.kind === "youtube-playlist";
}

/**
 * Where resolving an online link stands. Only the running request's `controller` may settle it, so a superseded or
 * cancelled request never exposes its result. `progress` is null until a playlist read reports one.
 */
export type OnlineResolutionState =
  | { phase: "idle" }
  | { phase: "resolving"; controller: AbortController; progress: MusicTabReadProgress | null }
  | { phase: "resolved"; preview: MusicOnlineSourcePreview }
  | { phase: "failed"; error: string; needsAccess: boolean };

export type OnlineResolutionEvent =
  | { type: "started"; controller: AbortController }
  | { type: "progressed"; controller: AbortController; progress: MusicTabReadProgress }
  | { type: "resolved"; controller: AbortController; preview: MusicOnlineSourcePreview }
  | { type: "failed"; controller: AbortController; error: string; needsAccess: boolean }
  | { type: "settled"; controller: AbortController }
  | { type: "cancelled" };

export const IDLE_ONLINE_RESOLUTION: OnlineResolutionState = { phase: "idle" };

/** Whether `controller` belongs to the request that is still running. */
export function isCurrentOnlineResolution(state: OnlineResolutionState, controller: AbortController): boolean {
  return state.phase === "resolving" && state.controller === controller;
}

/** Applies one resolution event; an event from a request that is no longer running returns the same state. */
export function transitionOnlineResolution(
  state: OnlineResolutionState,
  event: OnlineResolutionEvent,
): OnlineResolutionState {
  switch (event.type) {
    case "started":
      return { phase: "resolving", controller: event.controller, progress: null };
    case "progressed":
      return isCurrentOnlineResolution(state, event.controller)
        ? { phase: "resolving", controller: event.controller, progress: event.progress }
        : state;
    case "resolved":
      return isCurrentOnlineResolution(state, event.controller) ? { phase: "resolved", preview: event.preview } : state;
    case "failed":
      return isCurrentOnlineResolution(state, event.controller)
        ? { phase: "failed", error: event.error, needsAccess: event.needsAccess }
        : state;
    case "settled":
      return isCurrentOnlineResolution(state, event.controller) ? IDLE_ONLINE_RESOLUTION : state;
    case "cancelled":
      return state.phase === "resolving" ? IDLE_ONLINE_RESOLUTION : state;
  }
}
