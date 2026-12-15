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
/** How long after a copy the same page, shown again, needs no other. */
export const TAB_PREVIEW_FRESH_MS = 30 * 1000;
/** How close to the corners of an element a covering layer is looked for, in page units. */
const CORNER_INSET = 4;

/** A preview as the switcher shows it: its image is an object URL, so the bytes stay out of the script heap. */
interface ShownPreview extends Omit<MobileTabPreview, "tabId" | "image"> {
  url: string;
}

/** Runs `work` once the page has nothing more urgent to do. */
function atIdle(work: () => void): void {
  if ("requestIdleCallback" in globalThis) requestIdleCallback(work);
  else setTimeout(work, 0);
}

function shownPreview({ location, themeId, capturedAtMs, image }: MobileTabPreview): ShownPreview {
  return { location, themeId, capturedAtMs, url: URL.createObjectURL(image) };
}

/**
 * The last image of each tab's page, for the phone's tab switcher. Only the active tab is on screen, so its page is
 * copied while it shows and the copy stands for the tab once another takes its place. The images show the person's
 * content, so they stay on this device and go when their tab closes or a week after they were copied. A tab without one
 * falls back to its icon.
 */
export class MobileTabPreviews {
  #previews = $state.raw<ReadonlyMap<string, ShownPreview>>(new Map());
  #open: ReadonlySet<string> = new Set();
  /** The copy whose result may be kept; a newer copy or a timeout moves past it. */
  #request = 0;
  /** The tab whose page was copied last. */
  #lastCopiedTabId: string | null = null;
  #expiryScheduled = false;
  readonly #storage: MobileTabPreviewStorage;

  constructor(storage: MobileTabPreviewStorage) {
    this.#storage = storage;
  }

  /**
   * The address of the image of a tab's page, or null when it was never copied, has expired, or shows another place or
   * theme. It stays valid until the tab closes or its page is copied again.
   */
  imageOf(tab: Pick<WorkspaceTab, "id" | "location">, themeId: string): string | null {
    const preview = this.#previews.get(tab.id);
    if (!preview || preview.themeId !== themeId || !sameTabLocation(preview.location, tab.location)) return null;
    return preview.capturedAtMs < oldestKept() ? null : preview.url;
  }

  /** Whether the page of `subject` was copied moments ago and no other page has been copied since. */
  hasFreshCopy({ tabId, location, themeId }: MobileTabPreviewSubject): boolean {
    const preview = this.#previews.get(tabId);
    return this.#lastCopiedTabId === tabId && preview !== undefined && Date.now() - preview.capturedAtMs < TAB_PREVIEW_FRESH_MS
      && this.imageOf({ id: tabId, location }, themeId) !== null;
  }

  /** Shows `next` instead of the current previews and releases the images that left. */
  #show(next: ReadonlyMap<string, ShownPreview>): void {
    const before = this.#previews;
    this.#previews = next;
    for (const [tabId, { url }] of before) {
      if (next.get(tabId)?.url !== url) URL.revokeObjectURL(url);
    }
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
      this.#show(new Map([...this.#previews].filter(([id]) => open.has(id))));
    }
    await Promise.all([
      closed.length > 0 ? this.#stored("forget", this.#storage.remove(closed)) : undefined,
      opened.length > 0 ? this.#load(opened) : undefined,
    ]);
    this.#expireOnce();
  }

  /** Lets go of every image in memory, for a memory trim. The stored copies stay for `restore`. */
  release(): void {
    this.#request += 1;
    this.#lastCopiedTabId = null;
    this.#show(new Map());
  }

  /** Loads the stored images of the open tabs back after `release`. Settles once they are there, and never rejects. */
  async restore(): Promise<void> {
    if (this.#open.size > 0) await this.#load([...this.#open]);
  }

  /** Deletes the stored images that expired, whichever tab they belong to, once in the life of the app process. */
  #expireOnce(): void {
    if (this.#expiryScheduled) return;
    this.#expiryScheduled = true;
    atIdle(() => void this.#stored("expire", this.#storage.removeOlderThan(oldestKept())));
  }

  async #load(tabIds: readonly string[]): Promise<void> {
    const stored = await this.#stored("load", this.#storage.read(tabIds));
    // A copy made while the stored one loaded is newer, and a tab may have closed meanwhile.
    const missing = stored?.filter(({ tabId, capturedAtMs }) =>
      this.#open.has(tabId) && !this.#previews.has(tabId) && capturedAtMs >= oldestKept()) ?? [];
    if (missing.length === 0) return;
    this.#show(new Map([
      ...this.#previews,
      ...missing.map((preview) => [preview.tabId, shownPreview(preview)] as const),
    ]));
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
    take: () => Promise<Blob | null>,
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
    this.#show(new Map(this.#previews).set(subject.tabId, shownPreview(preview)));
    this.#lastCopiedTabId = subject.tabId;
    // The caller may be waiting to cover the page, which storing the image must not hold up.
    void this.#stored("save", this.#storage.write(preview));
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
