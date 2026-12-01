import type { RelayUnnamedReason, ScopeDelivery } from "$lib/api/collaboration";
import type { SyncAuthorityView } from "$lib/api/sync";

/** What the connectivity line of the Share dialog says, with the action the viewer can take. */
export type ConnectivityLine =
  /** Changes travel through the server: the viewer's own, or the one the item is shared through. */
  | { kind: "server"; own: boolean }
  /** No server carries the item; only its owner can set one up. */
  | { kind: "direct"; canSetUp: boolean }
  /** The server did not answer (`unreachable`), or could not take the latest changes (`stopped`). */
  | { kind: "stalled"; problem: "unreachable" | "stopped"; own: boolean }
  /** The owner's server did not take the item, which stays direct meanwhile. */
  | { kind: "refused"; reason: Exclude<RelayUnnamedReason, "unreachable"> };

/**
 * What the Share dialog says about how a shared item's changes travel.
 *
 * An item with no relay needs nothing more when its owner enrolled an always-on server device, so the line stays
 * hidden then. It also stays hidden while that is unknown, so it never flashes for a vault that has a server.
 *
 * @param delivery How the item's changes travel; undefined for an item that is not shared.
 * @param isOwner Whether the viewer owns the item.
 * @param authority The viewer's own devices; null until read.
 * @returns The line, or null when the dialog shows none.
 */
export function connectivityLine(
  delivery: ScopeDelivery | undefined,
  isOwner: boolean,
  authority: Pick<SyncAuthorityView, "devices"> | null,
): ConnectivityLine | null {
  if (delivery === undefined) return null;
  const { relay } = delivery;
  switch (relay.kind) {
    case "carried":
    case "unknown":
      return { kind: "server", own: isOwner };
    case "failing":
      return { kind: "stalled", problem: relay.problem === "unreachable" || relay.problem === "busy" ? "unreachable" : "stopped", own: isOwner };
    case "unnamed":
      if (!isOwner) return { kind: "direct", canSetUp: false };
      return relay.reason === "unreachable" ? { kind: "stalled", problem: "unreachable", own: true } : { kind: "refused", reason: relay.reason };
    case "none":
      if (!isOwner) return { kind: "direct", canSetUp: false };
      return authority === null || hasAlwaysOnServer(authority) ? null : { kind: "direct", canSetUp: true };
  }
}

function hasAlwaysOnServer(authority: Pick<SyncAuthorityView, "devices">): boolean {
  return authority.devices.some((entry) => entry.kind === "server" && entry.removedRevision === null);
}
