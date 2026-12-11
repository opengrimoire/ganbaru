import type { ViewSnapshotRegion } from "$lib/api/view-snapshot";
import { sameTabLocation, type WorkspaceTab, type WorkspaceTabLocation } from "$lib/workspace-tabs/model";

/** What a preview shows: one tab at one place, drawn in one theme. */
export interface MobileTabPreviewSubject {
  tabId: string;
  location: WorkspaceTabLocation;
  themeId: string;
}

interface MobileTabPreview {
  location: WorkspaceTabLocation;
  themeId: string;
  image: string;
}

/** How close to the corners of an element a covering layer is looked for, in page units. */
const CORNER_INSET = 4;

/**
 * The last image of each tab's page, for the phone's tab switcher. Only the active tab is on screen, so its page is
 * copied while it shows and the copy stands for the tab once another takes its place. The images live only in memory:
 * they show the person's content, and a tab without one falls back to its icon.
 */
export class MobileTabPreviews {
  #previews = $state.raw<ReadonlyMap<string, MobileTabPreview>>(new Map());
  /** The copy whose result may be kept; a newer copy or a timeout moves past it. */
  #request = 0;

  /** The image of a tab's page, or null when it was never copied or shows another place or theme. */
  imageOf(tab: Pick<WorkspaceTab, "id" | "location">, themeId: string): string | null {
    const preview = this.#previews.get(tab.id);
    if (!preview || preview.themeId !== themeId || !sameTabLocation(preview.location, tab.location)) return null;
    return preview.image;
  }

  /** Forgets the images of tabs that are gone. */
  retain(tabIds: readonly string[]): void {
    const open = new Set(tabIds);
    const kept = [...this.#previews].filter(([id]) => open.has(id));
    if (kept.length < this.#previews.size) this.#previews = new Map(kept);
  }

  /**
   * Copies the page that shows now and keeps the image for `subject`. Resolves within `timeoutMs` and never rejects,
   * so a caller can wait for the copy before it covers the page. A result that arrives late, or once `stillShown` is
   * false, may show something else and is dropped.
   */
  async capture(
    subject: MobileTabPreviewSubject,
    take: () => Promise<string | null>,
    stillShown: () => boolean,
    timeoutMs: number,
  ): Promise<void> {
    const request = ++this.#request;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const expired = new Promise<null>((resolve) => {
      timer = setTimeout(() => resolve(null), timeoutMs);
    });
    const taken = take().catch((error: unknown) => {
      console.warn("Failed to copy a tab preview", error);
      return null;
    });
    const image = await Promise.race([taken, expired]);
    clearTimeout(timer);
    if (image === null || request !== this.#request || !stillShown()) return;
    this.#previews = new Map(this.#previews).set(subject.tabId, {
      location: subject.location,
      themeId: subject.themeId,
      image,
    });
  }
}

const previews = new MobileTabPreviews();

/** The tab previews of this app window. */
export function getMobileTabPreviews(): MobileTabPreviews {
  return previews;
}

/** Where `element` sits in the page, whose width `page` spans. */
export function viewSnapshotRegion(element: Element, page: Element): ViewSnapshotRegion {
  const rect = element.getBoundingClientRect();
  const pageRect = page.getBoundingClientRect();
  return {
    x: rect.left - pageRect.left,
    y: rect.top - pageRect.top,
    width: rect.width,
    height: rect.height,
    pageWidth: pageRect.width,
  };
}

/** Whether no sheet, dialog, or menu lies over the center or corners of `element`. */
export function showsUncovered(element: Element): boolean {
  const rect = element.getBoundingClientRect();
  if (rect.width <= CORNER_INSET * 2 || rect.height <= CORNER_INSET * 2) return false;
  const points: readonly (readonly [number, number])[] = [
    [rect.left + rect.width / 2, rect.top + rect.height / 2],
    [rect.left + CORNER_INSET, rect.top + CORNER_INSET],
    [rect.right - CORNER_INSET, rect.top + CORNER_INSET],
    [rect.left + CORNER_INSET, rect.bottom - CORNER_INSET],
    [rect.right - CORNER_INSET, rect.bottom - CORNER_INSET],
  ];
  return points.every(([x, y]) => element.contains(document.elementFromPoint(x, y)));
}
