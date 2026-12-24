/** Options for {@link trackOutsideScroll}. */
export interface OutsideScrollOptions {
  /** Whether a node belongs to the open surface, whose own scrolling is ignored. */
  isInside: (node: Node) => boolean;
  /** Called when the person scrolls something outside the surface. */
  onUserScroll: () => void;
  /** Called when something outside scrolls by itself, such as a form that grows back as the soft keyboard hides. */
  onLayoutScroll: () => void;
}

/**
 * Watch scrolling outside an open menu or picker, telling a person's scroll apart from one the layout causes. A surface
 * that closes on scroll needs the difference: tapping its trigger while typing hides the soft keyboard, and the page
 * settling under it must not close what the tap just opened. Returns a function that stops watching.
 */
export function trackOutsideScroll({ isInside, onUserScroll, onLayoutScroll }: OutsideScrollOptions): () => void {
  let scrolledByHand = false;
  const outside = (event: Event) => !(event.target instanceof Node) || !isInside(event.target);
  const gesture = (event: Event) => {
    if (outside(event)) scrolledByHand = true;
  };
  const scroll = (event: Event) => {
    if (!outside(event)) return;
    if (scrolledByHand) onUserScroll();
    else onLayoutScroll();
  };
  window.addEventListener("wheel", gesture, { capture: true, passive: true });
  window.addEventListener("touchmove", gesture, { capture: true, passive: true });
  window.addEventListener("scroll", scroll, true);
  return () => {
    window.removeEventListener("wheel", gesture, true);
    window.removeEventListener("touchmove", gesture, true);
    window.removeEventListener("scroll", scroll, true);
  };
}
