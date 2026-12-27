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

/** Why typed source input could not be parsed. */
export type MusicSourceInputError =
  | "empty"
  | "unsupported"
  | "not-absolute"
  | "invalid-youtube-playlist"
  | "invalid-youtube-video"
  | "missing-youtube-id"
  | "unsupported-spotify-link";

/** Message for every source input error. */
export const MUSIC_SOURCE_INPUT_ERROR_MESSAGE_KEYS: Readonly<Record<MusicSourceInputError, MusicErrorKey>> = {
  empty: "music.errors.onlineLinkRequired",
  unsupported: "music.errors.onlineLinkRequired",
  "not-absolute": "music.errors.onlineLinkRequired",
  "invalid-youtube-playlist": "music.errors.youtubePlaylistIdInvalid",
  "invalid-youtube-video": "music.errors.youtubeVideoIdInvalid",
  "missing-youtube-id": "music.errors.youtubeIdMissing",
  "unsupported-spotify-link": "music.errors.spotifyLinkUnsupported",
};

export interface SourceParseResult {
  source: LocalFileSource | OnlineMusicSource | null;
  error: MusicSourceInputError | null;
}

const YOUTUBE_HOSTS = new Set([
  "youtube.com",
  "www.youtube.com",
  "m.youtube.com",
  "music.youtube.com",
  "youtu.be",
  "www.youtu.be",
  "youtube-nocookie.com",
  "www.youtube-nocookie.com",
]);

const SPOTIFY_HOSTS = new Set(["open.spotify.com", "spotify.com", "www.spotify.com"]);
const SPOTIFY_SHORT_LINK_HOST = "spotify.link";

const SPOTIFY_ID_PATTERN = /^[0-9A-Za-z]{22}$/;
const SPOTIFY_SHORT_LINK_PATH_PATTERN = /^\/([0-9A-Za-z_-]{1,64})\/?$/;
const VIDEO_ID_PATTERN = /^[a-zA-Z0-9_-]{6,}$/;
const PLAYLIST_ID_PATTERN = /^[a-zA-Z0-9_-]{2,}$/;
/**
 * Lists that YouTube makes up around one video, such as `RDMM` and `RDAMVM` followed by its ID. They have no page to
 * read. `RDCLAK` lists are real playlists of YouTube Music.
 */
const AUTOMATIC_LIST_PATTERN = /^RD(?!CLAK)/;
const WINDOWS_ABSOLUTE_PATH_PATTERN = /^[a-zA-Z]:[\\/]/;
const URL_LIKE_PATTERN = /^[a-zA-Z][a-zA-Z\d+.-]*:/;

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

export function parseMusicSourceInput(input: string): SourceParseResult {
  const trimmed = input.trim();
  if (!trimmed) {
    return { source: null, error: "empty" };
  }

  const url = parseUrl(trimmed);
  if (url) {
    if (isYouTubeUrl(url)) {
      return parseYouTubeSource(trimmed, url);
    }
    if (url.protocol === "spotify:" || SPOTIFY_HOSTS.has(url.hostname.toLowerCase())) {
      return parseSpotifySource(trimmed, url);
    }
    if (url.hostname.toLowerCase() === SPOTIFY_SHORT_LINK_HOST) {
      return parseSpotifyShortLink(trimmed, url);
    }
    if (url.protocol === "file:") {
      const path = decodeFileUrl(url);
      return {
        source: makeLocalFileSource(trimmed, path),
        error: null,
      };
    }
    return { source: null, error: "unsupported" };
  }

  if (looksLikeLocalPath(trimmed)) {
    return {
      source: makeLocalFileSource(trimmed, trimmed),
      error: null,
    };
  }

  return { source: null, error: "not-absolute" };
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

export function parseTimestampMs(value: string | null): number | null {
  if (!value) return null;
  const trimmed = value.trim().toLowerCase();
  if (!trimmed) return null;

  if (/^\d+(\.\d+)?$/.test(trimmed)) {
    return secondsToMs(Number(trimmed));
  }

  const colonValue = parseColonTimestamp(trimmed);
  if (colonValue !== null) return colonValue;

  const tokenPattern = /(\d+(?:\.\d+)?)(h|m|s)/g;
  let totalSeconds = 0;
  let consumed = "";
  for (const match of trimmed.matchAll(tokenPattern)) {
    const amount = Number(match[1]);
    const unit = match[2];
    consumed += match[0];
    if (unit === "h") totalSeconds += amount * 3600;
    if (unit === "m") totalSeconds += amount * 60;
    if (unit === "s") totalSeconds += amount;
  }
  if (consumed.length > 0 && consumed === trimmed.replace(/\s+/g, "")) {
    return secondsToMs(totalSeconds);
  }

  return null;
}

function parseYouTubeSource(originalInput: string, url: URL): SourceParseResult {
  const videoId = extractYouTubeVideoId(url);
  const listId = url.searchParams.get("list");
  // A song copied while its radio plays names the radio too, and only the song was meant.
  const playlistId = videoId && listId && AUTOMATIC_LIST_PATTERN.test(listId) ? null : listId;
  const startMs = parseTimestampMs(
    url.searchParams.get("start")
      ?? url.searchParams.get("t")
      ?? url.searchParams.get("time_continue"),
  );
  const endMs = parseTimestampMs(url.searchParams.get("end") ?? url.searchParams.get("end_seconds"));

  if (playlistId && !PLAYLIST_ID_PATTERN.test(playlistId)) {
    return { source: null, error: "invalid-youtube-playlist" };
  }
  if (videoId && !VIDEO_ID_PATTERN.test(videoId)) {
    return { source: null, error: "invalid-youtube-video" };
  }

  if (playlistId) {
    return {
      source: {
        kind: "youtube-playlist",
        originalInput,
        identity: makeYouTubePlaylistIdentity(playlistId, videoId),
        title: playlistId,
        playlistId,
        videoId,
        startMs,
        endMs,
      },
      error: null,
    };
  }

  if (videoId) {
    return {
      source: {
        kind: "youtube-video",
        originalInput,
        identity: `youtube:video:${videoId}`,
        title: videoId,
        videoId,
        startMs,
        endMs,
      },
      error: null,
    };
  }

  return { source: null, error: "missing-youtube-id" };
}

/**
 * Reads a Spotify link or URI. A link may start with a language segment and either form may name the playlist owner,
 * so the kind and the id are the last two parts.
 */
function parseSpotifySource(originalInput: string, url: URL): SourceParseResult {
  const parts = url.pathname.split(url.protocol === "spotify:" ? ":" : "/").filter(Boolean);
  const [kind, id] = parts.slice(-2);
  if (id && SPOTIFY_ID_PATTERN.test(id)) {
    if (kind === "track") return { source: { ...spotifyTrackSourceFromId(id), originalInput }, error: null };
    if (kind === "playlist") return { source: { ...spotifyPlaylistSourceFromId(id), originalInput }, error: null };
  }
  return { source: null, error: "unsupported-spotify-link" };
}

function parseSpotifyShortLink(originalInput: string, url: URL): SourceParseResult {
  const code = SPOTIFY_SHORT_LINK_PATH_PATTERN.exec(url.pathname)?.[1];
  return code
    ? { source: { kind: "spotify-short-link", originalInput, code }, error: null }
    : { source: null, error: "unsupported-spotify-link" };
}

function parseUrl(input: string): URL | null {
  try {
    return new URL(input);
  } catch {
    return null;
  }
}

function isYouTubeUrl(url: URL): boolean {
  return YOUTUBE_HOSTS.has(url.hostname.toLowerCase());
}

function extractYouTubeVideoId(url: URL): string | null {
  const host = url.hostname.toLowerCase();
  if (host === "youtu.be" || host === "www.youtu.be") {
    return firstPathSegment(url);
  }
  if (url.pathname === "/watch") {
    return url.searchParams.get("v");
  }
  const segments = url.pathname.split("/").filter(Boolean);
  if (segments[0] === "embed" || segments[0] === "shorts" || segments[0] === "live") {
    return segments[1] ?? null;
  }
  return null;
}

function firstPathSegment(url: URL): string | null {
  return url.pathname.split("/").filter(Boolean)[0] ?? null;
}

function makeYouTubePlaylistIdentity(playlistId: string, videoId: string | null): string {
  return videoId
    ? `youtube:playlist:${playlistId}:video:${videoId}`
    : `youtube:playlist:${playlistId}`;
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

function decodeFileUrl(url: URL): string {
  if (url.hostname && url.hostname !== "localhost") {
    return `//${url.hostname}${decodeURIComponent(url.pathname)}`;
  }
  return decodeURIComponent(url.pathname);
}

function looksLikeLocalPath(value: string): boolean {
  if (URL_LIKE_PATTERN.test(value)) return false;
  return value.startsWith("/") || WINDOWS_ABSOLUTE_PATH_PATTERN.test(value);
}

function fileNameFromPath(path: string): string {
  const name = path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
  const dotIndex = name.lastIndexOf(".");
  return dotIndex > 0 ? name.slice(0, dotIndex) : name;
}

function parseColonTimestamp(value: string): number | null {
  const pieces = value.split(":");
  if (pieces.length < 2 || pieces.length > 3) return null;
  if (!pieces.every((piece) => /^\d+(\.\d+)?$/.test(piece))) return null;
  const numbers = pieces.map(Number);
  if (numbers.some((number) => !Number.isFinite(number))) return null;
  const seconds = pieces.length === 2
    ? numbers[0] * 60 + numbers[1]
    : numbers[0] * 3600 + numbers[1] * 60 + numbers[2];
  return secondsToMs(seconds);
}

function secondsToMs(seconds: number): number {
  return Math.max(0, Math.round(seconds * 1000));
}
