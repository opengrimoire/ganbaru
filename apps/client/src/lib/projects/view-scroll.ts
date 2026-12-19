import { tick } from "svelte";

interface ScrollPosition {
  top: number;
  left: number;
}

/** Scroll positions by view, then by the `data-view-scroll` name of the scrolling element inside it. */
const positions = new Map<string, Map<string, ScrollPosition>>();

export interface ProjectViewScrollInput {
  /** The view in its pane, or `null` while no view is shown. */
  key: string | null;
  /** Whether the view came back with its loaded rows, so its position still points at the same tasks. */
  rowsKept: () => boolean;
}

function scrollName(element: EventTarget | null): string | null {
  return element instanceof HTMLElement ? element.dataset.viewScroll ?? null : null;
}

/**
 * Remembers where the marked elements inside `node` are scrolled and, when a view is shown again with its rows
 * still loaded, scrolls them back before the next paint. A view that reads its rows again starts at the top. `node`
 * may outlive the views it holds: a new `key` means another view is shown in it.
 */
export function rememberProjectViewScroll(node: HTMLElement, input: ProjectViewScrollInput) {
  let current = input;
  /** Counts shown views, so a restore for a view that was replaced before its tick does nothing. */
  let shown = 0;
  function remember(event: Event): void {
    const name = scrollName(event.target);
    const { key } = current;
    if (name === null || key === null) return;
    const { scrollTop: top, scrollLeft: left } = event.target as HTMLElement;
    const view = positions.get(key) ?? new Map<string, ScrollPosition>();
    view.set(name, { top, left });
    positions.set(key, view);
  }
  function restore(): void {
    const showing = ++shown;
    const { key, rowsKept } = current;
    if (key === null) return;
    void tick().then(() => {
      if (showing !== shown) return;
      if (!rowsKept()) {
        positions.delete(key);
        return;
      }
      const saved = positions.get(key);
      if (!saved) return;
      for (const element of node.querySelectorAll<HTMLElement>("[data-view-scroll]")) {
        const position = saved.get(element.dataset.viewScroll ?? "");
        if (!position) continue;
        element.scrollTop = position.top;
        element.scrollLeft = position.left;
      }
    });
  }
  restore();
  node.addEventListener("scroll", remember, true);
  return {
    update(next: ProjectViewScrollInput): void {
      const keyChanged = next.key !== current.key;
      current = next;
      if (keyChanged) restore();
    },
    destroy(): void {
      shown += 1;
      node.removeEventListener("scroll", remember, true);
    },
  };
}
