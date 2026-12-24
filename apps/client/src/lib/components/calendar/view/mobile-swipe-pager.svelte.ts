/**
 * Moves the day columns of the mobile Calendar with a horizontal swipe so the neighbor period slides
 * in beside them, then settles on the period that wins the release and swaps the live view to it
 * without a jump. The time gutter is never a slide, so the hour labels stay in place.
 */
import { untrack } from "svelte";
import type { Attachment } from "svelte/attachments";
import {
  calendarSwipeRelease,
  calendarSwipeSettleDuration,
  type CalendarSwipeDirection,
} from "../mobile-gestures";
import type { CalendarSwipeRelease } from "./mobile-swipe-controller";

/** Control points of the settle's deceleration curve, so the view keeps the finger's motion and eases to rest. */
export const SETTLE_EASING_POINTS = [0.25, 0.6, 0.3, 1] as const;
const SETTLE_EASING = `cubic-bezier(${SETTLE_EASING_POINTS.join(", ")})`;

/** How a settle moves the slides: their offset glides from one value to another along the settle curve. */
export interface CalendarSwipeSettleMotion {
  fromOffset: number;
  toOffset: number;
  /** Length of the glide in milliseconds. */
  duration: number;
  /** `performance.now()` when the glide started. */
  startedAt: number;
}

export type CalendarSwipePagerPhase =
  | { kind: "idle" }
  | { kind: "dragging"; offset: number }
  | { kind: "settling"; direction: CalendarSwipeDirection | null; token: number; motion: CalendarSwipeSettleMotion }
  | { kind: "committing"; direction: CalendarSwipeDirection; token: number };

/** Which period a sliding element belongs to: the live one, or the neighbor before or after it. */
export type CalendarSwipeSlideRole = "live" | CalendarSwipeDirection;

export interface CalendarSwipePagerOptions {
  /** Width of the whole view, used when no live slide can be measured. */
  getViewportWidth: () => number;
  /** Moves the live view to the neighbor period; resolves once the new period is applied. */
  navigate: (direction: CalendarSwipeDirection) => Promise<void>;
  /** Resolves after the live view has rendered the applied period. */
  afterRender: () => Promise<void>;
  reducedMotion?: () => boolean;
}

function prefersReducedMotion(): boolean {
  return typeof window !== "undefined" && window.matchMedia?.("(prefers-reduced-motion: reduce)").matches === true;
}

function restingOffset(direction: CalendarSwipeDirection | null, width: number): number {
  if (direction === "forward") return -width;
  if (direction === "back") return width;
  return 0;
}

function roleShift(role: CalendarSwipeSlideRole, width: number): number {
  if (role === "back") return -width;
  if (role === "forward") return width;
  return 0;
}

function clearSlide(element: HTMLElement): void {
  element.style.transition = "";
  element.style.transform = "";
  element.style.willChange = "";
}

export class CalendarSwipePager {
  phase = $state<CalendarSwipePagerPhase>({ kind: "idle" });
  private readonly slides = new Map<HTMLElement, CalendarSwipeSlideRole>();
  private width = 0;
  private offset = 0;
  private token = 0;
  private settleTimer: ReturnType<typeof setTimeout> | null = null;
  private readonly reducedMotion: () => boolean;

  constructor(private readonly options: CalendarSwipePagerOptions) {
    this.reducedMotion = options.reducedMotion ?? prefersReducedMotion;
  }

  /** Whether the neighbor periods are shown beside the live view. */
  get peeking(): boolean {
    return this.phase.kind !== "idle";
  }

  /** Whether a new swipe may start. */
  get idle(): boolean {
    return this.phase.kind === "idle";
  }

  /**
   * Attachment for a part of a period that slides with the finger, such as its day columns. The
   * time gutter paints above the live slides, and the layer holding the neighbor slides is clipped
   * to the live day area, so no period paints over the gutter.
   */
  slide(role: CalendarSwipeSlideRole): Attachment<HTMLElement> {
    return this.slideAttachments[role];
  }

  private readonly slideAttachments: Record<CalendarSwipeSlideRole, Attachment<HTMLElement>> = {
    live: (element) => this.registerSlide(element, "live"),
    back: (element) => this.registerSlide(element, "back"),
    forward: (element) => this.registerSlide(element, "forward"),
  };

  start = (): void => {
    if (this.phase.kind !== "idle") return;
    this.width = this.measureWidth();
    this.phase = { kind: "dragging", offset: 0 };
    this.paint(0, 0);
  };

  move = (deltaX: number): void => {
    if (this.phase.kind !== "dragging") return;
    const offset = Math.max(-this.width, Math.min(this.width, deltaX));
    this.phase = { kind: "dragging", offset };
    this.paint(offset, 0);
  };

  release = (release: CalendarSwipeRelease): void => {
    if (this.phase.kind !== "dragging") return;
    const direction = calendarSwipeRelease({ ...release, viewportWidth: this.width });
    this.settle(this.phase.offset, direction, release.velocityX);
  };

  abort = (): void => {
    if (this.phase.kind !== "dragging") return;
    this.settle(this.phase.offset, null, 0);
  };

  /**
   * Ends a running settle at once, as when a finger lands on the gliding view, so the next swipe can
   * follow without waiting for the glide. A settle toward a neighbor still moves to it.
   */
  hurry = (): void => {
    if (this.phase.kind !== "settling") return;
    const { direction, token } = this.phase;
    this.clearSettleTimer();
    this.paint(restingOffset(direction, this.width), 0);
    if (direction) void this.commit(direction, token);
    else this.finish(token);
  };

  /** Drops the swipe at once, as when the view is destroyed. */
  destroy = (): void => {
    this.token += 1;
    this.clearSettleTimer();
    this.phase = { kind: "idle" };
    this.paint(0, 0);
  };

  /** Box of the live day area, which the neighbor periods slide into, or null when unmeasured. */
  liveDayArea(): DOMRect | null {
    for (const [element, role] of this.slides) {
      if (role === "live" && element.offsetWidth > 0) return element.getBoundingClientRect();
    }
    return null;
  }

  /** Width one period travels: the live day area, so the gutter is not part of the way. */
  private measureWidth(): number {
    for (const [element, role] of this.slides) {
      if (role === "live" && element.offsetWidth > 0) return element.offsetWidth;
    }
    return this.options.getViewportWidth();
  }

  private registerSlide(element: HTMLElement, role: CalendarSwipeSlideRole): () => void {
    this.slides.set(element, role);
    // Reads the phase without tracking it: an attachment that tracked it would rerun on every phase
    // change and repaint without the settle transition.
    untrack(() => this.paintSlide(element, role, 0));
    return () => {
      this.slides.delete(element);
      clearSlide(element);
    };
  }

  private settle(fromOffset: number, direction: CalendarSwipeDirection | null, velocityX: number): void {
    const token = ++this.token;
    const toOffset = restingOffset(direction, this.width);
    const duration = this.reducedMotion()
      ? 0
      : calendarSwipeSettleDuration({ fromOffset, toOffset, velocityX, viewportWidth: this.width });
    this.phase = {
      kind: "settling",
      direction,
      token,
      motion: { fromOffset, toOffset, duration, startedAt: performance.now() },
    };
    this.paint(toOffset, duration);
    this.clearSettleTimer();
    this.settleTimer = setTimeout(() => {
      this.settleTimer = null;
      if (token !== this.token) return;
      if (direction) void this.commit(direction, token);
      else this.finish(token);
    }, duration);
  }

  private async commit(direction: CalendarSwipeDirection, token: number): Promise<void> {
    this.phase = { kind: "committing", direction, token };
    try {
      await this.options.navigate(direction);
      await this.options.afterRender();
    } finally {
      this.finish(token);
    }
  }

  private finish(token: number): void {
    if (token !== this.token) return;
    this.phase = { kind: "idle" };
    this.paint(0, 0);
  }

  private paint(offset: number, duration: number): void {
    this.offset = offset;
    for (const [element, role] of this.slides) this.paintSlide(element, role, duration);
  }

  /**
   * Moves one slide to the current offset. Only the transform animates, so the compositor runs the
   * whole settle; a clip that moved with it would lag behind and blank part of the days for a frame.
   */
  private paintSlide(element: HTMLElement, role: CalendarSwipeSlideRole, duration: number): void {
    if (this.phase.kind === "idle") {
      clearSlide(element);
      return;
    }
    const shift = this.offset + roleShift(role, this.width);
    element.style.transition =
      duration > 0 ? `transform ${duration}ms ${SETTLE_EASING}` : "";
    element.style.willChange = "transform";
    element.style.transform = `translate3d(${shift}px, 0, 0)`;
  }

  private clearSettleTimer(): void {
    if (this.settleTimer === null) return;
    clearTimeout(this.settleTimer);
    this.settleTimer = null;
  }
}
