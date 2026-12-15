/** How often the now-line clock samples the time while its timeline is on screen. */
export const NOW_LINE_TICK_MS = 1_000;

/**
 * The minute of day the now-line is drawn at: the current time floored to the last whole drawn pixel, so a sample
 * that would not move the line by a pixel yields the same value and invalidates nothing. Flooring keeps the line
 * and the past styling of events from running ahead of the clock.
 * @param now The current time.
 * @param hourHeight Pixels per hour of the timeline.
 * @returns The minute of day, between 0 and 1440.
 */
export function drawnNowMinute(now: Date, hourHeight: number): number {
  const exact = now.getHours() * 60 + now.getMinutes() + now.getSeconds() / 60 + now.getMilliseconds() / 60_000;
  if (!Number.isFinite(hourHeight) || hourHeight <= 0) return exact;
  const pixelsPerMinute = hourHeight / 60;
  return Math.floor(exact * pixelsPerMinute) / pixelsPerMinute;
}

/** What the now-line clock needs from its timeline. */
export interface NowLineClockOptions {
  /** The timeline element; while it has no box on screen (a hidden pane or view) the clock does not tick. */
  element: Element;
  /** Samples the time and stores what changed. */
  sample: () => void;
}

/**
 * Runs `sample` once a second while the document is visible and the timeline is on screen, and once again when it
 * comes back, so a hidden Calendar does no timer work.
 * @param options The timeline element and the sample to run.
 * @returns A function that stops the clock and its listeners.
 */
export function startNowLineClock({ element, sample }: NowLineClockOptions): () => void {
  let onScreen = true;
  let interval: ReturnType<typeof setInterval> | null = null;

  function sync(): void {
    const running = onScreen && !document.hidden;
    if (running && interval === null) {
      sample();
      interval = setInterval(sample, NOW_LINE_TICK_MS);
    } else if (!running && interval !== null) {
      clearInterval(interval);
      interval = null;
    }
  }

  const observer = typeof IntersectionObserver === "undefined"
    ? null
    : new IntersectionObserver((entries) => {
      const entry = entries.at(-1);
      if (!entry) return;
      onScreen = entry.isIntersecting;
      sync();
    });
  observer?.observe(element);
  document.addEventListener("visibilitychange", sync);
  sync();

  return () => {
    observer?.disconnect();
    document.removeEventListener("visibilitychange", sync);
    if (interval !== null) clearInterval(interval);
    interval = null;
  };
}
