import { describe, expect, it } from "vitest";
import { parseYouTubePlaylistRead, parseYouTubeVideoMetadata } from "./music";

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

describe("YouTube playlist read", () => {
  it("keeps the texts and counts of a complete answer", () => {
    const video = { videoId: "dQw4w9WgXcQ", title: "Song", channel: "Artist", durationMs: 213_000 };
    expect(parseYouTubePlaylistRead({ title: "Mix", total: 12, videos: [video] })).toEqual({
      title: "Mix",
      total: 12,
      videos: [video],
    });
  });

  it("reads texts and counts of the wrong shape as unknown", () => {
    const read = parseYouTubePlaylistRead({
      title: 7,
      total: -1,
      videos: [{ videoId: "dQw4w9WgXcQ", title: {}, channel: undefined, durationMs: 1.5 }],
    });
    expect(read).toEqual({
      title: null,
      total: null,
      videos: [{ videoId: "dQw4w9WgXcQ", title: null, channel: null, durationMs: null }],
    });
  });

  it.each([
    ["no object", null],
    ["no video list", { title: "Mix", total: 1 }],
    ["a video without an ID", { videos: [{ title: "Song" }] }],
    ["a video that is no object", { videos: ["dQw4w9WgXcQ"] }],
  ])("refuses an answer with %s", (_, value) => {
    expect(() => parseYouTubePlaylistRead(value)).toThrow("Invalid YouTube playlist");
  });
});
