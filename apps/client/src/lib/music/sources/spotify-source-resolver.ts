import {
  readMusicTabPlaylist,
  readMusicTabSong,
  type MusicTabPage,
  type MusicTabPageItem,
} from "$lib/api/music";
import type { SpotifyPlaylistSource, SpotifyTrackSource } from "$lib/music/sources";
import { LocalizedError } from "$lib/i18n/user-errors";
import { translate } from "$lib/i18n/translator.svelte";
import { isMusicTabBusy, resolutionCancelled, tabReadError, untilAborted } from "./tab-read";

export type MusicSpotifyResolutionSource = SpotifyTrackSource | SpotifyPlaylistSource;

export interface MusicSpotifyPreviewTrack {
  trackId: string;
  title: string;
  artist: string;
  imageId: string | null;
  durationMs: number | null;
  /** Whether the page gave a title; without one, `title` is the track id. */
  metadataResolved: boolean;
}

export interface MusicSpotifySourcePreview {
  kind: "spotify-track" | "spotify-playlist";
  playlistId: string | null;
  title: string;
  artist: string;
  tracks: MusicSpotifyPreviewTrack[];
  /** Whether the playlist holds more songs than were read, or may do so. */
  partial: boolean;
  duplicateCount: number;
}

export interface MusicSpotifyResolverDependencies {
  readSong(trackId: string): Promise<MusicTabPageItem>;
  readPlaylist(playlistId: string): Promise<MusicTabPage>;
}

const defaultDependencies: MusicSpotifyResolverDependencies = {
  readSong: (trackId) => readMusicTabSong("spotify", trackId),
  readPlaylist: (playlistId) => readMusicTabPlaylist("spotify", playlistId),
};

function previewTrack(trackId: string, item: MusicTabPageItem | null): MusicSpotifyPreviewTrack {
  const title = item?.title?.trim() ?? "";
  return {
    trackId,
    title: title || trackId,
    artist: item?.creator?.trim() ?? "",
    imageId: item?.imageId ?? null,
    durationMs: item?.durationMs ?? null,
    metadataResolved: title !== "",
  };
}

async function resolveTrack(
  source: SpotifyTrackSource,
  signal: AbortSignal,
  dependencies: MusicSpotifyResolverDependencies,
): Promise<MusicSpotifySourcePreview> {
  const item = await untilAborted(dependencies.readSong(source.trackId), signal)
    .catch((error: unknown) => {
      if (signal.aborted) throw error;
      // The tab stays with the music it plays, and the song reports its own texts once it plays there.
      if (isMusicTabBusy(error)) return null;
      throw tabReadError("spotify", error);
    });
  const track = previewTrack(source.trackId, item);
  return {
    kind: "spotify-track",
    playlistId: null,
    title: track.title,
    artist: track.artist,
    tracks: [track],
    partial: false,
    duplicateCount: 0,
  };
}

async function resolvePlaylist(
  source: SpotifyPlaylistSource,
  signal: AbortSignal,
  dependencies: MusicSpotifyResolverDependencies,
): Promise<MusicSpotifySourcePreview> {
  const playlist = await untilAborted(dependencies.readPlaylist(source.playlistId), signal)
    .catch((error: unknown) => {
      if (signal.aborted) throw error;
      throw tabReadError("spotify", error);
    });
  if (playlist.items.length === 0) throw new LocalizedError(translate("music.errors.spotifyPlaylistEmpty"));
  const tracks = new Map<string, MusicSpotifyPreviewTrack>();
  for (const item of playlist.items) {
    if (!tracks.has(item.mediaId)) tracks.set(item.mediaId, previewTrack(item.mediaId, item));
  }
  return {
    kind: "spotify-playlist",
    playlistId: source.playlistId,
    title: playlist.title?.trim() || source.title,
    artist: "",
    tracks: [...tracks.values()],
    partial: playlist.total === null || playlist.total > playlist.items.length,
    duplicateCount: 0,
  };
}

/**
 * Resolves one Spotify source by reading its page in the browser that plays Spotify.
 *
 * @throws A `LocalizedError` when the browser cannot supply the source, or an `AbortError` when the signal aborts.
 */
export async function resolveMusicSpotifySource(
  source: MusicSpotifyResolutionSource,
  signal: AbortSignal,
  overrides: Partial<MusicSpotifyResolverDependencies> = {},
): Promise<MusicSpotifySourcePreview> {
  if (signal.aborted) throw resolutionCancelled();
  const dependencies = { ...defaultDependencies, ...overrides };
  return source.kind === "spotify-track"
    ? resolveTrack(source, signal, dependencies)
    : resolvePlaylist(source, signal, dependencies);
}
