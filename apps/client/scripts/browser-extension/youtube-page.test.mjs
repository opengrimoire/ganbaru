import { describe, expect, it } from "vitest";

import {
  firstPlaylistVideo,
  isPlaylistId,
  isVideoId,
  pageText,
  playlistIdFromUrl,
  playlistUrl,
  readPlaylistPanel,
  videoIdFromUrl,
  watchUrl,
} from "../../../../extensions/chromium/youtube-page.js";

const VIDEO = "dQw4w9WgXcQ";
const OTHER_VIDEO = "jNQXAC9IVRw";

function panelVideo(videoId, overrides = {}) {
  return {
    playlistPanelVideoRenderer: {
      videoId,
      title: { simpleText: "Song" },
      shortBylineText: { runs: [{ text: "Artist" }, { text: " Music" }] },
      lengthText: { simpleText: "2:58" },
      ...overrides,
    },
  };
}

function watchPage(playlist) {
  return { contents: { twoColumnWatchNextResults: { playlist: { playlist } } } };
}

describe("YouTube page addresses", () => {
  it("reads the video only from a watch page on the exact YouTube origin", () => {
    expect(videoIdFromUrl(watchUrl(VIDEO))).toBe(VIDEO);
    expect(videoIdFromUrl(watchUrl(VIDEO, "PL12"))).toBe(VIDEO);
    expect(videoIdFromUrl(`https://www.youtube.com/shorts/${VIDEO}`)).toBeNull();
    expect(videoIdFromUrl(`https://www.youtube.com.example.com/watch?v=${VIDEO}`)).toBeNull();
    expect(videoIdFromUrl(`https://user@evil.example/watch?v=${VIDEO}`)).toBeNull();
    expect(videoIdFromUrl(`http://www.youtube.com/watch?v=${VIDEO}`)).toBeNull();
    expect(videoIdFromUrl("https://www.youtube.com/watch?v=short")).toBeNull();
    expect(videoIdFromUrl(undefined)).toBeNull();
    expect(videoIdFromUrl("not a url")).toBeNull();
  });

  it("reads the playlist from playlist and watch pages", () => {
    expect(playlistIdFromUrl(playlistUrl("PL12"))).toBe("PL12");
    expect(playlistIdFromUrl(watchUrl(VIDEO, "PL12"))).toBe("PL12");
    expect(playlistIdFromUrl(watchUrl(VIDEO))).toBeNull();
    expect(playlistIdFromUrl("https://www.youtube.com/feed?list=PL12")).toBeNull();
  });

  it("accepts only the documented ID shapes", () => {
    expect(isVideoId(VIDEO)).toBe(true);
    expect(isVideoId(`${VIDEO}x`)).toBe(false);
    expect(isVideoId("dQw4w9WgXc&")).toBe(false);
    expect(isPlaylistId("a".repeat(64))).toBe(true);
    expect(isPlaylistId("a".repeat(65))).toBe(false);
    expect(isPlaylistId("a")).toBe(false);
  });
});

describe("YouTube page data", () => {
  it("finds the first video in page order and skips entries that are not videos", () => {
    const data = {
      contents: [
        { lockupViewModel: { contentId: "PL-a-nested-playlist" } },
        { lockupViewModel: { contentId: VIDEO } },
        { lockupViewModel: { contentId: OTHER_VIDEO } },
      ],
    };
    expect(firstPlaylistVideo(data)).toBe(VIDEO);
    expect(firstPlaylistVideo({ contents: [] })).toBeNull();
    expect(firstPlaylistVideo(null)).toBeNull();
  });

  it("reads the playlist panel with its total", () => {
    const page = watchPage({
      title: "Mix",
      totalVideos: 300,
      contents: [panelVideo(VIDEO), panelVideo(OTHER_VIDEO, { lengthText: { simpleText: "1:02:03" } })],
    });
    expect(readPlaylistPanel(page)).toEqual({
      title: "Mix",
      total: 300,
      items: [
        { mediaId: VIDEO, title: "Song", creator: "Artist Music", imageId: null, durationMs: 178_000 },
        { mediaId: OTHER_VIDEO, title: "Song", creator: "Artist Music", imageId: null, durationMs: 3_723_000 },
      ],
    });
  });

  it("keeps a video whose details the page leaves out and drops entries without a video", () => {
    const page = watchPage({
      title: { runs: [{ text: "Mix" }] },
      contents: [
        panelVideo(VIDEO, { title: undefined, shortBylineText: undefined, lengthText: { simpleText: "LIVE" } }),
        { messageRenderer: {} },
        panelVideo("bad"),
      ],
    });
    expect(readPlaylistPanel(page)).toEqual({
      title: "Mix",
      total: null,
      items: [{ mediaId: VIDEO, title: null, creator: null, imageId: null, durationMs: null }],
    });
  });

  it("bounds the number of videos and the length of text", () => {
    const page = watchPage({ contents: Array.from({ length: 250 }, () => panelVideo(VIDEO)) });
    expect(readPlaylistPanel(page).items).toHaveLength(200);
    expect(pageText("x".repeat(600))).toHaveLength(500);
    expect(pageText("   ")).toBeNull();
    expect(pageText(12)).toBeNull();
  });

  it("returns nothing for a page without a playlist panel", () => {
    expect(readPlaylistPanel({})).toBeNull();
    expect(readPlaylistPanel(watchPage({ title: "Mix" }))).toBeNull();
  });
});
