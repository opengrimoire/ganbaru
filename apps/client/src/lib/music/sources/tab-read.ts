import type { MusicTabService } from "$lib/api/music";
import { LocalizedError } from "$lib/i18n/user-errors";
import { translate, type TranslationKey } from "$lib/i18n/translator.svelte";

/** Codes that a failed read of a page in the browser reports. */
type TabReadError =
  | "player-unavailable"
  | "extension-outdated"
  | "access-needed"
  | "busy"
  | "sign-in"
  | "not-found"
  | "timeout"
  | "hidden"
  | "closed"
  | "failed";

const TAB_READ_ERROR_MESSAGE_KEYS = {
  youtube: {
    "player-unavailable": "music.errors.youtubePlaylistNeedsBrowser",
    "extension-outdated": "music.nativeSession.youtubeExtensionOutdated",
    "access-needed": "music.errors.youtubeAccessNeeded",
    busy: "music.errors.youtubeResolveFailed",
    "sign-in": "music.errors.youtubePlaylistUnavailable",
    "not-found": "music.errors.youtubePlaylistUnavailable",
    timeout: "music.errors.youtubeTimedOut",
    hidden: "music.errors.youtubeResolveFailed",
    closed: "music.errors.youtubeResolveFailed",
    failed: "music.errors.youtubeResolveFailed",
  },
  spotify: {
    "player-unavailable": "music.errors.spotifyNeedsBrowser",
    "extension-outdated": "music.nativeSession.spotifyExtensionOutdated",
    "access-needed": "music.errors.spotifyAccessNeeded",
    busy: "music.errors.spotifyBusy",
    "sign-in": "music.errors.spotifySignIn",
    "not-found": "music.errors.spotifyLinkUnavailable",
    timeout: "music.errors.spotifyTimedOut",
    hidden: "music.errors.spotifyReadHidden",
    closed: "music.errors.spotifyReadClosed",
    failed: "music.errors.spotifyResolveFailed",
  },
} as const satisfies Readonly<Record<MusicTabService, Readonly<Record<TabReadError, TranslationKey>>>>;

function isTabReadError(value: unknown): value is TabReadError {
  return typeof value === "string" && Object.hasOwn(TAB_READ_ERROR_MESSAGE_KEYS.youtube, value);
}

/** The error a person sees for a failed read, with the code as its cause. */
export function tabReadError(service: MusicTabService, error: unknown): LocalizedError {
  const code = isTabReadError(error) ? error : "failed";
  return new LocalizedError(translate(TAB_READ_ERROR_MESSAGE_KEYS[service][code]), { cause: error });
}

/** Whether a resolution failed because the browser extension may not use the service yet. */
export function isMusicTabAccessNeeded(error: unknown): boolean {
  const code: TabReadError = "access-needed";
  return error instanceof LocalizedError && error.cause === code;
}

/** Whether the tab of the service cannot leave its page because music plays in it. */
export function isMusicTabBusy(error: unknown): boolean {
  const code: TabReadError = "busy";
  return error === code;
}

export function resolutionCancelled(): DOMException {
  return new DOMException("Resolution cancelled", "AbortError");
}

/** Settles with the work, or rejects as soon as the signal aborts; the work itself is left to finish unobserved. */
export function untilAborted<T>(work: Promise<T>, signal: AbortSignal): Promise<T> {
  return new Promise((resolve, reject) => {
    const onAbort = (): void => reject(resolutionCancelled());
    signal.addEventListener("abort", onAbort, { once: true });
    work.then(resolve, reject).finally(() => signal.removeEventListener("abort", onAbort));
  });
}
