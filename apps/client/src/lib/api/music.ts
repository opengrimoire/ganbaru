import { Channel, invoke } from "@tauri-apps/api/core";
import { parseMusicLinkReading, type MusicLinkReading } from "$lib/music/sources";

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

const MUSIC_TAB_READ_ENDS = ["complete", "limit", "stalled", "hidden", "closed", "changed"] as const;

/**
 * Why the read of a playlist stopped: every item was read, Ganbaru's own limit, a page that showed no more, a page
 * that stayed out of view, a tab that was closed, or a list that changed meanwhile.
 */
export type MusicTabReadEnd = (typeof MUSIC_TAB_READ_ENDS)[number];

/** How far the read of a playlist is; `hidden` means that the page has to come into view to go on. */
export type MusicTabReadProgress =
  | { phase: "connecting" }
  | { phase: "reading"; read: number; total: number | null; hidden: boolean };

/** What the browser tab read of a page; `total` is the count that the page states, and `end` is null when unknown. */
export interface MusicTabPage {
  title: string | null;
  /** The cover of a Spotify playlist itself. */
  imageId: string | null;
  total: number | null;
  end: MusicTabReadEnd | null;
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
    imageId: optionalText(value.imageId),
    total: optionalCount(value.total),
    end: MUSIC_TAB_READ_ENDS.find((end) => end === value.end) ?? null,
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

/** Validates one progress event of a read, or returns null for an event of another shape. */
export function parseMusicTabReadProgress(value: unknown): MusicTabReadProgress | null {
  if (!isRecord(value)) return null;
  if (value.phase === "connecting") return { phase: "connecting" };
  const read = optionalCount(value.read);
  if (value.phase !== "reading" || read === null) return null;
  return { phase: "reading", read, total: optionalCount(value.total), hidden: value.hidden === true };
}

/** Runs one read under its own id, and stops it in the browser when the signal aborts. */
async function runMusicTabRead<T>(signal: AbortSignal, read: (readId: string) => Promise<T>): Promise<T> {
  signal.throwIfAborted();
  const readId = crypto.randomUUID();
  const cancel = (): void => {
    // The read ends by its own time limit when the request to stop it fails.
    invoke("music_tab_cancel_read", { readId }).catch((error: unknown) => {
      console.warn("Failed to stop reading a music tab:", error);
    });
  };
  signal.addEventListener("abort", cancel, { once: true });
  try {
    return await read(readId);
  } finally {
    signal.removeEventListener("abort", cancel);
  }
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
export async function readMusicTabPlaylist(
  service: MusicTabService,
  playlistId: string,
  signal: AbortSignal,
  onProgress?: (progress: MusicTabReadProgress) => void,
): Promise<MusicTabPage> {
  const channel = new Channel<unknown>();
  channel.onmessage = (value) => {
    const progress = parseMusicTabReadProgress(value);
    if (progress) onProgress?.(progress);
  };
  return runMusicTabRead(signal, async (readId) =>
    parseMusicTabPage(await invoke("music_tab_read_playlist", { service, playlistId, readId, onProgress: channel })));
}

/**
 * Reads the texts of one song in a temporary browser tab.
 *
 * @throws A stable code such as `player-unavailable`, `busy`, or `not-found`.
 */
export async function readMusicTabSong(
  service: MusicTabService,
  mediaId: string,
  signal: AbortSignal,
): Promise<MusicTabPageItem> {
  return runMusicTabRead(signal, async (readId) => {
    const [item] = parseMusicTabPage(await invoke("music_tab_read_song", { service, mediaId, readId })).items;
    if (!item) throw new Error("Invalid music tab page");
    return item;
  });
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

/** Reads what a typed YouTube or Spotify link leads to, without using the network. */
export async function readMusicLink(input: string): Promise<MusicLinkReading> {
  return parseMusicLinkReading(await invoke("music_link_read", { input }), input);
}

/**
 * Asks Spotify which page a `spotify.link` address leads to, or returns null when it names none.
 *
 * @throws When Spotify cannot be reached.
 */
export async function getSpotifyShortLinkTarget(code: string): Promise<string | null> {
  const address: unknown = await invoke("music_spotify_short_link", { code });
  if (address === null || typeof address === "string") return address;
  throw new Error("Invalid Spotify short link response");
}
