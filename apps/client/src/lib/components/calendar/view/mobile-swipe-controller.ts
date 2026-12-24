/**
 * Horizontal touch swipe tracking for the mobile Calendar: follows one primary touch pointer, gives
 * up on vertical movement, reports the horizontal travel while the finger moves and its speed when it
 * lifts, and swallows the click that ends a horizontal swipe. A touch is either a swipe or a scroll:
 * once it is claimed as a swipe, the browser may no longer scroll it.
 */
import type { Attachment } from "svelte/attachments";
import { calendarSwipeAxis, type CalendarSwipeAxis } from "../mobile-gestures";

type SwipePointerEvent = Pick<
  PointerEvent,
  "pointerId" | "pointerType" | "isPrimary" | "button" | "clientX" | "clientY" | "preventDefault"
>;
type SwipeEndEvent = Pick<PointerEvent, "pointerId" | "type">;

interface SwipeSample {
  x: number;
  at: number;
}

interface CalendarMobileSwipeState {
  pointerId: number;
  startX: number;
  startY: number;
  lastX: number;
  lastY: number;
  axis: CalendarSwipeAxis;
  /** Recent horizontal positions, newest last, for the release speed. */
  samples: SwipeSample[];
}

/** How far back the release speed looks, so an earlier pause or reversal does not count. */
const VELOCITY_WINDOW_MS = 100;

export interface CalendarSwipeRelease {
  /** Finger travel from the press, positive to the right. */
  deltaX: number;
  /** Finger speed when it lifted, in pixels per millisecond, positive to the right. */
  velocityX: number;
}

export interface CalendarMobileSwipeControllerOptions {
  /** Whether a touch may start a swipe: the mobile layout with no panel or confirmation open. */
  canStart: () => boolean;
  /**
   * Whether a horizontal touch may be claimed as a swipe now. While it may not, as when the previous
   * swipe is still landing, the touch stays undecided and is claimed on a later move.
   */
  canClaim?: () => boolean;
  /** A touch that may become a swipe landed on the view. */
  onPress?: () => void;
  /** The touch has been claimed as a horizontal swipe. */
  onSwipeStart: () => void;
  /** The finger moved; `deltaX` is its travel from the press, positive to the right. */
  onSwipeMove: (deltaX: number) => void;
  /** The finger lifted after a horizontal swipe. */
  onSwipeRelease: (release: CalendarSwipeRelease) => void;
  /** The swipe was dropped, as when a touch edit or the browser takes over the touch. */
  onSwipeAbort: () => void;
  /** Receives the move, end, and cancel listeners while a swipe is tracked; defaults to `window`. */
  target?: Pick<Window, "addEventListener" | "removeEventListener">;
  now?: () => number;
}

/** Owns the swipe state and the window listeners that follow one touch. */
export class CalendarMobileSwipeController {
  private suppressClick = false;
  private state: CalendarMobileSwipeState | null = null;
  private readonly target: Pick<Window, "addEventListener" | "removeEventListener">;
  private readonly now: () => number;

  constructor(private readonly options: CalendarMobileSwipeControllerOptions) {
    this.target = options.target ?? window;
    this.now = options.now ?? (() => performance.now());
  }

  /** Whether the tracked touch has been claimed as a horizontal swipe. */
  get claimed(): boolean {
    return this.state?.axis === "horizontal";
  }

  /** Drops any tracked touch; a horizontal swipe in progress is aborted. */
  reset = (): void => {
    const swiping = this.state?.axis === "horizontal";
    this.clear();
    if (swiping) this.options.onSwipeAbort();
  };

  /** Swallows the next click, as after a touch edit on the grid ends. */
  suppressNextClick = (): void => {
    this.suppressClick = true;
  };

  handleStart = (event: SwipePointerEvent): void => {
    if (this.state || event.pointerType !== "touch" || !event.isPrimary || event.button !== 0
      || !this.options.canStart()) return;
    this.state = {
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      lastX: event.clientX,
      lastY: event.clientY,
      axis: null,
      samples: [{ x: event.clientX, at: this.now() }],
    };
    this.target.addEventListener("pointermove", this.handleMove);
    this.target.addEventListener("pointerup", this.handleEnd);
    this.target.addEventListener("pointercancel", this.handleEnd);
    this.options.onPress?.();
  };

  handleMove = (event: SwipePointerEvent): void => {
    const state = this.state;
    if (!state || event.pointerId !== state.pointerId) return;
    state.lastX = event.clientX;
    state.lastY = event.clientY;
    this.recordSample(state, event.clientX);
    const deltaX = event.clientX - state.startX;
    if (state.axis === null) {
      const axis = calendarSwipeAxis(deltaX, event.clientY - state.startY);
      if (axis === null) return;
      if (axis === "vertical") {
        this.clear();
        return;
      }
      if (this.options.canClaim && !this.options.canClaim()) return;
      state.axis = axis;
      this.options.onSwipeStart();
    }
    event.preventDefault();
    this.options.onSwipeMove(deltaX);
  };

  handleEnd = (event: SwipeEndEvent): void => {
    const state = this.state;
    if (!state || event.pointerId !== state.pointerId) return;
    this.clear();
    if (state.axis !== "horizontal") return;
    this.suppressClick = true;
    // A touch the browser took for itself was not released by the finger, so it turns no page.
    if (event.type === "pointercancel") {
      this.options.onSwipeAbort();
      return;
    }
    this.options.onSwipeRelease({ deltaX: state.lastX - state.startX, velocityX: this.velocity(state) });
  };

  /**
   * Keeps the browser from scrolling a touch that is a swipe. Movement that leans horizontal is held
   * back while the axis is undecided, so a slanted swipe is not taken as a scroll first; once the
   * touch is a swipe, no movement scrolls. A touch that turns out vertical scrolls as usual.
   */
  handleTouchMove = (event: Pick<TouchEvent, "cancelable" | "preventDefault">): void => {
    const state = this.state;
    if (!state || !event.cancelable) return;
    const leansHorizontal = Math.abs(state.lastX - state.startX) > Math.abs(state.lastY - state.startY);
    if (state.axis === "horizontal" || (state.axis === null && leansHorizontal)) event.preventDefault();
  };

  /** Attachment that lets the swipe hold back native scrolling on the element it follows touches in. */
  scrollGuard: Attachment<HTMLElement> = (element) => {
    element.addEventListener("touchmove", this.handleTouchMove, { passive: false });
    return () => element.removeEventListener("touchmove", this.handleTouchMove);
  };

  handleClick = (event: Pick<MouseEvent, "preventDefault" | "stopImmediatePropagation">): void => {
    if (!this.suppressClick) return;
    this.suppressClick = false;
    event.preventDefault();
    event.stopImmediatePropagation();
  };

  private recordSample(state: CalendarMobileSwipeState, x: number): void {
    const at = this.now();
    state.samples.push({ x, at });
    while (state.samples.length > 2 && at - state.samples[0].at > VELOCITY_WINDOW_MS) state.samples.shift();
  }

  private velocity(state: CalendarMobileSwipeState): number {
    const first = state.samples[0];
    const last = state.samples[state.samples.length - 1];
    // A finger that rested before lifting has no speed left, whatever its earlier motion.
    if (!first || !last || this.now() - last.at > VELOCITY_WINDOW_MS) return 0;
    const elapsed = last.at - first.at;
    return elapsed > 0 ? (last.x - first.x) / elapsed : 0;
  }

  private clear(): void {
    this.target.removeEventListener("pointermove", this.handleMove);
    this.target.removeEventListener("pointerup", this.handleEnd);
    this.target.removeEventListener("pointercancel", this.handleEnd);
    this.state = null;
  }
}
