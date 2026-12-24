/**
 * Rerun counter for Svelte stores and derived values in count benches. Effects run only under the browser
 * runtime, so a bench file that uses it starts with `// @vitest-environment jsdom`.
 */
import { flushSync } from "svelte";

/** A tracked read and how often it reran. */
export interface RerunCounter<T> {
  /** Reruns after the first run. A value read once and never invalidated counts 0. */
  readonly reruns: number;
  /** The value of the latest run. */
  readonly value: T;
  /** Stop tracking. */
  dispose(): void;
}

/**
 * Track a reactive read in an effect and count how often a change made it rerun.
 *
 * The read runs once at once (not counted); every later run counts one. Effects are flushed synchronously before
 * `reruns` and `value` are read, so a bench reads them right after the change it measures.
 *
 * @param read Reactive read, such as a store getter or a `$derived` exposed by a getter.
 * @returns The counter; call `dispose()` when done.
 */
export function countReruns<T>(read: () => T): RerunCounter<T> {
  let runs = 0;
  let latest = undefined as T;
  const dispose = $effect.root(() => {
    $effect(() => {
      latest = read();
      runs += 1;
    });
  });
  flushSync();
  return {
    get reruns() {
      flushSync();
      return runs - 1;
    },
    get value() {
      flushSync();
      return latest;
    },
    dispose,
  };
}
