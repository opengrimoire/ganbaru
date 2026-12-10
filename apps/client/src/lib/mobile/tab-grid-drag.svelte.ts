import type { Attachment } from "svelte/attachments";
import { suppressClickAfterRelease } from "$lib/utils/click-suppression";
import { TouchHoldArbiter } from "$lib/utils/touch-hold";
import { tabGridDropTarget, type TabGridDrop, type TabGridRect } from "./tab-grid";

/** A held card following the finger, and where it would land. */
interface TabGridDragState {
  id: string;
  pointerId: number;
  startX: number;
  startY: number;
  rects: TabGridRect[];
  handle: HTMLElement;
}

/**
 * Lets the phone's tab grid reorder cards in two dimensions: holding a card lifts it, the card follows the finger, and
 * releasing it beside another card drops it there. A swipe before the hold scrolls the grid as usual.
 */
export class TabGridDrag {
  /** The lifted card, or null. */
  draggedId = $state<string | null>(null);
  /** How far the lifted card has moved from where it was lifted. */
  offsetX = $state(0);
  offsetY = $state(0);
  /** Where the lifted card would land now, or null over itself. */
  drop = $state<TabGridDrop | null>(null);

  readonly #hold = new TouchHoldArbiter();
  readonly #elements = new Map<string, HTMLElement>();
  readonly #onDrop: (id: string, drop: TabGridDrop) => void;
  readonly #canStart: () => boolean;
  #drag: TabGridDragState | null = null;

  constructor(options: { onDrop: (id: string, drop: TabGridDrop) => void; canStart: () => boolean }) {
    this.#onDrop = options.onDrop;
    this.#canStart = options.canStart;
  }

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
    if (event.button !== 0 || this.#drag || !this.#canStart() || this.#elements.size < 2) return;
    if (!(event.currentTarget instanceof HTMLElement)) return;
    const handle = event.currentTarget;
    const { pointerId, clientX, clientY } = event;
    this.#hold.begin(event, () => this.#lift({ id, pointerId, startX: clientX, startY: clientY, rects: [], handle }));
  }

  /** Drop any drag without moving a card. */
  cancel(): void {
    this.#end();
  }

  #lift(drag: TabGridDragState): void {
    drag.rects = [...this.#elements].map(([id, element]) => {
      const rect = element.getBoundingClientRect();
      return { id, left: rect.left, top: rect.top, width: rect.width, height: rect.height };
    });
    this.#drag = drag;
    try {
      drag.handle.setPointerCapture(drag.pointerId);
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
    this.draggedId = drag.id;
  }

  readonly #move = (event: PointerEvent): void => {
    const drag = this.#drag;
    if (!drag || event.pointerId !== drag.pointerId) return;
    this.offsetX = event.clientX - drag.startX;
    this.offsetY = event.clientY - drag.startY;
    this.drop = tabGridDropTarget(drag.rects, drag.id, event.clientX, event.clientY);
  };

  readonly #release = (event: PointerEvent): void => {
    const drag = this.#drag;
    if (!drag || event.pointerId !== drag.pointerId) return;
    const drop = this.drop;
    this.#end();
    suppressClickAfterRelease();
    if (drop) this.#onDrop(drag.id, drop);
  };

  readonly #abort = (): void => {
    this.#end();
  };

  #end(): void {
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
