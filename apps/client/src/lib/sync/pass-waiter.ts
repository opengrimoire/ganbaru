import type { SyncState } from "$lib/api/sync";

/** How long a requested pass may take to start before the request counts as answered with the current state. */
export const PASS_START_WINDOW_MS = 1_500;
/** How long a request waits for its pass at most, so a stalled pass never keeps a button busy. */
export const PASS_WAIT_LIMIT_MS = 120_000;

/** A request waiting for the pass it asked for. */
interface Waiter {
  passStarted: boolean;
  startTimer: ReturnType<typeof setTimeout>;
  limitTimer: ReturnType<typeof setTimeout>;
  resolve: (state: SyncState) => void;
}

/** Follows the native status stream for callers waiting on the pass they requested. */
export interface PassWaiters {
  /**
   * Resolves with the state the requested pass ended in. A device that publishes no syncing state for a pass with
   * nothing to exchange (the coordinator) resolves with `current()` once the start window passes.
   *
   * @param current Reads the latest native state.
   */
  wait(current: () => SyncState): Promise<SyncState>;
  /** Takes every native status as it arrives, before any presentation delay. */
  observe(state: SyncState): void;
  /** Answers every waiting request with `state`, for a vault change. */
  settleAll(state: SyncState): void;
}

/**
 * Creates the waiters for requested passes.
 *
 * @param startWindowMs How long a pass may take to start.
 * @param limitMs How long a request waits at most.
 */
export function createPassWaiters(
  startWindowMs: number = PASS_START_WINDOW_MS,
  limitMs: number = PASS_WAIT_LIMIT_MS,
): PassWaiters {
  const waiters = new Set<Waiter>();

  function settle(waiter: Waiter, state: SyncState): void {
    if (!waiters.delete(waiter)) return;
    clearTimeout(waiter.startTimer);
    clearTimeout(waiter.limitTimer);
    waiter.resolve(state);
  }

  return {
    wait(current) {
      return new Promise<SyncState>((resolve) => {
        const waiter: Waiter = {
          passStarted: false,
          startTimer: setTimeout(() => {
            if (!waiter.passStarted) settle(waiter, current());
          }, startWindowMs),
          limitTimer: setTimeout(() => settle(waiter, current()), limitMs),
          resolve,
        };
        waiters.add(waiter);
      });
    },
    observe(state) {
      for (const waiter of [...waiters]) {
        if (state === "syncing") waiter.passStarted = true;
        else if (waiter.passStarted) settle(waiter, state);
      }
    },
    settleAll(state) {
      for (const waiter of [...waiters]) settle(waiter, state);
    },
  };
}
