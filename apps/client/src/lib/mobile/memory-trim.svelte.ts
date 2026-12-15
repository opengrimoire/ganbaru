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

/** What the shell lets go of on a trim, and how it loads it back. */
export interface MemoryTrimHooks {
  /** Drops what the page can build again: the tab preview images held in memory. */
  release: () => void;
  /** Loads back what `release` dropped, once the page is back and idle. */
  restore: () => void;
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
 * whatever `release` drops. Once the page shows again places are kept again, but the released ones stay unmounted
 * until each is next shown, which restores its saved state and scroll; mounting them hidden at idle could leave their
 * first scroll and measurements wrong. `restore` runs once the page is idle.
 */
export class MemoryTrim {
  #released = $state(false);
  /** The restore waiting for idle; a newer trim moves past it. */
  #generation = 0;
  readonly #hooks: MemoryTrimHooks;

  constructor(hooks: MemoryTrimHooks) {
    this.#hooks = hooks;
  }

  /** Whether a trim released the hidden views and the page has not shown again yet; no place is kept meanwhile. */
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

  /** The page shows again: keeps the places left from now on, and restores what `release` dropped once idle. */
  resume(): void {
    if (!this.#released) return;
    this.#released = false;
    const generation = this.#generation;
    this.#hooks.atIdle(() => {
      if (generation !== this.#generation || this.#released) return;
      this.#hooks.restore();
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
 * Delivers Android trims and page resumes to `trim` until the returned function stops it. A trim that arrives while
 * the page is still visible is ignored: the person is looking at it, and releasing would only rebuild at once.
 * @param trim The trim state the shell reads.
 */
export function listenForMemoryTrims(trim: MemoryTrim): () => void {
  const onTrim = (event: Event): void => {
    if (document.visibilityState === "visible") return;
    const level = trimLevelOf(event);
    if (level !== null) trim.trim(level);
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
