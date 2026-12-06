import type { Attachment } from "svelte/attachments";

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
      const current = block.getBoundingClientRect().width;
      const next = fittedWidth(current, scroller.clientHeight, content.getBoundingClientRect().height, bounds);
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
