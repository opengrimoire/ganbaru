import { SPOTIFY_ACCESS } from "./music-access.js";
import { createMusicTab } from "./music-tab.js";
import { pageCoverId, pageMilliseconds, pageText } from "./page-values.js";
import {
  isSpotifyId,
  isSpotifyPage,
  spotifyPlaylistIdFromUrl,
  spotifyPlaylistUrl,
  trackIdFromUrl,
  trackUrl,
} from "./spotify-page.js";
import { returnToTab, userWindowId } from "./tab-focus.js";

const MAX_PLAYLIST_SONGS = 5000;
const SONG_READ_LIMIT_MS = 20_000;
const PLAYLIST_OPEN_LIMIT_MS = 15_000;
const PLAYLIST_STALL_LIMIT_MS = 20_000;
/** Steps at the end of a list without new songs, since the last rows may still be on their way. */
const QUIET_STEPS_AT_END = 2;
/** The page may show its login button for a moment while it still loads the account. */
const SIGNED_OUT_STEPS = 3;

/** @type {import("./music-tab.js").MusicSite} */
const SPOTIFY = {
  service: "spotify",
  storageKey: "spotifyTab",
  portName: "spotify-tab",
  files: ["spotify-dom.js", "spotify-tab.js"],
  access: SPOTIFY_ACCESS,
  isMediaId: isSpotifyId,
  mediaUrl: trackUrl,
  mediaIdFromUrl: trackIdFromUrl,
  isSitePage: isSpotifyPage,
  userHost: "accounts.spotify.com",
  changesSongsInPage: true,
  movesOnAfterEnd: false,
  releaseMs: 500,
};

/**
 * Plays Spotify songs in the managed tab, and reads the names of songs and playlists that the user
 * adds. Reading opens one page at a time and waits between its steps, so it asks little of Spotify.
 *
 * @param {{ browser: typeof chrome, send: (message: Record<string, unknown>) => void, setTimer: typeof setTimeout, random: () => number }} options
 *   Browser API and the way to the app.
 */
export function createSpotifyPlayer({ browser, send, setTimer, random }) {
  const music = createMusicTab({ browser, site: SPOTIFY, send, setTimer });
  /**
   * The page that is open for reading. `stopped` is set when the app that asked is gone.
   * @type {null | { url: string, tabId: number | null, returnTo: number | null, stopped: boolean }}
   */
  let reading = null;

  /** Waits a random time within the bounds and returns how long that was. */
  async function pause(fromMs, toMs) {
    const delay = Math.round(fromMs + random() * (toMs - fromMs));
    await new Promise((resolve) => {
      setTimer(resolve, delay);
    });
    return delay;
  }

  /** Runs one step of the page reader. Returns null while the page is not there yet. */
  async function runStep(tabId, func) {
    const target = { tabId };
    await browser.scripting.executeScript({ target, files: ["spotify-dom.js"], injectImmediately: true });
    const [result] = await browser.scripting.executeScript({ target, func, injectImmediately: true });
    return result?.result ?? null;
  }

  function readStep(tabId, func) {
    return runStep(tabId, func).catch(() => null);
  }

  async function read(requestId, url, task) {
    if (!(await browser.permissions.contains(SPOTIFY_ACCESS))) {
      send({ type: "read_failed", requestId, reason: "access" });
      return;
    }
    if (reading) {
      send({ type: "read_failed", requestId, reason: "busy" });
      return;
    }
    const current = { url, tabId: null, returnTo: null, stopped: false };
    reading = current;
    const result = await task(current).catch((error) => {
      console.warn("Ganbaru Spotify reading:", error);
      return { type: "read_failed", reason: "failed" };
    });
    if (current.tabId !== null) {
      await returnToTab(browser, current.tabId, current.returnTo);
      await browser.tabs.remove(current.tabId).catch(() => undefined);
    }
    reading = null;
    if (!current.stopped) send({ ...result, requestId });
  }

  /** Reads one song in a hidden, muted tab, which never gets far enough to play. */
  async function readSong(mediaId, current) {
    // A second page that starts a song would stop the one that plays now.
    const audible = await browser.tabs.query({ url: SPOTIFY_ACCESS.origins, audible: true });
    if (music.isPlaying() || audible.length > 0) return { type: "read_failed", reason: "busy" };
    const created = await browser.tabs.create({ url: current.url, active: false });
    current.tabId = created.id;
    await browser.tabs.update(created.id, { muted: true });
    let waited = 0;
    let signedOutSteps = 0;
    let song = null;
    while (waited < SONG_READ_LIMIT_MS && !current.stopped) {
      waited += await pause(800, 1500);
      const step = await readStep(created.id, () => globalThis.ganbaruSpotify.readSong());
      if (!step) continue;
      song = step.song ?? song;
      if (step.complete) break;
      signedOutSteps = step.signedOut ? signedOutSteps + 1 : 0;
      if (signedOutSteps >= SIGNED_OUT_STEPS) return { type: "read_failed", reason: "sign_in" };
    }
    const item = song && pageItem({ mediaId, ...song });
    return item ? { type: "song", item } : { type: "read_failed", reason: "not_found" };
  }

  /**
   * Reads a playlist in a tab in front, since the page draws its rows only there. The user gets
   * what was read so far when they leave the tab.
   */
  async function readPlaylist(requestId, current) {
    await openInFront(current);
    const songs = new Map();
    const seen = new Set();
    let title = null;
    let total = null;
    let openingMs = 0;
    let stalledMs = 0;
    let quietSteps = 0;
    let signedOutSteps = 0;
    while (!current.stopped) {
      const waited = await pause(1000, 2500);
      const page = await browser.tabs.get(current.tabId).catch(() => null);
      if (!page?.active) break;
      const step = await readStep(current.tabId, () => globalThis.ganbaruSpotify.readPlaylist());
      signedOutSteps = step?.signedOut ? signedOutSteps + 1 : 0;
      if (signedOutSteps >= SIGNED_OUT_STEPS) return { type: "read_failed", reason: "sign_in" };
      if (step?.total == null) {
        openingMs += waited;
        if (openingMs >= PLAYLIST_OPEN_LIMIT_MS) break;
        continue;
      }
      title = pageText(step.title) ?? title;
      total = step.total;
      const before = seen.size;
      for (const row of step.rows) {
        if (seen.has(row.index)) continue;
        seen.add(row.index);
        const item = pageItem(row.item);
        if (item) songs.set(row.index, item);
      }
      const grew = seen.size > before;
      stalledMs = grew ? 0 : stalledMs + waited;
      quietSteps = !grew && step.atEnd ? quietSteps + 1 : 0;
      send({ type: "read_progress", requestId, read: songs.size, total: Math.min(total, MAX_PLAYLIST_SONGS) });
      if (seen.size >= Math.min(total, MAX_PLAYLIST_SONGS)) break;
      if (quietSteps >= QUIET_STEPS_AT_END || stalledMs >= PLAYLIST_STALL_LIMIT_MS) break;
    }
    const items = [...songs].sort(([left], [right]) => left - right)
      .map(([, item]) => item)
      .slice(0, MAX_PLAYLIST_SONGS);
    if (items.length === 0) {
      return { type: "read_failed", reason: stalledMs >= PLAYLIST_STALL_LIMIT_MS ? "timeout" : "not_found" };
    }
    // Rows without a song, such as podcast episodes, are not missing.
    return { type: "playlist", title, total: total - (seen.size - songs.size), items };
  }

  async function openInFront(current) {
    const windowId = await userWindowId(browser);
    if (windowId === null) {
      const opened = await browser.windows.create({ url: current.url, focused: false });
      current.tabId = opened.tabs[0].id;
      return;
    }
    const [previous] = await browser.tabs.query({ active: true, windowId });
    const created = await browser.tabs.create({ windowId, url: current.url, active: true });
    current.tabId = created.id;
    current.returnTo = previous?.id ?? null;
  }

  return {
    /** @param {Record<string, unknown>} message Command of the app for Spotify. */
    handleCommand(message) {
      switch (message.type) {
        case "read_song":
          if (!isSpotifyId(message.mediaId)) return;
          void read(message.requestId, trackUrl(message.mediaId), (current) =>
            readSong(message.mediaId, current));
          break;
        case "read_playlist":
          if (!isSpotifyId(message.playlistId)) return;
          void read(message.requestId, spotifyPlaylistUrl(message.playlistId), (current) =>
            readPlaylist(message.requestId, current));
          break;
        default:
          music.handleCommand(message);
      }
    },

    appClosed() {
      if (reading) reading.stopped = true;
      music.appClosed();
    },

    /** @param {number} tabId Tab that shows the page. @param {string} url Page URL. */
    ownsPage(tabId, url) {
      if (reading && (reading.tabId === null || reading.tabId === tabId) && samePage(url, reading.url)) return true;
      return music.ownsPage(tabId, url);
    },
  };
}

function samePage(url, expected) {
  const trackId = trackIdFromUrl(expected);
  if (trackId) return trackIdFromUrl(url) === trackId;
  return spotifyPlaylistIdFromUrl(url) === spotifyPlaylistIdFromUrl(expected);
}

/** Validates a song read from a page. Returns null for a row that is not a song. */
function pageItem(value) {
  const title = pageText(value?.title);
  if (!title || !isSpotifyId(value.mediaId)) return null;
  return {
    mediaId: value.mediaId,
    title,
    creator: pageText(value.creator),
    imageId: pageCoverId(value.imageId),
    durationMs: pageMilliseconds(value.durationMs),
  };
}
