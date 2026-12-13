import { cubicOut } from "svelte/easing";
import { scrollFadeSizes, type ScrollFadeSizes } from "./scroll-edge-fade";
import { prefersReducedMotion } from "./smooth-swap";

/** How long an animated reveal takes to arrive. */
const REVEAL_MS = 280;

/** What the person does to scroll a container themselves, which ends its animated reveal. */
const TAKEOVER_EVENTS = ["wheel", "touchstart", "pointerdown"] as const;

/** How to stop the animated reveal of each container that has one running. */
const runningReveals = new WeakMap<HTMLElement, () => void>();

/** A scroll container and the part of its content to reveal, in viewport pixels apart from the scroll metrics. */
export interface ScrollRevealMetrics {
  scrollTop: number;
  scrollHeight: number;
  clientHeight: number;
  /** The edges of the container's visible part, which a soft keyboard can make shorter than the container. */
  viewTop: number;
  viewBottom: number;
  top: number;
  bottom: number;
  /** The space each edge's fade takes from the visible part. */
  fades: ScrollFadeSizes;
}

/**
 * The scroll offset that shows everything from `top` to `bottom` clear of the edge fades with the least scrolling. When
 * it does not fit, its top stays visible.
 */
export function scrollRevealTop(metrics: ScrollRevealMetrics): number {
  const above = metrics.top - metrics.fades.top - metrics.viewTop;
  const below = metrics.bottom + metrics.fades.bottom - metrics.viewBottom;
  const delta = above < 0 ? above : Math.min(Math.max(0, below), above);
  const maxScrollTop = Math.max(0, metrics.scrollHeight - metrics.clientHeight);
  return Math.min(Math.max(0, metrics.scrollTop + delta), maxScrollTop);
}

/**
 * Scrolls `scroller` until it shows everything from the top of `first` to the bottom of `last`, see
 * {@link scrollRevealTop}. The scroll is animated unless `instant` is set or the person prefers less motion.
 *
 * @param visibleBottom Where the visible part of the window ends, above any soft keyboard.
 */
export function revealInScroller(
  scroller: HTMLElement,
  first: Element,
  last: Element,
  { visibleBottom, instant = false }: { visibleBottom: number; instant?: boolean },
): void {
  runningReveals.get(scroller)?.();
  const view = scroller.getBoundingClientRect();
  const top = scrollRevealTop({
    scrollTop: scroller.scrollTop,
    scrollHeight: scroller.scrollHeight,
    clientHeight: scroller.clientHeight,
    viewTop: view.top,
    viewBottom: Math.min(view.bottom, visibleBottom),
    top: first.getBoundingClientRect().top,
    bottom: last.getBoundingClientRect().bottom,
    fades: scrollFadeSizes(scroller, 0),
  });
  if (Math.abs(top - scroller.scrollTop) < 1) return;
  if (instant || prefersReducedMotion()) scroller.scrollTop = top;
  else animateScrollTop(scroller, top);
}

/**
 * Moves `scroller` to `top` frame by frame until it arrives or the person scrolls it. A native smooth scroll does not
 * serve here: WebKitGTK drops one that ends in content added in the same frame, past where the scroll range ended before.
 */
function animateScrollTop(scroller: HTMLElement, top: number): void {
  const from = scroller.scrollTop;
  let start: number | null = null;
  let frame = requestAnimationFrame(step);

  function step(now: number): void {
    start ??= now;
    const progress = Math.min(1, (now - start) / REVEAL_MS);
    scroller.scrollTop = from + (top - from) * cubicOut(progress);
    if (progress < 1) frame = requestAnimationFrame(step);
    else stop();
  }

  function stop(): void {
    cancelAnimationFrame(frame);
    for (const type of TAKEOVER_EVENTS) scroller.removeEventListener(type, stop);
    runningReveals.delete(scroller);
  }

  for (const type of TAKEOVER_EVENTS) scroller.addEventListener(type, stop, { passive: true });
  runningReveals.set(scroller, stop);
}
