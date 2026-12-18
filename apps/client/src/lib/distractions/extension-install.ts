import type { DistractionsExtensionStatus } from "$lib/api/distractions";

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
