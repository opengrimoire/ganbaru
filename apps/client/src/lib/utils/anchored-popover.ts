import { safeViewportRect } from "./keep-in-viewport";
import { pickSelectPopoverGeometry, type PopoverSide, type SelectPopoverHorizontalAlign } from "./select-popover-position";

/** Options for {@link anchoredPopover}. */
export interface AnchoredPopoverOptions {
  /** The control the popover opens from; it stays inside for dismissal. */
  anchor: HTMLElement | undefined;
  /** Other elements that count as inside, such as a nested panel opened from this one. */
  inside?: readonly (HTMLElement | undefined)[];
  /** Called on a pointer press outside the popover, its anchor, and `inside`. */
  onOutside: () => void;
  horizontalAlign?: SelectPopoverHorizontalAlign;
  /** The side of the anchor tried first, below by default. */
  preferredSide?: PopoverSide;
}

/**
 * Keep a fixed popover beside its anchor, on its preferred side or the other one when there is more room, while the page scrolls,
 * the viewport resizes, or its content or anchor changes size; and report pointer presses outside it.
 *
 * Pair it with `use:portal` and `position: fixed`. The popover stays hidden until it is first placed.
 */
export function anchoredPopover(node: HTMLElement, options: AnchoredPopoverOptions) {
  let current = options;
  node.style.visibility = "hidden";

  function place(): void {
    const anchor = current.anchor;
    if (!anchor?.isConnected) return;
    // Measure the natural width, not the cap from the previous placement, so a moved anchor can widen it again.
    node.style.maxWidth = "";
    const geometry = pickSelectPopoverGeometry({
      triggerRect: anchor.getBoundingClientRect(),
      boundaryRect: safeViewportRect(),
      contentHeight: node.scrollHeight,
      contentWidth: node.getBoundingClientRect().width,
      horizontalAlign: current.horizontalAlign ?? "start",
      preferredSide: current.preferredSide,
    });
    node.style.left = `${geometry.left}px`;
    node.style.top = `${geometry.top}px`;
    node.style.maxHeight = `${geometry.maxHeight}px`;
    node.style.maxWidth = `${geometry.maxWidth}px`;
    node.style.visibility = "";
  }

  function outside(event: PointerEvent): void {
    const target = event.target;
    if (!(target instanceof Node)) return;
    const owners = [node, current.anchor, ...(current.inside ?? [])];
    if (!owners.some((owner) => owner?.contains(target))) current.onOutside();
  }

  const frame = requestAnimationFrame(place);
  const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(place);
  observer?.observe(node);
  // An anchor that grows or shrinks, such as a tab easing open, takes the popover along.
  if (options.anchor) observer?.observe(options.anchor);
  place();
  window.addEventListener("pointerdown", outside, true);
  window.addEventListener("resize", place);
  window.addEventListener("scroll", place, true);
  window.visualViewport?.addEventListener("resize", place);

  return {
    update(next: AnchoredPopoverOptions) {
      if (next.anchor !== current.anchor) {
        if (current.anchor) observer?.unobserve(current.anchor);
        if (next.anchor) observer?.observe(next.anchor);
      }
      current = next;
      place();
    },
    destroy() {
      cancelAnimationFrame(frame);
      observer?.disconnect();
      window.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
      window.visualViewport?.removeEventListener("resize", place);
    },
  };
}
