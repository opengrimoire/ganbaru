import { describe, expect, it } from "vitest";
import { parseMusicTabPage, parseMusicTabReadProgress, parseYouTubeVideoMetadata } from "./music";

describe("YouTube video metadata", () => {
  it("keeps the texts of a found video and the plain statuses", () => {
    const found = { status: "found", title: "Song", channel: "Artist" };
    expect(parseYouTubeVideoMetadata(found)).toEqual(found);
    expect(parseYouTubeVideoMetadata({ status: "restricted" })).toEqual({ status: "restricted" });
  });

  it.each([null, { status: "found", title: "Song" }, { status: "blocked" }])("refuses %j", (value) => {
    expect(() => parseYouTubeVideoMetadata(value)).toThrow("Invalid YouTube video");
  });
});

describe("music tab page", () => {
  it("keeps the texts and counts of a complete answer", () => {
    const item = { mediaId: "dQw4w9WgXcQ", title: "Song", creator: "Artist", imageId: null, durationMs: 213_000 };
    expect(parseMusicTabPage({ title: "Mix", imageId: "cover", total: 12, end: "stalled", items: [item] })).toEqual({
      title: "Mix",
      imageId: "cover",
      total: 12,
      end: "stalled",
      items: [item],
    });
  });

  it("reads texts and counts of the wrong shape as unknown", () => {
    const read = parseMusicTabPage({
      title: 7,
      imageId: {},
      total: -1,
      end: "bored",
      items: [{ mediaId: "dQw4w9WgXcQ", title: {}, creator: undefined, imageId: 3, durationMs: 1.5 }],
    });
    expect(read).toEqual({
      title: null,
      imageId: null,
      total: null,
      end: null,
      items: [{ mediaId: "dQw4w9WgXcQ", title: null, creator: null, imageId: null, durationMs: null }],
    });
  });

  it.each([
    ["no object", null],
    ["no item list", { title: "Mix", total: 1 }],
    ["an item without an ID", { items: [{ title: "Song" }] }],
    ["an item that is no object", { items: ["dQw4w9WgXcQ"] }],
  ])("refuses an answer with %s", (_, value) => {
    expect(() => parseMusicTabPage(value)).toThrow("Invalid music tab page");
  });
});

describe("music tab read progress", () => {
  it("keeps both phases of a read", () => {
    expect(parseMusicTabReadProgress({ phase: "connecting" })).toEqual({ phase: "connecting" });
    const reading = { phase: "reading", read: 30, total: 47, hidden: true };
    expect(parseMusicTabReadProgress(reading)).toEqual(reading);
  });

  it("reads a total that the page did not state as unknown", () => {
    expect(parseMusicTabReadProgress({ phase: "reading", read: 0, total: null, hidden: false }))
      .toEqual({ phase: "reading", read: 0, total: null, hidden: false });
  });

  it.each([null, "reading", { phase: "done" }, { phase: "reading", read: -1 }, { phase: "reading" }])("ignores %j", (value) => {
    expect(parseMusicTabReadProgress(value)).toBeNull();
  });
});
