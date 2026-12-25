import {
  getYouTubeMetadata,
  readYouTubePlaylist,
  type MusicYouTubeMetadataResponse,
  type YouTubePlaylistRead,
} from "$lib/api/music";
import type { YouTubePlaylistSource, YouTubeVideoSource } from "$lib/music/sources";
import { LocalizedError } from "$lib/i18n/user-errors";
import { translate, type TranslationKey } from "$lib/i18n/translator.svelte";

export type MusicYouTubeResolutionSource = YouTubeVideoSource | YouTubePlaylistSource;

export interface MusicYouTubePreviewVideo {
  videoId: string;
  title: string;
  channel: string;
  durationMs: number | null;
  metadataResolved: boolean;
}

export interface MusicYouTubeSourcePreview {
  kind: "youtube-video" | "youtube-playlist";
  videoId: string | null;
  playlistId: string | null;
  title: string;
  channel: string;
  durationMs: number | null;
  videoIds: string[];
  videos: MusicYouTubePreviewVideo[];
  /** Whether the playlist holds more videos than were read, or may do so. */
  partial: boolean;
  duplicateCount: number;
}

export interface MusicYouTubeResolverDependencies {
  metadata(playlistId: string | null, videoIds: string[]): Promise<MusicYouTubeMetadataResponse>;
  readPlaylist(playlistId: string): Promise<YouTubePlaylistRead>;
}

const defaultDependencies: MusicYouTubeResolverDependencies = {
  metadata: getYouTubeMetadata,
  readPlaylist: readYouTubePlaylist,
};

/** Message for every code that a failed playlist read reports. */
const PLAYLIST_READ_ERROR_MESSAGE_KEYS = {
  "youtube-player-unavailable": "music.errors.youtubePlaylistNeedsBrowser",
  "youtube-extension-outdated": "music.nativeSession.youtubeExtensionOutdated",
  "youtube-access-needed": "music.errors.youtubeAccessNeeded",
  "youtube-playlist-not-found": "music.errors.youtubePlaylistUnavailable",
  "youtube-playlist-timeout": "music.errors.youtubeTimedOut",
  "youtube-playlist-failed": "music.errors.youtubeResolveFailed",
} as const satisfies Readonly<Record<string, TranslationKey>>;

function isPlaylistReadError(value: unknown): value is keyof typeof PLAYLIST_READ_ERROR_MESSAGE_KEYS {
  return typeof value === "string" && Object.hasOwn(PLAYLIST_READ_ERROR_MESSAGE_KEYS, value);
}

/** Whether a resolution failed because the browser extension may not use YouTube yet. */
export function isYouTubeAccessNeeded(error: unknown): boolean {
  const code: keyof typeof PLAYLIST_READ_ERROR_MESSAGE_KEYS = "youtube-access-needed";
  return error instanceof LocalizedError && error.cause === code;
}

function cancelled(): DOMException {
  return new DOMException("Resolution cancelled", "AbortError");
}

/** Settles with the work, or rejects as soon as the signal aborts; the work itself is left to finish unobserved. */
function untilAborted<T>(work: Promise<T>, signal: AbortSignal): Promise<T> {
  return new Promise((resolve, reject) => {
    const onAbort = (): void => reject(cancelled());
    signal.addEventListener("abort", onAbort, { once: true });
    work.then(resolve, reject).finally(() => signal.removeEventListener("abort", onAbort));
  });
}

async function resolveVideo(
  source: YouTubeVideoSource,
  signal: AbortSignal,
  dependencies: MusicYouTubeResolverDependencies,
): Promise<MusicYouTubeSourcePreview> {
  const metadata = await untilAborted(dependencies.metadata(null, [source.videoId]), signal)
    .catch((error: unknown) => {
      if (signal.aborted) throw error;
      throw new LocalizedError(translate("music.errors.youtubeResolveFailed"), { cause: error });
    });
  if (metadata.missingVideoIds.includes(source.videoId)) {
    throw new LocalizedError(translate("music.errors.youtubeUnavailable"));
  }
  const details = metadata.videos.find((video) => video.videoId === source.videoId);
  // YouTube describes no video whose owner blocks embedding, but such a video still plays in its tab.
  if (!details && !metadata.restrictedVideoIds.includes(source.videoId)) {
    throw new LocalizedError(translate("music.errors.youtubeResolveFailed"));
  }
  const video: MusicYouTubePreviewVideo = {
    videoId: source.videoId,
    title: details?.title.trim() || source.title,
    channel: details?.channel.trim() ?? "",
    durationMs: null,
    metadataResolved: Boolean(details?.title.trim()),
  };
  return {
    kind: "youtube-video",
    videoId: source.videoId,
    playlistId: null,
    title: video.title,
    channel: video.channel,
    durationMs: null,
    videoIds: [source.videoId],
    videos: [video],
    partial: false,
    duplicateCount: 0,
  };
}

async function resolvePlaylist(
  source: YouTubePlaylistSource,
  signal: AbortSignal,
  dependencies: MusicYouTubeResolverDependencies,
): Promise<MusicYouTubeSourcePreview> {
  const playlist = await untilAborted(dependencies.readPlaylist(source.playlistId), signal)
    .catch((error: unknown) => {
      if (signal.aborted) throw error;
      const key = isPlaylistReadError(error) ? PLAYLIST_READ_ERROR_MESSAGE_KEYS[error] : "music.errors.youtubeResolveFailed";
      throw new LocalizedError(translate(key), { cause: error });
    });
  if (playlist.videos.length === 0) throw new LocalizedError(translate("music.errors.youtubePlaylistUnavailable"));
  const videos = new Map<string, MusicYouTubePreviewVideo>();
  for (const video of playlist.videos) {
    if (videos.has(video.videoId)) continue;
    const title = video.title?.trim() ?? "";
    videos.set(video.videoId, {
      videoId: video.videoId,
      title: title || video.videoId,
      channel: video.channel?.trim() ?? "",
      durationMs: video.durationMs,
      metadataResolved: title !== "",
    });
  }
  return {
    kind: "youtube-playlist",
    videoId: source.videoId,
    playlistId: source.playlistId,
    title: playlist.title?.trim() || source.title,
    channel: "",
    durationMs: null,
    videoIds: [...videos.keys()],
    videos: [...videos.values()],
    partial: playlist.total === null || playlist.total > playlist.videos.length,
    duplicateCount: 0,
  };
}

/**
 * Resolves one YouTube source: a video through its public metadata, and a playlist through the browser that plays YouTube.
 *
 * @throws A `LocalizedError` when YouTube or the browser cannot supply the source, or an `AbortError` when the signal aborts.
 */
export async function resolveMusicYouTubeSource(
  source: MusicYouTubeResolutionSource,
  signal: AbortSignal,
  overrides: Partial<MusicYouTubeResolverDependencies> = {},
): Promise<MusicYouTubeSourcePreview> {
  if (signal.aborted) throw cancelled();
  const dependencies = { ...defaultDependencies, ...overrides };
  return source.kind === "youtube-video"
    ? resolveVideo(source, signal, dependencies)
    : resolvePlaylist(source, signal, dependencies);
}
