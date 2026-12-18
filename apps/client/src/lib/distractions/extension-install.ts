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

/** The extension's name in the browser, where a development app installs its own copy beside the released one. */
export const BROWSER_EXTENSION_NAME = import.meta.env.DEV ? "Ganbaru Dev" : "Ganbaru";
