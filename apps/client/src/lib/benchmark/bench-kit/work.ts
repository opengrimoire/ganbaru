/**
 * Deterministic work counters for frontend count benches.
 *
 * Two measures that do not depend on timing: {@link countReads} wraps an input in a Proxy that counts the entries real
 * code reads from it, and {@link sharedEntries} counts the entries a new container copied by reference from the one
 * it replaced. Nothing here is used by the app; it is imported only by bench files.
 */

/** Read counts by label, filled by the views {@link countReads} returns. */
export interface WorkCounter {
  /** Reads recorded under one label, or 0 when none were. */
  get(label: string): number;
  /** Every label with its reads. */
  counts(): Record<string, number>;
  /** Add reads under one label. */
  add(label: string, amount?: number): void;
  /** Forget every count. */
  reset(): void;
}

/** Create an empty {@link WorkCounter}. */
export function createWorkCounter(): WorkCounter {
  let counts = new Map<string, number>();
  return {
    get: (label) => counts.get(label) ?? 0,
    counts: () => Object.fromEntries(counts),
    add: (label, amount = 1) => {
      counts.set(label, (counts.get(label) ?? 0) + amount);
    },
    reset: () => {
      counts = new Map();
    },
  };
}

/** Options for {@link countReads}. */
export interface CountReadsOptions {
  /**
   * Replace each value read before it is returned, for example to wrap nested containers in their own counting view.
   * Defaults to returning the value unchanged.
   */
  wrap?: (value: unknown, key: string) => unknown;
}

function isEntryKey(target: object, key: string | symbol): key is string {
  if (typeof key !== "string") return false;
  if (Array.isArray(target)) return key !== "length" && String(Number(key)) === key;
  return Object.prototype.hasOwnProperty.call(target, key);
}

/**
 * Wrap a container in a view that counts entry reads under `label`.
 *
 * An entry read is a `get` of an array index or of an own property of an object, which covers indexing, iteration,
 * spreading, `Object.entries`, `some`, and `includes`. Reads of `length`, methods, and symbols are not counted. The
 * view forwards every other trap to `target`, so code that only reads behaves as it does on `target`.
 *
 * @param target Array or object to observe.
 * @param label Label the reads are added under.
 * @param counter Counter that receives the reads.
 * @param options Wrapping of the values read.
 * @returns A Proxy over `target`.
 */
export function countReads<T extends object>(
  target: T,
  label: string,
  counter: WorkCounter,
  options: CountReadsOptions = {},
): T {
  return new Proxy(target, {
    get(object, key, receiver) {
      const value: unknown = Reflect.get(object, key, receiver);
      if (!isEntryKey(object, key)) return value;
      counter.add(label);
      return options.wrap ? options.wrap(value, key) : value;
    },
  });
}

/**
 * Count the entries `after` holds by reference from `before`, which is the work of copying a container to change a
 * few of its entries.
 *
 * Returns 0 when `after` is `before`, since nothing was copied. Otherwise counts every own key of `after` whose value
 * is the identical value under the same key of `before`.
 *
 * @param before The container that was replaced.
 * @param after The container that replaced it.
 * @returns Entries carried over by reference.
 */
export function sharedEntries(
  before: Readonly<Record<string, unknown>> | readonly unknown[],
  after: Readonly<Record<string, unknown>> | readonly unknown[],
): number {
  if (before === after) return 0;
  const previous = before as Readonly<Record<string, unknown>>;
  const next = after as Readonly<Record<string, unknown>>;
  let shared = 0;
  for (const key of Object.keys(next)) {
    if (Object.prototype.hasOwnProperty.call(previous, key) && previous[key] === next[key]) shared += 1;
  }
  return shared;
}
