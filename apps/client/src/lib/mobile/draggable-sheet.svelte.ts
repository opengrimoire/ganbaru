import { untrack } from "svelte";
import {
  bottomSheetDragHeight,
  bottomSheetHeights,
  bottomSheetReleaseVelocity,
  higherBottomSheetDetent,
  settleBottomSheet,
  BOTTOM_SHEET_EXIT_MAX_MS,
  type BottomSheetDetent,
  type BottomSheetHeights,
  type BottomSheetSample,
} from "$lib/mobile/bottom-sheet";
import { isTextEntryElement } from "$lib/mobile/keyboard";
import { TOUCH_SLOP_PX } from "$lib/utils/touch-hold";

/** Share of the sheet's area the peek shows when the content is taller than that. */
export const DRAGGABLE_SHEET_PEEK_RATIO = 0.6;
/** Release samples kept for velocity; older ones fall outside the velocity window anyway. */
const MAX_SAMPLES = 8;
/** Attribute that marks the element scrolling the sheet's content, so the sheet can size itself to that content. */
export const DRAGGABLE_SHEET_SCROLL_ATTRIBUTE = "data-sheet-scroll";

export interface DraggableSheetOptions {
  /** The sheet element, as tall as the area it can fill; the controller moves it down to show only part of it. */
  sheet: () => HTMLElement | undefined;
  /** Whether the sheet opens at its full height, as it does for a mouse that cannot drag it. */
  startFull: () => boolean;
  /**
   * Whether the full height is the whole area however short the content is, as for a panel that lists notes, instead
   * of fitting the content.
   */
  fillArea?: () => boolean;
  /** Share of the area the peek shows, {@link DRAGGABLE_SHEET_PEEK_RATIO} when left out. */
  peekRatio?: number;
  /** Downward release speed in pixels per millisecond at which a flick closes the sheet from any height. */
  closeFlingVelocity?: number;
  onClose: () => void;
}

interface SheetGesture {
  startX: number;
  startY: number;
  /** Rendered visible height when the touch began, which may sit partway through a settle. */
  startVisible: number;
  target: Element | null;
  claimed: "sheet" | "none" | null;
  samples: BottomSheetSample[];
}

interface SheetDrag {
  startVisible: number;
  deltaY: number;
}

/**
 * Return the detent heights of a sheet whose area is `area` tall and whose content needs `natural` pixels: the full
 * height fits the content within the area, and the peek shows `peekRatio` of the area at most.
 */
export function draggableSheetHeights(
  area: number,
  natural: number,
  peekRatio: number = DRAGGABLE_SHEET_PEEK_RATIO,
): BottomSheetHeights {
  const full = Math.min(Math.max(0, area), Math.max(0, natural));
  return bottomSheetHeights(full, 0, Math.min(full, area * peekRatio));
}

/** Return whether `element` scrolls on its own in the direction a finger moving `deltaY` would scroll it. */
function canScrollToward(element: HTMLElement, deltaY: number): boolean {
  const { overflowY } = getComputedStyle(element);
  if (overflowY !== "auto" && overflowY !== "scroll") return false;
  if (element.scrollHeight <= element.clientHeight + 1) return false;
  return deltaY > 0
    ? element.scrollTop > 0
    : element.scrollTop + element.clientHeight < element.scrollHeight - 1;
}

/** Return whether a nested scroller or slider between `target` and `boundary` should keep a vertical drag. */
function nestedControlKeepsDrag(target: Element | null, boundary: HTMLElement, deltaY: number): boolean {
  for (let current = target; current && current !== boundary; current = current.parentElement) {
    if (current instanceof HTMLInputElement && current.type === "range") return true;
    if (current instanceof HTMLElement && canScrollToward(current, deltaY)) return true;
  }
  return false;
}

/**
 * Moves a modal bottom sheet between a peek and its full height: it slides in from the bottom, follows vertical drags
 * on its grabber and content, settles at the detent the release carries it nearest to, and closes when released well
 * below the peek. Focusing a text field raises it to full height so the field stays above the keyboard.
 */
export class DraggableSheetController {
  detent = $state<BottomSheetDetent>("peek");
  entered = $state(false);
  private drag = $state<SheetDrag | null>(null);
  private area = $state(0);
  private natural = $state(0);
  private gesture: SheetGesture | null = null;
  /** Downward speed of the release that closed the sheet, in pixels per millisecond; 0 for any other close. */
  closeSpeed = 0;

  heights: BottomSheetHeights = $derived.by(() =>
    draggableSheetHeights(this.area, this.natural, this.options.peekRatio),
  );

  constructor(private readonly options: DraggableSheetOptions) {
    if (options.startFull()) this.detent = "full";

    $effect(() => {
      const sheet = options.sheet();
      if (!sheet) return;
      const measure = () => this.measure(sheet);
      const observer = new ResizeObserver(measure);
      const observe = () => {
        observer.disconnect();
        observer.observe(sheet);
        const scroll = sheet.querySelector(`[${DRAGGABLE_SHEET_SCROLL_ATTRIBUTE}]`);
        if (scroll) {
          observer.observe(scroll);
          for (const child of scroll.children) observer.observe(child);
        }
        measure();
      };
      const mutations = new MutationObserver(observe);
      mutations.observe(sheet, { childList: true, subtree: true });
      untrack(observe);
      return () => {
        observer.disconnect();
        mutations.disconnect();
      };
    });

    $effect(() => {
      if (this.entered || this.area <= 0) return;
      let second = 0;
      const first = requestAnimationFrame(() => {
        second = requestAnimationFrame(() => {
          this.entered = true;
        });
      });
      return () => {
        cancelAnimationFrame(first);
        cancelAnimationFrame(second);
      };
    });

    $effect(() => {
      const sheet = options.sheet();
      if (!sheet) return;
      const start = (event: TouchEvent) => this.handleTouchStart(event);
      const move = (event: TouchEvent) => this.handleTouchMove(event, sheet);
      const end = () => this.handleTouchEnd();
      const focus = (event: FocusEvent) => {
        if (event.target instanceof Element && isTextEntryElement(event.target)) this.raise("full");
      };
      sheet.addEventListener("touchstart", start, { passive: true });
      sheet.addEventListener("touchmove", move, { passive: false });
      sheet.addEventListener("touchend", end);
      sheet.addEventListener("touchcancel", end);
      sheet.addEventListener("focusin", focus);
      return () => {
        sheet.removeEventListener("touchstart", start);
        sheet.removeEventListener("touchmove", move);
        sheet.removeEventListener("touchend", end);
        sheet.removeEventListener("touchcancel", end);
        sheet.removeEventListener("focusin", focus);
      };
    });
  }

  /** Visible height of the sheet right now, in CSS pixels. */
  get visibleHeight(): number {
    const drag = this.drag;
    if (drag) return bottomSheetDragHeight(drag.startVisible, drag.deltaY, this.heights);
    if (!this.entered) return 0;
    return this.heights[this.detent];
  }

  /** Whether position changes animate: not while a finger moves the sheet or before it slides in. */
  get animated(): boolean {
    return this.entered && this.drag === null;
  }

  /** Downward offset that hides the part of the sheet below its visible height, as CSS; all of it until measured. */
  get offset(): string {
    return this.area > 0 ? `${Math.max(0, this.area - this.visibleHeight)}px` : "100%";
  }

  /**
   * Height of the sheet hidden below the screen edge while it rests, in CSS pixels, so content pinned to its bottom
   * can sit above that edge. It keeps the resting value during a drag, so the content does not move under the finger.
   */
  get restingHiddenHeight(): number {
    if (!this.entered || this.area <= 0) return 0;
    return Math.max(0, this.area - this.heights[this.detent]);
  }

  /** Open the sheet at least as far as `detent`. */
  raise(detent: BottomSheetDetent): void {
    this.detent = higherBottomSheetDetent(this.detent, detent);
  }

  private measure(sheet: HTMLElement): void {
    this.area = sheet.clientHeight;
    const scroll = sheet.querySelector<HTMLElement>(`[${DRAGGABLE_SHEET_SCROLL_ATTRIBUTE}]`);
    this.natural = scroll && !this.options.fillArea?.()
      ? sheet.clientHeight - scroll.clientHeight + scroll.scrollHeight
      : sheet.clientHeight;
  }

  /**
   * Return whether a vertical drag from `target` moves the sheet: below full height it always does, apart from nested
   * scrollers and sliders, and at full height only a pull down from the top of the content does.
   */
  private claimsVerticalDrag(target: Element | null, deltaY: number, sheet: HTMLElement): boolean {
    const scroll = sheet.querySelector<HTMLElement>(`[${DRAGGABLE_SHEET_SCROLL_ATTRIBUTE}]`);
    if (nestedControlKeepsDrag(target, scroll && scroll.contains(target) ? scroll : sheet, deltaY)) return false;
    if (this.detent !== "full") return true;
    return deltaY > 0 && (scroll?.scrollTop ?? 0) <= 0;
  }

  private handleTouchStart(event: TouchEvent): void {
    const touch = event.touches[0];
    if (event.touches.length !== 1 || !touch) {
      this.gesture = null;
      this.drag = null;
      return;
    }
    this.gesture = {
      startX: touch.clientX,
      startY: touch.clientY,
      startVisible: this.renderedVisibleHeight(),
      target: event.target instanceof Element ? event.target : null,
      claimed: null,
      samples: [{ y: touch.clientY, time: event.timeStamp }],
    };
  }

  private handleTouchMove(event: TouchEvent, sheet: HTMLElement): void {
    const gesture = this.gesture;
    const touch = event.touches[0];
    if (!gesture || gesture.claimed === "none" || !touch) return;
    // A touch that another control already handles, such as a held card being reordered, never moves the sheet.
    if (gesture.claimed === null && event.defaultPrevented) {
      gesture.claimed = "none";
      return;
    }
    const deltaX = touch.clientX - gesture.startX;
    const deltaY = touch.clientY - gesture.startY;
    if (gesture.claimed === null) {
      if (Math.hypot(deltaX, deltaY) <= TOUCH_SLOP_PX) return;
      gesture.claimed = Math.abs(deltaY) > Math.abs(deltaX) && this.claimsVerticalDrag(gesture.target, deltaY, sheet)
        ? "sheet"
        : "none";
      if (gesture.claimed === "none") return;
      if (document.activeElement instanceof HTMLElement && isTextEntryElement(document.activeElement)) {
        document.activeElement.blur();
      }
    }
    if (event.cancelable) event.preventDefault();
    gesture.samples.push({ y: touch.clientY, time: event.timeStamp });
    if (gesture.samples.length > MAX_SAMPLES) gesture.samples.shift();
    this.drag = { startVisible: gesture.startVisible, deltaY };
  }

  /** Visible height on screen, read from the transform so a settle that is under way counts where it is. */
  private renderedVisibleHeight(): number {
    const sheet = this.options.sheet();
    if (!sheet || !this.entered) return this.visibleHeight;
    const offset = new DOMMatrixReadOnly(getComputedStyle(sheet).transform).m42;
    return Math.max(0, this.area - offset);
  }

  private handleTouchEnd(): void {
    const gesture = this.gesture;
    const drag = this.drag;
    this.gesture = null;
    if (!gesture || gesture.claimed !== "sheet" || !drag) return;
    const released = bottomSheetDragHeight(drag.startVisible, drag.deltaY, this.heights);
    const velocity = bottomSheetReleaseVelocity(gesture.samples);
    const result = settleBottomSheet(released, velocity, this.heights, "close", this.options.closeFlingVelocity);
    if (result === "close") {
      // The sheet stays where the finger left it, instead of settling back toward a detent, so its exit starts there.
      this.closeSpeed = Math.max(0, -velocity);
      this.options.onClose();
      window.setTimeout(() => {
        if (this.drag === drag) this.drag = null;
      }, BOTTOM_SHEET_EXIT_MAX_MS * 2);
      return;
    }
    this.drag = null;
    if (result === "collapse") return;
    this.detent = result;
    // A sheet settling below full shows its content from the top again.
    if (result !== "full") {
      this.options.sheet()?.querySelector(`[${DRAGGABLE_SHEET_SCROLL_ATTRIBUTE}]`)?.scrollTo({ top: 0, behavior: "smooth" });
    }
  }
}
