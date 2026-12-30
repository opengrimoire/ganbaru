import { describe, expect, it, vi } from "vitest";

const {
  musicArtworkAssetDataUrl,
  musicArtworkImageDataUrl,
  musicEmbeddedArtworkDataUrl,
  musicYouTubeThumbnailDataUrl,
} = vi.hoisted(() => ({
  musicArtworkAssetDataUrl: vi.fn(async (reference: string) => `asset:${reference}`),
  musicArtworkImageDataUrl: vi.fn(async (path: string) => `file:${path}`),
  musicEmbeddedArtworkDataUrl: vi.fn(async (path: string) => `embedded:${path}`),
  musicYouTubeThumbnailDataUrl: vi.fn(async (videoId: string) => `youtube:${videoId}`),
}));

vi.mock("$lib/music/library/artwork-cache", () => ({
  musicArtworkAssetDataUrl,
  musicArtworkImageDataUrl,
  musicEmbeddedArtworkDataUrl,
  musicYouTubeThumbnailDataUrl,
}));

import {
  musicReviewArtworkDataUrl,
  musicReviewDurationMs,
  musicReviewSource,
  musicReviewVideoPath,
  nextMusicWeight,
  parseMusicReviewAutoplay,
  sortReviewPlaylists,
} from "./review";
import type { MusicInspectorDetail, MusicPlaylistSummary } from "$lib/music/library/contracts";

const playlist = (id: string, name: string, orderKey = "a0"): MusicPlaylistSummary => ({
  id, orderKey, name, icon: "lucide:list-music", shuffleEnabled: true, mixEnabled: false, repeatMode: "all", syncFiles: false, totalCount: 0,
  eligibleCount: 0, unavailableCount: 0, snoozedCount: 0, localCount: 0, onlineCount: 0, version: 1,
});

const managedArtwork = `music/artwork/${"e".repeat(64)}.jpg`;

function detail(sourceKind: "local-file" | "youtube-video"): MusicInspectorDetail {
  return {
    item: {
      id: "item", identityKey: "item", sourceKind, mediaKind: "audio",
      youtubeVideoId: sourceKind === "youtube-video" ? "abc12345" : null, spotifyTrackId: null, spotifyImageId: null,
      originalTitle: "Title", originalArtist: "Artist", originalAlbum: "Album",
      originalTrackNumber: null, originalArtworkIdentity: null, youtubeResolutionState: null,
      titleOverride: null, artistOverride: null, albumOverride: null, artworkOverride: null,
      durationMs: 1000, availability: "available", reviewState: "unreviewed",
      reviewChangedAtMs: null, reviewDeferredUntilMs: null, discoveredAtMs: 1, updatedAtMs: 1, version: 1,
    },
    locations: sourceKind === "local-file" ? [{
      id: "location", itemId: "item", rootId: "root", relativePath: "album/song.flac",
      fileSizeBytes: 1, modifiedAtMs: 1, lightweightFingerprint: "a", strongFingerprint: "b",
      availability: "available", lastSeenGeneration: 1, firstSeenAtMs: 1, updatedAtMs: 1,
    }] : [],
    memberships: [], skipRanges: [], snoozes: [], signals: [], statistics: null, sourceCollectionIds: [],
  };
}

describe("music review helpers", () => {
  it("prefers the live duration over the saved one", () => {
    expect(musicReviewDurationMs(null, 96_000)).toBe(96_000);
    expect(musicReviewDurationMs(97_000, 96_000)).toBe(97_000);
    expect(musicReviewDurationMs(null, null)).toBe(0);
  });

  it("defaults unsafe stored autoplay values", () => {
    expect(parseMusicReviewAutoplay("true")).toBe(false);
  });

  it("resolves local and YouTube canonical items into playable sources", () => {
    expect(musicReviewSource(detail("local-file"), [{ rootId: "root", folderPath: "/Music", status: "available" }]))
      .toMatchObject({ kind: "local-file", path: "/Music/album/song.flac" });
    expect(musicReviewSource(detail("youtube-video"), []))
      .toMatchObject({ kind: "youtube-video", videoId: "abc12345" });
  });

  it("finds the file of a local video only", () => {
    const bindings = [{ rootId: "root", folderPath: "/Music", status: "available" as const }];
    const video = detail("local-file");
    video.item.mediaKind = "video";
    const online = detail("youtube-video");
    online.item.mediaKind = "video";

    expect(musicReviewVideoPath(video, bindings)).toBe("/Music/album/song.flac");
    expect(musicReviewVideoPath(video, [])).toBeNull();
    expect(musicReviewVideoPath(detail("local-file"), bindings)).toBeNull();
    expect(musicReviewVideoPath(online, bindings)).toBeNull();
  });

  it("resolves scanner-detected sidecar artwork for review playback", () => {
    const localDetail = detail("local-file");
    localDetail.item.originalArtworkIdentity = "sidecar:album/cover.jpg";

    expect(musicReviewSource(localDetail, [{ rootId: "root", folderPath: "/Music", status: "available" }]))
      .toMatchObject({
        kind: "local-file",
        path: "/Music/album/song.flac",
        artworkPath: "/Music/album/cover.jpg",
      });
  });

  it("shows cached YouTube artwork in Review while respecting a chosen override", async () => {
    const youtubeDetail = detail("youtube-video");
    youtubeDetail.item.youtubeVideoId = "abcDEF_1234";

    expect(await musicReviewArtworkDataUrl(youtubeDetail, [])).toBe("youtube:abcDEF_1234");
    expect(musicYouTubeThumbnailDataUrl).toHaveBeenCalledWith("abcDEF_1234", "small");

    youtubeDetail.item.artworkOverride = managedArtwork;
    expect(await musicReviewArtworkDataUrl(youtubeDetail, [])).toBe(`asset:${managedArtwork}`);
    expect(musicArtworkAssetDataUrl).toHaveBeenCalledWith(managedArtwork);
  });

  it("plays and shows a managed artwork override from the vault for local items", async () => {
    const localDetail = detail("local-file");
    localDetail.item.originalArtworkIdentity = "sidecar:album/cover.jpg";
    localDetail.item.artworkOverride = managedArtwork;
    const bindings = [{ rootId: "root", folderPath: "/Music", status: "available" as const }];

    expect(musicReviewSource(localDetail, bindings)).toMatchObject({ artworkPath: managedArtwork });
    expect(await musicReviewArtworkDataUrl(localDetail, bindings)).toBe(`asset:${managedArtwork}`);
  });

  it("reads scanner-detected sidecar artwork from the device when no override is set", async () => {
    const localDetail = detail("local-file");
    localDetail.item.originalArtworkIdentity = "sidecar:album/cover.jpg";

    expect(await musicReviewArtworkDataUrl(localDetail, [{ rootId: "root", folderPath: "/Music", status: "available" }]))
      .toBe("file:/Music/album/cover.jpg");
    expect(musicArtworkImageDataUrl).toHaveBeenCalledWith("/Music/album/cover.jpg");
  });

  it("keeps playlist ordering independent from selection while filtering", () => {
    expect(sortReviewPlaylists([playlist("a", "Work", "a1"), playlist("b", "Reading", "a0")], "")
      .map((entry) => entry.id)).toEqual(["b", "a"]);
    expect(sortReviewPlaylists([playlist("a", "Work"), playlist("b", "Reading")], "read")
      .map((entry) => entry.id)).toEqual(["b"]);
  });

  it("cycles through all probability weights", () => {
    expect(nextMusicWeight("much-more-often")).toBe("rarely");
  });
});
