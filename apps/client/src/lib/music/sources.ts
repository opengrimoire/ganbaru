import type { MusicErrorKey } from "./user-errors";

export type MusicSourceKind = "local-file" | "youtube-video" | "spotify-track";

export interface MusicSourceBase {
  originalInput: string;
  identity: string;
  title: string;
  /** Display artist from the library, when known; file tags apply otherwise. */
  artist?: string | null;
  /** Display album from the library, when known; file tags apply otherwise. */
  album?: string | null;
  startMs: number | null;
  endMs: number | null;
}

export interface LocalFileSource extends MusicSourceBase {
  kind: "local-file";
  path: string;
  artworkPath: string | null;
}

export interface YouTubeVideoSource extends MusicSourceBase {
  kind: "youtube-video";
  videoId: string;
}

export interface YouTubePlaylistSource extends MusicSourceBase {
  kind: "youtube-playlist";
  playlistId: string;
  videoId: string | null;
}

export interface SpotifyTrackSource extends MusicSourceBase {
  kind: "spotify-track";
  trackId: string;
  /** Cover of the song, or null while no page has reported one. */
  imageId: string | null;
}

export interface SpotifyPlaylistSource extends MusicSourceBase {
  kind: "spotify-playlist";
  playlistId: string;
}

/** A `spotify.link` address, which the phone app can copy. Only Spotify knows whether it leads to a song, a playlist, or neither. */
export interface SpotifyShortLink {
  kind: "spotify-short-link";
  originalInput: string;
  code: string;
}

/** What the player can play. A playlist link adds its items to the library and never plays itself. */
export type MusicSource = LocalFileSource | YouTubeVideoSource | SpotifyTrackSource;

/** What a link to an online service adds to the library. */
export type OnlineMusicSource =
  | YouTubeVideoSource
  | YouTubePlaylistSource
  | SpotifyTrackSource
  | SpotifyPlaylistSource
  | SpotifyShortLink;

export interface YouTubeVideoSourceOptions {
  startMs?: number | null;
  endMs?: number | null;
}

/** Why a typed link leads to nothing that the library takes. The native side reads the link. */
export type MusicSourceInputError =
  | "unsupported"
  | "invalid-youtube-playlist"
  | "invalid-youtube-video"
  | "missing-youtube-id"
  | "unsupported-spotify-link";

/** Message for every source input error. */
export const MUSIC_SOURCE_INPUT_ERROR_MESSAGE_KEYS: Readonly<Record<MusicSourceInputError, MusicErrorKey>> = {
  unsupported: "music.errors.onlineLinkRequired",
  "invalid-youtube-playlist": "music.errors.youtubePlaylistIdInvalid",
  "invalid-youtube-video": "music.errors.youtubeVideoIdInvalid",
  "missing-youtube-id": "music.errors.youtubeIdMissing",
  "unsupported-spotify-link": "music.errors.spotifyLinkUnsupported",
};

/** What a typed link leads to, or why it leads to nothing. */
export type MusicLinkReading =
  | { source: OnlineMusicSource; error: null }
  | { source: null; error: MusicSourceInputError };

const SPOTIFY_ID_PATTERN = /^[0-9A-Za-z]{22}$/;
const VIDEO_ID_PATTERN = /^[a-zA-Z0-9_-]{6,}$/;

/** Extracts the video ID from a standalone library identity. */
export function youtubeVideoIdFromIdentity(identityKey: string): string | null {
  const prefix = "youtube:video:";
  if (!identityKey.startsWith(prefix)) return null;
  const videoId = identityKey.slice(prefix.length);
  return VIDEO_ID_PATTERN.test(videoId) ? videoId : null;
}

/** Extracts the track ID from a Spotify library identity. */
export function spotifyTrackIdFromIdentity(identityKey: string): string | null {
  const prefix = "spotify-track:";
  if (!identityKey.startsWith(prefix)) return null;
  const trackId = identityKey.slice(prefix.length);
  return SPOTIFY_ID_PATTERN.test(trackId) ? trackId : null;
}

export function formatSourceKind(kind: MusicSourceKind): string {
  switch (kind) {
    case "local-file":
      return "Local file";
    case "youtube-video":
      return "YouTube video";
    case "spotify-track":
      return "Spotify song";
  }
}

export function sourceDisplayLabel(source: MusicSource): string {
  if (source.title) return source.title;
  switch (source.kind) {
    case "local-file":
      return fileNameFromPath(source.path);
    case "youtube-video":
      return source.videoId;
    case "spotify-track":
      return source.trackId;
  }
}

export function localFileSourceFromPath(path: string, title?: string, artworkPath?: string | null): LocalFileSource {
  return makeLocalFileSource(path, path, title, artworkPath);
}

/**
 * The source of a synced file that this device holds without its library folder. The native session resolves the copy,
 * so the path only names the file.
 */
export function receivedFileSource(relativePath: string | null, title: string, artworkPath: string | null): LocalFileSource {
  return localFileSourceFromPath(relativePath ?? title, title, artworkPath);
}

export function youtubeVideoSourceFromId(
  videoId: string,
  options: YouTubeVideoSourceOptions = {},
): YouTubeVideoSource {
  return {
    kind: "youtube-video",
    originalInput: `https://www.youtube.com/watch?v=${encodeURIComponent(videoId)}`,
    identity: `youtube:video:${videoId}`,
    title: videoId,
    videoId,
    startMs: options.startMs ?? null,
    endMs: options.endMs ?? null,
  };
}

/** The source of a whole YouTube playlist, with the video that its link opens it at. */
export function youtubePlaylistSourceFromId(
  playlistId: string,
  options: YouTubeVideoSourceOptions & { videoId?: string | null } = {},
): YouTubePlaylistSource {
  const videoId = options.videoId ?? null;
  return {
    kind: "youtube-playlist",
    originalInput: `https://www.youtube.com/playlist?list=${encodeURIComponent(playlistId)}`,
    identity: videoId ? `youtube:playlist:${playlistId}:video:${videoId}` : `youtube:playlist:${playlistId}`,
    title: playlistId,
    playlistId,
    videoId,
    startMs: options.startMs ?? null,
    endMs: options.endMs ?? null,
  };
}

/** The playable source of a Spotify track, whose cover is known only once a page reported it. */
export function spotifyTrackSourceFromId(
  trackId: string,
  options: { imageId?: string | null; startMs?: number | null; endMs?: number | null } = {},
): SpotifyTrackSource {
  return {
    kind: "spotify-track",
    originalInput: `https://open.spotify.com/track/${trackId}`,
    identity: `spotify-track:${trackId}`,
    title: trackId,
    trackId,
    imageId: options.imageId ?? null,
    startMs: options.startMs ?? null,
    endMs: options.endMs ?? null,
  };
}

/** The source of a whole Spotify playlist. */
export function spotifyPlaylistSourceFromId(playlistId: string): SpotifyPlaylistSource {
  return {
    kind: "spotify-playlist",
    originalInput: `https://open.spotify.com/playlist/${playlistId}`,
    identity: `spotify-playlist:${playlistId}`,
    title: playlistId,
    playlistId,
    startMs: null,
    endMs: null,
  };
}

function isMusicSourceInputError(value: unknown): value is MusicSourceInputError {
  return typeof value === "string" && Object.hasOwn(MUSIC_SOURCE_INPUT_ERROR_MESSAGE_KEYS, value);
}

function linkText(value: unknown): string {
  if (typeof value === "string" && value) return value;
  throw new Error("Invalid music link response");
}

function linkTime(value: unknown): number | null {
  if (value === null || (typeof value === "number" && Number.isSafeInteger(value) && value >= 0)) return value;
  throw new Error("Invalid music link response");
}

function parseLinkSource(value: object, input: string): OnlineMusicSource {
  const raw = value as Record<string, unknown>;
  const originalInput = input.trim();
  switch (raw.kind) {
    case "youtube-video":
      return {
        ...youtubeVideoSourceFromId(linkText(raw.videoId), { startMs: linkTime(raw.startMs), endMs: linkTime(raw.endMs) }),
        originalInput,
      };
    case "youtube-playlist":
      return {
        ...youtubePlaylistSourceFromId(linkText(raw.playlistId), {
          videoId: raw.videoId === null ? null : linkText(raw.videoId),
          startMs: linkTime(raw.startMs),
          endMs: linkTime(raw.endMs),
        }),
        originalInput,
      };
    case "spotify-track":
      return { ...spotifyTrackSourceFromId(linkText(raw.trackId)), originalInput };
    case "spotify-playlist":
      return { ...spotifyPlaylistSourceFromId(linkText(raw.playlistId)), originalInput };
    case "spotify-short-link":
      return { kind: "spotify-short-link", originalInput, code: linkText(raw.code) };
    default:
      throw new Error("Invalid music link response");
  }
}

/**
 * Validates the native answer to a typed link and names the source it leads to.
 *
 * @param value The answer of the native link reader.
 * @param input The link as typed.
 * @throws When the answer has another shape.
 */
export function parseMusicLinkReading(value: unknown, input: string): MusicLinkReading {
  if (typeof value === "object" && value !== null && "source" in value && "error" in value) {
    const { source, error } = value;
    if (typeof source === "object" && source !== null && error === null) {
      return { source: parseLinkSource(source, input), error: null };
    }
    if (source === null && isMusicSourceInputError(error)) return { source: null, error };
  }
  throw new Error("Invalid music link response");
}

function makeLocalFileSource(
  originalInput: string,
  path: string,
  title?: string,
  artworkPath?: string | null,
): LocalFileSource {
  const normalizedPath = normalizeLocalPath(path);
  return {
    kind: "local-file",
    originalInput,
    identity: `local:${normalizedPath}`,
    title: title?.trim() || fileNameFromPath(normalizedPath),
    path: normalizedPath,
    artworkPath: artworkPath ? normalizeLocalPath(artworkPath) : null,
    startMs: null,
    endMs: null,
  };
}

function normalizeLocalPath(path: string): string {
  return path.replace(/\\/g, "/");
}

function fileNameFromPath(path: string): string {
  const name = path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
  const dotIndex = name.lastIndexOf(".");
  return dotIndex > 0 ? name.slice(0, dotIndex) : name;
}
