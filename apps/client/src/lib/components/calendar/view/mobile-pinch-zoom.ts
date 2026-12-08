/**
 * Two-finger pinch zoom for the mobile Calendar: spreading the fingers vertically makes the hours
 * taller and bringing them together makes them shorter. The time between the fingers stays between
 * them, moving with them as they move, and lifting a finger glides to the nearest zoom level.
 */
import type { Attachment } from "svelte/attachments";
import {
  minuteAtViewportPoint,
  pinchHourHeight,
  pinchSettleLevelIndex,
  pinchSpan,
  type PinchScrollFrame,
} from "$lib/calendar/pinch-zoom";
import type { CalendarZoom } from "$lib/stores/calendar-zoom.svelte";

type PinchTouch = Pick<Touch, "identifier" | "clientY">;
type PinchTouchEvent = Pick<TouchEvent, "cancelable" | "preventDefault"> & {
  touches: ArrayLike<PinchTouch>;
};

interface GrowthSample {
  /** Natural logarithm of the hour height. */
  logHeight: number;
  at: number;
}

interface CalendarPinchState {
  firstId: number;
  secondId: number;
  scrollContainer: HTMLElement;
  /** Top of the scroll view on screen, measured when the pinch started. */
  viewTop: number;
  frame: PinchScrollFrame;
  startSpan: number;
  startHeight: number;
  /** Time of day held between the fingers. */
  minute: number;
  height: number;
  /** Midpoint of the fingers below the top of the scroll view. */
  pointY: number;
  /** Recent heights, newest last, for the release speed. */
  samples: GrowthSample[];
  /** Pending animation frame that paints the latest height, or 0. */
  frameRequest: number;
  /** Inline overflow of the scroll view before the pinch held its scrolling. */
  overflowY: string;
}

/** How far back the release speed looks, so an earlier pause or reversal does not count. */
const VELOCITY_WINDOW_MS = 100;

export interface CalendarPinchZoomOptions {
  /** Whether two fingers may start a pinch now, as when no swipe or touch edit owns the touch. */
  canStart: () => boolean;
  /** A pinch took the touch, so other gestures following it must let go. */
  onPinchStart: () => void;
  zoom: Pick<CalendarZoom, "scrollContainer" | "pinchStart" | "pinchMove" | "pinchEnd">;
  now?: () => number;
  requestFrame?: (callback: () => void) => number;
  cancelFrame?: (handle: number) => void;
}

/** Owns one pinch at a time and the scroll hold that keeps the browser from panning under it. */
export class CalendarPinchZoomController {
  private state: CalendarPinchState | null = null;
  /** Scroll view still held after the pinch ended, until the last finger lifts. */
  private heldAfterPinch: { scrollContainer: HTMLElement; overflowY: string } | null = null;
  private readonly now: () => number;
  private readonly requestFrame: (callback: () => void) => number;
  private readonly cancelFrame: (handle: number) => void;

  constructor(private readonly options: CalendarPinchZoomOptions) {
    this.now = options.now ?? (() => performance.now());
    this.requestFrame = options.requestFrame ?? ((callback) => requestAnimationFrame(callback));
    this.cancelFrame = options.cancelFrame ?? ((handle) => cancelAnimationFrame(handle));
  }

  /** Whether a pinch is following two fingers. */
  get pinching(): boolean {
    return this.state !== null;
  }

  handleTouchStart = (event: PinchTouchEvent): void => {
    if (this.state || event.touches.length !== 2 || !this.options.canStart()) return;
    const scrollContainer = this.options.zoom.scrollContainer;
    if (!scrollContainer?.isConnected) return;
    const height = this.options.zoom.pinchStart();
    if (height === null) return;

    const [first, second] = [event.touches[0], event.touches[1]];
    const viewTop = scrollContainer.getBoundingClientRect().top;
    const hours = scrollContainer.querySelector<HTMLElement>("[data-zoom-body]");
    const hoursTop = hours ? hours.getBoundingClientRect().top - viewTop + scrollContainer.scrollTop : 0;
    const frame: PinchScrollFrame = { hoursTop, viewportHeight: scrollContainer.clientHeight };
    const pointY = (first.clientY + second.clientY) / 2 - viewTop;

    this.releaseHeldScroll();
    this.state = {
      firstId: first.identifier,
      secondId: second.identifier,
      scrollContainer,
      viewTop,
      frame,
      startSpan: pinchSpan(first.clientY, second.clientY),
      startHeight: height,
      minute: minuteAtViewportPoint(scrollContainer.scrollTop, pointY, height, frame),
      height,
      pointY,
      samples: [{ logHeight: Math.log(height), at: this.now() }],
      frameRequest: 0,
      overflowY: scrollContainer.style.overflowY,
    };
    // Hiding the overflow stops a scroll the first finger already started; the zoom still sets scrollTop.
    scrollContainer.style.overflowY = "hidden";
    this.options.onPinchStart();
    if (event.cancelable) event.preventDefault();
  };

  handleTouchMove = (event: PinchTouchEvent): void => {
    const state = this.state;
    if (!state) {
      if (this.heldAfterPinch && event.cancelable) event.preventDefault();
      return;
    }
    if (event.cancelable) event.preventDefault();
    const pair = this.findPair(state, event.touches);
    if (!pair) return;
    const [first, second] = pair;
    state.height = pinchHourHeight(state.startHeight, state.startSpan, pinchSpan(first.clientY, second.clientY));
    state.pointY = (first.clientY + second.clientY) / 2 - state.viewTop;
    this.recordSample(state);
    if (!state.frameRequest) state.frameRequest = this.requestFrame(() => this.paint(state));
  };

  handleTouchEnd = (event: PinchTouchEvent): void => {
    const state = this.state;
    if (!state) {
      if (!this.heldAfterPinch) return;
      if (event.cancelable) event.preventDefault();
      if (event.touches.length === 0) this.releaseHeldScroll();
      return;
    }
    if (this.findPair(state, event.touches)) return;
    // Without a default, the lifted fingers would land as a tap on the grid or an event.
    if (event.cancelable) event.preventDefault();
    this.finish(state);
    this.heldAfterPinch = { scrollContainer: state.scrollContainer, overflowY: state.overflowY };
    if (event.touches.length === 0) this.releaseHeldScroll();
  };

  /** Ends a pinch in progress at the nearest zoom level, as when the view goes away. */
  reset = (): void => {
    const state = this.state;
    if (state) {
      this.finish(state);
      state.scrollContainer.style.overflowY = state.overflowY;
    }
    this.releaseHeldScroll();
  };

  /** Attachment that follows two-finger touches on the element; listeners stay non-passive to hold scrolling. */
  attach: Attachment<HTMLElement> = (element) => {
    const options = { capture: true, passive: false };
    element.addEventListener("touchstart", this.handleTouchStart, options);
    element.addEventListener("touchmove", this.handleTouchMove, options);
    element.addEventListener("touchend", this.handleTouchEnd, options);
    element.addEventListener("touchcancel", this.handleTouchEnd, options);
    return () => {
      element.removeEventListener("touchstart", this.handleTouchStart, options);
      element.removeEventListener("touchmove", this.handleTouchMove, options);
      element.removeEventListener("touchend", this.handleTouchEnd, options);
      element.removeEventListener("touchcancel", this.handleTouchEnd, options);
      this.reset();
    };
  };

  private paint(state: CalendarPinchState): void {
    state.frameRequest = 0;
    if (this.state !== state) return;
    this.options.zoom.pinchMove(state.height, state.minute, { pointY: state.pointY, frame: state.frame });
  }

  private finish(state: CalendarPinchState): void {
    if (state.frameRequest) this.cancelFrame(state.frameRequest);
    state.frameRequest = 0;
    this.state = null;
    const index = pinchSettleLevelIndex(state.height, this.growthPerMs(state));
    this.options.zoom.pinchEnd(index, { pointY: state.pointY, frame: state.frame });
  }

  private releaseHeldScroll(): void {
    const held = this.heldAfterPinch;
    if (!held) return;
    this.heldAfterPinch = null;
    held.scrollContainer.style.overflowY = held.overflowY;
  }

  private findPair(state: CalendarPinchState, touches: ArrayLike<PinchTouch>): [PinchTouch, PinchTouch] | null {
    let first: PinchTouch | null = null;
    let second: PinchTouch | null = null;
    for (let index = 0; index < touches.length; index++) {
      const touch = touches[index];
      if (touch.identifier === state.firstId) first = touch;
      else if (touch.identifier === state.secondId) second = touch;
    }
    return first && second ? [first, second] : null;
  }

  private recordSample(state: CalendarPinchState): void {
    const at = this.now();
    state.samples.push({ logHeight: Math.log(state.height), at });
    while (state.samples.length > 2 && at - state.samples[0].at > VELOCITY_WINDOW_MS) state.samples.shift();
  }

  private growthPerMs(state: CalendarPinchState): number {
    const first = state.samples[0];
    const last = state.samples[state.samples.length - 1];
    // Fingers that rested before lifting have no speed left, whatever their earlier motion.
    if (!first || !last || this.now() - last.at > VELOCITY_WINDOW_MS) return 0;
    const elapsed = last.at - first.at;
    return elapsed > 0 ? (last.logHeight - first.logHeight) / elapsed : 0;
  }
}
