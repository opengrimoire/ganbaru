import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { WorkspaceTabLocation } from "$lib/workspace-tabs/model";
import { MobileTabPreviews, type MobileTabPreviewSubject } from "./tab-previews.svelte";

const NOTES: WorkspaceTabLocation = { kind: "notes", projectId: null, item: { type: "notes-page", id: "page-1" } };
const OTHER_PAGE: WorkspaceTabLocation = { kind: "notes", projectId: null, item: { type: "notes-page", id: "page-2" } };
const SUBJECT: MobileTabPreviewSubject = { tabId: "a", location: NOTES, themeId: "dark" };
const shown = (): boolean => true;

describe("MobileTabPreviews", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("keeps an image for the tab, place, and theme it was copied from", async () => {
    const previews = new MobileTabPreviews();
    await previews.capture(SUBJECT, () => Promise.resolve("image"), shown, 100);

    expect(previews.imageOf({ id: "a", location: { ...NOTES } }, "dark")).toBe("image");
    expect(previews.imageOf({ id: "a", location: OTHER_PAGE }, "dark")).toBeNull();
    expect(previews.imageOf({ id: "a", location: null }, "dark")).toBeNull();
    expect(previews.imageOf({ id: "a", location: NOTES }, "light")).toBeNull();
    expect(previews.imageOf({ id: "b", location: NOTES }, "dark")).toBeNull();
  });

  it("stops waiting at the timeout and drops the late image", async () => {
    const previews = new MobileTabPreviews();
    let finish: (image: string) => void = () => undefined;
    const capture = previews.capture(SUBJECT, () => new Promise((resolve) => { finish = resolve; }), shown, 100);

    await vi.advanceTimersByTimeAsync(100);
    await capture;
    finish("late");
    await vi.advanceTimersByTimeAsync(0);

    expect(previews.imageOf({ id: "a", location: NOTES }, "dark")).toBeNull();
  });

  it("drops an image a newer copy replaced while it was under way", async () => {
    const previews = new MobileTabPreviews();
    let finish: (image: string) => void = () => undefined;
    const older = previews.capture(SUBJECT, () => new Promise((resolve) => { finish = resolve; }), shown, 100);
    await previews.capture(SUBJECT, () => Promise.resolve("newer"), shown, 100);
    finish("older");
    await older;

    expect(previews.imageOf({ id: "a", location: NOTES }, "dark")).toBe("newer");
  });

  it("drops an image of a page that was covered or left meanwhile", async () => {
    const previews = new MobileTabPreviews();
    await previews.capture(SUBJECT, () => Promise.resolve("image"), () => false, 100);

    expect(previews.imageOf({ id: "a", location: NOTES }, "dark")).toBeNull();
  });

  it("keeps the earlier image when a copy fails or is refused", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => undefined);
    const previews = new MobileTabPreviews();
    await previews.capture(SUBJECT, () => Promise.resolve("image"), shown, 100);
    await previews.capture(SUBJECT, () => Promise.reject(new Error("no surface")), shown, 100);
    await previews.capture(SUBJECT, () => Promise.resolve(null), shown, 100);

    expect(previews.imageOf({ id: "a", location: NOTES }, "dark")).toBe("image");
    expect(warn).toHaveBeenCalledTimes(1);
  });

  it("forgets the images of closed tabs", async () => {
    const previews = new MobileTabPreviews();
    await previews.capture(SUBJECT, () => Promise.resolve("a"), shown, 100);
    await previews.capture({ ...SUBJECT, tabId: "b" }, () => Promise.resolve("b"), shown, 100);
    previews.retain(["b"]);

    expect(previews.imageOf({ id: "a", location: NOTES }, "dark")).toBeNull();
    expect(previews.imageOf({ id: "b", location: NOTES }, "dark")).toBe("b");
  });
});
