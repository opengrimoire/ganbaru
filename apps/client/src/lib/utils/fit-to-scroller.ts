import type { Attachment } from "svelte/attachments";
import { SWAP_LEAVING_ATTRIBUTE } from "./smooth-swap";

/** Marks the scrolling area whose height a block fitted by {@link fitWidthToScroller} may take. */
export const FIT_SCROLLER_ATTRIBUTE = "data-fit-scroller";

/** The smallest and largest width a fitted block may take, in pixels. */
export interface FitWidthBounds {
  min: number;
  max: number;
}

/**
 * The width a block that grows as tall as it is wide should take so its scrolling area stops scrolling: its width now
 * plus the room left in the area, which is negative while the content overflows. Stays within `bounds`, so the content
 * scrolls only once the block reaches its smallest width.
 */
export function fittedWidth(current: number, viewportHeight: number, contentHeight: number, bounds: FitWidthBounds): number {
  const wanted = current + viewportHeight - contentHeight;
  return Math.round(Math.min(bounds.max, Math.max(bounds.min, wanted)));
}

/** Whether `element` is easing its own height, as a panel that grows or shrinks smoothly between contents does. */
function easingHeight(element: HTMLElement): boolean {
  if (typeof element.getAnimations !== "function") return false;
  return element.getAnimations().some((animation) => {
    const effect = animation.effect;
    return effect instanceof KeyframeEffect && effect.getKeyframes().some((keyframe) => "height" in keyframe);
  });
}

/**
 * The height `content` settles at, which differs from its height now while a panel between it and `block` eases its
 * height: such a panel ends as tall as its own content, so that is counted in place of its height in the middle of
 * the easing. Fitting to the settled height keeps the block from resizing on every frame of the easing.
 */
function settledHeight(content: HTMLElement, block: HTMLElement): number {
  let height = content.getBoundingClientRect().height;
  for (let element = block.parentElement; element && element !== content; element = element.parentElement) {
    const inner = element.firstElementChild;
    if (!(inner instanceof HTMLElement) || !easingHeight(element)) continue;
    height += inner.getBoundingClientRect().height - element.getBoundingClientRect().height;
  }
  return height;
}

/**
 * Caps the width of a block that grows as tall as it is wide, such as a QR code, so the scrolling area marked with
 * {@link FIT_SCROLLER_ATTRIBUTE} around it fits its content without scrolling. The area's first child is its content.
 * Outside such an area the block keeps its own width.
 */
export function fitWidthToScroller(bounds: FitWidthBounds): Attachment<HTMLElement> {
  return (block) => {
    const scroller = block.closest<HTMLElement>(`[${FIT_SCROLLER_ATTRIBUTE}]`);
    const content = scroller?.firstElementChild;
    if (!scroller || !(content instanceof HTMLElement) || typeof ResizeObserver === "undefined") return;

    function fit(): void {
      if (!scroller || !(content instanceof HTMLElement)) return;
      // Content fading away keeps the size it had, instead of growing into the room the arriving content leaves.
      if (block.closest(`[${SWAP_LEAVING_ATTRIBUTE}]`)) return;
      const current = block.getBoundingClientRect().width;
      const next = fittedWidth(current, scroller.clientHeight, settledHeight(content, block), bounds);
      if (Math.abs(next - current) >= 1) block.style.maxWidth = `${next}px`;
    }

    const observer = new ResizeObserver(fit);
    observer.observe(scroller);
    observer.observe(content);
    fit();
    return () => {
      observer.disconnect();
      block.style.maxWidth = "";
    };
  };
}
