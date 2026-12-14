import { VIEWPORT_EDGE_MARGIN_PX } from "$lib/utils/keep-in-viewport";

/** Center the player panel over its trigger while keeping it within the horizontal bounds. */
export function centeredSoundscapePanelLeft(triggerLeft: number, triggerWidth: number, panelWidth: number, bounds: { left: number; right: number }): number {
  const centeredLeft = triggerLeft + (triggerWidth - panelWidth) / 2;
  return Math.max(
    bounds.left + VIEWPORT_EDGE_MARGIN_PX,
    Math.min(centeredLeft, bounds.right - VIEWPORT_EDGE_MARGIN_PX - panelWidth),
  );
}
