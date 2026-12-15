/** The window event `MainActivity` dispatches with the level Android passed to `onTrimMemory`, as its number detail. */
export const ANDROID_TRIM_MEMORY_EVENT = "ganbaru:android-trim-memory";

/** The `ComponentCallbacks2` trim levels, as Android numbers them. */
export const ANDROID_TRIM_MEMORY_LEVELS = {
  runningModerate: 5,
  runningLow: 10,
  runningCritical: 15,
  uiHidden: 20,
  background: 40,
  moderate: 60,
  complete: 80,
} as const;

/**
 * Whether a trim level asks the page to let go of what only speeds up coming back. From `uiHidden` up the app is out of
 * sight, so the hidden kept places and the tab preview images can go; while it runs in the foreground they are what
 * the person sees next, so lower levels keep them.
 */
export function releasesHiddenViews(level: number): boolean {
  return level >= ANDROID_TRIM_MEMORY_LEVELS.uiHidden;
}

/** What the shell lets go of on a trim, and how it builds it again. */
export interface MemoryTrimHooks {
  /** Drops what the page can build again: the tab preview images held in memory. */
  release: () => void;
  /** Builds again what `release` dropped, once the page is back and idle. */
  rebuild: () => void;
  /** Runs `work` once the page has nothing more urgent to do. */
  atIdle: (work: () => void) => void;
}

/** Runs `work` once the page has nothing more urgent to do. */
export function runAtIdle(work: () => void): void {
  if ("requestIdleCallback" in globalThis) requestIdleCallback(work);
  else setTimeout(work, 0);
}

/**
 * Follows Android's memory trims: a trim from `uiHidden` up releases the hidden kept places, through `released`, and
 * whatever `release` drops; once the page shows again and is idle, places are kept again and `rebuild` runs.
 */
export class MemoryTrim {
  #released = $state(false);
  /** The rebuild waiting for idle; a newer trim moves past it. */
  #generation = 0;
  readonly #hooks: MemoryTrimHooks;

  constructor(hooks: MemoryTrimHooks) {
    this.#hooks = hooks;
  }

  /** Whether a trim released the hidden views and the page has not rebuilt them yet; no place is kept meanwhile. */
  get released(): boolean {
    return this.#released;
  }

  /**
   * Applies a trim level. Returns whether it released anything.
   * @param level The level Android passed to `onTrimMemory`.
   */
  trim(level: number): boolean {
    if (!releasesHiddenViews(level)) return false;
    this.#generation += 1;
    if (!this.#released) {
      this.#released = true;
      this.#hooks.release();
    }
    return true;
  }

  /** The page shows again: keeps places and rebuilds what the trim released, once the page is idle. */
  resume(): void {
    if (!this.#released) return;
    const generation = this.#generation;
    this.#hooks.atIdle(() => {
      if (generation !== this.#generation || !this.#released) return;
      this.#released = false;
      this.#hooks.rebuild();
    });
  }
}

/** The trim level an Android trim event carries, or null for an event without one. */
export function trimLevelOf(event: Event): number | null {
  if (!(event instanceof CustomEvent)) return null;
  const level: unknown = event.detail;
  return typeof level === "number" && Number.isInteger(level) ? level : null;
}

/**
 * Delivers Android trims and page resumes to `trim` until the returned function stops it.
 * @param trim The trim state the shell reads.
 */
export function listenForMemoryTrims(trim: MemoryTrim): () => void {
  const onTrim = (event: Event): void => {
    const level = trimLevelOf(event);
    if (level === null || !trim.trim(level)) return;
    if (document.visibilityState === "visible") trim.resume();
  };
  const onVisibility = (): void => {
    if (document.visibilityState === "visible") trim.resume();
  };
  window.addEventListener(ANDROID_TRIM_MEMORY_EVENT, onTrim);
  document.addEventListener("visibilitychange", onVisibility);
  return () => {
    window.removeEventListener(ANDROID_TRIM_MEMORY_EVENT, onTrim);
    document.removeEventListener("visibilitychange", onVisibility);
  };
}
