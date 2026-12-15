/** Runs work once the main thread is idle; the returned function cancels it. */
export interface IdleScheduler {
  request(work: () => void): () => void;
}

/** Longest wait for an idle period, so a busy phone still warms its surfaces up. */
const IDLE_TIMEOUT_MS = 1_000;

/** Quiet time after the last scroll event before a scroll counts as finished. */
export const SCROLL_QUIET_MS = 150;

/** The browser's idle callback, or a next-task timer where the WebView has none. */
export function browserIdleScheduler(): IdleScheduler {
  return {
    request(work) {
      if (typeof globalThis.requestIdleCallback === "function") {
        const handle = globalThis.requestIdleCallback(() => work(), { timeout: IDLE_TIMEOUT_MS });
        return () => globalThis.cancelIdleCallback(handle);
      }
      const handle = setTimeout(work, 0);
      return () => clearTimeout(handle);
    },
  };
}

/** Why background preparation is paused: a finger or pointer is down, or a scroll is running. */
export type InteractionHold = "pointer" | "scroll";

export interface DeferredSurfaceQueueOptions<S extends string> {
  /** Imports a surface's code and starts its data load. */
  load: (surface: S) => Promise<void>;
  isReady: (surface: S) => boolean;
  idle: IdleScheduler;
  onPrepared?: (surface: S) => void;
  onFailed?: (surface: S, error: unknown) => void;
  /** Called once every surface of the background order has been prepared or has failed. */
  onDrained?: () => void;
}

/**
 * Prepares the phone shell's deferred surfaces. A surface the person asks for is prepared at once and shared by every
 * request for it; the rest are prepared one at a time in idle periods, and none starts while a pointer is down or a
 * scroll is running.
 */
export class DeferredSurfaceQueue<S extends string> {
  readonly #options: DeferredSurfaceQueueOptions<S>;
  readonly #loads = new Map<S, Promise<void>>();
  readonly #holds = new Set<InteractionHold>();
  #pending: S[] = [];
  #started = false;
  #running = false;
  #disposed = false;
  #cancelIdle: (() => void) | null = null;

  constructor(options: DeferredSurfaceQueueOptions<S>) {
    this.#options = options;
  }

  /** Prepares `surface` now, whatever is held, and resolves once it is complete or has failed. */
  prepare(surface: S): Promise<void> {
    if (this.#options.isReady(surface)) return Promise.resolve();
    const existing = this.#loads.get(surface);
    if (existing) return existing;
    const request = this.#options.load(surface)
      .then(
        () => { if (!this.#disposed) this.#options.onPrepared?.(surface); },
        (error: unknown) => { if (!this.#disposed) this.#options.onFailed?.(surface, error); },
      )
      .finally(() => {
        this.#loads.delete(surface);
      });
    this.#loads.set(surface, request);
    return request;
  }

  /** Starts preparing `order` in the background, first surface first. Later calls do nothing. */
  start(order: readonly S[]): void {
    if (this.#started || this.#disposed) return;
    this.#started = true;
    this.#pending = [...new Set(order)];
    this.#schedule();
  }

  hold(reason: InteractionHold): void {
    this.#holds.add(reason);
    this.#cancelIdle?.();
    this.#cancelIdle = null;
  }

  release(reason: InteractionHold): void {
    if (!this.#holds.delete(reason)) return;
    this.#schedule();
  }

  get held(): boolean {
    return this.#holds.size > 0;
  }

  dispose(): void {
    this.#disposed = true;
    this.#cancelIdle?.();
    this.#cancelIdle = null;
    this.#pending = [];
  }

  #schedule(): void {
    if (!this.#started || this.#disposed || this.#running || this.#cancelIdle || this.held) return;
    this.#cancelIdle = this.#options.idle.request(() => {
      this.#cancelIdle = null;
      this.#runNext();
    });
  }

  #runNext(): void {
    if (this.#disposed || this.held) return;
    while (this.#pending.length > 0 && this.#options.isReady(this.#pending[0])) this.#pending.shift();
    const surface = this.#pending.shift();
    if (surface === undefined) {
      this.#options.onDrained?.();
      return;
    }
    this.#running = true;
    void this.prepare(surface).finally(() => {
      this.#running = false;
      this.#schedule();
    });
  }
}

/** Timer functions, injected so tests can drive the scroll quiet time. */
export interface HoldTimers {
  setTimeout(work: () => void, delayMs: number): unknown;
  clearTimeout(handle: unknown): void;
}

const globalTimers: HoldTimers = {
  setTimeout: (work, delayMs) => setTimeout(work, delayMs),
  clearTimeout: (handle) => clearTimeout(handle as ReturnType<typeof setTimeout>),
};

/**
 * Holds the queue while a pointer is down on `target` or something inside it scrolls, and releases it on pointer up
 * or cancel and once scrolling has been quiet for {@link SCROLL_QUIET_MS}. Returns a function that stops watching.
 */
export function watchInteractionHolds(
  target: EventTarget,
  queue: Pick<DeferredSurfaceQueue<string>, "hold" | "release">,
  timers: HoldTimers = globalTimers,
): () => void {
  let scrollQuiet: unknown = null;
  const pointerDown = () => queue.hold("pointer");
  const pointerUp = () => queue.release("pointer");
  const scrolled = () => {
    queue.hold("scroll");
    if (scrollQuiet !== null) timers.clearTimeout(scrollQuiet);
    scrollQuiet = timers.setTimeout(() => {
      scrollQuiet = null;
      queue.release("scroll");
    }, SCROLL_QUIET_MS);
  };
  const options = { capture: true, passive: true };
  target.addEventListener("pointerdown", pointerDown, options);
  target.addEventListener("pointerup", pointerUp, options);
  target.addEventListener("pointercancel", pointerUp, options);
  target.addEventListener("scroll", scrolled, options);
  return () => {
    if (scrollQuiet !== null) timers.clearTimeout(scrollQuiet);
    target.removeEventListener("pointerdown", pointerDown, options);
    target.removeEventListener("pointerup", pointerUp, options);
    target.removeEventListener("pointercancel", pointerUp, options);
    target.removeEventListener("scroll", scrolled, options);
  };
}
