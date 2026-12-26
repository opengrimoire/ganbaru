import { describe, expect, it } from "vitest";
import { parseMusicTabPage, parseYouTubeVideoMetadata } from "./music";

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
    expect(parseMusicTabPage({ title: "Mix", total: 12, items: [item] })).toEqual({
      title: "Mix",
      total: 12,
      items: [item],
    });
  });

  it("reads texts and counts of the wrong shape as unknown", () => {
    const read = parseMusicTabPage({
      title: 7,
      total: -1,
      items: [{ mediaId: "dQw4w9WgXcQ", title: {}, creator: undefined, imageId: 3, durationMs: 1.5 }],
    });
    expect(read).toEqual({
      title: null,
      total: null,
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
