/**
 * Median timer for frontend benches. Times are reported, never asserted: they depend on the machine.
 *
 * Reports print `[bench] row N ...` lines to the console. Vitest's default reporter may leave out the console output
 * of passing tests, so read them with
 * `pnpm --dir apps/client exec vitest run src/lib/benchmark --maxWorkers=1 --reporter=verbose`.
 */

/** Result of {@link medianTime}. */
export interface MedianTiming {
  label: string;
  /** Median of the measured runs, in milliseconds. */
  medianMs: number;
  /** Every measured run in order, in milliseconds. */
  samplesMs: number[];
}

/** Options for {@link medianTime}. */
export interface MedianTimeOptions {
  /** Measured runs. Defaults to 9. */
  runs?: number;
  /** Unmeasured runs first, to warm the JIT. Defaults to 2. */
  warmup?: number;
}

/**
 * Median of a sorted copy; the mean of the two middle values for an even count.
 *
 * @param samples Values in any order; must not be empty.
 * @returns The median.
 */
export function median(samples: readonly number[]): number {
  if (samples.length === 0) throw new Error("median needs at least one sample");
  const sorted = [...samples].sort((left, right) => left - right);
  const middle = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 1 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
}

/**
 * Run a function repeatedly and take the median wall time.
 *
 * @param label Name printed with the result.
 * @param run Work to time; awaited when it returns a promise. The run index is passed in.
 * @param options Run and warmup counts.
 * @returns The timing.
 */
export async function medianTime(
  label: string,
  run: (index: number) => unknown,
  options: MedianTimeOptions = {},
): Promise<MedianTiming> {
  const runs = options.runs ?? 9;
  const warmup = options.warmup ?? 2;
  for (let index = 0; index < warmup; index += 1) await run(index);
  const samplesMs: number[] = [];
  for (let index = 0; index < runs; index += 1) {
    const started = performance.now();
    await run(warmup + index);
    samplesMs.push(performance.now() - started);
  }
  return { label, medianMs: median(samplesMs), samplesMs };
}

/**
 * Print a timing and an optional counted value on one line, for the bench output.
 *
 * @param timing Result of {@link medianTime}.
 * @param extra Counted values to print next to it.
 */
export function reportTiming(timing: MedianTiming, extra: Record<string, number | string> = {}): void {
  const details = Object.entries(extra).map(([key, value]) => `${key}=${value}`).join(" ");
  console.info(`[bench] ${timing.label}: median ${timing.medianMs.toFixed(3)} ms${details ? ` ${details}` : ""}`);
}

/**
 * Print a counted value on one line, for the bench output.
 *
 * @param label Scoreboard row or bench name.
 * @param values Counted values.
 */
export function reportCount(label: string, values: Record<string, number | string>): void {
  const details = Object.entries(values).map(([key, value]) => `${key}=${value}`).join(" ");
  console.info(`[bench] ${label}: ${details}`);
}
