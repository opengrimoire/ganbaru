import type { MusicTabService } from "$lib/api/music";
import type { DistractionsExtensionStatus } from "$lib/api/distractions";

/** Every supported browser opens its extensions page from this address. */
export const BROWSER_EXTENSIONS_PAGE = "chrome://extensions";

/**
 * What the browser extension setup shows:
 *
 * - `checking` until the first status read ends.
 * - `connected` while a browser is talking to this app session.
 * - `returning` when an extension connected before and is silent now, which a closed browser explains.
 * - `install` when no extension has ever connected, or the status cannot be read.
 */
export type ExtensionSetupView = "checking" | "connected" | "returning" | "install";

/** Picks the setup view from the last status read and whether the first read failed. */
export function extensionSetupView(
  status: Pick<DistractionsExtensionStatus, "connected" | "lastSeenAt"> | null,
  failed: boolean,
): ExtensionSetupView {
  if (!status) return failed ? "install" : "checking";
  if (status.connected) return "connected";
  return status.lastSeenAt === null ? "install" : "returning";
}

/**
 * What a screen that asks for YouTube access shows:
 *
 * - `checking` until the first status read ends.
 * - `granted` when the extension last reported access, which a closed browser does not take back.
 * - `turn-on` when the extension reported that it has no access.
 * - `reload` when an extension connected without reporting it, since the browser still runs an older version.
 * - `install` when no extension has ever connected, or the status cannot be read.
 */
export type MusicTabAccessView = "checking" | "granted" | "turn-on" | "reload" | "install";

/** Picks the view of one music service from the last status read and whether the first read failed. */
export function musicTabAccessView(
  service: MusicTabService,
  status: Pick<DistractionsExtensionStatus, "connected" | "lastSeenAt" | "youtubeAccess" | "spotifyAccess"> | null,
  failed: boolean,
): MusicTabAccessView {
  if (!status) return failed ? "install" : "checking";
  const access = service === "youtube" ? status.youtubeAccess : status.spotifyAccess;
  if (access !== null) return access ? "granted" : "turn-on";
  return status.connected || status.lastSeenAt !== null ? "reload" : "install";
}

/** The extension's name in the browser, where a development app installs its own copy beside the released one. */
export const BROWSER_EXTENSION_NAME = import.meta.env.DEV ? "Ganbaru Dev" : "Ganbaru";
