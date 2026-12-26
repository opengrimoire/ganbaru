import { invoke } from "@tauri-apps/api/core";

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

/** A streaming service that plays in a tab of the user's own browser. */
export type MusicTabService = "youtube" | "spotify";

/** One video or song that the browser tab read from a page. */
export interface MusicTabPageItem {
  mediaId: string;
  title: string | null;
  creator: string | null;
  imageId: string | null;
  durationMs: number | null;
}

/** What the browser tab read of a page; `total` is the count that the page states. */
export interface MusicTabPage {
  title: string | null;
  total: number | null;
  items: MusicTabPageItem[];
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

/** Validates what the tab read, since its texts and counts come from a web page. */
export function parseMusicTabPage(value: unknown): MusicTabPage {
  if (!isRecord(value) || !Array.isArray(value.items)) throw new Error("Invalid music tab page");
  return {
    title: optionalText(value.title),
    total: optionalCount(value.total),
    items: value.items.map((item: unknown) => {
      if (!isRecord(item) || typeof item.mediaId !== "string") throw new Error("Invalid music tab page item");
      return {
        mediaId: item.mediaId,
        title: optionalText(item.title),
        creator: optionalText(item.creator),
        imageId: optionalText(item.imageId),
        durationMs: optionalCount(item.durationMs),
      };
    }),
  };
}

/** Brings the browser tab that plays a service to the front. */
export async function showMusicTab(service: MusicTabService): Promise<void> {
  await invoke("music_tab_show", { service });
}

/**
 * Reads a playlist in a temporary browser tab. The page can hold fewer items than its total.
 *
 * @throws A stable code such as `player-unavailable` or `not-found`.
 */
export async function readMusicTabPlaylist(service: MusicTabService, playlistId: string): Promise<MusicTabPage> {
  return parseMusicTabPage(await invoke("music_tab_read_playlist", { service, playlistId }));
}

/**
 * Reads the texts of one song in a temporary browser tab.
 *
 * @throws A stable code such as `player-unavailable`, `busy`, or `not-found`.
 */
export async function readMusicTabSong(service: MusicTabService, mediaId: string): Promise<MusicTabPageItem> {
  const [item] = parseMusicTabPage(await invoke("music_tab_read_song", { service, mediaId })).items;
  if (!item) throw new Error("Invalid music tab page");
  return item;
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

/** Loads a validated Spotify cover from the device-local image cache. */
export async function getSpotifyCover(imageId: string): Promise<string | null> {
  return invoke("music_spotify_cover", { imageId });
}
