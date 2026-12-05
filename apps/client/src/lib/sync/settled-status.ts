import type { SyncStatusView } from "$lib/api/sync";

/**
 * How long a pass runs before the interface says it is syncing. Most passes, background or requested, find little
 * or nothing to exchange and end well within it, so the status a person reads only changes when the outcome does.
 */
export const SYNCING_REVEAL_DELAY_MS = 2_000;

/** Timer functions, injectable so tests control time. */
export interface SettledStatusTimers {
  set(callback: () => void, delayMs: number): ReturnType<typeof setTimeout>;
  clear(handle: ReturnType<typeof setTimeout>): void;
}

const DEFAULT_TIMERS: SettledStatusTimers = {
  set: (callback, delayMs) => setTimeout(callback, delayMs),
  clear: (handle) => clearTimeout(handle),
};

/** Turns the native status stream into the status the interface shows. */
export interface SettledSyncStatus {
  /**
   * Takes the next native status. A pass that starts while another status is shown is held back until it outlasts
   * the reveal delay; any other status is shown at once and drops a held pass.
   *
   * @param next The status the native service published.
   * @param shown The status the interface shows now, or `null` before the first one.
   */
  receive(next: SyncStatusView, shown: SyncStatusView | null): void;
  /** Drops a held pass without showing it, for a vault change or the last unsubscribe. */
  cancel(): void;
}

/**
 * Creates the presenter that keeps short sync passes from flickering the status.
 *
 * @param show Called with each status the interface should show.
 * @param delayMs How long a pass runs before it is shown.
 * @param timers Timer functions.
 */
export function createSettledSyncStatus(
  show: (status: SyncStatusView) => void,
  delayMs: number = SYNCING_REVEAL_DELAY_MS,
  timers: SettledStatusTimers = DEFAULT_TIMERS,
): SettledSyncStatus {
  let held: { status: SyncStatusView; timer: ReturnType<typeof setTimeout> } | null = null;

  function cancel(): void {
    if (held === null) return;
    timers.clear(held.timer);
    held = null;
  }

  return {
    receive(next, shown) {
      if (next.state !== "syncing" || shown === null || shown.state === "syncing") {
        cancel();
        show(next);
        return;
      }
      if (held !== null) {
        held.status = next;
        return;
      }
      const timer = timers.set(() => {
        const reveal = held?.status;
        held = null;
        if (reveal) show(reveal);
      }, delayMs);
      held = { status: next, timer };
    },
    cancel,
  };
}
