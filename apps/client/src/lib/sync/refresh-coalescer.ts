/** Notices that follow a refresh within this many milliseconds fold into one trailing refresh. */
export const REFRESH_COALESCE_MS = 250;

/** Timer functions, injectable so tests can drive time. */
export interface CoalescerTimers {
  setTimeout: (callback: () => void, ms: number) => unknown;
}

/**
 * Where a coalesced refresh is: nothing waits, a refresh runs, or the quiet window after one runs. `pending` records
 * that a notice arrived while running or quiet, so exactly one trailing refresh follows.
 */
type CoalescerPhase = { kind: "idle" } | { kind: "running"; pending: boolean } | { kind: "quiet"; pending: boolean };

/**
 * Coalesces a burst of change notices on the leading edge: the first notice refreshes at once, and every notice
 * that arrives while that refresh runs or within `windowMs` after it ends folds into one trailing refresh.
 *
 * @param refresh Rereads what changed; a returned promise counts as running until it settles.
 * @param onError Reports a refresh that failed; later notices still refresh.
 * @param windowMs The quiet window after each refresh.
 * @param timers Timer functions, the global ones by default.
 * @returns A function to call for every notice.
 */
export function coalesceRefresh(
  refresh: () => Promise<unknown> | void,
  onError: (error: unknown) => void,
  windowMs: number = REFRESH_COALESCE_MS,
  timers: CoalescerTimers = globalThis,
): () => void {
  let phase: CoalescerPhase = { kind: "idle" };

  const endQuiet = (): void => {
    if (phase.kind !== "quiet") return;
    if (phase.pending) start();
    else phase = { kind: "idle" };
  };

  const finish = (): void => {
    phase = { kind: "quiet", pending: phase.kind === "running" && phase.pending };
    timers.setTimeout(endQuiet, windowMs);
  };

  function start(): void {
    phase = { kind: "running", pending: false };
    let result: Promise<unknown> | void;
    try {
      result = refresh();
    } catch (error: unknown) {
      onError(error);
      finish();
      return;
    }
    if (result instanceof Promise) {
      result.catch(onError).finally(finish);
    } else {
      finish();
    }
  }

  return () => {
    if (phase.kind === "idle") start();
    else phase = { ...phase, pending: true };
  };
}
