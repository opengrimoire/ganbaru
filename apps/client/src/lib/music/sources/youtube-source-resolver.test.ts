import { describe, expect, it, vi } from "vitest";
import type { YouTubePlaylistRead } from "$lib/api/music";
import { parseMusicSourceInput, youtubeVideoSourceFromId, type YouTubePlaylistSource } from "$lib/music/sources";
import { resolveMusicYouTubeSource, type MusicYouTubeResolverDependencies } from "./youtube-source-resolver";

const VIDEO = youtubeVideoSourceFromId("abcDEF_1234");

function playlistSource(): YouTubePlaylistSource {
  const parsed = parseMusicSourceInput("https://youtube.com/playlist?list=PLdR7m7PFLzQ5uOyE0psTM3pCleLxeKaCj");
  if (parsed.source?.kind !== "youtube-playlist") throw new Error("Expected a playlist source");
  return parsed.source;
}

function metadata(
  response: Partial<Awaited<ReturnType<MusicYouTubeResolverDependencies["metadata"]>>>,
): Partial<MusicYouTubeResolverDependencies> {
  return {
    metadata: async () => ({
      playlist: null, videos: [], missingVideoIds: [], restrictedVideoIds: [], truncated: false, ...response,
    }),
  };
}

function resolveVideo(overrides: Partial<MusicYouTubeResolverDependencies>) {
  return resolveMusicYouTubeSource(VIDEO, new AbortController().signal, overrides);
}

function resolvePlaylist(read: YouTubePlaylistRead) {
  return resolveMusicYouTubeSource(playlistSource(), new AbortController().signal, { readPlaylist: async () => read });
}

describe("YouTube video resolver", () => {
  it("uses the public metadata of the video", async () => {
    const preview = await resolveVideo(metadata({
      videos: [{ videoId: "abcDEF_1234", title: " Resolved title ", channel: "Composer" }],
    }));
    expect(preview).toMatchObject({ title: "Resolved title", channel: "Composer", videoIds: ["abcDEF_1234"], partial: false });
    expect(preview.videos[0]?.metadataResolved).toBe(true);
  });

  it("accepts a video whose owner blocks embedding, without a title of its own", async () => {
    const preview = await resolveVideo(metadata({ restrictedVideoIds: ["abcDEF_1234"] }));
    expect(preview.videos).toEqual([expect.objectContaining({ videoId: "abcDEF_1234", metadataResolved: false })]);
  });

  it("rejects a missing video", async () => {
    await expect(resolveVideo(metadata({ missingVideoIds: ["abcDEF_1234"] }))).rejects.toThrow("removed or is private");
  });

  it("asks to check the connection when YouTube gave no answer", async () => {
    await expect(resolveVideo(metadata({}))).rejects.toThrow("check your connection");
    await expect(resolveVideo({ metadata: async () => { throw new Error("offline"); } })).rejects.toThrow("check your connection");
  });
});

describe("YouTube playlist resolver", () => {
  it("keeps the order, texts, and durations that the browser read", async () => {
    const preview = await resolvePlaylist({
      title: "Made in Abyss complete OST",
      total: 2,
      videos: [
        { videoId: "01L4CFQdrWA", title: "Endless Embrace", channel: "MYTH & ROID - Topic", durationMs: 95_000 },
        { videoId: "O4iot2Jy_D0", title: null, channel: null, durationMs: null },
      ],
    });
    expect(preview.title).toBe("Made in Abyss complete OST");
    expect(preview.partial).toBe(false);
    expect(preview.videos).toEqual([
      { videoId: "01L4CFQdrWA", title: "Endless Embrace", channel: "MYTH & ROID - Topic", durationMs: 95_000, metadataResolved: true },
      { videoId: "O4iot2Jy_D0", title: "O4iot2Jy_D0", channel: "", durationMs: null, metadataResolved: false },
    ]);
  });

  it("lists a repeated video once without calling the playlist partial", async () => {
    const video = { videoId: "01L4CFQdrWA", title: "Endless Embrace", channel: null, durationMs: null };
    const preview = await resolvePlaylist({ title: null, total: 2, videos: [video, video] });
    expect(preview.videoIds).toEqual(["01L4CFQdrWA"]);
    expect(preview.partial).toBe(false);
  });

  it.each([5, null])("marks a read as partial when YouTube states a total of %s", async (total) => {
    const preview = await resolvePlaylist({
      title: null, total, videos: [{ videoId: "01L4CFQdrWA", title: "One", channel: null, durationMs: null }],
    });
    expect(preview.partial).toBe(true);
  });

  it("treats a playlist without videos as unavailable", async () => {
    await expect(resolvePlaylist({ title: null, total: 0, videos: [] })).rejects.toThrow("unavailable, private, or empty");
  });

  it.each([
    ["youtube-player-unavailable", "Ganbaru extension"],
    ["youtube-extension-outdated", "too old"],
    ["youtube-access-needed", "Turn on YouTube music"],
    ["youtube-playlist-not-found", "unavailable, private, or empty"],
    ["youtube-playlist-timeout", "did not respond in time"],
    ["youtube-playlist-failed", "could not be checked"],
    ["something else", "could not be checked"],
  ])("explains the failure %s", async (code, text) => {
    await expect(resolveMusicYouTubeSource(playlistSource(), new AbortController().signal, {
      readPlaylist: () => Promise.reject(code),
    })).rejects.toThrow(text);
  });

  it("starts nothing when already cancelled and stops waiting when cancelled later", async () => {
    const controller = new AbortController();
    const readPlaylist = vi.fn(() => new Promise<YouTubePlaylistRead>(() => undefined));
    const pending = resolveMusicYouTubeSource(playlistSource(), controller.signal, { readPlaylist });
    controller.abort();
    await expect(pending).rejects.toMatchObject({ name: "AbortError" });
    readPlaylist.mockClear();
    await expect(resolveMusicYouTubeSource(playlistSource(), controller.signal, { readPlaylist })).rejects.toThrow("cancelled");
    expect(readPlaylist).not.toHaveBeenCalled();
  });
});
