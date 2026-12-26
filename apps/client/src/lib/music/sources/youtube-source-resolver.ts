import {
  getYouTubeMetadata,
  readMusicTabPlaylist,
  type MusicTabPage,
  type MusicTabReadProgress,
  type YouTubeVideoMetadata,
} from "$lib/api/music";
import type { YouTubePlaylistSource, YouTubeVideoSource } from "$lib/music/sources";
import { LocalizedError } from "$lib/i18n/user-errors";
import { translate } from "$lib/i18n/translator.svelte";
import { resolutionCancelled, tabReadError, untilAborted } from "./tab-read";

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
  metadata(videoId: string): Promise<YouTubeVideoMetadata>;
  readPlaylist(
    playlistId: string,
    signal: AbortSignal,
    onProgress?: (progress: MusicTabReadProgress) => void,
  ): Promise<MusicTabPage>;
}

const defaultDependencies: MusicYouTubeResolverDependencies = {
  metadata: getYouTubeMetadata,
  readPlaylist: (playlistId, signal, onProgress) => readMusicTabPlaylist("youtube", playlistId, signal, onProgress),
};

async function resolveVideo(
  source: YouTubeVideoSource,
  signal: AbortSignal,
  dependencies: MusicYouTubeResolverDependencies,
): Promise<MusicYouTubeSourcePreview> {
  const metadata = await untilAborted(dependencies.metadata(source.videoId), signal)
    .catch((error: unknown) => {
      if (signal.aborted) throw error;
      throw new LocalizedError(translate("music.errors.youtubeResolveFailed"), { cause: error });
    });
  if (metadata.status === "missing") throw new LocalizedError(translate("music.errors.youtubeUnavailable"));
  if (metadata.status === "unknown") throw new LocalizedError(translate("music.errors.youtubeResolveFailed"));
  // A restricted video has no details here, but it plays in its tab, which then reports its texts.
  const title = metadata.status === "found" ? metadata.title.trim() : "";
  const video: MusicYouTubePreviewVideo = {
    videoId: source.videoId,
    title: title || source.title,
    channel: metadata.status === "found" ? metadata.channel.trim() : "",
    durationMs: null,
    metadataResolved: title !== "",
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
  onProgress: ((progress: MusicTabReadProgress) => void) | undefined,
  dependencies: MusicYouTubeResolverDependencies,
): Promise<MusicYouTubeSourcePreview> {
  const playlist = await untilAborted(dependencies.readPlaylist(source.playlistId, signal, onProgress), signal)
    .catch((error: unknown) => {
      if (signal.aborted) throw error;
      throw tabReadError("youtube", error);
    });
  if (playlist.items.length === 0) throw new LocalizedError(translate("music.errors.youtubePlaylistUnavailable"));
  const videos = new Map<string, MusicYouTubePreviewVideo>();
  for (const video of playlist.items) {
    if (videos.has(video.mediaId)) continue;
    const title = video.title?.trim() ?? "";
    videos.set(video.mediaId, {
      videoId: video.mediaId,
      title: title || video.mediaId,
      channel: video.creator?.trim() ?? "",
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
    partial: playlist.total === null || playlist.total > playlist.items.length,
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
  onProgress?: (progress: MusicTabReadProgress) => void,
  overrides: Partial<MusicYouTubeResolverDependencies> = {},
): Promise<MusicYouTubeSourcePreview> {
  if (signal.aborted) throw resolutionCancelled();
  const dependencies = { ...defaultDependencies, ...overrides };
  return source.kind === "youtube-video"
    ? resolveVideo(source, signal, dependencies)
    : resolvePlaylist(source, signal, onProgress, dependencies);
}
