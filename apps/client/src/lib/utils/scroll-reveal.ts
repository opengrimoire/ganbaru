import { scrollFadeSizes, type ScrollFadeSizes } from "./scroll-edge-fade";
import { prefersReducedMotion } from "./smooth-swap";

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
  scroller.scrollTo({ top, behavior: instant || prefersReducedMotion() ? "auto" : "smooth" });
}
