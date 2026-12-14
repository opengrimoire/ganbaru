interface CachedWindow<TValue> {
  value: TValue;
  rows: number;
  /** Whether a view asked for this window, as opposed to a prefetch nobody used yet. */
  shown: boolean;
}

export interface WindowRowCacheOptions<TValue> {
  /** Rows the cache may hold before it evicts. Protected windows stay even when they alone exceed it. */
  rowBudget: number;
  /** Rows one window holds in memory. */
  rowsOf: (value: TValue) => number;
  /** Keys that are never evicted, read at each eviction because they follow the shown window and the date. */
  protectedKeys: () => ReadonlySet<string>;
}

/**
 * Loaded windows bounded by the rows they hold, because a month in a busy calendar weighs as much as several weeks.
 *
 * Over budget it evicts windows that were prefetched and never shown, oldest first, and then the least recently shown.
 */
export class WindowRowCache<TValue> {
  readonly #options: WindowRowCacheOptions<TValue>;
  /** Ordered from the least to the most recently used. */
  readonly #entries = new Map<string, CachedWindow<TValue>>();
  #rows = 0;

  constructor(options: WindowRowCacheOptions<TValue>) {
    if (!Number.isInteger(options.rowBudget) || options.rowBudget < 1) {
      throw new Error("WindowRowCache row budget must be a positive integer");
    }
    this.#options = options;
  }

  get size(): number {
    return this.#entries.size;
  }

  /** Rows held by every cached window together. */
  get rows(): number {
    return this.#rows;
  }

  has(key: string): boolean {
    return this.#entries.has(key);
  }

  /** Read a window without changing its recency. */
  peek(key: string): TValue | undefined {
    return this.#entries.get(key)?.value;
  }

  /** Find the first matching window, least recently used first, without changing its recency. */
  find(predicate: (value: TValue, key: string) => boolean): TValue | undefined {
    for (const [key, entry] of this.#entries) {
      if (predicate(entry.value, key)) return entry.value;
    }
    return undefined;
  }

  /** Store a window, evicting others when it goes over budget. The stored window itself always stays. */
  set(key: string, value: TValue, { shown }: { shown: boolean }): void {
    const previous = this.#entries.get(key);
    this.#delete(key);
    const rows = this.#options.rowsOf(value);
    this.#entries.set(key, { value, rows, shown: shown || previous?.shown === true });
    this.#rows += rows;
    this.#evict(key);
  }

  /** Record that a view uses a cached window, which makes it the most recent one. */
  markShown(key: string): void {
    const entry = this.#entries.get(key);
    if (!entry) return;
    this.#entries.delete(key);
    this.#entries.set(key, { ...entry, shown: true });
    this.#evict(key);
  }

  clear(): void {
    this.#entries.clear();
    this.#rows = 0;
  }

  #delete(key: string): void {
    const entry = this.#entries.get(key);
    if (!entry) return;
    this.#entries.delete(key);
    this.#rows -= entry.rows;
  }

  #evict(keptKey: string): void {
    if (this.#rows <= this.#options.rowBudget) return;
    const protectedKeys = this.#options.protectedKeys();
    for (const shown of [false, true]) {
      for (const [key, entry] of [...this.#entries]) {
        if (this.#rows <= this.#options.rowBudget) return;
        if (entry.shown !== shown || key === keptKey || protectedKeys.has(key)) continue;
        this.#delete(key);
      }
    }
  }
}
