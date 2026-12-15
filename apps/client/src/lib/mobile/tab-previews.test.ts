import { invoke } from "@tauri-apps/api/core";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { takeViewSnapshot } from "$lib/api/view-snapshot";
import { MAX_WORKSPACE_TABS, type WorkspaceTab, type WorkspaceTabLocation } from "$lib/workspace-tabs/model";
import { parseMobileTabPreview, upgradePreviewDatabase, type MobileTabPreview, type MobileTabPreviewStorage } from "./tab-preview-storage";
import { MobileTabPreviews, TAB_PREVIEW_FRESH_MS, TAB_PREVIEW_LIFETIME_MS, type MobileTabPreviewSubject } from "./tab-previews.svelte";

const NOTES: WorkspaceTabLocation = { kind: "notes", projectId: null, item: { type: "notes-page", id: "page-1" } };
const OTHER_PAGE: WorkspaceTabLocation = { kind: "notes", projectId: null, item: { type: "notes-page", id: "page-2" } };
const SUBJECT: MobileTabPreviewSubject = { tabId: "a", location: NOTES, themeId: "dark" };
const shown = (): boolean => true;

/** The images behind the object URLs that were created and not yet revoked. */
const liveImages = new Map<string, Blob>();

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

function jpeg(content: string): Blob {
  return new Blob([content], { type: "image/jpeg" });
}

function copy(content: string): () => Promise<Blob> {
  return () => Promise.resolve(jpeg(content));
}

/** The content of the image a tab's card would show, or null without one. */
async function shownImage(
  previews: MobileTabPreviews, tab: Pick<WorkspaceTab, "id" | "location">, themeId = "dark",
): Promise<string | null> {
  const url = previews.imageOf(tab, themeId);
  const image = url === null ? undefined : liveImages.get(url);
  return image ? await image.text() : null;
}

/** Stored previews that outlive a `MobileTabPreviews`, as the device's storage outlives the app process. */
class MemoryStorage implements MobileTabPreviewStorage {
  readonly previews = new Map<string, MobileTabPreview>();

  async read(tabIds: readonly string[]): Promise<MobileTabPreview[]> {
    return tabIds.flatMap((id) => this.previews.get(id) ?? []);
  }

  async write(preview: MobileTabPreview): Promise<void> {
    this.previews.set(preview.tabId, preview);
  }

  async remove(tabIds: readonly string[]): Promise<void> {
    for (const id of tabIds) this.previews.delete(id);
  }

  async removeOlderThan(capturedAtMs: number): Promise<void> {
    for (const [id, preview] of this.previews) if (preview.capturedAtMs < capturedAtMs) this.previews.delete(id);
  }
}

describe("MobileTabPreviews", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    liveImages.clear();
    let nextUrl = 0;
    vi.spyOn(URL, "createObjectURL").mockImplementation((image) => {
      const url = `blob:preview/${nextUrl += 1}`;
      liveImages.set(url, image as Blob);
      return url;
    });
    vi.spyOn(URL, "revokeObjectURL").mockImplementation((url) => {
      liveImages.delete(url);
    });
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("keeps an image for the tab, place, and theme it was copied from", async () => {
    const previews = new MobileTabPreviews(new MemoryStorage());
    await previews.capture(SUBJECT, copy("image"), shown, 100);

    expect(await shownImage(previews, { id: "a", location: { ...NOTES } })).toBe("image");
    expect(previews.imageOf({ id: "a", location: OTHER_PAGE }, "dark")).toBeNull();
    expect(previews.imageOf({ id: "a", location: null }, "dark")).toBeNull();
    expect(previews.imageOf({ id: "a", location: NOTES }, "light")).toBeNull();
    expect(previews.imageOf({ id: "b", location: NOTES }, "dark")).toBeNull();
  });

  it("stops waiting at the timeout and drops the late image", async () => {
    const previews = new MobileTabPreviews(new MemoryStorage());
    let finish: (image: Blob) => void = () => undefined;
    const capture = previews.capture(SUBJECT, () => new Promise((resolve) => { finish = resolve; }), shown, 100);

    await vi.advanceTimersByTimeAsync(100);
    await capture;
    finish(jpeg("late"));
    await vi.advanceTimersByTimeAsync(0);

    expect(previews.imageOf({ id: "a", location: NOTES }, "dark")).toBeNull();
  });

  it("drops an image a newer copy replaced while it was under way", async () => {
    const previews = new MobileTabPreviews(new MemoryStorage());
    let finish: (image: Blob) => void = () => undefined;
    const older = previews.capture(SUBJECT, () => new Promise((resolve) => { finish = resolve; }), shown, 100);
    await previews.capture(SUBJECT, copy("newer"), shown, 100);
    finish(jpeg("older"));
    await older;

    expect(await shownImage(previews, { id: "a", location: NOTES })).toBe("newer");
  });

  it("drops an image of a page that was covered or left meanwhile", async () => {
    const previews = new MobileTabPreviews(new MemoryStorage());
    await previews.capture(SUBJECT, copy("image"), () => false, 100);

    expect(previews.imageOf({ id: "a", location: NOTES }, "dark")).toBeNull();
  });

  it("keeps the earlier image when a copy fails or is refused", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => undefined);
    const previews = new MobileTabPreviews(new MemoryStorage());
    await previews.capture(SUBJECT, copy("image"), shown, 100);
    await previews.capture(SUBJECT, () => Promise.reject(new Error("no surface")), shown, 100);
    await previews.capture(SUBJECT, () => Promise.resolve(null), shown, 100);

    expect(await shownImage(previews, { id: "a", location: NOTES })).toBe("image");
    expect(warn).toHaveBeenCalledTimes(1);
  });

  it("forgets the images of closed tabs, in storage too", async () => {
    const storage = new MemoryStorage();
    const previews = new MobileTabPreviews(storage);
    await previews.follow(["a", "b"]);
    await previews.capture(SUBJECT, copy("a"), shown, 100);
    await previews.capture({ ...SUBJECT, tabId: "b" }, copy("b"), shown, 100);
    await previews.follow(["b"]);

    expect(previews.imageOf({ id: "a", location: NOTES }, "dark")).toBeNull();
    expect(await shownImage(previews, { id: "b", location: NOTES })).toBe("b");
    expect([...storage.previews.keys()]).toEqual(["b"]);
  });

  it("releases the images in memory on a memory trim and restores them from storage", async () => {
    const storage = new MemoryStorage();
    const previews = new MobileTabPreviews(storage);
    await previews.follow(["a", "b"]);
    await previews.capture(SUBJECT, copy("a"), shown, 100);

    previews.release();
    expect(liveImages.size).toBe(0);
    expect(previews.imageOf({ id: "a", location: NOTES }, "dark")).toBeNull();
    expect(previews.hasFreshCopy(SUBJECT)).toBe(false);
    expect([...storage.previews.keys()]).toEqual(["a"]);

    await previews.restore();
    expect(await shownImage(previews, { id: "a", location: NOTES })).toBe("a");
    expect(liveImages.size).toBe(1);
  });

  it("shows the images again after the app restarts, also for tabs restored after a starting tab", async () => {
    const storage = new MemoryStorage();
    await new MobileTabPreviews(storage).capture(SUBJECT, copy("image"), shown, 100);

    const restarted = new MobileTabPreviews(storage);
    await restarted.follow(["starting"]);
    expect(storage.previews.has("a")).toBe(true);
    await restarted.follow(["a"]);

    expect(await shownImage(restarted, { id: "a", location: NOTES })).toBe("image");
    expect(restarted.imageOf({ id: "a", location: OTHER_PAGE }, "dark")).toBeNull();
  });

  it("expires an image a week after its page was last copied", async () => {
    const storage = new MemoryStorage();
    const previews = new MobileTabPreviews(storage);
    await previews.follow(["a"]);
    await previews.capture(SUBJECT, copy("old"), shown, 100);
    vi.advanceTimersByTime(TAB_PREVIEW_LIFETIME_MS - 1);
    await previews.capture(SUBJECT, copy("image"), shown, 100);
    vi.advanceTimersByTime(TAB_PREVIEW_LIFETIME_MS);
    expect(await shownImage(previews, { id: "a", location: NOTES })).toBe("image");

    vi.advanceTimersByTime(1);
    expect(previews.imageOf({ id: "a", location: NOTES }, "dark")).toBeNull();
    await new MobileTabPreviews(storage).follow(["b"]);
    await vi.advanceTimersByTimeAsync(0);
    expect(storage.previews.size).toBe(0);
  });

  it("keeps a copy made while the stored image was loading", async () => {
    const storage = new MemoryStorage();
    storage.previews.set("a", { ...SUBJECT, image: jpeg("stored"), capturedAtMs: Date.now() });
    let load: () => void = () => undefined;
    const read = storage.read.bind(storage);
    storage.read = async (ids) => {
      const stored = await read(ids);
      await new Promise<void>((resolve) => { load = resolve; });
      return stored;
    };
    const previews = new MobileTabPreviews(storage);
    const following = previews.follow(["a"]);
    await vi.advanceTimersByTimeAsync(0);
    await previews.capture(SUBJECT, copy("newer"), shown, 100);
    load();
    await following;

    expect(await shownImage(previews, { id: "a", location: NOTES })).toBe("newer");
  });

  it("keeps working from memory when storage fails", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => undefined);
    const failing = (): Promise<never> => Promise.reject(new Error("no storage"));
    const previews = new MobileTabPreviews({ read: failing, write: failing, remove: failing, removeOlderThan: failing });
    await previews.follow(["a", "b"]);
    await previews.capture(SUBJECT, copy("image"), shown, 100);
    await previews.follow(["a"]);

    expect(await shownImage(previews, { id: "a", location: NOTES })).toBe("image");
  });

  it("shows every stored preview of a full strip after a start, holding addresses instead of image data", async () => {
    const storage = new MemoryStorage();
    const tabs = Array.from({ length: MAX_WORKSPACE_TABS }, (_, index) => ({ id: `tab-${index}`, location: NOTES }));
    // About what a dense page weighs at the width the phone copies.
    const content = "x".repeat(40_000);
    for (const { id } of tabs) {
      storage.previews.set(id, { ...SUBJECT, tabId: id, image: jpeg(content), capturedAtMs: Date.now() });
    }
    const previews = new MobileTabPreviews(storage);
    await previews.follow(tabs.map(({ id }) => id));

    const urls = tabs.map((tab) => previews.imageOf(tab, "dark"));
    expect(new Set(urls).size).toBe(MAX_WORKSPACE_TABS);
    expect(urls.every((url) => url?.startsWith("blob:") && liveImages.get(url)?.size === content.length)).toBe(true);
    const heldCharacters = urls.reduce((total, url) => total + (url?.length ?? 0), 0);
    const asDataUrls = MAX_WORKSPACE_TABS * Math.ceil(content.length / 3) * 4;
    console.info(`[bench] MO9 preview characters held for ${MAX_WORKSPACE_TABS} tabs: ${heldCharacters}, as data URLs ${asDataUrls}`);
    expect(heldCharacters).toBeLessThan(MAX_WORKSPACE_TABS * 100);
  });

  it("releases an image once its page is copied again and once its tab closes", async () => {
    const previews = new MobileTabPreviews(new MemoryStorage());
    const tab = { id: "a", location: NOTES };
    await previews.follow(["a", "b"]);
    await previews.capture(SUBJECT, copy("first"), shown, 100);
    await previews.capture({ ...SUBJECT, tabId: "b" }, copy("b"), shown, 100);
    const first = previews.imageOf(tab, "dark") ?? "";
    const other = previews.imageOf({ ...tab, id: "b" }, "dark") ?? "";
    await previews.capture(SUBJECT, copy("second"), shown, 100);
    const second = previews.imageOf(tab, "dark") ?? "";

    expect(liveImages.has(first)).toBe(false);
    expect(liveImages.has(second)).toBe(true);
    await previews.follow(["b"]);
    expect(liveImages.has(second)).toBe(false);
    expect(liveImages.has(other)).toBe(true);
  });

  it("looks for expired images once, not on every copy", async () => {
    const storage = new MemoryStorage();
    const expire = vi.spyOn(storage, "removeOlderThan");
    const previews = new MobileTabPreviews(storage);
    await previews.follow(["a"]);
    for (let round = 0; round < 3; round += 1) await previews.capture(SUBJECT, copy("image"), shown, 100);
    await previews.follow(["a", "b"]);
    await vi.advanceTimersByTimeAsync(0);

    expect(expire).toHaveBeenCalledTimes(1);
  });

  it("calls a copy fresh only for a moment, for the same place and theme, and until another page is copied", async () => {
    const previews = new MobileTabPreviews(new MemoryStorage());
    expect(previews.hasFreshCopy(SUBJECT)).toBe(false);
    await previews.capture(SUBJECT, copy("image"), shown, 100);

    expect(previews.hasFreshCopy(SUBJECT)).toBe(true);
    expect(previews.hasFreshCopy({ ...SUBJECT, location: OTHER_PAGE })).toBe(false);
    expect(previews.hasFreshCopy({ ...SUBJECT, themeId: "light" })).toBe(false);
    vi.advanceTimersByTime(TAB_PREVIEW_FRESH_MS);
    expect(previews.hasFreshCopy(SUBJECT)).toBe(false);

    await previews.capture(SUBJECT, copy("image"), shown, 100);
    await previews.capture({ ...SUBJECT, tabId: "b" }, copy("b"), shown, 100);
    expect(previews.hasFreshCopy(SUBJECT)).toBe(false);
  });
});

describe("takeViewSnapshot", () => {
  const REGION = { x: 0, y: 0, width: 10, height: 10, pageWidth: 10 };

  it("returns the bytes the command sends as a JPEG image, and null for no bytes", async () => {
    vi.mocked(invoke).mockResolvedValueOnce(new Uint8Array([1, 2, 3]).buffer).mockResolvedValueOnce(new ArrayBuffer(0));
    const image = await takeViewSnapshot(REGION);
    expect(image?.type).toBe("image/jpeg");
    expect(image?.size).toBe(3);
    expect(await takeViewSnapshot(REGION)).toBeNull();
  });

  it("rejects an image sent as a string", async () => {
    vi.mocked(invoke).mockResolvedValueOnce("data:image/jpeg;base64,AAAA");
    await expect(takeViewSnapshot(REGION)).rejects.toThrow("ArrayBuffer");
  });
});

describe("parseMobileTabPreview", () => {
  const STORED = { ...SUBJECT, image: jpeg("stored"), capturedAtMs: 1 };

  it("reads what was stored", () => {
    expect(parseMobileTabPreview(STORED)).toEqual(STORED);
  });

  it.each([
    ["nothing", undefined],
    ["a place of another kind", { ...STORED, location: { kind: "gone" } }],
    ["an image stored as a data URL", { ...STORED, image: "data:image/jpeg;base64,AAAA" }],
    ["an image of another type", { ...STORED, image: new Blob(["<svg/>"], { type: "image/svg+xml" }) }],
    ["no copy time", { ...STORED, capturedAtMs: Number.NaN }],
    ["no theme", { ...STORED, themeId: null }],
  ])("rejects %s", (_name, value) => {
    expect(parseMobileTabPreview(value)).toBeNull();
  });
});

describe("upgradePreviewDatabase", () => {
  it.each([
    ["a new database", [], ["create previews"]],
    ["previews stored as data URLs", ["previews"], ["delete previews", "create previews"]],
  ])("starts an empty store over %s", (_name, stores, expected) => {
    const changes: string[] = [];
    upgradePreviewDatabase({
      objectStoreNames: { contains: (name: string) => stores.includes(name) } as unknown as DOMStringList,
      deleteObjectStore: (name) => { changes.push(`delete ${name}`); },
      createObjectStore: (name) => {
        changes.push(`create ${name}`);
        return { createIndex: () => undefined } as unknown as IDBObjectStore;
      },
    });
    expect(changes).toEqual(expected);
  });
});
