import {
  CALENDAR_ZOOM_PERCENT_LEVELS,
  calendarGridMinutesForHourHeight,
  calendarZoomHourHeightForPercent,
} from "$lib/calendar/zoom-levels";
import {
  CALENDAR_ZOOM_HOUR_HEIGHTS,
  minuteAtViewportPoint,
  scrollTopKeepingMinuteAt,
  type PinchScrollFrame,
} from "$lib/calendar/pinch-zoom";
import { getCalendarViewScope, type CalendarViewScope } from "$lib/calendar/view-scope";

const STORAGE_KEY = "ganbaru-calendar-zoom";
export const CALENDAR_ZOOM_FRAME_EVENT = "ganbaru-calendar-zoom-frame";
const ZOOM_LEVELS = CALENDAR_ZOOM_HOUR_HEIGHTS;
const DEFAULT_INDEX = CALENDAR_ZOOM_PERCENT_LEVELS.indexOf(100);
const ANIMATION_DURATION_MS = 150;
/** How long a released pinch takes to settle on its zoom level. */
const PINCH_SETTLE_MS = 220;

/** A point of the scroll view that keeps showing the same time while the zoom changes. */
export interface ZoomAnchor {
  /** Distance of the point below the top of the scroll view. */
  pointY: number;
  frame: PinchScrollFrame;
}

function findClosestIndex(height: number): number {
  let best = 0;
  let bestDistance = Math.abs(ZOOM_LEVELS[0] - height);
  for (let i = 1; i < ZOOM_LEVELS.length; i++) {
    const distance = Math.abs(ZOOM_LEVELS[i] - height);
    if (distance < bestDistance) {
      best = i;
      bestDistance = distance;
    }
  }
  return best;
}

function loadSaved(): number {
  if (typeof localStorage === "undefined") return ZOOM_LEVELS[DEFAULT_INDEX];
  const saved = localStorage.getItem(STORAGE_KEY);
  if (!saved) return ZOOM_LEVELS[DEFAULT_INDEX];
  const parsed = parseFloat(saved);
  if (Number.isNaN(parsed)) return ZOOM_LEVELS[DEFAULT_INDEX];
  return parsed;
}

function easeOutCubic(t: number): number {
  return 1 - Math.pow(1 - t, 3);
}

interface CalendarZoomOptions {
  /** Whether level changes are remembered for the next launch. */
  persists: boolean;
}

function createCalendarZoom({ persists }: CalendarZoomOptions) {
  let levelIndex = findClosestIndex(loadSaved());
  let hourHeight = $state(ZOOM_LEVELS[levelIndex]);

  let scrollRef: HTMLElement | null = null;
  let stickyHeaderHeight = 0;
  let zoomRaf = 0;
  let gestureActive = $state(false);
  let commitTimer = 0;

  // Animation state
  let animating = $state(false);
  let animStartTime = 0;
  let animDuration = ANIMATION_DURATION_MS;
  let animFromHeight = 0;
  let animToHeight = 0;
  /** The time kept under the anchor point while the animation runs. */
  let animMinute = 0;
  let animAnchor: ZoomAnchor | null = null;

  function animateTick() {
    const scrollContainer = scrollRef;
    const anchor = animAnchor;
    if (!scrollContainer || !anchor) {
      zoomRaf = 0;
      animating = false;
      return;
    }

    const elapsed = performance.now() - animStartTime;
    const t = Math.min(1, elapsed / animDuration);
    const eased = easeOutCubic(t);

    const currentHeight = animFromHeight + (animToHeight - animFromHeight) * eased;

    scrollContainer.style.setProperty("--hour-h", String(currentHeight));
    scrollContainer.scrollTop = scrollTopKeepingMinuteAt(animMinute, anchor.pointY, currentHeight, anchor.frame);
    scrollContainer.dispatchEvent(new CustomEvent(CALENDAR_ZOOM_FRAME_EVENT));

    if (t < 1) {
      zoomRaf = requestAnimationFrame(animateTick);
    } else {
      zoomRaf = 0;
      animating = false;
    }
  }

  /** The middle of the scroll view below the sticky header, which keeps its time for button and key zooms. */
  function centerAnchor(scrollContainer: HTMLElement): ZoomAnchor {
    const viewportHeight = scrollContainer.clientHeight;
    return {
      pointY: (viewportHeight - stickyHeaderHeight) / 2,
      frame: { hoursTop: 0, viewportHeight },
    };
  }

  function startOrRetargetAnimation(
    toHeight: number,
    anchor?: ZoomAnchor,
    duration: number = ANIMATION_DURATION_MS,
  ) {
    const scrollContainer = scrollRef;
    if (!scrollContainer) return;

    const keep = anchor ?? centerAnchor(scrollContainer);
    // Start from the rendered height, which may be mid-animation.
    const fromHeight = getRenderedHourHeight(scrollContainer);

    animMinute = minuteAtViewportPoint(scrollContainer.scrollTop, keep.pointY, fromHeight, keep.frame);
    animAnchor = keep;
    animFromHeight = fromHeight;
    animToHeight = toHeight;
    animDuration = duration;
    animStartTime = performance.now();
    animating = true;

    if (!zoomRaf) {
      zoomRaf = requestAnimationFrame(animateTick);
    }
  }

  function commitZoom() {
    commitTimer = 0;

    if (animating) {
      commitTimer = window.setTimeout(commitZoom, 30);
      return;
    }

    gestureActive = false;
    const scrollContainer = scrollRef;
    const finalHeight = ZOOM_LEVELS[levelIndex];

    // Snap to the exact level in case the last frame landed short of it.
    if (scrollContainer) {
      scrollContainer.style.setProperty("--hour-h", String(finalHeight));
      scrollContainer.dispatchEvent(new CustomEvent(CALENDAR_ZOOM_FRAME_EVENT));
    }

    hourHeight = finalHeight;

    // Notify components that update only after a zoom settles.
    if (scrollContainer) {
      scrollContainer.dispatchEvent(new CustomEvent("zoomcommit", { bubbles: true }));
    }
  }

  function persist(height: number) {
    if (persists) localStorage.setItem(STORAGE_KEY, String(height));
  }

  function getRenderedHourHeight(scrollContainer: HTMLElement): number {
    const currentHeightValue = scrollContainer.style.getPropertyValue("--hour-h");
    const currentHeight = currentHeightValue ? parseFloat(currentHeightValue) : Number.NaN;
    return Number.isFinite(currentHeight) && currentHeight > 0 ? currentHeight : hourHeight;
  }

  function setZoomIndex(targetIndex: number): void {
    if (targetIndex === levelIndex) return;

    levelIndex = targetIndex;
    const nextHeight = ZOOM_LEVELS[targetIndex];
    persist(nextHeight);

    if (scrollRef) {
      gestureActive = true;
      startOrRetargetAnimation(nextHeight);
      clearTimeout(commitTimer);
      commitTimer = window.setTimeout(commitZoom, ANIMATION_DURATION_MS + 50);
    } else {
      hourHeight = nextHeight;
    }
  }

  return {
    get hourHeight() {
      return hourHeight;
    },
    get gridMinutes() {
      return calendarGridMinutesForHourHeight(hourHeight);
    },
    get isAnimating() {
      return gestureActive || animating;
    },
    /** Register scroll container so buttons/keyboard can animate. */
    registerScrollContainer(container: HTMLElement, stickyHeight: number) {
      scrollRef = container;
      stickyHeaderHeight = stickyHeight;
    },
    reset() {
      const defaultHeight = ZOOM_LEVELS[DEFAULT_INDEX];
      if (zoomRaf) {
        cancelAnimationFrame(zoomRaf);
        zoomRaf = 0;
      }
      clearTimeout(commitTimer);
      commitTimer = 0;
      animating = false;
      levelIndex = DEFAULT_INDEX;
      persist(defaultHeight);

      if (scrollRef && getRenderedHourHeight(scrollRef) !== defaultHeight) {
        gestureActive = true;
        startOrRetargetAnimation(defaultHeight);
        commitTimer = window.setTimeout(commitZoom, ANIMATION_DURATION_MS + 50);
      } else {
        gestureActive = false;
        hourHeight = defaultHeight;
        if (scrollRef) {
          scrollRef.style.setProperty("--hour-h", String(defaultHeight));
          scrollRef.dispatchEvent(new CustomEvent(CALENDAR_ZOOM_FRAME_EVENT));
        }
      }
    },
    /** The registered scroll view whose hours zoom, if one is showing. */
    get scrollContainer(): HTMLElement | null {
      return scrollRef;
    },
    /**
     * Starts following a pinch: stops any zoom animation where it is and holds off the settled
     * height until {@link pinchEnd}.
     *
     * @returns The hour height on screen, or null when no scroll view is registered.
     */
    pinchStart(): number | null {
      const scrollContainer = scrollRef;
      if (!scrollContainer) return null;
      if (zoomRaf) {
        cancelAnimationFrame(zoomRaf);
        zoomRaf = 0;
      }
      clearTimeout(commitTimer);
      commitTimer = 0;
      animating = false;
      gestureActive = true;
      return getRenderedHourHeight(scrollContainer);
    },
    /** Shows `height` while pinching, with `minute` kept under the point `anchor` names. */
    pinchMove(height: number, minute: number, anchor: ZoomAnchor): void {
      const scrollContainer = scrollRef;
      if (!scrollContainer) return;
      scrollContainer.style.setProperty("--hour-h", String(height));
      scrollContainer.scrollTop = scrollTopKeepingMinuteAt(minute, anchor.pointY, height, anchor.frame);
      scrollContainer.dispatchEvent(new CustomEvent(CALENDAR_ZOOM_FRAME_EVENT));
    },
    /** Ends a pinch by gliding to the zoom level at `index`, keeping the time under `anchor` in place. */
    pinchEnd(index: number, anchor: ZoomAnchor): void {
      levelIndex = Math.max(0, Math.min(ZOOM_LEVELS.length - 1, index));
      const height = ZOOM_LEVELS[levelIndex];
      persist(height);
      if (!scrollRef) {
        gestureActive = false;
        hourHeight = height;
        return;
      }
      startOrRetargetAnimation(height, anchor, PINCH_SETTLE_MS);
      clearTimeout(commitTimer);
      commitTimer = window.setTimeout(commitZoom, PINCH_SETTLE_MS + 50);
    },
    get canZoomIn() {
      return hourHeight < ZOOM_LEVELS[ZOOM_LEVELS.length - 1];
    },
    get canZoomOut() {
      return hourHeight > ZOOM_LEVELS[0];
    },
    get isDefault() {
      return hourHeight === ZOOM_LEVELS[DEFAULT_INDEX];
    },
    /** Percent relative to the default hour height. Default row = 100%. */
    get zoomPercent() {
      return Math.round((hourHeight / ZOOM_LEVELS[DEFAULT_INDEX]) * 100);
    },
    setZoomPercent(percent: number) {
      setZoomIndex(findClosestIndex(calendarZoomHourHeightForPercent(percent)));
    },
    /** Zoom one level with smooth animation. */
    zoomStep(direction: 1 | -1) {
      const targetIndex = Math.max(
        0,
        Math.min(ZOOM_LEVELS.length - 1, levelIndex + direction),
      );
      setZoomIndex(targetIndex);
    },
  };
}

export type CalendarZoom = ReturnType<typeof createCalendarZoom>;

// The primary pane's zoom is the remembered one; a split's secondary pane and the Calendar modal start from it and
// zoom on their own.
const zooms: Record<CalendarViewScope, CalendarZoom> = {
  primary: createCalendarZoom({ persists: true }),
  secondary: createCalendarZoom({ persists: false }),
  overlay: createCalendarZoom({ persists: false }),
};

/** The primary Calendar zoom, the one outside a split view and the one remembered for the next launch. */
export function getCalendarZoom(): CalendarZoom {
  return zooms.primary;
}

/** The Calendar zoom of the calling view's split pane or modal. Call during component initialization. */
export function useCalendarZoom(): CalendarZoom {
  return zooms[getCalendarViewScope()];
}
