import { prefersReducedMotion } from "$lib/utils/smooth-swap";

/** The start is soft enough to show the text leaving sideways, and most of the time goes to the landing. */
const MOTION: KeyframeAnimationOptions = { duration: 300, easing: "cubic-bezier(0.25, 0.4, 0.2, 1)" };

/** How many straight steps draw the curve of the text. */
const TEXT_PATH_STEPS = 16;

/** How much of its climb the text has made where its curve bends, so it clears the first control before it turns. */
const TEXT_BEND_CLIMB = 0.2;

/** Where the parts of a composer box rest, relative to its bottom left corner, in CSS pixels. */
export interface ComposerRest {
  /** Height of the box. */
  height: number;
  /** Distance from the left edge of the box to the text. */
  textLeft: number;
  /** Distance from the bottom edge of the box up to the top of the text. */
  textTop: number;
}

/** Return the point of a quadratic curve at `progress`, from 0 to 1. */
function curvePoint(start: number, bend: number, end: number, progress: number): number {
  const rest = 1 - progress;
  return rest * rest * start + 2 * rest * progress * bend + progress * progress * end;
}

/**
 * Return the way of the text between two layouts, as CSS `translate` values that end at its new place. In the single
 * row the text stands beside the first control, and in the full layout above it, so the text goes around that control:
 * it leaves the row to the side, then turns up and back. It returns to the row over the same curve.
 */
export function composerTextPath(from: ComposerRest, to: ComposerRest): string[] {
  const opening = to.height > from.height;
  const row = opening ? from : to;
  const full = opening ? to : from;
  const bendLeft = row.textLeft + Math.abs(row.textLeft - full.textLeft);
  const bendTop = row.textTop + (full.textTop - row.textTop) * TEXT_BEND_CLIMB;
  return Array.from({ length: TEXT_PATH_STEPS + 1 }, (_, step) => {
    const progress = opening ? step / TEXT_PATH_STEPS : 1 - step / TEXT_PATH_STEPS;
    const left = curvePoint(row.textLeft, bendLeft, full.textLeft, progress) - to.textLeft;
    const top = to.textTop - curvePoint(row.textTop, bendTop, full.textTop, progress);
    return `${left.toFixed(2)}px ${top.toFixed(2)}px`;
  });
}

/**
 * Moves a composer box between its single row and its full layout. The box takes its new layout at once, so the page
 * lays out one time. Only the upper part of the painted surface and the text then travel from their old place. Both
 * change nothing but `translate`, so the compositor keeps them together while the page is still busy.
 */
export class ComposerMotion {
  readonly #box: HTMLElement;
  readonly #text: HTMLElement;
  readonly #surface: HTMLElement;
  readonly #observer: ResizeObserver | null;
  #rest: ComposerRest | null = null;
  #running: Animation[] = [];
  #frame = 0;

  /**
   * @param box The composer box, whose bottom edge stays in place.
   * @param text The element that holds the text, inside the box. Its padding places the text.
   * @param surface The upper part of the painted surface. It reaches `--composer-surface-reach` further down than it
   *   shows, so it leaves no gap while it is above its place.
   */
  constructor(box: HTMLElement, text: HTMLElement, surface: HTMLElement) {
    this.#box = box;
    this.#text = text;
    this.#surface = surface;
    // The observer reads each resting layout after the browser made it, so a motion never forces the old layout again.
    this.#observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(() => {
      if (!this.#running.some((animation) => animation.playState !== "finished")) this.#rest = this.#measure();
    });
    this.#observer?.observe(box);
  }

  /**
   * Holds the last resting layout until the page shows the current one, then plays the way to it. The new layout often
   * arrives with the keyboard, in a frame long enough to hide the start of a motion that did not wait.
   *
   * @param onStart Called as the motion starts, or at once when there is nothing to play.
   */
  play(onStart: () => void): void {
    this.#stop();
    const from = this.#rest;
    const to = from && this.#measure();
    if (to) this.#rest = to;
    if (!from || !to || from.height === to.height || prefersReducedMotion()) {
      onStart();
      return;
    }
    const growth = to.height - from.height;
    this.#surface.style.setProperty("--composer-surface-reach", `${Math.max(0, -growth)}px`);
    this.#running = [
      this.#surface.animate({ translate: [`0px ${growth}px`, "0px 0px"] }, MOTION),
      this.#text.animate({ translate: composerTextPath(from, to) }, MOTION),
    ];
    for (const animation of this.#running) animation.pause();
    // The first callback can still run before the new layout is painted, the second one cannot.
    this.#frame = requestAnimationFrame(() => {
      this.#frame = requestAnimationFrame(() => {
        for (const animation of this.#running) animation.play();
        onStart();
      });
    });
  }

  destroy(): void {
    this.#observer?.disconnect();
    this.#stop();
  }

  #stop(): void {
    cancelAnimationFrame(this.#frame);
    for (const animation of this.#running) animation.cancel();
    this.#running = [];
  }

  #measure(): ComposerRest {
    const box = this.#box.getBoundingClientRect();
    const text = this.#text.getBoundingClientRect();
    // Padding inside the element keeps the text clear of the controls, so the edges of the element say nothing about it.
    const { paddingLeft, paddingTop } = getComputedStyle(this.#text);
    return {
      height: box.height,
      textLeft: text.left + Number.parseFloat(paddingLeft) - box.left,
      textTop: box.bottom - text.top - Number.parseFloat(paddingTop),
    };
  }
}
