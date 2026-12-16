import type { SyncDeviceRef, SyncStatusView } from "$lib/api/sync";
import { syncCannotReachDevices, syncHasVersionProblem } from "./status";

/**
 * What keeps this device or another out of sync: a pause, no way to reach any other device, one device that stopped
 * answering, or a version gap.
 */
export type SyncProblem = "paused" | "unreachable" | "deviceUnreachable" | "updateNeeded";

/**
 * How sync stands for the toast. `pending` means the status cannot be judged yet, such as during a pass; `inSync`
 * needs proof that a pass reached another device, so a status from before any pass never counts as recovered.
 */
export type SyncHealth =
  | { kind: "off" }
  | { kind: "pending" }
  | { kind: "inSync" }
  | { kind: "problem"; problem: SyncProblem };

/**
 * Reads how sync stands from the status the interface shows.
 *
 * @param status The shown sync status.
 * @param loaded Whether the store read a status for the active vault yet.
 */
export function syncHealth(status: SyncStatusView, loaded: boolean): SyncHealth {
  if (!loaded || status.state === "off") return { kind: "off" };
  if (status.paused) return { kind: "problem", problem: "paused" };
  if (syncHasVersionProblem(status)) return { kind: "problem", problem: "updateNeeded" };
  if (status.state === "syncing") return { kind: "pending" };
  if (syncCannotReachDevices(status) || status.state === "error" || status.anchorUnreachableSinceMs !== null) {
    return { kind: "problem", problem: "unreachable" };
  }
  if (syncUnreachableDevices(status).length > 0) return { kind: "problem", problem: "deviceUnreachable" };
  return status.lastExchangeAtMs === null ? { kind: "pending" } : { kind: "inSync" };
}

/** The toast to show: a warning about a problem, or the news that sync recovered from it. */
export type SyncHealthToast =
  | { id: number; kind: "warning"; problem: SyncProblem }
  | { id: number; kind: "recovered"; problem: SyncProblem };

/**
 * How long a foreground episode runs before its first judgment. Resuming starts a pass, so the status shown at the
 * moment of resuming is often stale; most passes end well within this, and a longer one shows as syncing, which waits.
 */
export const SYNC_HEALTH_SETTLE_MS = 5_000;

/** How long the same unrecovered warning stays quiet after it showed, so a quick switch to another app and back does not repeat it. */
export const SYNC_HEALTH_QUIET_MS = 2 * 60_000;

/** How long a warning toast shows before it hides itself. */
export const SYNC_WARNING_TOAST_MS = 5_000;

/** How long a recovery toast shows before it hides itself. */
export const SYNC_RECOVERED_TOAST_MS = 3_000;

/** Timer and clock functions, injectable so tests control time. */
export interface SyncHealthToastClock {
  now(): number;
  set(callback: () => void, delayMs: number): ReturnType<typeof setTimeout>;
  clear(handle: ReturnType<typeof setTimeout>): void;
}

const DEFAULT_CLOCK: SyncHealthToastClock = {
  now: () => Date.now(),
  set: (callback, delayMs) => setTimeout(callback, delayMs),
  clear: (handle) => clearTimeout(handle),
};

/**
 * One foreground episode, from opening or resuming the app until it leaves the foreground. It settles before it
 * judges, and warns at most once.
 */
type Episode =
  | { phase: "background" }
  | { phase: "settling"; timer: ReturnType<typeof setTimeout> }
  | { phase: "watching" }
  | { phase: "warned" };

/** Decides when the sync toast shows, from foreground changes and the sync health. */
export interface SyncHealthToastController {
  /** The app came to the foreground, at start or on resume, which starts a new episode. */
  foreground(): void;
  /** The app left the foreground, which ends the episode. */
  background(): void;
  /** Takes the current sync health. */
  observe(health: SyncHealth): void;
  /** Drops pending timers, for unmounting. */
  dispose(): void;
}

/**
 * Creates the controller behind the sync toast. In each foreground episode it warns once per problem, after the
 * episode settled, and not when the same problem warned within the quiet period. Once a warned problem gives way to
 * proof of sync, in that episode or a later one, it shows the recovery once, and a later problem warns again.
 *
 * @param show Called with each toast to show.
 * @param clock Clock and timer functions.
 */
export function createSyncHealthToastController(
  show: (toast: SyncHealthToast) => void,
  clock: SyncHealthToastClock = DEFAULT_CLOCK,
): SyncHealthToastController {
  let episode: Episode = { phase: "background" };
  let health: SyncHealth = { kind: "off" };
  /** The problem a warning named that has not recovered yet. */
  let outstanding: SyncProblem | null = null;
  let lastWarning: { problem: SyncProblem; atMs: number } | null = null;
  let nextId = 1;

  function endEpisode(): void {
    if (episode.phase === "settling") clock.clear(episode.timer);
    episode = { phase: "background" };
  }

  function warn(problem: SyncProblem): void {
    episode = { phase: "warned" };
    outstanding = problem;
    const now = clock.now();
    const quiet = lastWarning !== null && lastWarning.problem === problem && now - lastWarning.atMs < SYNC_HEALTH_QUIET_MS;
    if (quiet) return;
    lastWarning = { problem, atMs: now };
    show({ id: nextId++, kind: "warning", problem });
  }

  function judge(): void {
    if (health.kind === "off") {
      outstanding = null;
      return;
    }
    if (health.kind === "inSync" && outstanding !== null) {
      const recovered = outstanding;
      outstanding = null;
      lastWarning = null;
      // A problem after a confirmed recovery is news, so the episode may warn again.
      if (episode.phase === "warned") episode = { phase: "watching" };
      show({ id: nextId++, kind: "recovered", problem: recovered });
      return;
    }
    if (health.kind !== "problem") return;
    if (episode.phase === "watching") warn(health.problem);
    else if (outstanding !== null) outstanding = health.problem;
  }

  return {
    foreground() {
      endEpisode();
      const timer = clock.set(() => {
        if (episode.phase !== "settling" || episode.timer !== timer) return;
        episode = { phase: "watching" };
        judge();
      }, SYNC_HEALTH_SETTLE_MS);
      episode = { phase: "settling", timer };
    },
    background() {
      endEpisode();
    },
    observe(next) {
      health = next;
      if (episode.phase === "watching" || episode.phase === "warned") judge();
    },
    dispose() {
      endEpisode();
    },
  };
}

/**
 * The other devices that stopped answering this one since the app started.
 *
 * @param status The shown sync status.
 */
export function syncUnreachableDevices(status: SyncStatusView): SyncDeviceRef[] {
  return status.builds.devices
    .filter((build) => !build.device.ownDevice && build.reachable === false)
    .map((build) => build.device);
}
