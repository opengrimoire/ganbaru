import { describe, expect, it } from "vitest";
import type { MusicItemListEntry } from "$lib/music/library/contracts";
import { musicListArtworkSource, musicListVideoPath } from "./list-artwork";

function item(patch: Partial<MusicItemListEntry> = {}): MusicItemListEntry {
  return {
    id: "track-1", identityKey: "local:track-1", sourceKind: "local-file", mediaKind: "audio",
    title: "Track", artist: "Artist", album: "Album", localRootId: "root-1", relativePath: "album/track.flac",
    originalArtworkIdentity: null, artworkOverride: null, youtubeResolutionState: null, spotifyImageId: null, durationMs: null, availability: "available",
    reviewState: "reviewed", discoveredAtMs: 1, updatedAtMs: 1, version: 1, playlistCount: 1,
    activeSnoozeCount: 0, lastPlayedAtMs: null, playCount: 0, membershipId: "membership-1",
    membershipOrderKey: "a0", membershipWeight: "normal", membershipEnabled: true, membershipVersion: 1, fileReceived: false, skipRangeCount: 0,
    ...patch,
    sourceCollectionIds: patch.sourceCollectionIds ?? [],
  };
}

const bindings = [{ rootId: "root-1", folderPath: "/Music", status: "available" as const }];

describe("music list artwork", () => {
  it("prefers a managed artwork override from the vault", () => {
    const reference = `music/artwork/${"b".repeat(64)}.webp`;
    expect(musicListArtworkSource(item({ artworkOverride: reference }), bindings)).toEqual({
      kind: "asset",
      reference,
    });
  });

  it("never reads an override that is not a managed reference as a device path", () => {
    expect(musicListArtworkSource(item({ artworkOverride: "/custom/cover.png" }), bindings)).toBeNull();
  });

  it("resolves scanner-detected sidecar artwork", () => {
    expect(musicListArtworkSource(item({ originalArtworkIdentity: "sidecar:album/cover.jpg" }), bindings)).toEqual({
      kind: "file",
      path: "/Music/album/cover.jpg",
    });
  });

  it("refuses sidecar paths from vault data that could leave the source root", () => {
    for (const path of ["../secret.png", "album/../../secret.png", "/etc/cover.png", "\\\\server\\share\\cover.png", "C:\\cover.png", "album//cover.png", "./cover.png", ""]) {
      expect(musicListArtworkSource(item({ originalArtworkIdentity: `sidecar:${path}` }), bindings)).toBeNull();
    }
  });

  it("resolves embedded artwork through the media file", () => {
    expect(musicListArtworkSource(item({ originalArtworkIdentity: "embedded:sha256:cover" }), bindings)).toEqual({
      kind: "embedded",
      path: "/Music/album/track.flac",
      identity: "embedded:sha256:cover",
    });
  });

  it("finds the file of a local video that this device can read", () => {
    const video = { mediaKind: "video", relativePath: "openings/clip.webm" } as const;
    expect(musicListVideoPath(item(video), bindings)).toBe("/Music/openings/clip.webm");
    expect(musicListVideoPath(item({ ...video, mediaKind: "audio" }), bindings)).toBeNull();
    expect(musicListVideoPath(item({ ...video, availability: "missing" }), bindings)).toBeNull();
    expect(musicListVideoPath(item({ ...video, sourceKind: "youtube-video" }), bindings)).toBeNull();
    expect(musicListVideoPath(item(video), [])).toBeNull();
  });
});
