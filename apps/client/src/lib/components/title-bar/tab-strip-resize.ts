/** Marks the animations that ease tab widths, apart from the page's other animations. */
export const RESIZE_ANIMATION_ID = "titlebar-tab-resize";

/** Change, in CSS pixels, too small to see. */
const MIN_CHANGE_PX = 0.5;

/** A label or tab the strip draws, by its key. */
export interface StripElement {
  key: string;
  element: HTMLElement;
}

/** The strip as it was drawn before a change, waiting for the new layout to ease into. Edges start at the strip's left. */
interface StripBefore {
  items: Map<string, { left: number; right: number }>;
  end: number;
}

/** Where an item starts to ease from: its width, and the room beside it. */
interface Start {
  width: number;
  /** Null keeps the item's own margin. */
  marginLeft: number | null;
}

/** How long and with which curve the strip eases. */
export interface StripEasing {
  duration: number;
  easing: string;
}

/**
 * The width the remaining tabs keep after one is closed with the pointer, so the next close button lands under it, or
 * null when no tab that can change width remains. Closing the last tab of the strip shares its room among the
 * others, which brings the close button of the new last tab to the same place.
 */
export function heldTabWidth(
  { width, gap, closesLast, remaining }: { width: number; gap: number; closesLast: boolean; remaining: number },
): number | null {
  if (remaining === 0) return null;
  return closesLast ? width + (width + gap) / remaining : width;
}

/**
 * Eases the tab strip between two layouts as browsers do: an opened tab grows from nothing, and a closed one is gone at
 * once while the others move and widen into its room. The widths themselves are animated, so everything laid out after
 * a tab follows it, and every step starts from what is drawn, so quick changes run into each other.
 *
 * Call {@link capture} before the strip changes, {@link pause} right after, and {@link play} once the new layout can
 * be measured, all before the browser paints.
 */
export class TabStripResize {
  #before: StripBefore | null = null;
  #running: Animation[] = [];

  /** A change was captured and has not been played. */
  get pending(): boolean {
    return this.#before !== null;
  }

  /** Record what the strip draws. Changes captured in a row play as one, from the first. */
  capture(strip: HTMLElement): void {
    if (this.#before) return;
    const bounds = strip.getBoundingClientRect();
    const items: StripBefore["items"] = new Map();
    for (const element of strip.querySelectorAll<HTMLElement>("[data-strip-key]")) {
      const { left, right, width } = element.getBoundingClientRect();
      if (width > 0) items.set(element.dataset.stripKey ?? "", { left: left - bounds.left, right: right - bounds.left });
    }
    this.#before = { items, end: bounds.width };
  }

  /** Cancel running animations, so the layout can be measured as it will end up. */
  pause(): void {
    for (const animation of this.#running) animation.cancel();
    this.#running = [];
  }

  /** Ease from the captured strip to `shown`, its visible items in order. */
  play(shown: readonly StripElement[], gap: number, timing: StripEasing): void {
    const before = this.#before;
    this.stop();
    if (!before || !shown.some(({ key }) => before.items.has(key))) return;
    const { starts, room } = startsOf(before, shown.map(({ key }) => key), gap);
    const changes = shown.map(({ key, element }, index) => {
      const style = getComputedStyle(element);
      return {
        element,
        opened: !before.items.has(key),
        from: starts[index],
        to: { width: element.getBoundingClientRect().width, marginLeft: Number.parseFloat(style.marginLeft) || 0 },
        radius: style.borderRadius || "0px",
      };
    });
    const changed = room >= MIN_CHANGE_PX || changes.some(({ from, to }) =>
      Math.abs(from.width - to.width) >= MIN_CHANGE_PX
      || (from.marginLeft !== null && Math.abs(from.marginLeft - to.marginLeft) >= MIN_CHANGE_PX));
    if (!changed) return;
    // Every item takes part, because one left out would absorb the room the others have not taken yet.
    changes.forEach(({ element, opened, from, to, radius }, index) => {
      const fixed: Keyframe = { minWidth: "0px", flexShrink: 0 };
      // Content that does not fit yet is cut along the tab's own rounded shape.
      if (opened) fixed.clipPath = `inset(0 round ${radius})`;
      const last = index === changes.length - 1;
      this.#running.push(element.animate(
        [
          { ...fixed, ...frame(from.width, from.marginLeft ?? to.marginLeft), ...(last && { marginRight: `${room}px` }) },
          { ...fixed, ...frame(to.width, to.marginLeft), ...(last && { marginRight: "0px" }) },
        ],
        { ...timing, id: RESIZE_ANIMATION_ID },
      ));
    });
  }

  /** Show the strip at its final layout at once. */
  stop(): void {
    this.#before = null;
    this.pause();
  }
}

function frame(width: number, marginLeft: number): Keyframe {
  return { width: `${width}px`, marginLeft: `${marginLeft}px` };
}

/**
 * The widths and left margins that draw `keys` where they were before the change, with the room that closed items left
 * at the end. A new item starts without width at the end of the one before it and opens the gap on its left, so its
 * right edge never passes the strip's end. A null margin keeps the item's own, for items that changed order.
 */
function startsOf(
  before: StripBefore,
  keys: readonly string[],
  gap: number,
): { starts: Start[]; room: number } {
  const lefts = keys.flatMap((key) => before.items.get(key)?.left ?? []);
  const ordered = lefts.every((left, index) => index === 0 || left >= lefts[index - 1]);
  let end = 0;
  const starts = keys.map((key, index) => {
    const gapBefore = index === 0 ? 0 : gap;
    const drawn = before.items.get(key);
    if (!drawn) return { width: 0, marginLeft: -gapBefore };
    const marginLeft = ordered ? drawn.left - end - gapBefore : null;
    end = drawn.right;
    return { width: drawn.right - drawn.left, marginLeft };
  });
  return { starts, room: ordered ? Math.max(0, before.end - end) : 0 };
}
