import {
  getSpotifyShortLinkTarget,
  readMusicLink,
  readMusicTabPlaylist,
  readMusicTabSong,
  type MusicTabPage,
  type MusicTabPageItem,
  type MusicTabReadEnd,
  type MusicTabReadProgress,
} from "$lib/api/music";
import type { MusicLinkReading, SpotifyPlaylistSource, SpotifyShortLink, SpotifyTrackSource } from "$lib/music/sources";
import { localizedMusicError, musicSourceInputErrorMessage } from "$lib/music/user-errors";
import { LocalizedError } from "$lib/i18n/user-errors";
import { translate } from "$lib/i18n/translator.svelte";
import { isMusicTabBusy, resolutionCancelled, tabReadError, untilAborted } from "./tab-read";

export type MusicSpotifyResolutionSource = SpotifyTrackSource | SpotifyPlaylistSource | SpotifyShortLink;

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
  /** The cover of the playlist or song itself, or `null` when its page names none. */
  imageId: string | null;
  tracks: MusicSpotifyPreviewTrack[];
  /** Whether the playlist holds more songs than were read, or may do so. */
  partial: boolean;
  /** How many songs the page of a playlist states, or `null` when it states none. */
  total: number | null;
  /** Why the read of a playlist stopped, or `null` when unknown. */
  readEnd: MusicTabReadEnd | null;
  duplicateCount: number;
}

export interface MusicSpotifyResolverDependencies {
  /** The page that a short link leads to, or null when Spotify names none. */
  readShortLink(code: string): Promise<string | null>;
  /** What the address of that page leads to. */
  readLink(address: string): Promise<MusicLinkReading>;
  readSong(trackId: string, signal: AbortSignal): Promise<MusicTabPageItem>;
  readPlaylist(
    playlistId: string,
    signal: AbortSignal,
    onProgress?: (progress: MusicTabReadProgress) => void,
  ): Promise<MusicTabPage>;
}

const defaultDependencies: MusicSpotifyResolverDependencies = {
  readShortLink: getSpotifyShortLinkTarget,
  readLink: readMusicLink,
  readSong: (trackId, signal) => readMusicTabSong("spotify", trackId, signal),
  readPlaylist: (playlistId, signal, onProgress) => readMusicTabPlaylist("spotify", playlistId, signal, onProgress),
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

/** Finds the song or playlist behind a short link. */
async function followShortLink(
  link: SpotifyShortLink,
  signal: AbortSignal,
  dependencies: MusicSpotifyResolverDependencies,
): Promise<SpotifyTrackSource | SpotifyPlaylistSource> {
  const address = await untilAborted(dependencies.readShortLink(link.code), signal)
    .catch((error: unknown) => {
      if (signal.aborted) throw error;
      throw localizedMusicError(error, "music.errors.spotifyResolveFailed");
    });
  if (address === null) throw new LocalizedError(translate("musicPlaylistRead.shortLinkFailed"));
  const { source } = await untilAborted(dependencies.readLink(address), signal)
    .catch((error: unknown) => {
      if (signal.aborted) throw error;
      throw localizedMusicError(error, "music.errors.spotifyResolveFailed");
    });
  if (source?.kind === "spotify-track" || source?.kind === "spotify-playlist") return source;
  throw new LocalizedError(musicSourceInputErrorMessage("unsupported-spotify-link"));
}

async function resolveTrack(
  source: SpotifyTrackSource,
  signal: AbortSignal,
  dependencies: MusicSpotifyResolverDependencies,
): Promise<MusicSpotifySourcePreview> {
  const item = await untilAborted(dependencies.readSong(source.trackId, signal), signal)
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
    imageId: track.imageId,
    tracks: [track],
    partial: false,
    total: null,
    readEnd: null,
    duplicateCount: 0,
  };
}

async function resolvePlaylist(
  source: SpotifyPlaylistSource,
  signal: AbortSignal,
  onProgress: ((progress: MusicTabReadProgress) => void) | undefined,
  dependencies: MusicSpotifyResolverDependencies,
): Promise<MusicSpotifySourcePreview> {
  const playlist = await untilAborted(dependencies.readPlaylist(source.playlistId, signal, onProgress), signal)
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
    imageId: playlist.imageId,
    tracks: [...tracks.values()],
    partial: playlist.end === null
      ? playlist.total === null || playlist.total > playlist.items.length
      : playlist.end !== "complete",
    total: playlist.total,
    readEnd: playlist.end,
    duplicateCount: 0,
  };
}

/**
 * Resolves one Spotify source by reading its page in the browser that plays Spotify. A short link is followed first. The
 * read of a playlist reports how far it is.
 *
 * @throws A `LocalizedError` when the browser cannot supply the source, or an `AbortError` when the signal aborts.
 */
export async function resolveMusicSpotifySource(
  source: MusicSpotifyResolutionSource,
  signal: AbortSignal,
  onProgress?: (progress: MusicTabReadProgress) => void,
  overrides: Partial<MusicSpotifyResolverDependencies> = {},
): Promise<MusicSpotifySourcePreview> {
  if (signal.aborted) throw resolutionCancelled();
  const dependencies = { ...defaultDependencies, ...overrides };
  const target = source.kind === "spotify-short-link" ? await followShortLink(source, signal, dependencies) : source;
  return target.kind === "spotify-track"
    ? resolveTrack(target, signal, dependencies)
    : resolvePlaylist(target, signal, onProgress, dependencies);
}
