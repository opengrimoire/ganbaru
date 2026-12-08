/**
 * Moves the mobile Calendar view with a horizontal swipe so the neighbor period slides in beside it,
 * then settles on the period that wins the release and swaps the live view to it without a jump.
 */
import type { Attachment } from "svelte/attachments";
import {
  calendarSwipeRelease,
  calendarSwipeSettleDuration,
  type CalendarSwipeDirection,
} from "../mobile-gestures";
import type { CalendarSwipeRelease } from "./mobile-swipe-controller";

/** Deceleration curve for the settle, so the view keeps the finger's motion and eases to rest. */
const SETTLE_EASING = "cubic-bezier(0.25, 0.6, 0.3, 1)";

export type CalendarSwipePagerPhase =
  | { kind: "idle" }
  | { kind: "dragging"; offset: number }
  | { kind: "settling"; direction: CalendarSwipeDirection | null; token: number }
  | { kind: "committing"; direction: CalendarSwipeDirection; token: number };

export interface CalendarSwipePagerOptions {
  /** Width of one period, read when the swipe starts and when it settles. */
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

export class CalendarSwipePager {
  phase = $state<CalendarSwipePagerPhase>({ kind: "idle" });
  private track: HTMLElement | null = null;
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

  /** Attaches the element that holds the live view and its neighbors. */
  readonly attachTrack: Attachment<HTMLElement> = (element) => {
    this.track = element;
    return () => {
      if (this.track === element) this.track = null;
    };
  };

  start = (): void => {
    if (this.phase.kind !== "idle") return;
    this.phase = { kind: "dragging", offset: 0 };
    this.paint(0, 0);
  };

  move = (deltaX: number): void => {
    if (this.phase.kind !== "dragging") return;
    const width = this.options.getViewportWidth();
    const offset = Math.max(-width, Math.min(width, deltaX));
    this.phase = { kind: "dragging", offset };
    this.paint(offset, 0);
  };

  release = (release: CalendarSwipeRelease): void => {
    if (this.phase.kind !== "dragging") return;
    const width = this.options.getViewportWidth();
    const direction = calendarSwipeRelease({ ...release, viewportWidth: width });
    this.settle(this.phase.offset, direction, release.velocityX, width);
  };

  abort = (): void => {
    if (this.phase.kind !== "dragging") return;
    this.settle(this.phase.offset, null, 0, this.options.getViewportWidth());
  };

  /** Drops the swipe at once, as when the view is destroyed. */
  destroy = (): void => {
    this.token += 1;
    this.clearSettleTimer();
    this.phase = { kind: "idle" };
    this.paint(0, 0);
  };

  private settle(
    fromOffset: number,
    direction: CalendarSwipeDirection | null,
    velocityX: number,
    width: number,
  ): void {
    const token = ++this.token;
    const toOffset = restingOffset(direction, width);
    const duration = this.reducedMotion()
      ? 0
      : calendarSwipeSettleDuration({ fromOffset, toOffset, velocityX, viewportWidth: width });
    this.phase = { kind: "settling", direction, token };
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
    const track = this.track;
    if (!track) return;
    track.style.transition = duration > 0 ? `transform ${duration}ms ${SETTLE_EASING}` : "";
    track.style.transform = offset === 0 && this.phase.kind === "idle" ? "" : `translate3d(${offset}px, 0, 0)`;
  }

  private clearSettleTimer(): void {
    if (this.settleTimer === null) return;
    clearTimeout(this.settleTimer);
    this.settleTimer = null;
  }
}
