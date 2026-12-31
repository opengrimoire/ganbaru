import { prefersReducedMotion } from "$lib/utils/smooth-swap";

const MOTION: KeyframeAnimationOptions = { duration: 200, easing: "cubic-bezier(0.2, 0.8, 0.2, 1)" };

/** Where the parts of a composer box rest, relative to its bottom left corner, in CSS pixels. */
export interface ComposerRest {
  /** Height of the box. */
  height: number;
  /** Distance from the left edge of the box to the text. */
  textLeft: number;
  /** Distance from the bottom edge of the box up to the top of the text. */
  textTop: number;
}

/** Return how far the text starts from its new place so it seems to leave `from`, as a CSS `translate` value. */
export function composerTextOffset(from: ComposerRest, to: ComposerRest): string {
  return `${from.textLeft - to.textLeft}px ${to.textTop - from.textTop}px`;
}

/**
 * Moves a composer box between its single row and its full layout. The box takes its new layout at once, so the page
 * lays out one time. Only the painted surface, the `::before` of the box, and the text then travel from their old place.
 */
export class ComposerMotion {
  readonly #box: HTMLElement;
  readonly #text: HTMLElement;
  readonly #observer: ResizeObserver | null;
  #rest: ComposerRest | null = null;
  #running: Animation[] = [];

  /**
   * @param box The composer box, whose bottom edge stays in place.
   * @param text The element that holds the text, inside the box.
   */
  constructor(box: HTMLElement, text: HTMLElement) {
    this.#box = box;
    this.#text = text;
    // The observer reads each resting layout after the browser made it, so a motion never forces the old layout again.
    this.#observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(() => {
      if (!this.#running.some((animation) => animation.playState === "running")) this.#rest = this.#measure();
    });
    this.#observer?.observe(box);
  }

  /** Plays the way from the last resting layout to the current one. */
  play(): void {
    for (const animation of this.#running) animation.cancel();
    this.#running = [];
    const from = this.#rest;
    if (!from) return;
    const to = this.#measure();
    this.#rest = to;
    if (from.height === to.height || prefersReducedMotion()) return;
    this.#running = [
      this.#box.animate(
        { height: [`${from.height}px`, `${to.height}px`] },
        { ...MOTION, pseudoElement: "::before" },
      ),
      this.#text.animate({ translate: [composerTextOffset(from, to), "0px 0px"] }, MOTION),
    ];
  }

  destroy(): void {
    this.#observer?.disconnect();
    for (const animation of this.#running) animation.cancel();
  }

  #measure(): ComposerRest {
    const box = this.#box.getBoundingClientRect();
    const text = this.#text.getBoundingClientRect();
    return { height: box.height, textLeft: text.left - box.left, textTop: box.bottom - text.top };
  }
}
