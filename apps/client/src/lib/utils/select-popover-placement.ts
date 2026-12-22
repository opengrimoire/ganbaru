import { isTextEntryElement, scrollContainerOf } from "$lib/mobile/keyboard";
import { keyboardDisplacementOf } from "$lib/stores/viewport.svelte";
import { safeViewportRect } from "./keep-in-viewport";
import {
  pickSelectPopoverGeometry,
  type SelectPopoverGeometry,
  type SelectPopoverGeometryInput,
  type SelectPopoverRect,
} from "./select-popover-position";

/** What {@link placeSelectPopover} places, and how. */
export interface SelectPopoverPlacementInput extends Omit<SelectPopoverGeometryInput, "triggerRect" | "boundaryRect"> {
  trigger: HTMLElement;
  /** The fixed popover, once it is rendered. */
  popover: HTMLElement | undefined;
  /** An element the popover also stays inside, besides the visible viewport. */
  boundary?: HTMLElement | null;
}

/** How far `trigger` moves down when the bottom edge of the surface around it drops by `lift` and its scroll clamps. */
function scrollSettleOf(trigger: HTMLElement, lift: number): number {
  if (lift <= 0) return 0;
  const container = scrollContainerOf(trigger);
  if (!container) return 0;
  const restingMaximum = Math.max(0, container.scrollHeight - container.clientHeight - lift);
  return Math.max(0, container.scrollTop - restingMaximum);
}

function rectOf(element: HTMLElement, down: number, grow = 0): SelectPopoverRect {
  const { top, right, bottom, left, width, height } = element.getBoundingClientRect();
  return { top: top + down, right, bottom: bottom + down + grow, left, width, height: height + grow };
}

/**
 * Place a fixed popover beside its trigger. A tap on the trigger takes focus from any text field, so the soft keyboard
 * is about to hide: the popover takes the side and size it will have then and waits under the keyboard, instead of
 * growing on every frame of its slide. While a text field has focus, the popover stays above the keyboard. Call it again
 * on each of those frames, because the trigger can still move.
 */
export function placeSelectPopover({ trigger, popover, boundary, ...options }: SelectPopoverPlacementInput): SelectPopoverGeometry {
  const { lift, shift } = keyboardDisplacementOf(trigger);
  const keyboardStays = isTextEntryElement(trigger.ownerDocument.activeElement);
  const settle = keyboardStays ? 0 : shift + scrollSettleOf(trigger, lift);
  const area = safeViewportRect({ ignoreKeyboard: !keyboardStays });
  const limits = boundary ? rectOf(boundary, keyboardStays ? 0 : shift, keyboardStays ? 0 : lift) : area;
  const top = Math.max(area.top, limits.top);
  const right = Math.min(area.right, limits.right);
  const bottom = Math.min(area.bottom, limits.bottom);
  const left = Math.max(area.left, limits.left);
  const geometry = pickSelectPopoverGeometry({
    ...options,
    triggerRect: rectOf(trigger, settle),
    boundaryRect: { top, right, bottom, left, width: Math.max(0, right - left), height: Math.max(0, bottom - top) },
  });
  // A shifted surface moves the fixed popovers inside it along, so their coordinates are those of the surface at rest.
  const carried = shift > 0 && popover && keyboardDisplacementOf(popover).shift > 0 ? shift : 0;
  return { ...geometry, top: geometry.top - settle + carried };
}
