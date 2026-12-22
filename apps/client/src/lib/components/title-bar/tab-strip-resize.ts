/** Marks the animations that ease tab widths, apart from the page's other animations. */
export const RESIZE_ANIMATION_ID = "titlebar-tab-resize";

/** Width change, in CSS pixels, too small to see. */
const MIN_CHANGE_PX = 0.5;
/** A clip at the element's own edges, which hides what does not fit while it grows or shrinks. */
const CLIPPED = "inset(0)";

/** A label or tab the strip draws, by its key. */
export interface StripElement {
  key: string;
  element: HTMLElement;
}

/** A copy of a closed label or tab, drawn in its old slot while the slot closes. */
interface LeavingCopy {
  element: HTMLElement;
  groupId: string | null;
}

/** The strip as it was drawn before a change, waiting for the new layout to ease into. */
interface StripBefore {
  widths: Map<string, number>;
  /** Copies of what the change removes, each with the key of the item it stays in front of, or null at the end. */
  removed: (LeavingCopy & { width: number; nextKey: string | null })[];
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

/** An inert copy of a label or tab without its highlight and close button, which leave at once. */
function leavingCopy(source: HTMLElement): HTMLElement {
  const copy = source.cloneNode(true) as HTMLElement;
  copy.removeAttribute("data-strip-key");
  copy.removeAttribute("data-highlighted");
  for (const element of [copy, ...copy.querySelectorAll("[id]")]) element.removeAttribute("id");
  copy.inert = true;
  copy.setAttribute("aria-hidden", "true");
  if (source.dataset.stripKind === "tab") copy.style.backgroundColor = "transparent";
  const close = copy.querySelector<HTMLElement>(".titlebar-tab-close");
  if (close) close.style.visibility = "hidden";
  return copy;
}

/** The right margin that takes an element of no width out of the row, with the gap beside it. */
function closedMargin(element: HTMLElement, gap: number): string {
  // The second tab of a split already closes the gap before it.
  return `${-(gap + (Number.parseFloat(getComputedStyle(element).marginLeft) || 0))}px`;
}

/**
 * Eases the tab strip between two layouts as browsers do: an opened tab grows from nothing, a closed one shrinks away,
 * and the others change width along with them. The widths themselves are animated, so everything laid out after a tab
 * follows it, and every step starts from what is drawn, so quick changes run into each other.
 *
 * Call {@link capture} before the strip changes, {@link pause} right after, and {@link play} once the new layout can
 * be measured, all before the browser paints.
 */
export class TabStripResize {
  #before: StripBefore | null = null;
  #running: Animation[] = [];
  #leaving: LeavingCopy[] = [];

  /** A change was captured and has not been played. */
  get pending(): boolean {
    return this.#before !== null;
  }

  /** The closed labels and tabs that are still shrinking. */
  get leaving(): readonly LeavingCopy[] {
    return this.#leaving;
  }

  /** Record what the strip draws, where only the items in `nextKeys` stay. Changes captured in a row play as one. */
  capture(strip: HTMLElement, nextKeys: ReadonlySet<string>): void {
    const before = this.#before ?? { widths: new Map<string, number>(), removed: [] };
    this.#before = before;
    const elements = [...strip.querySelectorAll<HTMLElement>("[data-strip-key]")];
    let nextKey: string | null = null;
    const removed: StripBefore["removed"] = [];
    for (const element of elements.reverse()) {
      const key = element.dataset.stripKey ?? "";
      const width = before.widths.get(key) ?? element.getBoundingClientRect().width;
      if (width > 0) before.widths.set(key, width);
      if (nextKeys.has(key)) nextKey = key;
      else if (width > 0) {
        removed.unshift({ element: leavingCopy(element), groupId: element.dataset.stripGroup ?? null, width, nextKey });
      }
    }
    before.removed.push(...removed);
  }

  /** Take running animations and closed items out of the layout, so it can be measured as it will end up. */
  pause(): void {
    for (const animation of this.#running) animation.cancel();
    this.#running = [];
    for (const { element } of this.#leaving) element.style.display = "none";
  }

  /** Ease from the captured strip to `shown`, its visible items in order. */
  play(strip: HTMLElement, shown: readonly StripElement[], gap: number, timing: StripEasing): void {
    const before = this.#before;
    this.#before = null;
    if (!before || !shown.some(({ key }) => before.widths.has(key))) {
      this.stop();
      return;
    }
    const changes = shown.map(({ key, element }) => ({
      element,
      from: before.widths.get(key) ?? null,
      to: element.getBoundingClientRect().width,
    }));
    for (const { element } of this.#leaving) element.style.display = "";
    const byKey = new Map(shown.map(({ key, element }) => [key, element]));
    let last = shown[shown.length - 1].element;
    for (const { element, groupId, width, nextKey } of before.removed) {
      const next = nextKey === null ? undefined : byKey.get(nextKey);
      if (next) {
        strip.insertBefore(element, next);
      } else {
        last.after(element);
        last = element;
      }
      this.#shrink({ element, groupId }, width, gap, timing);
    }
    const changed = this.#leaving.length > 0
      || changes.some(({ from, to }) => from === null || Math.abs(from - to) >= MIN_CHANGE_PX);
    if (!changed) return;
    // Every item takes part, because one left out would absorb the room the others have not taken yet.
    for (const { element, from, to } of changes) {
      const fixed = { minWidth: "0px", flexShrink: 0 };
      const keyframes: Keyframe[] = from === null
        ? [
          { ...fixed, width: "0px", marginRight: closedMargin(element, gap), clipPath: CLIPPED },
          { ...fixed, width: `${to}px`, marginRight: "0px", clipPath: CLIPPED },
        ]
        : [{ ...fixed, width: `${from}px` }, { ...fixed, width: `${to}px` }];
      this.#running.push(element.animate(keyframes, { ...timing, id: RESIZE_ANIMATION_ID }));
    }
  }

  /** Show the strip at its final layout at once. */
  stop(): void {
    this.#before = null;
    this.pause();
    for (const { element } of this.#leaving) element.remove();
    this.#leaving = [];
  }

  #shrink(copy: LeavingCopy, width: number, gap: number, timing: StripEasing): void {
    const { element } = copy;
    const fixed = { minWidth: "0px", flexShrink: 0, clipPath: CLIPPED };
    this.#leaving.push(copy);
    const animation = element.animate(
      [
        { ...fixed, width: `${width}px`, marginRight: "0px" },
        { ...fixed, width: "0px", marginRight: closedMargin(element, gap) },
      ],
      // It stays closed until it is removed, which may be a frame after it ends.
      { ...timing, fill: "forwards" },
    );
    const remove = (): void => {
      element.remove();
      this.#leaving = this.#leaving.filter((candidate) => candidate !== copy);
    };
    void animation.finished.then(remove, remove);
  }
}
