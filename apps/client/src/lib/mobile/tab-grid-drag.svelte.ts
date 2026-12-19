import type { Attachment } from "svelte/attachments";
import { suppressClickAfterRelease } from "$lib/utils/click-suppression";
import { TouchHoldArbiter } from "$lib/utils/touch-hold";
import { tabGridAutoScrollStep, tabGridDropTarget, type TabGridDrop, type TabGridRect } from "./tab-grid";

/** A held card following the finger, and where every card sat when it was lifted. */
interface TabGridDragState {
  id: string;
  pointerId: number;
  startX: number;
  startY: number;
  /** The finger's last place, read again while the grid scrolls under it. */
  x: number;
  y: number;
  rects: TabGridRect[];
  handle: HTMLElement;
  startScrollTop: number;
  /** The furthest the grid could scroll at the lift, because a lifted card past the last row would extend it. */
  maxScrollTop: number;
}

export interface TabGridDragOptions {
  onDrop: (id: string, drop: TabGridDrop) => void;
  canStart: () => boolean;
  /** Whether dropping the dragged card onto another groups them. */
  canGroup: (id: string, targetId: string) => boolean;
}

/**
 * Lets the phone's tab grid rearrange its cards: holding a card lifts it, the card follows the finger, and releasing it
 * beside another card moves it there, while releasing it over another card groups them. Holding a lifted card near the
 * grid's top or bottom edge scrolls the grid. A swipe before the hold scrolls the grid as usual.
 */
export class TabGridDrag {
  /** The lifted card, or null. */
  draggedId = $state<string | null>(null);
  /** How far the lifted card has moved from its place in the grid. */
  offsetX = $state(0);
  offsetY = $state(0);
  /** Where the lifted card would land now, or null over its own place. */
  drop = $state<TabGridDrop | null>(null);

  readonly #hold = new TouchHoldArbiter();
  readonly #elements = new Map<string, HTMLElement>();
  readonly #options: TabGridDragOptions;
  #scroller: HTMLElement | null = null;
  #drag: TabGridDragState | null = null;
  #frame = 0;

  constructor(options: TabGridDragOptions) {
    this.#options = options;
  }

  /** Register the element that scrolls the grid. */
  readonly scroller: Attachment<HTMLElement> = (element) => {
    this.#scroller = element;
    return () => {
      if (this.#scroller === element) this.#scroller = null;
    };
  };

  /** Register a card element, so the drag can measure it. */
  card(id: string): Attachment<HTMLElement> {
    return (element) => {
      this.#elements.set(id, element);
      return () => {
        if (this.#elements.get(id) === element) this.#elements.delete(id);
      };
    };
  }

  /** Start waiting for a hold on the card `id`. */
  pointerDown(event: PointerEvent, id: string): void {
    if (event.button !== 0 || this.#drag || !this.#options.canStart() || this.#elements.size < 2) return;
    if (!(event.currentTarget instanceof HTMLElement)) return;
    const handle = event.currentTarget;
    const { pointerId, clientX, clientY } = event;
    this.#hold.begin(event, () => this.#lift(id, pointerId, clientX, clientY, handle));
  }

  /** Drop any drag without moving a card. */
  cancel(): void {
    this.#end();
  }

  #lift(id: string, pointerId: number, x: number, y: number, handle: HTMLElement): void {
    const rects = [...this.#elements].map(([cardId, element]) => {
      const rect = element.getBoundingClientRect();
      return { id: cardId, left: rect.left, top: rect.top, width: rect.width, height: rect.height };
    });
    const scroller = this.#scroller;
    this.#drag = {
      id,
      pointerId,
      startX: x,
      startY: y,
      x,
      y,
      rects,
      handle,
      startScrollTop: scroller?.scrollTop ?? 0,
      maxScrollTop: scroller ? scroller.scrollHeight - scroller.clientHeight : 0,
    };
    try {
      handle.setPointerCapture(pointerId);
    } catch {
      // The pointer may already be gone; window listeners still track it.
    }
    window.addEventListener("pointermove", this.#move);
    window.addEventListener("pointerup", this.#release);
    window.addEventListener("pointercancel", this.#abort);
    window.addEventListener("blur", this.#abort);
    this.offsetX = 0;
    this.offsetY = 0;
    this.drop = null;
    this.draggedId = id;
    this.#frame = requestAnimationFrame(this.#autoScroll);
  }

  readonly #move = (event: PointerEvent): void => {
    const drag = this.#drag;
    if (!drag || event.pointerId !== drag.pointerId) return;
    drag.x = event.clientX;
    drag.y = event.clientY;
    this.#follow(drag);
  };

  /** Place the lifted card under the finger, counting how far the grid has scrolled, and read where it would land. */
  #follow(drag: TabGridDragState): void {
    const scrolled = (this.#scroller?.scrollTop ?? drag.startScrollTop) - drag.startScrollTop;
    this.offsetX = drag.x - drag.startX;
    this.offsetY = drag.y - drag.startY + scrolled;
    const own = drag.rects.find((rect) => rect.id === drag.id);
    if (!own) return;
    this.drop = tabGridDropTarget(
      drag.rects,
      drag.id,
      own.left + own.width / 2 + this.offsetX,
      own.top + own.height / 2 + this.offsetY,
      (targetId) => this.#options.canGroup(drag.id, targetId),
    );
  }

  readonly #autoScroll = (): void => {
    const drag = this.#drag;
    const scroller = this.#scroller;
    if (!drag || !scroller) return;
    const { top, bottom } = scroller.getBoundingClientRect();
    const from = scroller.scrollTop;
    // A finger still resting where it lifted the card has not asked to scroll.
    const step = drag.x === drag.startX && drag.y === drag.startY ? 0 : tabGridAutoScrollStep(drag.y, top, bottom);
    const to = Math.min(drag.maxScrollTop, Math.max(0, from + step));
    if (to !== from) {
      scroller.scrollTop = to;
      this.#follow(drag);
    }
    this.#frame = requestAnimationFrame(this.#autoScroll);
  };

  readonly #release = (event: PointerEvent): void => {
    const drag = this.#drag;
    if (!drag || event.pointerId !== drag.pointerId) return;
    const drop = this.drop;
    this.#end();
    suppressClickAfterRelease();
    if (drop) this.#options.onDrop(drag.id, drop);
  };

  readonly #abort = (): void => {
    this.#end();
  };

  #end(): void {
    cancelAnimationFrame(this.#frame);
    window.removeEventListener("pointermove", this.#move);
    window.removeEventListener("pointerup", this.#release);
    window.removeEventListener("pointercancel", this.#abort);
    window.removeEventListener("blur", this.#abort);
    this.#hold.finish();
    const drag = this.#drag;
    if (drag) {
      try {
        if (drag.handle.hasPointerCapture(drag.pointerId)) drag.handle.releasePointerCapture(drag.pointerId);
      } catch {
        // A detached handle has no capture left to release.
      }
    }
    this.#drag = null;
    this.draggedId = null;
    this.drop = null;
    this.offsetX = 0;
    this.offsetY = 0;
  }
}
