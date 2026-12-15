/** Shortest time between two runs of resume work that has no input fingerprint. */
export const RESUME_RECHECK_INTERVAL_MS = 30_000;

interface LastRun {
  fingerprint: string | null;
  atMs: number;
}

/**
 * Decides which reconcile work a return to the foreground repeats. Work with a fingerprint of its inputs runs again
 * only when the fingerprint changed since its last successful run; work without one runs again only after
 * {@link RESUME_RECHECK_INTERVAL_MS}. A failed run records nothing, so the next return tries again.
 */
export class ResumeReconcileGate<K extends string> {
  readonly #lastRuns = new Map<K, LastRun>();
  readonly #intervalMs: number;
  readonly #now: () => number;

  constructor(intervalMs = RESUME_RECHECK_INTERVAL_MS, now: () => number = Date.now) {
    this.#intervalMs = intervalMs;
    this.#now = now;
  }

  /** Whether `key` should run for inputs `fingerprint`, or `null` when it has no fingerprint. */
  due(key: K, fingerprint: string | null): boolean {
    const last = this.#lastRuns.get(key);
    if (!last) return true;
    if (fingerprint !== null) return last.fingerprint !== fingerprint;
    return this.#now() - last.atMs >= this.#intervalMs;
  }

  /** Records a successful run of `key` for inputs `fingerprint`. */
  record(key: K, fingerprint: string | null): void {
    this.#lastRuns.set(key, { fingerprint, atMs: this.#now() });
  }

  /**
   * Runs `work` when {@link due}, recording it once it resolves. The fingerprint is taken before the work reads
   * anything, so inputs that change during the run make the next call run again.
   */
  async run(key: K, fingerprint: string | null, work: () => Promise<void>): Promise<void> {
    if (!this.due(key, fingerprint)) return;
    await work();
    this.record(key, fingerprint);
  }
}

/**
 * The local calendar day, time zone, and UTC offset, which every schedule built from local times depends on, so a
 * date rollover or a time zone change while away always reconciles.
 */
export function localDayFingerprint(now: Date = new Date()): string {
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  return `${now.getFullYear()}-${now.getMonth() + 1}-${now.getDate()}|${zone}|${now.getTimezoneOffset()}`;
}

/** Joins inputs into one fingerprint. */
export function fingerprintOf(...parts: readonly (string | number | boolean)[]): string {
  return JSON.stringify(parts);
}
