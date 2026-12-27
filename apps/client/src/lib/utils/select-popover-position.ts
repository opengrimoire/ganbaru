export interface SelectPopoverRect {
  top: number;
  right: number;
  bottom: number;
  left: number;
  width: number;
  height: number;
}

export interface SelectPopoverGeometry {
  top: number;
  left: number;
  width: number | null;
  minWidth: number;
  maxWidth: number;
  maxHeight: number;
  placement: PopoverSide;
}

export type SelectPopoverHorizontalAlign = "start" | "end";

/** The side of its trigger a popover opens on while it fits there. */
export type PopoverSide = "above" | "below";

export interface SelectPopoverGeometryInput {
  triggerRect: SelectPopoverRect;
  boundaryRect: SelectPopoverRect;
  contentHeight: number;
  contentWidth?: number;
  horizontalAlign?: SelectPopoverHorizontalAlign;
  /** The side tried first; the popover takes the roomier side when its content does not fit there. */
  preferredSide?: PopoverSide;
  gap?: number;
  inset?: number;
}

/**
 * Picks the trigger edge a popover wider than its trigger should align to, so it grows toward the
 * side of the boundary with more room: start-aligned popovers grow toward the right, end-aligned ones
 * toward the left.
 *
 * @param triggerRect The trigger's horizontal extent.
 * @param boundaryLeft The left edge of the area the popover may occupy.
 * @param boundaryRight The right edge of the area the popover may occupy.
 * @returns `"end"` when there is more room left of the trigger's right edge than right of its left edge.
 */
export function pickRoomierHorizontalAlign(
  triggerRect: Pick<SelectPopoverRect, "left" | "right">,
  boundaryLeft: number,
  boundaryRight: number,
): SelectPopoverHorizontalAlign {
  const roomGrowingRight = boundaryRight - triggerRect.left;
  const roomGrowingLeft = triggerRect.right - boundaryLeft;
  return roomGrowingLeft > roomGrowingRight ? "end" : "start";
}

/**
 * Picks the top of a fixed popover that keeps its full height: on the preferred side when it fits there, on the other
 * side when only that one fits, and otherwise above its trigger, pushed down to stay on screen.
 *
 * @param trigger The trigger's vertical extent in viewport pixels.
 * @param height The popover's rendered height.
 * @param viewportHeight The height of the area the popover may occupy.
 * @param preferredSide The side tried first.
 * @param gap Space between the popover and its trigger.
 * @param inset Space kept between the popover and the viewport edges.
 * @returns The popover's top in viewport pixels.
 */
export function pickFixedPopoverTop(
  trigger: Pick<SelectPopoverRect, "top" | "bottom">,
  height: number,
  viewportHeight: number,
  preferredSide: PopoverSide,
  gap = 4,
  inset = 8,
): number {
  const aboveTop = trigger.top - height - gap;
  const belowTop = trigger.bottom + gap;
  const fitsAbove = aboveTop >= inset;
  const fitsBelow = belowTop + height + inset <= viewportHeight;
  if (fitsBelow && (preferredSide === "below" || !fitsAbove)) return belowTop;
  return Math.max(inset, aboveTop);
}

/**
 * Places a fixed panel beside the surface that opened it: on its right when the panel fits there, else on its left, and
 * otherwise below or above it.
 *
 * @param host The surface the panel must not cover.
 * @param rowTop The top of the row that opened the panel, which the panel lines up with while it stays on screen.
 * @param panel The panel's rendered size.
 * @param viewport The size of the area the panel may occupy.
 * @param gap Space between the panel and the host.
 * @param inset Space kept between the panel and the viewport edges.
 * @returns The panel's left and top in viewport pixels.
 */
export function pickBesidePanelPosition(
  host: Pick<SelectPopoverRect, "top" | "right" | "bottom" | "left">,
  rowTop: number,
  panel: { width: number; height: number },
  viewport: { width: number; height: number },
  gap = 4,
  inset = 8,
): { left: number; top: number } {
  const besideTop = clamp(rowTop, inset, viewport.height - inset - panel.height);
  const rightLeft = host.right + gap;
  if (rightLeft + panel.width + inset <= viewport.width) return { left: rightLeft, top: besideTop };
  const leftLeft = host.left - gap - panel.width;
  if (leftLeft >= inset) return { left: leftLeft, top: besideTop };
  return {
    left: clamp(host.left, inset, viewport.width - inset - panel.width),
    top: pickFixedPopoverTop(host, panel.height, viewport.height, "below", gap, inset),
  };
}

function clamp(value: number, min: number, max: number): number {
  if (max < min) return min;
  return Math.min(Math.max(value, min), max);
}

function finiteOrZero(value: number): number {
  return Number.isFinite(value) ? Math.max(0, value) : 0;
}

export function pickSelectPopoverGeometry({
  triggerRect,
  boundaryRect,
  contentHeight,
  contentWidth,
  horizontalAlign = "start",
  preferredSide = "below",
  gap = 6,
  inset = 8,
}: SelectPopoverGeometryInput): SelectPopoverGeometry {
  const safeGap = finiteOrZero(gap);
  const safeInset = finiteOrZero(inset);
  const topBound = boundaryRect.top + safeInset;
  const bottomBound = boundaryRect.bottom - safeInset;
  const leftBound = boundaryRect.left + safeInset;
  const rightBound = boundaryRect.right - safeInset;

  const belowTop = triggerRect.bottom + safeGap;
  const aboveBottom = triggerRect.top - safeGap;
  const belowSpace = finiteOrZero(bottomBound - belowTop);
  const aboveSpace = finiteOrZero(aboveBottom - topBound);
  const desiredHeight = finiteOrZero(contentHeight);
  const preferredSpace = preferredSide === "below" ? belowSpace : aboveSpace;
  const otherSpace = preferredSide === "below" ? aboveSpace : belowSpace;
  const otherSide = preferredSide === "below" ? "above" : "below";
  const placement = preferredSpace >= desiredHeight || preferredSpace >= otherSpace ? preferredSide : otherSide;
  const availableHeight = placement === "below" ? belowSpace : aboveSpace;
  const maxHeight = finiteOrZero(availableHeight);
  const renderedHeight = Math.min(desiredHeight, maxHeight);
  const top = placement === "below"
    ? belowTop
    : Math.max(topBound, aboveBottom - renderedHeight);

  const maxAvailableWidth = finiteOrZero(rightBound - leftBound);
  const triggerWidth = finiteOrZero(triggerRect.width);
  const desiredWidth = Math.max(triggerWidth, finiteOrZero(contentWidth ?? triggerWidth));
  const renderedWidth = Math.min(desiredWidth, maxAvailableWidth);
  const left = horizontalAlign === "end"
    ? clamp(
        clamp(triggerRect.right, leftBound, rightBound) - renderedWidth,
        leftBound,
        rightBound - renderedWidth,
      )
    : clamp(triggerRect.left, leftBound, rightBound - renderedWidth);
  const maxWidth = finiteOrZero(horizontalAlign === "end" ? renderedWidth : rightBound - left);

  return {
    top,
    left,
    width: horizontalAlign === "end" ? renderedWidth : null,
    minWidth: Math.min(triggerWidth, maxWidth),
    maxWidth,
    maxHeight,
    placement,
  };
}

/**
 * Measures the width a popover wants for its content, border included, regardless of the width,
 * minimum, and maximum it was last given. Reading `scrollWidth` of a popover that already carries an
 * explicit width returns that width minus its border, so feeding it back into the geometry on every
 * recompute shrinks the popover a little each time.
 *
 * @param element The rendered popover.
 * @returns The border-box width the content takes at its natural size.
 */
export function measureNaturalWidth(element: HTMLElement): number {
  const { width, minWidth, maxWidth } = element.style;
  element.style.width = "max-content";
  element.style.minWidth = "0px";
  element.style.maxWidth = "none";
  const natural = element.getBoundingClientRect().width;
  element.style.width = width;
  element.style.minWidth = minWidth;
  element.style.maxWidth = maxWidth;
  return natural;
}
