import { invoke } from "@tauri-apps/api/core";
import { translate } from "$lib/i18n/translator.svelte";

export interface MediaFolderTrack {
  path: string;
  title: string;
  artworkPath: string | null;
}

export interface MediaFolderSelection {
  folderPath: string;
  displayName?: string | null;
  tracks: MediaFolderTrack[];
  truncated: boolean;
}

/**
 * What YouTube's public metadata says about one video: its texts, that it was removed, is private, or never existed
 * (`missing`), that its owner blocks embedding and so gets no details (`restricted`), or nothing usable (`unknown`).
 */
export type YouTubeVideoMetadata =
  | { status: "found"; title: string; channel: string }
  | { status: "missing" | "restricted" | "unknown" };

/** One video of a playlist that the browser tab read. */
export interface YouTubePlaylistReadVideo {
  videoId: string;
  title: string | null;
  channel: string | null;
  durationMs: number | null;
}

/** What the browser tab read of a playlist; `total` is the count that YouTube states. */
export interface YouTubePlaylistRead {
  title: string | null;
  total: number | null;
  videos: YouTubePlaylistReadVideo[];
}

export async function pickMediaFolder(): Promise<MediaFolderSelection | null> {
  return invoke("music_pick_media_folder");
}

export async function detectDefaultMusicFolder(): Promise<MediaFolderSelection | null> {
  return invoke("music_detect_default_folder");
}

export async function pickMusicRootBindingFolder(): Promise<string | null> {
  return invoke<string | null>("music_pick_root_binding_folder");
}

export async function pickMediaFile(): Promise<string | null> {
  return invoke("music_pick_media_file");
}

export async function pickSoundscapeFile(): Promise<string | null> {
  return invoke("music_pick_soundscape_file");
}

/**
 * Lets the user pick an image, copies it into the active vault as managed artwork, and returns
 * the managed reference an artwork override stores, or `null` when canceled.
 */
export async function pickArtworkFile(): Promise<string | null> {
  return invoke("music_pick_artwork_file");
}

/** Reads managed artwork of the active vault, by its reference, as a data URL. */
export async function loadMusicArtworkAssetDataUrl(reference: string): Promise<string> {
  return invoke("music_artwork_asset_data_url", { reference });
}

export async function pickAndReadMusicInterchangeFile(): Promise<string | null> {
  const contents = await invoke<unknown>("music_pick_and_read_interchange_file");
  if (contents !== null && typeof contents !== "string") throw new Error("Invalid Music import file response");
  return contents;
}

export async function loadArtworkDataUrl(path: string): Promise<string> {
  return invoke("music_artwork_data_url", { path });
}

export async function loadEmbeddedArtworkDataUrl(path: string): Promise<string | null> {
  return invoke("music_embedded_artwork_data_url", { path });
}

/** Hosts a media file for this window and returns the URL that plays it. */
export async function registerMediaFile(path: string, generation: number): Promise<string> {
  return invoke("music_register_media_file", { path, generation });
}

/** Hosts the cover of a track for this window, from its stored location or else from the media file itself. */
export async function registerTrackArtwork(
  path: string,
  artworkPath: string | null,
  generation: number,
): Promise<string | null> {
  return invoke("music_register_track_artwork", { path, artworkPath, generation });
}

/** Releases the media this window registered up to a generation, except the listed URLs. */
export async function retainHostedMedia(mediaUrls: string[], generation: number): Promise<void> {
  await invoke("music_retain_hosted_media", { mediaUrls, generation });
}

export async function revealLocalFile(path: string): Promise<void> {
  await invoke("music_reveal_local_file", { path });
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function optionalText(value: unknown): string | null {
  return typeof value === "string" ? value : null;
}

function optionalCount(value: unknown): number | null {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0 ? value : null;
}

/** Validates a playlist read, since its texts and counts come from a web page. */
export function parseYouTubePlaylistRead(value: unknown): YouTubePlaylistRead {
  if (!isRecord(value) || !Array.isArray(value.videos)) throw new Error("Invalid YouTube playlist response");
  return {
    title: optionalText(value.title),
    total: optionalCount(value.total),
    videos: value.videos.map((video: unknown) => {
      if (!isRecord(video) || typeof video.videoId !== "string") throw new Error("Invalid YouTube playlist video");
      return {
        videoId: video.videoId,
        title: optionalText(video.title),
        channel: optionalText(video.channel),
        durationMs: optionalCount(video.durationMs),
      };
    }),
  };
}

/** Brings the browser tab that plays YouTube to the front. */
export async function showYouTubeTab(): Promise<void> {
  await invoke("music_youtube_tab_show");
}

/**
 * Reads the videos of a YouTube playlist in a temporary browser tab. It can hold fewer videos than its total.
 *
 * @throws A stable code such as `youtube-player-unavailable` or `youtube-playlist-not-found`.
 */
export async function readYouTubePlaylist(playlistId: string): Promise<YouTubePlaylistRead> {
  return parseYouTubePlaylistRead(await invoke("music_youtube_tab_read_playlist", { playlistId }));
}

/** Validates the public metadata of a video. */
export function parseYouTubeVideoMetadata(value: unknown): YouTubeVideoMetadata {
  if (isRecord(value)) {
    const { status, title, channel } = value;
    if (status === "missing" || status === "restricted" || status === "unknown") return { status };
    if (status === "found" && typeof title === "string" && typeof channel === "string") return { status, title, channel };
  }
  throw new Error("Invalid YouTube video response");
}

/** Reads the public title and channel of one video. */
export async function getYouTubeMetadata(videoId: string): Promise<YouTubeVideoMetadata> {
  return parseYouTubeVideoMetadata(await invoke("music_youtube_metadata", { videoId }));
}

/** The YouTube picture a view needs: `small` for lists and previews, `large` for the player. */
export type YouTubeThumbnailSize = "small" | "large";

/** Loads a validated YouTube thumbnail from the device-local image cache. */
export async function getYouTubeThumbnail(videoId: string, size: YouTubeThumbnailSize): Promise<string | null> {
  return invoke("music_youtube_thumbnail", { videoId, size });
}

/**
 * Asks natively before playing local files that no picker or root binding on this device
 * granted. Resolves `false` when the user cancels; granted files never show the dialog.
 */
export async function confirmLocalMusicSources(paths: readonly string[]): Promise<boolean> {
  return invoke<boolean>("music_confirm_local_sources", {
    paths,
    prompt: {
      title: translate("music.nativeSession.localSourceReviewTitle"),
      message: translate("music.nativeSession.localSourceReviewMessage"),
      allowLabel: translate("music.nativeSession.localSourceReviewAllow"),
      cancelLabel: translate("music.nativeSession.localSourceReviewCancel"),
      moreLabel: translate("music.nativeSession.localSourceReviewMore"),
    },
  });
}
