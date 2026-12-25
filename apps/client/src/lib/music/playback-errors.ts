import { translate } from "$lib/i18n/translator.svelte";
import type { NativeMusicIssue, NativeMusicTabPlayer } from "./session/native-session";
import type { MusicErrorKey } from "./user-errors";

/**
 * Stable playback failure codes reported by the WebView player and the YouTube tab.
 *
 * The code, not display text, travels through the native Music session in the snapshot `error`
 * field, so every window can show the message in its own language.
 */
export const MUSIC_PLAYBACK_ERROR_CODES = [
  "youtube-unavailable",
  "local-not-ready",
  "local-aborted",
  "local-network",
  "local-decode",
  "local-unsupported",
  "local-failed",
  "local-play-rejected",
] as const;

export type MusicPlaybackErrorCode = (typeof MUSIC_PLAYBACK_ERROR_CODES)[number];

/** Message for every playback failure code. */
export const MUSIC_PLAYBACK_ERROR_MESSAGE_KEYS: Readonly<Record<MusicPlaybackErrorCode, MusicErrorKey>> = {
  "youtube-unavailable": "music.errors.youtubeUnavailable",
  "local-not-ready": "music.errors.localNotReady",
  "local-aborted": "music.errors.localAborted",
  "local-network": "music.errors.localNetwork",
  "local-decode": "music.errors.localDecode",
  "local-unsupported": "music.errors.localUnsupported",
  "local-failed": "music.errors.playbackFailed",
  "local-play-rejected": "music.errors.localPlayRejected",
};

/** Whether `value` is a playback failure code. */
export function isMusicPlaybackErrorCode(value: unknown): value is MusicPlaybackErrorCode {
  return typeof value === "string" && Object.hasOwn(MUSIC_PLAYBACK_ERROR_MESSAGE_KEYS, value);
}

/**
 * Maps an `HTMLMediaElement` error code to a playback failure code.
 *
 * @param code The element's `MediaError.code`, or undefined when the element reports none.
 */
export function localMediaErrorCode(code: number | undefined): MusicPlaybackErrorCode {
  switch (code) {
    case 1: return "local-aborted";
    case 2: return "local-network";
    case 3: return "local-decode";
    case 4: return "local-unsupported";
    default: return "local-failed";
  }
}

/**
 * The localized message for a playback error in a Music snapshot.
 *
 * Known codes get their own message. Anything else, such as diagnostic text the native session
 * wrote, gets the generic playback message.
 *
 * @param error The snapshot `error` value.
 */
export function musicPlaybackErrorMessage(error: string): string {
  return translate(isMusicPlaybackErrorCode(error) ? MUSIC_PLAYBACK_ERROR_MESSAGE_KEYS[error] : "music.errors.playbackFailed");
}

/** What a window can play, which decides how an issue reads there. */
export interface MusicIssueSurface {
  /** Whether this window plays local video itself. */
  decodesBrowserMedia: boolean;
  tabPlayer: NativeMusicTabPlayer;
}

/**
 * The localized notice for a native session issue that has no playback error, or null when the
 * issue needs no notice in the player.
 *
 * @param issue The snapshot `issue` value.
 * @param surface What the window can play.
 */
export function nativeMusicIssueMessage(issue: NativeMusicIssue | null, surface: MusicIssueSurface): string | null {
  switch (issue) {
    case "browser-host-unavailable":
      return translate(surface.decodesBrowserMedia
        ? "music.nativeSession.browserUnavailable"
        : "music.nativeSession.browserUnavailableOtherWindow");
    case "interrupted":
      return translate("music.nativeSession.interrupted");
    case "youtube-player-unavailable":
      return translate(surface.tabPlayer === "unsupported"
        ? "music.nativeSession.youtubeUnsupported"
        : "music.nativeSession.youtubePlayerUnavailable");
    case "youtube-extension-outdated":
      return translate("music.nativeSession.youtubeExtensionOutdated");
    case "youtube-access-needed":
      return translate("music.nativeSession.youtubeAccessNeeded");
    case "youtube-attention":
      return translate("music.nativeSession.youtubeAttention");
    case "youtube-player-unresponsive":
      return translate("music.nativeSession.youtubePlayerUnresponsive");
    case "no-eligible-items":
    case "source-failure":
    case "persistence-failure":
    case "restored":
    case null:
      return null;
  }
}

/** The step that solves a native session issue, or null when the player offers none. */
export type MusicIssueAction = "open-extension-settings" | "show-youtube-tab" | "turn-on-youtube";

/**
 * The step that solves an issue with the YouTube tab.
 *
 * @param issue The snapshot `issue` value.
 * @param tabPlayer What the browser that plays YouTube can do.
 */
export function nativeMusicIssueAction(
  issue: NativeMusicIssue | null,
  tabPlayer: NativeMusicTabPlayer,
): MusicIssueAction | null {
  if (tabPlayer === "unsupported") return null;
  if (issue === "youtube-attention") return "show-youtube-tab";
  if (issue === "youtube-access-needed") return "turn-on-youtube";
  return issue === "youtube-player-unavailable" || issue === "youtube-extension-outdated"
    ? "open-extension-settings"
    : null;
}

/**
 * The localized player message for a native snapshot: its playback error when it has one,
 * otherwise the notice for its issue.
 *
 * @param error The snapshot `error` value.
 * @param issue The snapshot `issue` value.
 * @param surface What the window can play.
 */
export function nativeMusicSnapshotMessage(
  error: string | null,
  issue: NativeMusicIssue | null,
  surface: MusicIssueSurface,
): string | null {
  return error ? musicPlaybackErrorMessage(error) : nativeMusicIssueMessage(issue, surface);
}
