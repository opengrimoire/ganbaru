import type { RelayUnnamedReason, ScopeDelivery, ScopeRelay } from "$lib/api/collaboration";
import type { SyncAuthorityView, SyncRelayProblem } from "$lib/api/sync";

/**
 * How a server that carries an item falls short, by what the line can claim: `relayNeedsUpdate` or `deviceNeedsUpdate` when the server and
 * this app speak other protocol versions, naming the older side, `accessRefused` when the server turned this device's key away, `notClaimed` when it
 * holds no such item, `partial` when it delayed some changes, and `stopped` for any other stop.
 */
export type ServerProblem =
  | "unreachable"
  | "busy"
  | "relayNeedsUpdate"
  | "deviceNeedsUpdate"
  | "accessRefused"
  | "notClaimed"
  | "partial"
  | "stopped";

/**
 * A connectivity problem of a shared item that asks the viewer for something. Delivery that works, or that the viewer
 * cannot change, shows nothing.
 */
export type ConnectivityLine =
  /** Sync is paused, so nothing travels through the server until it resumes. */
  | { kind: "paused" }
  /** No server carries the item and its owner can set one up here, so people elsewhere cannot reach it. */
  | { kind: "setUp" }
  | { kind: "stalled"; problem: ServerProblem; own: boolean }
  /** The owner's server did not take the item, which stays direct meanwhile. */
  | { kind: "refused"; reason: Exclude<RelayUnnamedReason, StalledReason>; canReview: boolean };

/** Reasons a space could not name the owner's server that read like the same problem of a server that carries it. */
type StalledReason = Extract<RelayUnnamedReason, "unreachable" | "busy" | "relayNeedsUpdate" | "deviceNeedsUpdate">;

const STALLED_REASONS: ReadonlySet<RelayUnnamedReason> = new Set<StalledReason>([
  "unreachable",
  "busy",
  "relayNeedsUpdate",
  "deviceNeedsUpdate",
]);

function isStalledReason(reason: RelayUnnamedReason): reason is StalledReason {
  return STALLED_REASONS.has(reason);
}

/** How a shared item's changes travel and whether the viewer owns it, for a line placed apart from the item's list. */
export interface DeliverySubject {
  /** Undefined for an item that is not shared. */
  delivery: ScopeDelivery | undefined;
  isOwner: boolean;
}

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
  switch (problem) {
    case "unreachable":
    case "busy":
    case "relayNeedsUpdate":
    case "deviceNeedsUpdate":
    case "accessRefused":
    case "notClaimed":
      return problem;
    default:
      return PARTIAL_PROBLEMS.has(problem) ? "partial" : "stopped";
  }
}

/**
 * What a shared item's sharing surfaces say about how its changes travel: only a problem the viewer can act on.
 *
 * An item with no relay needs nothing more when its owner enrolled an always-on server device, so the notice stays
 * hidden then. It also stays hidden while that is unknown, so the setup never flashes for a vault that has a server.
 *
 * @param delivery How the item's changes travel; undefined for an item that is not shared.
 * @returns The problem, or null when delivery needs nothing from the viewer.
 */
export function connectivityLine(
  delivery: ScopeDelivery | undefined,
  { isOwner, authority, paused, desktop }: ConnectivityViewer,
): ConnectivityLine | null {
  if (delivery === undefined) return null;
  const { relay } = delivery;
  if (relay.kind === "none") {
    if (!isOwner || relay.ownServer || !desktop || authority === null || hasAlwaysOnServer(authority)) return null;
    return { kind: "setUp" };
  }
  if (relay.kind === "unnamed" && !isOwner) return null;
  if (paused === true) return { kind: "paused" };
  switch (relay.kind) {
    case "carried":
    case "unknown":
      return null;
    case "failing":
      return { kind: "stalled", problem: serverProblem(relay.problem), own: isOwner };
    case "unnamed":
      return isStalledReason(relay.reason)
        ? { kind: "stalled", problem: relay.reason, own: true }
        : { kind: "refused", reason: relay.reason, canReview: desktop };
  }
}

/**
 * Whether asking for another pass can clear `line`. A server on another protocol version answers the same until it or
 * this app updates, and a paused sync or a missing server asks for their own action instead.
 *
 * @param line The line shown.
 * @returns Whether the line offers a retry.
 */
export function connectivityRetries(line: ConnectivityLine): boolean {
  switch (line.kind) {
    case "paused":
    case "setUp":
      return false;
    case "stalled":
      return line.problem !== "relayNeedsUpdate" && line.problem !== "deviceNeedsUpdate";
    case "refused":
      return true;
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
