import type { ViewSnapshotRegion } from "$lib/api/view-snapshot";
import { sameTabLocation, type WorkspaceTab, type WorkspaceTabLocation } from "$lib/workspace-tabs/model";
import { createMobileTabPreviewDatabase, type MobileTabPreview, type MobileTabPreviewStorage } from "./tab-preview-storage";

/** What a preview shows: one tab at one place, drawn in one theme. */
export interface MobileTabPreviewSubject {
  tabId: string;
  location: WorkspaceTabLocation;
  themeId: string;
}

/** How long an image stands for its tab after the page was last copied. */
export const TAB_PREVIEW_LIFETIME_MS = 7 * 24 * 60 * 60 * 1000;
/** How close to the corners of an element a covering layer is looked for, in page units. */
const CORNER_INSET = 4;

/**
 * The last image of each tab's page, for the phone's tab switcher. Only the active tab is on screen, so its page is
 * copied while it shows and the copy stands for the tab once another takes its place. The images show the person's
 * content, so they stay on this device and go when their tab closes or a week after they were copied. A tab without one
 * falls back to its icon.
 */
export class MobileTabPreviews {
  #previews = $state.raw<ReadonlyMap<string, MobileTabPreview>>(new Map());
  #open: ReadonlySet<string> = new Set();
  /** The copy whose result may be kept; a newer copy or a timeout moves past it. */
  #request = 0;
  readonly #storage: MobileTabPreviewStorage;

  constructor(storage: MobileTabPreviewStorage) {
    this.#storage = storage;
  }

  /** The image of a tab's page, or null when it was never copied, has expired, or shows another place or theme. */
  imageOf(tab: Pick<WorkspaceTab, "id" | "location">, themeId: string): string | null {
    const preview = this.#previews.get(tab.id);
    if (!preview || preview.themeId !== themeId || !sameTabLocation(preview.location, tab.location)) return null;
    return preview.capturedAtMs < oldestKept() ? null : preview.image;
  }

  /**
   * Follows the open tabs: forgets the images of tabs that closed since the last call and loads the stored images of
   * tabs that opened. Settles once the stored images are there, and never rejects.
   */
  async follow(tabIds: readonly string[]): Promise<void> {
    const before = this.#open;
    const open = new Set(tabIds);
    this.#open = open;
    const closed = [...before].filter((id) => !open.has(id));
    const opened = tabIds.filter((id) => !before.has(id));
    if (closed.some((id) => this.#previews.has(id))) {
      this.#previews = new Map([...this.#previews].filter(([id]) => open.has(id)));
    }
    await Promise.all([
      closed.length > 0 ? this.#stored("forget", this.#storage.remove(closed)) : undefined,
      opened.length > 0 ? this.#load(opened) : undefined,
    ]);
  }

  async #load(tabIds: readonly string[]): Promise<void> {
    await this.#stored("expire", this.#storage.removeOlderThan(oldestKept()));
    const stored = await this.#stored("load", this.#storage.read(tabIds));
    // A copy made while the stored one loaded is newer, and a tab may have closed meanwhile.
    const missing = stored?.filter(({ tabId }) => this.#open.has(tabId) && !this.#previews.has(tabId)) ?? [];
    if (missing.length === 0) return;
    this.#previews = new Map([...this.#previews, ...missing.map((preview) => [preview.tabId, preview] as const)]);
  }

  /** The outcome of a storage step, or undefined when it failed; the images in memory keep working without it. */
  async #stored<T>(step: string, work: Promise<T>): Promise<T | undefined> {
    try {
      return await work;
    } catch (error) {
      console.warn(`Failed to ${step} stored tab previews`, error);
      return undefined;
    }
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
    const preview: MobileTabPreview = { ...subject, image, capturedAtMs: Date.now() };
    this.#previews = new Map(this.#previews).set(subject.tabId, preview);
    // The caller may be waiting to cover the page, which storing the image must not hold up.
    void this.#stored("save", this.#storage.write(preview));
    void this.#stored("expire", this.#storage.removeOlderThan(oldestKept()));
  }
}

/** The copy time of the oldest image that has not expired. */
function oldestKept(): number {
  return Date.now() - TAB_PREVIEW_LIFETIME_MS;
}

const previews = new MobileTabPreviews(createMobileTabPreviewDatabase());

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
