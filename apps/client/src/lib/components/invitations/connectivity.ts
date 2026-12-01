import type { RelayUnnamedReason, ScopeDelivery, ScopeRelay } from "$lib/api/collaboration";
import type { SyncAuthorityView, SyncRelayProblem } from "$lib/api/sync";

/** How a server that carries an item falls short, by what the sentence can claim. */
export type ServerProblem = "unreachable" | "busy" | "partial" | "stopped";

/** What the connectivity line of the Share dialog says, with the action the viewer can take. */
export type ConnectivityLine =
  /** Changes travel through the server: the viewer's own, or the one the item is shared through. */
  | { kind: "server"; own: boolean }
  /** Nothing observed in this app run says how changes travel. */
  | { kind: "unknown" }
  /** Sync is paused, so nothing travels through the server until it resumes. */
  | { kind: "paused" }
  /** No server carries the item; `canSetUp` when its owner can set one up here. */
  | { kind: "direct"; canSetUp: boolean }
  | { kind: "stalled"; problem: ServerProblem; own: boolean }
  /** The owner's server did not take the item, which stays direct meanwhile. */
  | { kind: "refused"; reason: Exclude<RelayUnnamedReason, "unreachable" | "busy">; canReview: boolean };

/** What the line depends on besides the item. */
export interface ConnectivityViewer {
  isOwner: boolean;
  /** The viewer's own devices; null until read. */
  authority: Pick<SyncAuthorityView, "devices"> | null;
  /** Whether sync is paused; null until read. */
  paused: boolean | null;
  /** Whether servers are set up on this device, which only a computer does. */
  desktop: boolean;
}

/**
 * Problems a pass reports after which it can go on. Some also end a pass, so their sentence claims a delay of some
 * changes and not that the exchange stopped.
 */
const PARTIAL_PROBLEMS: ReadonlySet<SyncRelayProblem> = new Set<SyncRelayProblem>([
  "adminRefused",
  "adminSetFull",
  "assetRefused",
  "epochAhead",
  "epochDisputed",
  "noProgress",
  "recordRefused",
  "refused",
  "relayBehind",
]);

function serverProblem(problem: SyncRelayProblem): ServerProblem {
  if (problem === "unreachable" || problem === "busy") return problem;
  return PARTIAL_PROBLEMS.has(problem) ? "partial" : "stopped";
}

/**
 * What the Share dialog says about how a shared item's changes travel.
 *
 * An item with no relay needs nothing more when its owner enrolled an always-on server device, so the line stays
 * hidden then. It also stays hidden while that is unknown, so the setup never flashes for a vault that has a server.
 *
 * @param delivery How the item's changes travel; undefined for an item that is not shared.
 * @returns The line, or null when the dialog shows none.
 */
export function connectivityLine(
  delivery: ScopeDelivery | undefined,
  { isOwner, authority, paused, desktop }: ConnectivityViewer,
): ConnectivityLine | null {
  if (delivery === undefined) return null;
  const { relay } = delivery;
  if (relay.kind === "none") {
    if (!isOwner) return { kind: "direct", canSetUp: false };
    if (authority !== null && hasAlwaysOnServer(authority)) return null;
    if (relay.ownServer || !desktop) return { kind: "direct", canSetUp: false };
    return authority === null ? null : { kind: "direct", canSetUp: true };
  }
  if (relay.kind === "unnamed" && !isOwner) return { kind: "direct", canSetUp: false };
  if (paused === true) return { kind: "paused" };
  switch (relay.kind) {
    case "carried":
      return paused === null ? { kind: "unknown" } : { kind: "server", own: isOwner };
    case "unknown":
      return { kind: "unknown" };
    case "failing":
      return { kind: "stalled", problem: serverProblem(relay.problem), own: isOwner };
    case "unnamed":
      return relay.reason === "unreachable" || relay.reason === "busy"
        ? { kind: "stalled", problem: relay.reason, own: true }
        : { kind: "refused", reason: relay.reason, canReview: desktop };
  }
}

function hasAlwaysOnServer(authority: Pick<SyncAuthorityView, "devices">): boolean {
  return authority.devices.some((entry) => entry.kind === "server" && entry.removedRevision === null);
}

/** How often an open dialog reads the delivery again: a pass that changes only one item emits no status event. */
export const DELIVERY_REFRESH_MS = 5_000;

/** How often a retry reads the delivery, and how long it waits for a pass to report before it counts as failed. */
export const RETRY_READ_MS = 1_000;
export const RETRY_WAIT_MS = 30_000;

/**
 * What a retry achieved, by the relay before it and now.
 *
 * @returns Null while no pass reported, otherwise whether the failure is gone.
 */
export function retryOutcome(before: ScopeRelay | undefined, now: ScopeRelay | undefined): boolean | null {
  if (now === undefined) return null;
  if (now.kind === "carried" || now.kind === "none") return true;
  // A read that found nothing says nothing about the pass.
  if (now.kind === "unknown") return null;
  return JSON.stringify(now) === JSON.stringify(before) ? null : false;
}
