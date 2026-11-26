import type { SyncAuthorityView, SyncStatusView } from "$lib/api/sync";

/**
 * Whether changes can reach other people while this person's own devices are off: a relay carried the last pass, or
 * an always-on server device is enrolled and not removed. Without either, shared changes travel only while a device
 * of this person is online, and the Share dialog says so.
 *
 * The answer is unknown (null) until both the sync status and the authorization state have loaded, so the line never
 * flashes for a vault that does have a server.
 */
export function hasAlwaysOnDevice(
  status: Pick<SyncStatusView, "relay"> | null,
  authority: Pick<SyncAuthorityView, "devices"> | null,
): boolean | null {
  if (status === null || authority === null) return null;
  if (status.relay !== null) return true;
  return authority.devices.some((entry) => entry.kind === "server" && entry.removedRevision === null);
}
