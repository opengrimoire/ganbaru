export interface MobileCenteredPanelGeometryInput {
  anchorLeft: number;
  anchorWidth: number;
  desiredWidth: number;
  viewportLeft: number;
  viewportWidth: number;
  inset?: number;
}

export interface MobileCenteredPanelGeometry {
  left: number;
  width: number;
}

export interface MobileTopBarPanelGeometryInput extends MobileCenteredPanelGeometryInput {
  anchorBottom: number;
  desiredHeight: number;
  viewportTop: number;
  viewportHeight: number;
  gap?: number;
}

export interface MobileTopBarPanelGeometry extends MobileCenteredPanelGeometry {
  top: number;
  height: number;
}

function finiteNonNegative(value: number): number {
  return Number.isFinite(value) ? Math.max(0, value) : 0;
}

function clamp(value: number, minimum: number, maximum: number): number {
  if (maximum < minimum) return minimum;
  return Math.min(Math.max(value, minimum), maximum);
}


/** Center a mobile floating panel on its trigger, then keep it inside the visible viewport. */
export function mobileCenteredPanelGeometry({
  anchorLeft,
  anchorWidth,
  desiredWidth,
  viewportLeft,
  viewportWidth,
  inset = 8,
}: MobileCenteredPanelGeometryInput): MobileCenteredPanelGeometry {
  const safeViewportLeft = Number.isFinite(viewportLeft) ? viewportLeft : 0;
  const safeViewportWidth = finiteNonNegative(viewportWidth);
  const safeInset = Math.min(finiteNonNegative(inset), safeViewportWidth / 2);
  const leftBound = safeViewportLeft + safeInset;
  const availableWidth = Math.max(0, safeViewportWidth - safeInset * 2);
  const width = Math.min(finiteNonNegative(desiredWidth), availableWidth);
  const safeAnchorLeft = Number.isFinite(anchorLeft) ? anchorLeft : leftBound;
  const anchorCenter = safeAnchorLeft + finiteNonNegative(anchorWidth) / 2;
  const maximumLeft = leftBound + availableWidth - width;

  return {
    left: clamp(anchorCenter - width / 2, leftBound, maximumLeft),
    width,
  };
}

/** Place a mobile utility panel below its top-bar trigger within the visible viewport. */
export function mobileTopBarPanelGeometry({
  anchorBottom,
  desiredHeight,
  viewportTop,
  viewportHeight,
  gap = 4,
  ...horizontalInput
}: MobileTopBarPanelGeometryInput): MobileTopBarPanelGeometry {
  const horizontal = mobileCenteredPanelGeometry(horizontalInput);
  const safeViewportTop = Number.isFinite(viewportTop) ? viewportTop : 0;
  const safeViewportHeight = finiteNonNegative(viewportHeight);
  const safeInset = Math.min(
    finiteNonNegative(horizontalInput.inset ?? 8),
    safeViewportHeight / 2,
  );
  const topBound = safeViewportTop + safeInset;
  const bottomBound = safeViewportTop + safeViewportHeight - safeInset;
  const safeAnchorBottom = Number.isFinite(anchorBottom) ? anchorBottom : topBound;
  const top = clamp(safeAnchorBottom + finiteNonNegative(gap), topBound, bottomBound);

  return {
    ...horizontal,
    top,
    height: Math.min(finiteNonNegative(desiredHeight), Math.max(0, bottomBound - top)),
  };
}

export interface MobileBottomBarPanelGeometryInput extends MobileCenteredPanelGeometryInput {
  anchorTop: number;
  desiredHeight: number;
  viewportTop: number;
  viewportHeight: number;
  gap?: number;
}

export interface MobileBottomBarPanelGeometry extends MobileCenteredPanelGeometry {
  /** Viewport coordinate of the panel's bottom edge, which rests just above its trigger. */
  bottom: number;
  /** The most height the panel may take above its trigger. */
  height: number;
}

/** Place a mobile utility panel above its bottom-bar trigger within the visible viewport. */
export function mobileBottomBarPanelGeometry({
  anchorTop,
  desiredHeight,
  viewportTop,
  viewportHeight,
  gap = 4,
  ...horizontalInput
}: MobileBottomBarPanelGeometryInput): MobileBottomBarPanelGeometry {
  const horizontal = mobileCenteredPanelGeometry(horizontalInput);
  const safeViewportTop = Number.isFinite(viewportTop) ? viewportTop : 0;
  const safeViewportHeight = finiteNonNegative(viewportHeight);
  const safeInset = Math.min(
    finiteNonNegative(horizontalInput.inset ?? 8),
    safeViewportHeight / 2,
  );
  const topBound = safeViewportTop + safeInset;
  const bottomBound = safeViewportTop + safeViewportHeight - safeInset;
  const safeAnchorTop = Number.isFinite(anchorTop) ? anchorTop : bottomBound;
  const bottom = clamp(safeAnchorTop - finiteNonNegative(gap), topBound, bottomBound);

  return {
    ...horizontal,
    bottom,
    height: Math.min(finiteNonNegative(desiredHeight), Math.max(0, bottom - topBound)),
  };
}

export interface MobileSidePanelGeometryInput {
  /** Viewport coordinate of the trigger's left edge; the panel ends just before it. */
  anchorLeft: number;
  /** Viewport coordinate of the trigger's top edge. */
  anchorTop: number;
  anchorHeight: number;
  desiredWidth: number;
  /** The panel's rendered height, which centers it on the trigger; 0 before it is measured. */
  panelHeight: number;
  viewportLeft: number;
  viewportWidth: number;
  viewportTop: number;
  viewportHeight: number;
  inset?: number;
  gap?: number;
}

export interface MobileSidePanelGeometry {
  left: number;
  width: number;
  top: number;
  /** The most height the panel may take inside the viewport. */
  maxHeight: number;
}

/**
 * Place a mobile utility panel at the left of its trigger, centered on it vertically and shifted only as far as the
 * viewport needs.
 */
export function mobileSidePanelGeometry({
  anchorLeft,
  anchorTop,
  anchorHeight,
  desiredWidth,
  panelHeight,
  viewportLeft,
  viewportWidth,
  viewportTop,
  viewportHeight,
  inset = 8,
  gap = 8,
}: MobileSidePanelGeometryInput): MobileSidePanelGeometry {
  const safeViewportLeft = Number.isFinite(viewportLeft) ? viewportLeft : 0;
  const safeViewportWidth = finiteNonNegative(viewportWidth);
  const safeViewportTop = Number.isFinite(viewportTop) ? viewportTop : 0;
  const safeViewportHeight = finiteNonNegative(viewportHeight);
  const horizontalInset = Math.min(finiteNonNegative(inset), safeViewportWidth / 2);
  const verticalInset = Math.min(finiteNonNegative(inset), safeViewportHeight / 2);
  const leftBound = safeViewportLeft + horizontalInset;
  const rightBound = safeViewportLeft + safeViewportWidth - horizontalInset;
  const topBound = safeViewportTop + verticalInset;
  const bottomBound = safeViewportTop + safeViewportHeight - verticalInset;
  const safeAnchorLeft = Number.isFinite(anchorLeft) ? anchorLeft : rightBound;
  const right = clamp(safeAnchorLeft - finiteNonNegative(gap), leftBound, rightBound);
  const width = Math.min(finiteNonNegative(desiredWidth), right - leftBound);
  const maxHeight = Math.max(0, bottomBound - topBound);
  const height = Math.min(finiteNonNegative(panelHeight), maxHeight);
  const anchorCenter = Number.isFinite(anchorTop)
    ? anchorTop + finiteNonNegative(anchorHeight) / 2
    : (topBound + bottomBound) / 2;

  return {
    left: right - width,
    width,
    top: clamp(anchorCenter - height / 2, topBound, bottomBound - height),
    maxHeight,
  };
}
