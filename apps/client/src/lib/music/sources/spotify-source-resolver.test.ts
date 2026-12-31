import { describe, expect, it, vi } from "vitest";
import type { MusicTabPageItem, MusicTabReadEnd, MusicTabReadProgress } from "$lib/api/music";
import { LocalizedError } from "$lib/i18n/user-errors";
import { spotifyPlaylistSourceFromId, spotifyTrackSourceFromId, type MusicLinkReading, type SpotifyShortLink } from "$lib/music/sources";
import { resolveMusicSpotifySource } from "./spotify-source-resolver";
import { isMusicTabAccessNeeded } from "./tab-read";

const TRACK = "4uLU6hMCjMI75M1A2tKUQC";
const OTHER = "7ouMYWpwJ422jRcDASZB7P";
const PLAYLIST = "5kQz7WmVb2TnRx9LpGc3Yd";

function item(mediaId: string, title: string | null): MusicTabPageItem {
  return { mediaId, title, creator: " Artist ", imageId: "ab67616d00001e02aa", durationMs: 200_000 };
}

const SHORT_LINK: SpotifyShortLink = {
  kind: "spotify-short-link",
  originalInput: "https://spotify.link/hRkBrwub9xb",
  code: "hRkBrwub9xb",
};

/** Answers as the native link reader does for the page that a short link leads to. */
function linkReader(reading: MusicLinkReading) {
  return vi.fn(async (_address: string) => reading);
}

describe("Spotify source resolver", () => {
  it("reads the song behind a short link", async () => {
    const readShortLink = vi.fn(async () => `https://open.spotify.com/intl-es/track/${TRACK}`);
    const readSong = vi.fn(async () => item(TRACK, "Song"));
    const readLink = linkReader({ source: spotifyTrackSourceFromId(TRACK), error: null });
    const preview = await resolveMusicSpotifySource(SHORT_LINK, new AbortController().signal, undefined, { readShortLink, readLink, readSong });
    expect(readLink).toHaveBeenCalledExactlyOnceWith(`https://open.spotify.com/intl-es/track/${TRACK}`);
    expect(readShortLink).toHaveBeenCalledExactlyOnceWith("hRkBrwub9xb");
    expect(readSong).toHaveBeenCalledWith(TRACK, expect.any(AbortSignal));
    expect(preview).toMatchObject({ kind: "spotify-track", title: "Song" });
  });

  it("reads the playlist behind a short link", async () => {
    const preview = await resolveMusicSpotifySource(SHORT_LINK, new AbortController().signal, undefined, {
      readShortLink: async () => `https://open.spotify.com/playlist/${PLAYLIST}`,
      readLink: linkReader({ source: spotifyPlaylistSourceFromId(PLAYLIST), error: null }),
      readPlaylist: async () => ({ title: "Focus", imageId: "playlist-cover", total: 1, end: "complete", items: [item(TRACK, "One")] }),
    });
    expect(preview).toMatchObject({ kind: "spotify-playlist", playlistId: PLAYLIST, title: "Focus" });
  });

  it.each<[string, () => Promise<string | null>, string]>([
    ["names no page", async () => null, "open it in your browser"],
    ["leads to an album", async () => `https://open.spotify.com/album/${TRACK}`, "Enter a Spotify song or playlist link."],
    ["cannot be asked", () => Promise.reject("offline"), "try again in a minute"],
  ])("explains a short link that %s and opens no page", async (_, readShortLink, message) => {
    const readSong = vi.fn(async () => item(TRACK, "Song"));
    const readLink = linkReader({ source: null, error: "unsupported-spotify-link" });
    const failure: unknown = await resolveMusicSpotifySource(SHORT_LINK, new AbortController().signal, undefined, { readShortLink, readLink, readSong })
      .catch((error: unknown) => error);
    expect(failure).toBeInstanceOf(LocalizedError);
    expect(String(failure)).toContain(message);
    expect(readSong).not.toHaveBeenCalled();
  });

  it("opens no page when a short link is given up while it is followed", async () => {
    const controller = new AbortController();
    const readSong = vi.fn(async () => item(TRACK, "Song"));
    const pending = resolveMusicSpotifySource(SHORT_LINK, controller.signal, undefined, {
      readShortLink: () => new Promise<string>(() => undefined),
      readSong,
    });
    controller.abort();
    await expect(pending).rejects.toMatchObject({ name: "AbortError" });
    expect(readSong).not.toHaveBeenCalled();
  });

  it("names a song from its page", async () => {
    const preview = await resolveMusicSpotifySource(spotifyTrackSourceFromId(TRACK), new AbortController().signal, undefined, {
      readSong: async () => item(TRACK, " Song "),
    });
    expect(preview).toMatchObject({ kind: "spotify-track", title: "Song", artist: "Artist" });
    expect(preview.tracks).toEqual([{
      trackId: TRACK, title: "Song", artist: "Artist", imageId: "ab67616d00001e02aa", durationMs: 200_000, metadataResolved: true,
    }]);
  });

  it("leaves a song without texts while its tab plays music", async () => {
    const preview = await resolveMusicSpotifySource(spotifyTrackSourceFromId(TRACK), new AbortController().signal, undefined, {
      readSong: () => Promise.reject("busy"),
    });
    expect(preview.tracks).toEqual([{
      trackId: TRACK, title: TRACK, artist: "", imageId: null, durationMs: null, metadataResolved: false,
    }]);
  });

  it("lists every song of a playlist once and tells when the page held fewer than its total", async () => {
    const preview = await resolveMusicSpotifySource(spotifyPlaylistSourceFromId(PLAYLIST), new AbortController().signal, undefined, {
      readPlaylist: async () => ({ title: "Focus", imageId: "playlist-cover", total: 5, end: null, items: [item(TRACK, "One"), item(OTHER, null), item(TRACK, "One")] }),
    });
    expect(preview.title).toBe("Focus");
    expect(preview.imageId).toBe("playlist-cover");
    expect(preview.tracks.map((track) => [track.trackId, track.metadataResolved])).toEqual([[TRACK, true], [OTHER, false]]);
    expect(preview.partial).toBe(true);
  });

  it.each<[MusicTabReadEnd, boolean]>([
    ["complete", false],
    ["limit", true],
    ["stalled", true],
    ["hidden", true],
    ["closed", true],
    ["changed", true],
  ])("trusts the reader over the count of the page when it ended as %s", async (end, partial) => {
    const preview = await resolveMusicSpotifySource(spotifyPlaylistSourceFromId(PLAYLIST), new AbortController().signal, undefined, {
      readPlaylist: async () => ({ title: "Focus", imageId: "playlist-cover", total: partial ? 1 : 5, end, items: [item(TRACK, "One")] }),
    });
    expect(preview).toMatchObject({ partial, readEnd: end });
  });

  it("passes on how far the read of a playlist is", async () => {
    const reported: MusicTabReadProgress[] = [];
    const progress: MusicTabReadProgress = { phase: "reading", read: 1, total: 2, hidden: false };
    await resolveMusicSpotifySource(spotifyPlaylistSourceFromId(PLAYLIST), new AbortController().signal, (value) => reported.push(value), {
      readPlaylist: async (_id, _signal, onProgress) => {
        onProgress?.(progress);
        return { title: "Focus", imageId: "playlist-cover", total: 1, end: "complete", items: [item(TRACK, "One")] };
      },
    });
    expect(reported).toEqual([progress]);
  });

  it("fails a playlist while its tab plays music, because it has nothing to list", async () => {
    await expect(resolveMusicSpotifySource(spotifyPlaylistSourceFromId(PLAYLIST), new AbortController().signal, undefined, {
      readPlaylist: () => Promise.reject("busy"),
    })).rejects.toBeInstanceOf(LocalizedError);
  });

  it("tells missing access apart from other failures", async () => {
    const failure = (code: string): Promise<unknown> =>
      resolveMusicSpotifySource(spotifyTrackSourceFromId(TRACK), new AbortController().signal, undefined, {
        readSong: () => Promise.reject(code),
      }).catch((error: unknown) => error);
    expect(isMusicTabAccessNeeded(await failure("access-needed"))).toBe(true);
    expect(isMusicTabAccessNeeded(await failure("sign-in"))).toBe(false);
  });

  it("stops at once when the signal aborts", async () => {
    const controller = new AbortController();
    const readSong = vi.fn(() => new Promise<MusicTabPageItem>(() => undefined));
    const pending = resolveMusicSpotifySource(spotifyTrackSourceFromId(TRACK), controller.signal, undefined, { readSong });
    controller.abort();
    await expect(pending).rejects.toMatchObject({ name: "AbortError" });
  });
});
