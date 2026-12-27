import { YOUTUBE_ACCESS } from "./music-access.js";
import { createMusicTab } from "./music-tab.js";
import {
  firstPlaylistVideo,
  isPlaylistId,
  isVideoId,
  playlistIdFromUrl,
  playlistUrl,
  readPlaylistPanel,
  videoIdFromUrl,
  watchUrl,
} from "./youtube-page.js";

const PLAYLIST_READ_TIMEOUT_MS = 20_000;

/** @type {import("./music-tab.js").MusicSite} */
const YOUTUBE = {
  service: "youtube",
  storageKey: "youtubeTab",
  portName: "youtube-tab",
  files: ["youtube-tab.js"],
  access: YOUTUBE_ACCESS,
  isMediaId: isVideoId,
  mediaUrl: (mediaId) => watchUrl(mediaId),
  mediaIdFromUrl: videoIdFromUrl,
  isSitePage: (url) => videoIdFromUrl(url) !== null,
  userHost: "consent.youtube.com",
  changesSongsInPage: false,
  movesOnAfterEnd: true,
  releaseMs: 0,
};

/**
 * Plays YouTube videos in the managed tab, and reads playlists in a tab of their own.
 *
 * @param {{ browser: typeof chrome, send: (message: Record<string, unknown>) => void, setTimer: typeof setTimeout, clearTimer: typeof clearTimeout }} options
 *   Browser API and the way to the app.
 */
export function createYouTubePlayer({ browser, send, setTimer, clearTimer }) {
  const music = createMusicTab({ browser, site: YOUTUBE, send, setTimer });
  /** Playlist pages that are open for reading, by playlist ID. */
  const readings = new Map();

  async function readPlaylist(requestId, playlistId) {
    if (!(await browser.permissions.contains(YOUTUBE_ACCESS))) {
      send({ type: "read_failed", requestId, reason: "access" });
      return;
    }
    if (readings.has(playlistId)) {
      send({ type: "read_failed", requestId, reason: "failed" });
      return;
    }
    const reading = { requestId, tabId: null, loaded: null, stop: () => undefined, stopped: false };
    readings.set(playlistId, reading);
    const cancelled = new Promise((resolve) => {
      reading.stop = () => resolve(null);
    });
    let timer;
    const timeout = new Promise((resolve) => {
      timer = setTimer(() => resolve({ reason: "timeout" }), PLAYLIST_READ_TIMEOUT_MS);
    });
    const result = await Promise.race([
      readPlaylistPages(playlistId, reading).catch(() => ({ reason: "failed" })),
      timeout,
      cancelled,
    ]);
    clearTimer(timer);
    reading.stopped = true;
    readings.delete(playlistId);
    if (reading.tabId !== null) await browser.tabs.remove(reading.tabId).catch(() => undefined);
    if (!result) return;
    if (result.playlist) send({ type: "playlist", requestId, ...result.playlist });
    else send({ type: "read_failed", requestId, reason: result.reason });
  }

  /** Reads a playlist from two pages of a tab that stays in the background, so nothing plays. */
  async function readPlaylistPages(playlistId, reading) {
    let loaded = pageLoaded(reading);
    const created = await browser.tabs.create({ url: playlistUrl(playlistId), active: false });
    if (reading.stopped) {
      await browser.tabs.remove(created.id).catch(() => undefined);
      return { reason: "failed" };
    }
    reading.tabId = created.id;
    await loaded;
    const firstVideo = firstPlaylistVideo(await readPageData(created.id));
    if (!firstVideo) return { reason: "not_found" };
    loaded = pageLoaded(reading);
    await browser.tabs.update(created.id, { url: watchUrl(firstVideo, playlistId) });
    await loaded;
    const playlist = readPlaylistPanel(await readPageData(created.id));
    return playlist?.items.length ? { playlist } : { reason: "not_found" };
  }

  function pageLoaded(reading) {
    return new Promise((resolve) => {
      reading.loaded = resolve;
    });
  }

  async function readPageData(tabId) {
    const [result] = await browser.scripting.executeScript({ target: { tabId }, func: pageDataText });
    if (typeof result?.result !== "string") return null;
    return JSON.parse(result.result);
  }

  browser.webNavigation.onDOMContentLoaded.addListener((details) => {
    if (details.frameId !== 0) return;
    for (const [playlistId, reading] of readings) {
      // The page may load before the browser answers with the ID of its new tab.
      const opening = reading.tabId === null && playlistIdFromUrl(details.url) === playlistId;
      if (opening || reading.tabId === details.tabId) reading.loaded?.();
    }
  });

  return {
    /** @param {Record<string, unknown>} message Command of the app for YouTube. */
    handleCommand(message) {
      switch (message.type) {
        case "read_playlist":
          if (isPlaylistId(message.playlistId)) void readPlaylist(message.requestId, message.playlistId);
          break;
        case "cancel_read":
          for (const reading of readings.values()) {
            if (reading.requestId === message.requestId) reading.stop();
          }
          break;
        default:
          music.handleCommand(message);
      }
    },

    appClosed: music.appClosed,

    /** @param {number} tabId Tab that shows the page. @param {string} url Page URL. */
    ownsPage(tabId, url) {
      const reading = readings.get(playlistIdFromUrl(url));
      if (reading && (reading.tabId === null || reading.tabId === tabId)) return true;
      return music.ownsPage(tabId, url);
    },
  };
}

/** Returns the data that YouTube embeds in its own page. Runs inside the page's tab. */
function pageDataText() {
  const prefix = "var ytInitialData = ";
  for (const script of document.scripts) {
    const text = script.textContent.trim();
    if (text.startsWith(prefix)) return text.slice(prefix.length).replace(/;$/, "");
  }
  return null;
}
