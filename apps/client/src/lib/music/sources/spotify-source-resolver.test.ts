import { describe, expect, it, vi } from "vitest";
import type { MusicTabPageItem } from "$lib/api/music";
import { LocalizedError } from "$lib/i18n/user-errors";
import { spotifyPlaylistSourceFromId, spotifyTrackSourceFromId } from "$lib/music/sources";
import { resolveMusicSpotifySource } from "./spotify-source-resolver";
import { isMusicTabAccessNeeded } from "./tab-read";

const TRACK = "4uLU6hMCjMI75M1A2tKUQC";
const OTHER = "7ouMYWpwJ422jRcDASZB7P";
const PLAYLIST = "43iW54xalkXoK8jBjTJj65";

function item(mediaId: string, title: string | null): MusicTabPageItem {
  return { mediaId, title, creator: " Artist ", imageId: "ab67616d00001e02aa", durationMs: 200_000 };
}

describe("Spotify source resolver", () => {
  it("names a song from its page", async () => {
    const preview = await resolveMusicSpotifySource(spotifyTrackSourceFromId(TRACK), new AbortController().signal, {
      readSong: async () => item(TRACK, " Song "),
    });
    expect(preview).toMatchObject({ kind: "spotify-track", title: "Song", artist: "Artist" });
    expect(preview.tracks).toEqual([{
      trackId: TRACK, title: "Song", artist: "Artist", imageId: "ab67616d00001e02aa", durationMs: 200_000, metadataResolved: true,
    }]);
  });

  it("leaves a song without texts while its tab plays music", async () => {
    const preview = await resolveMusicSpotifySource(spotifyTrackSourceFromId(TRACK), new AbortController().signal, {
      readSong: () => Promise.reject("busy"),
    });
    expect(preview.tracks).toEqual([{
      trackId: TRACK, title: TRACK, artist: "", imageId: null, durationMs: null, metadataResolved: false,
    }]);
  });

  it("lists every song of a playlist once and tells when the page held fewer than its total", async () => {
    const preview = await resolveMusicSpotifySource(spotifyPlaylistSourceFromId(PLAYLIST), new AbortController().signal, {
      readPlaylist: async () => ({ title: "Focus", total: 5, items: [item(TRACK, "One"), item(OTHER, null), item(TRACK, "One")] }),
    });
    expect(preview.title).toBe("Focus");
    expect(preview.tracks.map((track) => [track.trackId, track.metadataResolved])).toEqual([[TRACK, true], [OTHER, false]]);
    expect(preview.partial).toBe(true);
  });

  it("fails a playlist while its tab plays music, because it has nothing to list", async () => {
    await expect(resolveMusicSpotifySource(spotifyPlaylistSourceFromId(PLAYLIST), new AbortController().signal, {
      readPlaylist: () => Promise.reject("busy"),
    })).rejects.toBeInstanceOf(LocalizedError);
  });

  it("tells missing access apart from other failures", async () => {
    const failure = (code: string): Promise<unknown> =>
      resolveMusicSpotifySource(spotifyTrackSourceFromId(TRACK), new AbortController().signal, {
        readSong: () => Promise.reject(code),
      }).catch((error: unknown) => error);
    expect(isMusicTabAccessNeeded(await failure("access-needed"))).toBe(true);
    expect(isMusicTabAccessNeeded(await failure("sign-in"))).toBe(false);
  });

  it("stops at once when the signal aborts", async () => {
    const controller = new AbortController();
    const readSong = vi.fn(() => new Promise<MusicTabPageItem>(() => undefined));
    const pending = resolveMusicSpotifySource(spotifyTrackSourceFromId(TRACK), controller.signal, { readSong });
    controller.abort();
    await expect(pending).rejects.toMatchObject({ name: "AbortError" });
  });
});
