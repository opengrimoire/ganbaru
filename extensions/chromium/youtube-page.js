const YOUTUBE_ORIGIN = "https://www.youtube.com";
const VIDEO_ID = /^[A-Za-z0-9_-]{11}$/;
const PLAYLIST_ID = /^[A-Za-z0-9_-]{2,64}$/;
const MAX_TEXT_LENGTH = 500;
const MAX_PLAYLIST_VIDEOS = 200;

/**
 * @param {unknown} value Candidate video ID.
 * @returns {value is string} Whether the value is a YouTube video ID.
 */
export function isVideoId(value) {
  return typeof value === "string" && VIDEO_ID.test(value);
}

/**
 * @param {unknown} value Candidate playlist ID.
 * @returns {value is string} Whether the value is a YouTube playlist ID.
 */
export function isPlaylistId(value) {
  return typeof value === "string" && PLAYLIST_ID.test(value);
}

/**
 * Builds the watch page address of a video.
 *
 * @param {string} videoId YouTube video ID.
 * @param {string} [playlistId] Playlist to show beside the video.
 * @returns {string} The page URL.
 */
export function watchUrl(videoId, playlistId) {
  const url = new URL("/watch", YOUTUBE_ORIGIN);
  url.searchParams.set("v", videoId);
  if (playlistId) url.searchParams.set("list", playlistId);
  return url.href;
}

/**
 * @param {string} playlistId YouTube playlist ID.
 * @returns {string} The playlist page URL.
 */
export function playlistUrl(playlistId) {
  const url = new URL("/playlist", YOUTUBE_ORIGIN);
  url.searchParams.set("list", playlistId);
  return url.href;
}

/**
 * Reads the video ID of a watch page on the exact YouTube origin.
 *
 * @param {unknown} url Page URL.
 * @returns {string | null} The video ID, or null for any other page.
 */
export function videoIdFromUrl(url) {
  const parsed = youtubeUrl(url);
  if (!parsed || parsed.pathname !== "/watch") return null;
  const videoId = parsed.searchParams.get("v");
  return isVideoId(videoId) ? videoId : null;
}

/**
 * Reads the playlist ID of a playlist or watch page on the exact YouTube origin.
 *
 * @param {unknown} url Page URL.
 * @returns {string | null} The playlist ID, or null for any other page.
 */
export function playlistIdFromUrl(url) {
  const parsed = youtubeUrl(url);
  if (!parsed || (parsed.pathname !== "/watch" && parsed.pathname !== "/playlist")) return null;
  const playlistId = parsed.searchParams.get("list");
  return isPlaylistId(playlistId) ? playlistId : null;
}

/**
 * Bounds text read from a page.
 *
 * @param {unknown} value Page text.
 * @returns {string | null} The trimmed text, or null when there is none.
 */
export function pageText(value) {
  if (typeof value !== "string") return null;
  const text = value.trim().slice(0, MAX_TEXT_LENGTH);
  return text || null;
}

/**
 * Finds the first video of a playlist page.
 *
 * @param {unknown} data Page data of a playlist page.
 * @returns {string | null} The video ID, or null when the playlist shows no video.
 */
export function firstPlaylistVideo(data) {
  let found = null;
  visit(data, (key, value) => {
    if (key !== "lockupViewModel" && key !== "playlistVideoRenderer") return false;
    const videoId = value.contentId ?? value.videoId;
    if (isVideoId(videoId)) found = videoId;
    return found !== null;
  });
  return found;
}

/**
 * Reads the playlist that a watch page shows beside its video.
 *
 * @param {unknown} data Page data of a watch page opened with a playlist.
 * @returns {{ title: string | null, total: number | null, items: Array<{ mediaId: string, title: string | null, creator: string | null, imageId: null, durationMs: number | null }> } | null}
 *   The playlist, or null when the page shows none.
 */
export function readPlaylistPanel(data) {
  const panel = data?.contents?.twoColumnWatchNextResults?.playlist?.playlist;
  if (!panel || !Array.isArray(panel.contents)) return null;
  const items = [];
  for (const entry of panel.contents) {
    const video = entry?.playlistPanelVideoRenderer;
    if (!isVideoId(video?.videoId)) continue;
    items.push({
      mediaId: video.videoId,
      title: rendererText(video.title),
      creator: rendererText(video.shortBylineText),
      imageId: null,
      durationMs: clockMs(rendererText(video.lengthText)),
    });
    if (items.length === MAX_PLAYLIST_VIDEOS) break;
  }
  return {
    title: rendererText(panel.title) ?? pageText(panel.title),
    total: Number.isSafeInteger(panel.totalVideos) && panel.totalVideos >= 0
      ? panel.totalVideos
      : null,
    items,
  };
}

function youtubeUrl(url) {
  if (typeof url !== "string") return null;
  try {
    const parsed = new URL(url);
    return parsed.origin === YOUTUBE_ORIGIN ? parsed : null;
  } catch {
    return null;
  }
}

function rendererText(value) {
  if (typeof value?.simpleText === "string") return pageText(value.simpleText);
  if (!Array.isArray(value?.runs)) return null;
  return pageText(value.runs.map((run) => (typeof run?.text === "string" ? run.text : "")).join(""));
}

function clockMs(text) {
  if (!text || !/^\d{1,3}(:\d{2}){1,2}$/.test(text)) return null;
  return text.split(":").reduce((total, part) => total * 60 + Number(part), 0) * 1000;
}

function visit(root, matches) {
  const pending = [root];
  while (pending.length > 0) {
    const node = pending.shift();
    if (!node || typeof node !== "object") continue;
    for (const [key, value] of Object.entries(node)) {
      if (!value || typeof value !== "object") continue;
      if (matches(key, value)) return;
      pending.push(value);
    }
  }
}
