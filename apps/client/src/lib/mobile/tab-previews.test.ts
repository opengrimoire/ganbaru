import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { WorkspaceTabLocation } from "$lib/workspace-tabs/model";
import { parseMobileTabPreview, type MobileTabPreview, type MobileTabPreviewStorage } from "./tab-preview-storage";
import { MobileTabPreviews, TAB_PREVIEW_LIFETIME_MS, type MobileTabPreviewSubject } from "./tab-previews.svelte";

const NOTES: WorkspaceTabLocation = { kind: "notes", projectId: null, item: { type: "notes-page", id: "page-1" } };
const OTHER_PAGE: WorkspaceTabLocation = { kind: "notes", projectId: null, item: { type: "notes-page", id: "page-2" } };
const SUBJECT: MobileTabPreviewSubject = { tabId: "a", location: NOTES, themeId: "dark" };
const shown = (): boolean => true;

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
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("keeps an image for the tab, place, and theme it was copied from", async () => {
    const previews = new MobileTabPreviews(new MemoryStorage());
    await previews.capture(SUBJECT, () => Promise.resolve("image"), shown, 100);

    expect(previews.imageOf({ id: "a", location: { ...NOTES } }, "dark")).toBe("image");
    expect(previews.imageOf({ id: "a", location: OTHER_PAGE }, "dark")).toBeNull();
    expect(previews.imageOf({ id: "a", location: null }, "dark")).toBeNull();
    expect(previews.imageOf({ id: "a", location: NOTES }, "light")).toBeNull();
    expect(previews.imageOf({ id: "b", location: NOTES }, "dark")).toBeNull();
  });

  it("stops waiting at the timeout and drops the late image", async () => {
    const previews = new MobileTabPreviews(new MemoryStorage());
    let finish: (image: string) => void = () => undefined;
    const capture = previews.capture(SUBJECT, () => new Promise((resolve) => { finish = resolve; }), shown, 100);

    await vi.advanceTimersByTimeAsync(100);
    await capture;
    finish("late");
    await vi.advanceTimersByTimeAsync(0);

    expect(previews.imageOf({ id: "a", location: NOTES }, "dark")).toBeNull();
  });

  it("drops an image a newer copy replaced while it was under way", async () => {
    const previews = new MobileTabPreviews(new MemoryStorage());
    let finish: (image: string) => void = () => undefined;
    const older = previews.capture(SUBJECT, () => new Promise((resolve) => { finish = resolve; }), shown, 100);
    await previews.capture(SUBJECT, () => Promise.resolve("newer"), shown, 100);
    finish("older");
    await older;

    expect(previews.imageOf({ id: "a", location: NOTES }, "dark")).toBe("newer");
  });

  it("drops an image of a page that was covered or left meanwhile", async () => {
    const previews = new MobileTabPreviews(new MemoryStorage());
    await previews.capture(SUBJECT, () => Promise.resolve("image"), () => false, 100);

    expect(previews.imageOf({ id: "a", location: NOTES }, "dark")).toBeNull();
  });

  it("keeps the earlier image when a copy fails or is refused", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => undefined);
    const previews = new MobileTabPreviews(new MemoryStorage());
    await previews.capture(SUBJECT, () => Promise.resolve("image"), shown, 100);
    await previews.capture(SUBJECT, () => Promise.reject(new Error("no surface")), shown, 100);
    await previews.capture(SUBJECT, () => Promise.resolve(null), shown, 100);

    expect(previews.imageOf({ id: "a", location: NOTES }, "dark")).toBe("image");
    expect(warn).toHaveBeenCalledTimes(1);
  });

  it("forgets the images of closed tabs, in storage too", async () => {
    const storage = new MemoryStorage();
    const previews = new MobileTabPreviews(storage);
    await previews.follow(["a", "b"]);
    await previews.capture(SUBJECT, () => Promise.resolve("a"), shown, 100);
    await previews.capture({ ...SUBJECT, tabId: "b" }, () => Promise.resolve("b"), shown, 100);
    await previews.follow(["b"]);

    expect(previews.imageOf({ id: "a", location: NOTES }, "dark")).toBeNull();
    expect(previews.imageOf({ id: "b", location: NOTES }, "dark")).toBe("b");
    expect([...storage.previews.keys()]).toEqual(["b"]);
  });

  it("shows the images again after the app restarts, also for tabs restored after a starting tab", async () => {
    const storage = new MemoryStorage();
    await new MobileTabPreviews(storage).capture(SUBJECT, () => Promise.resolve("image"), shown, 100);

    const restarted = new MobileTabPreviews(storage);
    await restarted.follow(["starting"]);
    expect(storage.previews.has("a")).toBe(true);
    await restarted.follow(["a"]);

    expect(restarted.imageOf({ id: "a", location: NOTES }, "dark")).toBe("image");
    expect(restarted.imageOf({ id: "a", location: OTHER_PAGE }, "dark")).toBeNull();
  });

  it("expires an image a week after its page was last copied", async () => {
    const storage = new MemoryStorage();
    const previews = new MobileTabPreviews(storage);
    await previews.follow(["a"]);
    await previews.capture(SUBJECT, () => Promise.resolve("old"), shown, 100);
    vi.advanceTimersByTime(TAB_PREVIEW_LIFETIME_MS - 1);
    await previews.capture(SUBJECT, () => Promise.resolve("image"), shown, 100);
    vi.advanceTimersByTime(TAB_PREVIEW_LIFETIME_MS);
    expect(previews.imageOf({ id: "a", location: NOTES }, "dark")).toBe("image");

    vi.advanceTimersByTime(1);
    expect(previews.imageOf({ id: "a", location: NOTES }, "dark")).toBeNull();
    await new MobileTabPreviews(storage).follow(["b"]);
    expect(storage.previews.size).toBe(0);
  });

  it("keeps a copy made while the stored image was loading", async () => {
    const storage = new MemoryStorage();
    storage.previews.set("a", { ...SUBJECT, image: "stored", capturedAtMs: Date.now() });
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
    await previews.capture(SUBJECT, () => Promise.resolve("newer"), shown, 100);
    load();
    await following;

    expect(previews.imageOf({ id: "a", location: NOTES }, "dark")).toBe("newer");
  });

  it("keeps working from memory when storage fails", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => undefined);
    const failing = (): Promise<never> => Promise.reject(new Error("no storage"));
    const previews = new MobileTabPreviews({ read: failing, write: failing, remove: failing, removeOlderThan: failing });
    await previews.follow(["a", "b"]);
    await previews.capture(SUBJECT, () => Promise.resolve("image"), shown, 100);
    await previews.follow(["a"]);

    expect(previews.imageOf({ id: "a", location: NOTES }, "dark")).toBe("image");
  });
});

describe("parseMobileTabPreview", () => {
  const STORED = { ...SUBJECT, image: "data:image/jpeg;base64,AAAA", capturedAtMs: 1 };

  it("reads what was stored", () => {
    expect(parseMobileTabPreview(STORED)).toEqual(STORED);
  });

  it.each([
    ["nothing", undefined],
    ["a place of another kind", { ...STORED, location: { kind: "gone" } }],
    ["an image from elsewhere", { ...STORED, image: "https://example.com/a.jpg" }],
    ["no copy time", { ...STORED, capturedAtMs: Number.NaN }],
    ["no theme", { ...STORED, themeId: null }],
  ])("rejects %s", (_name, value) => {
    expect(parseMobileTabPreview(value)).toBeNull();
  });
});
