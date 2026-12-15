import { tick } from "svelte";

interface ScrollPosition {
  top: number;
  left: number;
}

/** Scroll positions by view, then by the `data-view-scroll` name of the scrolling element inside it. */
const positions = new Map<string, Map<string, ScrollPosition>>();

export interface ProjectViewScrollInput {
  /** The view in its pane. */
  key: string;
  /** Whether the view came back with its loaded rows, so its position still points at the same tasks. */
  rowsKept: () => boolean;
}

function scrollName(element: EventTarget | null): string | null {
  return element instanceof HTMLElement ? element.dataset.viewScroll ?? null : null;
}

/**
 * Remembers where the marked elements inside `node` are scrolled and, when the view mounts again with its rows
 * still loaded, scrolls them back before the next paint. A view that reads its rows again starts at the top.
 */
export function rememberProjectViewScroll(node: HTMLElement, { key, rowsKept }: ProjectViewScrollInput) {
  let disposed = false;
  function remember(event: Event): void {
    const name = scrollName(event.target);
    if (name === null) return;
    const { scrollTop: top, scrollLeft: left } = event.target as HTMLElement;
    const view = positions.get(key) ?? new Map<string, ScrollPosition>();
    view.set(name, { top, left });
    positions.set(key, view);
  }
  void tick().then(() => {
    if (disposed) return;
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
  node.addEventListener("scroll", remember, true);
  return {
    destroy(): void {
      disposed = true;
      node.removeEventListener("scroll", remember, true);
    },
  };
}
