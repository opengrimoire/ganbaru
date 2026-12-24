import { getContext, setContext } from "svelte";
import { isTextEntryElement } from "$lib/mobile/keyboard";
import {
  SIDE_DRAWER_PAGE_SHADE,
  SIDE_DRAWER_SETTLE_EASING,
  SIDE_DRAWER_SETTLE_MS,
  SIDE_DRAWER_TRAVEL_EASING,
  SIDE_DRAWER_TRAVEL_MS,
  settleSideDrawer,
  sideDrawerClaimsDrag,
  sideDrawerClosedDragSide,
  sideDrawerDirection,
  sideDrawerDragOffset,
  sideDrawerProgress,
  sideDrawerReleaseVelocity,
  themedSideDrawerPageShadeColor,
  type SideDrawerRest,
  type SideDrawerSample,
  type SideDrawerSide,
} from "$lib/mobile/side-drawer";
import { prefersReducedMotion } from "$lib/utils/smooth-swap";
import { TOUCH_LONG_PRESS_MS, TOUCH_SLOP_PX, touchHoldActive } from "$lib/utils/touch-hold";

/** The elements of one drawer that move as it opens. */
export interface SideDrawerElements {
  /** The layer over the page column that holds the rest, hidden while the drawer rests closed. */
  layer: HTMLElement;
  /**
   * The shade over the pushed page and behind the drawer's content, which also closes the drawer when tapped. One layer
   * colors both, so their backgrounds cannot differ, even by the rounding of two separate blends.
   */
  shade: HTMLElement;
  /** The drawer's content, which sits beside the page past the screen edge and moves in with it. */
  panel: HTMLElement;
}

/** One drawer the phone shell can reveal, registered by the component that renders it. */
export interface SideDrawerHandle {
  readonly side: SideDrawerSide;
  /** Whether a swipe on the page may open the drawer; its owner always may, and a swipe on the open drawer closes it. */
  readonly swipeOpens: boolean;
  /** Whether the drawer may open now; a drawer for a view that is hidden or covered says no. */
  enabled(): boolean;
  /** Whether the drawer's owner holds it open. */
  isOpen(): boolean;
  /** Asks the owner to hold the drawer open, after a swipe opened it. */
  onOpen(): void;
  /** Asks the owner to close the drawer. */
  onClose(): void;
  /** The drawer's elements, or null until they are on the page. */
  elements(): SideDrawerElements | null;
}

/** How the drawers move: all closed, one open, one under a finger, or one easing toward a rest. */
type DrawerMotion =
  | { kind: "closed" }
  | { kind: "open"; handle: SideDrawerHandle }
  | {
    kind: "dragging";
    handle: SideDrawerHandle;
    originX: number;
    startReveal: number;
    reveal: number;
    samples: SideDrawerSample[];
  }
  | { kind: "settling"; handle: SideDrawerHandle; target: SideDrawerRest; timer: ReturnType<typeof setTimeout> | null };

/** A touch that has not yet moved far enough to tell whether it is a drawer drag. */
interface PendingTouch {
  startX: number;
  startY: number;
  startTime: number;
  target: Element | null;
  root: HTMLElement;
  /** The drawer whose layer took the touch, or null for a touch on the page. */
  handle: SideDrawerHandle | null;
}

/** How long a drawer takes to ease into a rest, and along which curve. */
interface SideDrawerEase {
  duration: number;
  easing: string;
}

/** Carries on from the finger's speed after a release. */
const RELEASE_EASE: SideDrawerEase = { duration: SIDE_DRAWER_SETTLE_MS, easing: SIDE_DRAWER_SETTLE_EASING };
/** Moves a drawer its owner opened or closed, which no finger has set in motion. */
const TRAVEL_EASE: SideDrawerEase = { duration: SIDE_DRAWER_TRAVEL_MS, easing: SIDE_DRAWER_TRAVEL_EASING };

/** Release samples kept for velocity; older ones fall outside the velocity window anyway. */
const MAX_SAMPLES = 8;
/** Elements under a touch that keep horizontal drags: text entry, and overlays and pages that cover the view. */
const INNER_CONTROL_SELECTOR =
  'input, textarea, select, [role="dialog"], [aria-modal="true"], .surface-floating, .surface-dialog, [data-mobile-search-page]';
/** How long after a horizontal scroll a swipe over the same scroller still belongs to it, so swiping back to its edge opens no drawer. */
const SCROLL_REST_MS = 400;
const SIDE_DRAWERS_KEY = Symbol("side-drawers");

/** Return whether `element` scrolls on its own in the direction a finger moving `deltaX` would scroll it. */
function scrollsHorizontallyToward(element: Element, deltaX: number): boolean {
  if (!(element instanceof HTMLElement)) return false;
  if (element.scrollWidth <= element.clientWidth + 1) return false;
  const { overflowX } = getComputedStyle(element);
  if (overflowX !== "auto" && overflowX !== "scroll") return false;
  return deltaX > 0 ? element.scrollLeft > 0 : element.scrollLeft + element.clientWidth < element.scrollWidth - 1;
}

/** Return whether `element` handles horizontal touch movement itself instead of letting the page pan. */
function ownsHorizontalTouch(element: Element): boolean {
  const { touchAction } = getComputedStyle(element);
  return touchAction !== "" && touchAction !== "auto" && touchAction !== "manipulation" && !touchAction.includes("pan-x");
}

/**
 * The phone shell's side drawers: the view's sidebar at the start edge and the tabs at the end edge. Both share one
 * page column, which this controller alone moves together with the drawer beside it, so at most one drawer shows at a time and a drag never crosses
 * from one into the other. Positions are written straight to the elements, so a drag never re-renders the views. At
 * rest the drawer and a closed page carry no transform, so fixed menus inside them position against the screen.
 */
export class SideDrawers {
  /** The drawer on screen, open or moving, or null while every drawer rests closed. */
  shown = $state.raw<SideDrawerHandle | null>(null);
  #motion: DrawerMotion = { kind: "closed" };
  #pending: PendingTouch | null = null;
  #page: HTMLElement | null = null;
  readonly #handles = new Set<SideDrawerHandle>();
  /** The last horizontal position of each scroller in the page, and when it got there. */
  readonly #scrolls = new WeakMap<Element, { left: number; movedAt: number }>();

  /** Make `page`, the top bar and view column, the element the drawers push aside, and listen there for swipes. */
  attachPage(page: HTMLElement): () => void {
    this.#page = page;
    const stopListening = this.#listen(page, null);
    const onScroll = (event: Event) => this.#noteScroll(event);
    page.addEventListener("scroll", onScroll, { capture: true, passive: true });
    return () => {
      stopListening();
      page.removeEventListener("scroll", onScroll, { capture: true });
      if (this.#page === page) this.#page = null;
      page.style.transform = "";
      page.style.transition = "";
      page.style.willChange = "";
    };
  }

  /** Register a drawer whose layer is `layer`, so swipes on it close it and the page can reveal it. */
  register(handle: SideDrawerHandle, layer: HTMLElement): () => void {
    this.#handles.add(handle);
    const stopListening = this.#listen(layer, handle);
    return () => {
      stopListening();
      this.#handles.delete(handle);
      if (this.#motion.kind !== "closed" && this.#motion.handle === handle) {
        this.#setMotion({ kind: "closed" });
        if (this.#page) {
          this.#page.style.transform = "";
          this.#page.style.transition = "";
          this.#page.style.willChange = "";
        }
      }
    };
  }

  /** Move a drawer toward the rest its owner holds it at, closing any other drawer at once. */
  sync(handle: SideDrawerHandle): void {
    const motion = this.#motion;
    if (motion.kind === "dragging") return;
    if (handle.isOpen()) {
      if (motion.kind !== "closed" && motion.handle !== handle) {
        const other = motion.handle;
        this.#finish(other, "closed");
        if (other.isOpen()) other.onClose();
      }
      this.#settleTo(handle, "open");
    } else if (motion.kind !== "closed" && motion.handle === handle) {
      this.#settleTo(handle, "closed");
    }
  }

  /** Close a drawer that can no longer show, at once, such as one whose view was left. */
  release(handle: SideDrawerHandle): void {
    if (this.#motion.kind !== "closed" && this.#motion.handle === handle) this.#finish(handle, "closed");
    if (handle.isOpen()) handle.onClose();
  }

  #setMotion(next: DrawerMotion): void {
    if (this.#motion.kind === "settling" && this.#motion.timer !== null) clearTimeout(this.#motion.timer);
    if (this.#motion.kind === "closed" && next.kind !== "closed") {
      const shade = next.handle.elements()?.shade;
      if (shade) shade.style.backgroundColor = themedSideDrawerPageShadeColor();
    }
    this.#motion = next;
    this.shown = next.kind === "closed" ? null : next.handle;
  }

  #width(handle: SideDrawerHandle): number {
    return handle.elements()?.panel.offsetWidth ?? 0;
  }

  /** How far the page sits pushed aside toward revealing `handle` right now, including partway through a settle. */
  #measuredReveal(handle: SideDrawerHandle): number {
    const layer = handle.elements()?.layer;
    if (!this.#page || !layer) return 0;
    const offset = this.#page.getBoundingClientRect().left - layer.getBoundingClientRect().left;
    return Math.min(Math.max(offset * sideDrawerDirection(handle.side), 0), this.#width(handle));
  }

  #paint(handle: SideDrawerHandle, reveal: number, mode: "drag" | "rest" | SideDrawerEase): void {
    const elements = handle.elements();
    const page = this.#page;
    const width = this.#width(handle);
    const direction = sideDrawerDirection(handle.side);
    const progress = sideDrawerProgress(reveal, width);
    const transition = typeof mode === "object"
      ? `transform ${mode.duration}ms ${mode.easing}, opacity ${mode.duration}ms ${mode.easing}`
      : "none";
    const resting = mode === "rest";
    for (const element of [page, elements?.shade, elements?.panel]) {
      if (element) element.style.transition = transition;
    }
    if (page) {
      page.style.transform = resting && reveal === 0 ? "" : `translate3d(${direction * reveal}px, 0, 0)`;
      page.style.willChange = mode === "drag" ? "transform" : "";
    }
    if (!elements) return;
    elements.shade.style.opacity = String(SIDE_DRAWER_PAGE_SHADE * progress);
    elements.panel.style.transform = resting ? "" : `translate3d(${direction * (reveal - width)}px, 0, 0)`;
  }

  #finish(handle: SideDrawerHandle, rest: SideDrawerRest): void {
    this.#setMotion(rest === "open" ? { kind: "open", handle } : { kind: "closed" });
    this.#paint(handle, rest === "open" ? this.#width(handle) : 0, "rest");
  }

  /** Ease `handle` to `target` from `from`, the reveal a finger released it at, or otherwise from where it is on screen. */
  #settleTo(handle: SideDrawerHandle, target: SideDrawerRest, from?: number): void {
    const ease = from === undefined ? TRAVEL_EASE : RELEASE_EASE;
    const motion = this.#motion;
    if (from === undefined) {
      if (target === "closed" && motion.kind === "closed") return;
      if (motion.kind !== "closed" && motion.handle === handle) {
        if (motion.kind === "open" && target === "open") return;
        if (motion.kind === "settling" && motion.target === target) return;
      }
      from = motion.kind === "closed" ? 0 : motion.kind === "open" ? this.#width(handle) : this.#measuredReveal(handle);
    }
    const width = this.#width(handle);
    const to = target === "open" ? width : 0;
    if (prefersReducedMotion() || from === to) {
      this.#finish(handle, target);
      return;
    }
    const settling: DrawerMotion & { kind: "settling" } = { kind: "settling", handle, target, timer: null };
    this.#setMotion(settling);
    this.#paint(handle, from, "drag");
    // Commit the start position before the transition so the browser eases from it.
    void handle.elements()?.panel.offsetWidth;
    this.#paint(handle, to, ease);
    settling.timer = setTimeout(() => {
      if (this.#motion === settling) this.#finish(handle, target);
    }, ease.duration);
  }

  /** Remember when a scroller in the page last moved horizontally; vertical scrolling leaves it alone. */
  #noteScroll(event: Event): void {
    const scroller = event.target;
    if (!(scroller instanceof Element)) return;
    const left = scroller.scrollLeft;
    if (left === (this.#scrolls.get(scroller)?.left ?? 0)) return;
    this.#scrolls.set(scroller, { left, movedAt: event.timeStamp });
  }

  /** The drawer at `side` that a swipe may open now, if any. */
  #swipeableHandle(side: SideDrawerSide): SideDrawerHandle | null {
    for (const handle of this.#handles) {
      if (handle.side === side && handle.swipeOpens && handle.elements() && handle.enabled()) return handle;
    }
    return null;
  }

  /**
   * Return whether something under the touch keeps a horizontal drag for itself: text entry, an overlay the view opened
   * over itself, a drag handle such as a column resize grip, a horizontal scroller with room to scroll or
   * only just at rest, or a selection.
   */
  #innerControlKeepsDrag(touch: PendingTouch, deltaX: number, handle: SideDrawerHandle): boolean {
    const panel = handle.elements()?.panel ?? null;
    for (let current = touch.target; current && current !== touch.root && current !== panel; current = current.parentElement) {
      if (current.matches(INNER_CONTROL_SELECTOR)) return true;
      if (ownsHorizontalTouch(current) || scrollsHorizontallyToward(current, deltaX)) return true;
      const scroll = this.#scrolls.get(current);
      if (scroll && touch.startTime - scroll.movedAt < SCROLL_REST_MS) return true;
    }
    const selection = document.getSelection();
    return Boolean(selection && !selection.isCollapsed && selection.anchorNode && touch.root.contains(selection.anchorNode));
  }

  #touchStart(event: TouchEvent, root: HTMLElement, handle: SideDrawerHandle | null): void {
    const touch = event.touches[0];
    const motion = this.#motion;
    const takes = handle === null ? motion.kind === "closed" : motion.kind !== "closed" && motion.handle === handle;
    if (!takes || event.touches.length !== 1 || !touch || motion.kind === "dragging") {
      this.#pending = null;
      return;
    }
    this.#pending = {
      startX: touch.clientX,
      startY: touch.clientY,
      startTime: event.timeStamp,
      target: event.target instanceof Element ? event.target : null,
      root,
      handle,
    };
  }

  /** Start a drag once a pending touch shows it is one, or leave the touch to the view. */
  #claim(event: TouchEvent, touch: Touch): void {
    const start = this.#pending;
    if (!start) return;
    const deltaX = touch.clientX - start.startX;
    const deltaY = touch.clientY - start.startY;
    if (Math.hypot(deltaX, deltaY) <= TOUCH_SLOP_PX) return;
    this.#pending = null;
    if (event.defaultPrevented || touchHoldActive() || event.timeStamp - start.startTime >= TOUCH_LONG_PRESS_MS) return;
    const motion = this.#motion;
    let handle: SideDrawerHandle | null;
    let startReveal: number;
    if (start.handle === null) {
      const side = motion.kind === "closed" ? sideDrawerClosedDragSide(deltaX, deltaY) : null;
      handle = side ? this.#swipeableHandle(side) : null;
      startReveal = 0;
    } else {
      handle = motion.kind !== "closed" && motion.handle === start.handle ? start.handle : null;
      const rest: SideDrawerRest = motion.kind === "settling" ? motion.target : "open";
      if (handle && !sideDrawerClaimsDrag(sideDrawerDirection(handle.side) * deltaX, deltaY, rest)) handle = null;
      // The drag starts from the drawer's position on screen, so it never snaps out of a settle still under way.
      startReveal = handle ? (motion.kind === "open" ? this.#width(handle) : this.#measuredReveal(handle)) : 0;
    }
    if (!handle || this.#innerControlKeepsDrag(start, deltaX, handle)) return;
    // The drag starts where the finger is now, so the page does not jump by the slop.
    this.#setMotion({ kind: "dragging", handle, originX: touch.clientX, startReveal, reveal: startReveal, samples: [] });
    if (document.activeElement instanceof HTMLElement && isTextEntryElement(document.activeElement)) {
      document.activeElement.blur();
    }
  }

  #touchMove(event: TouchEvent): void {
    const touch = event.touches[0];
    if (!touch || event.touches.length !== 1) return;
    if (this.#motion.kind !== "dragging") this.#claim(event, touch);
    const motion = this.#motion;
    if (motion.kind !== "dragging") return;
    if (event.cancelable) event.preventDefault();
    const direction = sideDrawerDirection(motion.handle.side);
    motion.samples.push({ x: direction * touch.clientX, time: event.timeStamp });
    if (motion.samples.length > MAX_SAMPLES) motion.samples.shift();
    motion.reveal = sideDrawerDragOffset(
      motion.startReveal,
      direction * (touch.clientX - motion.originX),
      this.#width(motion.handle),
    );
    this.#paint(motion.handle, motion.reveal, "drag");
  }

  #touchEnd(): void {
    this.#pending = null;
    const motion = this.#motion;
    if (motion.kind !== "dragging") return;
    const { handle, reveal } = motion;
    const target = settleSideDrawer(reveal, sideDrawerReleaseVelocity(motion.samples), this.#width(handle));
    // The settle starts before the owner hears about it, so the sync that follows finds it under way.
    this.#settleTo(handle, target, reveal);
    if (target === "open" && !handle.isOpen()) handle.onOpen();
    else if (target === "closed" && handle.isOpen()) handle.onClose();
  }

  #listen(element: HTMLElement, handle: SideDrawerHandle | null): () => void {
    const start = (event: TouchEvent) => this.#touchStart(event, element, handle);
    const move = (event: TouchEvent) => this.#touchMove(event);
    const end = () => this.#touchEnd();
    element.addEventListener("touchstart", start, { passive: true });
    element.addEventListener("touchmove", move, { passive: false });
    element.addEventListener("touchend", end);
    element.addEventListener("touchcancel", end);
    return () => {
      element.removeEventListener("touchstart", start);
      element.removeEventListener("touchmove", move);
      element.removeEventListener("touchend", end);
      element.removeEventListener("touchcancel", end);
    };
  }
}

/** Create the phone shell's side drawers for the views below. Call during component initialization. */
export function provideSideDrawers(): SideDrawers {
  const drawers = new SideDrawers();
  setContext(SIDE_DRAWERS_KEY, drawers);
  return drawers;
}

/**
 * Return the phone shell's side drawers. Outside the shell a drawer gets its own controller with no page, so it opens
 * and closes from its button and takes no swipes. Call during component initialization.
 */
export function getSideDrawers(): SideDrawers {
  return getContext<SideDrawers | undefined>(SIDE_DRAWERS_KEY) ?? new SideDrawers();
}
