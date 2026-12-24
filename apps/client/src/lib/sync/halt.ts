import type { DesktopNetworkAccessState } from "$lib/api/sync-devices";

/**
 * Why this device exchanges nothing with the others while the vault syncs: the user paused sync, or this computer
 * keeps its devices out of the local network and the vault has no server to sync through instead.
 */
export type SyncHalt = "paused" | "networkClosed";

/** What decides whether sync is halted on this device. */
export interface SyncHaltInput {
  /** Whether the vault syncs at all; a vault that syncs with nothing is never halted. */
  syncing: boolean;
  paused: boolean;
  /** This computer's local network access, or null where the platform reports none. */
  networkAccess: DesktopNetworkAccessState | null;
  /** Whether the vault syncs through a relay or anchor server, which local network access does not gate. */
  hasServer: boolean;
}

/** Whether local network access lets the other devices reach this computer. */
export function networkAccessOpen(state: DesktopNetworkAccessState | null): boolean {
  return state === null || state === "granted" || state === "notRequired";
}

/**
 * Reads why sync is halted on this device.
 *
 * @returns The reason, or null while sync can run.
 */
export function syncHalt(input: SyncHaltInput): SyncHalt | null {
  if (!input.syncing) return null;
  if (input.paused) return "paused";
  if (!input.hasServer && !networkAccessOpen(input.networkAccess)) return "networkClosed";
  return null;
}
